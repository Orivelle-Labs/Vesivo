import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import * as agent from '../../../client/agent.ts';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import { progressLabel, conversationQueue } from '../../../client/conversations.ts';
import { useTurnClickGuard } from '../../../client/composables/useTurnClickGuard.ts';
import { externalActionBlock, replyGrantIssue } from '../../../client/external-state.ts';

const { descriptor } = parse(readFileSync(new URL('../../../client/components/ApprovalCard.vue', import.meta.url), 'utf8'));
const render = Vue.compile(descriptor.template.content);
const marker = '\n\n（由 Vesivo 代回复）';
const approval = {
  approvalId:'draft-1', taskId:'turn', toolName:'messages_reply', digest:'digest', policyVersion:2,
  chatId:'oc_shared', status:'pending', expiresAtMs:Number.MAX_SAFE_INTEGER, reason:'请核对并确认这条回复。',
  arguments:{text:'辛苦验证！'+marker, chatId:'oc_shared',parentMessageId:'om_one',sourceDocumentIds:[]},
};
function setup(t, changes = {}, edit) {
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const stub = { default: () => null }, calls = [], edits = [];
  const props = Vue.reactive({inline:true,redraft:true,edit,approval:{...approval,...changes}});
  const client = Vue.reactive({
    busy:false,busyFor(){return this.busy;},canRunAgent:true,snapshot:{chats:[],
      connection:{accountAlias:'one',sessionId:'s1',identityState:'verified',grantedCapabilities:['reply'],sendAvailable:false},
      runtime:{paused:false,sleeping:false},
      agent:{enabled:true,policies:[],approvals:[props.approval],tasks:[]}},
    call: async (method,params) => { calls.push([method,params]); return true; },
    notify() {},refresh() {},
  });
  const component = componentScript(descriptor, {
    vue:{...Vue,onBeforeUnmount:Vue.onScopeDispose}, '../stores/client':{useClientStore:()=>client},
    '../agent':agent,'../external-state':{replyGrantIssue},'./Icon.vue':stub,'./CloudSources.vue':stub,'./Modal.vue':stub,'./MessageText.vue':stub,
  });
  const ui = scope.run(() => component.setup(props,{expose(){},emit:(_name,value)=>edits.push(value)}));
  const Modal = { props:{open:Boolean}, setup:(p,{slots})=>()=>p.open ? Vue.h('section',slots.default?.()) : null };
  const html = () => renderToString(Vue.createSSRApp({props:component.props,render,setup:()=>({...ui}),
    components:{Modal,Icon:stub.default,CloudSources:stub.default,MessageText:stub.default}},props));
  return {ui,client,props,calls,edits,html};
}

test('inline replies require the verified grant only for sending, including after a live revocation', async t=>{
  const {ui,client,html,calls}=setup(t);
  const button=(markup,label)=>[...markup.matchAll(/<button([^>]*)>(?:<!---->)?([^<]+)<\/button>/g)].find(m=>m[2]===label)?.[1];
  assert.doesNotMatch(button(await html(),'确认发送'),/disabled/);
  Object.assign(client.snapshot.connection,{grantedCapabilities:[],sendAvailable:true});
  await ui.decide('approve',true);
  assert.deepEqual(calls,[]);
  const blocked=await html();
  assert.match(button(blocked,'确认发送'),/disabled/);
  assert.match(blocked,/请先在飞书连接中补充发送权限。/);
  for (const label of ['重新起草','按要求改写','放弃草稿']) assert.doesNotMatch(button(blocked,label),/disabled/,label);
  ui.body.value='手改稿';
  ui.startRewrite();
  ui.instruction.value='改成短句';
  await ui.submitRewrite();
  await ui.decide('reject');
  assert.deepEqual(calls,[
    ['approvals.decide',{approvalId:'draft-1',decision:'rewrite',replyText:'手改稿',instruction:'改成短句'}],
    ['approvals.decide',{approvalId:'draft-1',decision:'reject'}],
  ]);
});

test('a task approval rechecks the grant while open and keeps edits until explicit confirmation',async t=>{
  const {ui,client,props,calls,html}=setup(t);
  Object.assign(props,{inline:false,taskView:true});
  ui.show();
  ui.reviewed.value=true;
  delete client.snapshot.connection.grantedCapabilities;
  await ui.decide('approve');
  assert.deepEqual(calls,[]);
  const blocked=await html();
  assert.equal(blocked.match(/请先在飞书连接中补充发送权限。/g)?.length,1);
  assert.match(blocked,/<button[^>]*disabled[^>]*>确认发送<\/button>/);
  ui.open.value=false;
  assert.match(await html(),/请先在飞书连接中补充发送权限。/);
  ui.buffer.value='保留这份修改';
  ui.saveDraft();
  assert.equal(ui.body.value,'保留这份修改');
  client.snapshot.connection.grantedCapabilities=['reply'];
  assert.doesNotMatch(await html(),/补充发送权限/);
  ui.show();
  await ui.decide('approve');
  assert.deepEqual(calls,[]);
  ui.reviewed.value=true;
  await ui.decide('approve');
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'approve',replyText:'保留这份修改',review:true}]]);
});

test('a non-message approval does not require reply permission',async t=>{
  const {ui,client,calls}=setup(t,{toolName:'calendar_create',arguments:{summary:'内部讨论'}});
  client.snapshot.connection.grantedCapabilities=['calendar_create'];
  ui.show();
  ui.reviewed.value=true;
  await ui.decide('approve');
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'approve'}]]);
});

test('the generic approval dialog cannot approve or edit a reaction',async t=>{
  const {ui,calls}=setup(t,{toolName:'messages_react',arguments:{chatId:approval.chatId,parentMessageId:'om_m',emojiType:'OK'}});
  ui.show();
  assert.equal(ui.open.value,false);
  ui.reviewed.value=true;
  ui.startRewrite();
  assert.equal(ui.revising.value,false);
  await ui.decide('approve',true);
  assert.deepEqual(calls,[]);
});

test('saving and confirming a task draft counts 4000 body code points, with or without a legacy marker', async t => {
  for (const [unit,suffix] of [['汉',marker],['𠮷',''],['🙂',marker]]) {
    const {ui,props,calls}=setup(t,{arguments:{...approval.arguments,text:'原稿'+suffix}});
    Object.assign(props,{inline:false,taskView:true});
    const limit=unit.repeat(4000);
    ui.editing.value=true;
    for (const invalid of [' \n\t',limit+unit,limit+' ','手动添加'+marker]) {
      ui.buffer.value=invalid;
      ui.saveDraft();
      assert.equal(ui.editing.value,true);
      assert.equal(ui.body.value,'原稿');
    }
    ui.buffer.value=limit;
    ui.saveDraft();
    assert.equal(ui.editing.value,false);
    assert.equal(ui.body.value,limit);
    assert.equal(ui.edited.value,true);
    ui.show();
    await ui.decide('approve');
    assert.deepEqual(calls,[],'saving still requires explicit review');
    ui.reviewed.value=true;
    await ui.decide('approve');
    assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'approve',
      replyText:limit,review:true}]]);
  }
});

test('inline send and rewrite validate the editable body before starting and submitting', async t => {
  const {ui,calls}=setup(t);
  const limit='文'.repeat(3999)+'🙂';
  for (const [invalid,reason] of [
    ['\t\n　','请填写回复正文。'],
    ['文'.repeat(4001),'回复正文最多 4000 个字符。'],
    [limit+'🙂','回复正文最多 4000 个字符。'],
    ['重复'+marker,'请移除正文中的代回复标识。'],
    ['嵌入'+marker+'标识','请移除正文中的代回复标识。'],
  ]) {
    ui.body.value=invalid;
    assert.equal(ui.bodyError.value,reason);
    await ui.decide('approve',true);
    ui.startRewrite();
    assert.equal(ui.revising.value,false);
    assert.deepEqual(calls,[]);
  }
  ui.body.value=limit;
  ui.startRewrite();
  const instruction='字'.repeat(333)+'!';
  ui.instruction.value=instruction;
  assert.equal(ui.readyToRewrite.value,true);
  ui.body.value+=' ';
  await ui.submitRewrite();
  assert.deepEqual(calls,[]);
  ui.body.value=limit;
  await ui.submitRewrite();
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'rewrite',
    replyText:limit,instruction}]]);
});

test('an unchanged full-length approval sends only its ID and decision, and hides the legacy marker', async t => {
  const body='🙂'.repeat(4000);
  const {ui,calls}=setup(t,{arguments:{...approval.arguments,text:body+marker}});
  assert.equal(ui.body.value,body);
  assert.equal(ui.fields.value.find(field=>field.label==='最终发送正文').value,body);
  assert.equal(ui.edited.value,false);
  await ui.decide('approve',true);
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'approve'}]]);
});

test('rewrite uses only the visible draft, never sends, and permits only one outstanding request', async t => {
  const {ui,calls} = setup(t);
  ui.body.value = '手改稿';
  ui.startRewrite();
  assert.equal(ui.readyToRewrite.value,false);
  await ui.decide('approve',true);
  ui.show();
  assert.equal(ui.open.value,false);
  ui.instruction.value='字'.repeat(334);
  await ui.submitRewrite();
  assert.deepEqual(calls,[]);
  ui.instruction.value='  补充我下周安排复测  ';
  ui.rewriteKey({key:'Enter',metaKey:true,isComposing:true});
  ui.rewriteKey({key:'Enter'});
  assert.deepEqual(calls,[]);
  const pending=ui.submitRewrite();
  await ui.submitRewrite();
  await pending;
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'rewrite',
    replyText:'手改稿',instruction:'补充我下周安排复测'}]]);
  assert.equal(ui.instruction.value,'');
  assert.equal(ui.revising.value,false);
});

test('cancel, expiry, changed sessions, and no model permission never submit a correction', async t => {
  const {ui,client,calls}=setup(t);
  ui.startRewrite();
  ui.instruction.value='她指的是另一个人';
  ui.cancelRewrite();
  assert.equal(ui.body.value,'辛苦验证！');
  assert.equal(ui.instruction.value,'');
  ui.startRewrite();
  ui.instruction.value='旧会话的修改要求';
  client.snapshot.connection.sessionId='s2';
  await Vue.nextTick();
  assert.equal(ui.revising.value,false);
  assert.equal(ui.instruction.value,'');
  ui.startRewrite();
  ui.instruction.value='再确认一下';
  client.canRunAgent=false;
  await ui.submitRewrite();
  client.canRunAgent=true;
  client.snapshot.agent.approvals[0].expiresAtMs=1;
  await ui.submitRewrite();
  assert.deepEqual(calls,[]);
  assert.ok(externalActionBlock(client.snapshot,'approvals.decide',{decision:'rewrite'}));
});

test('a rejected rewrite preserves the edit and instruction for an explicit retry', async t => {
  const {ui,client}=setup(t);
  client.call=async () => undefined;
  ui.body.value='还没发的修改';
  ui.startRewrite();
  ui.instruction.value='说明谁负责';
  await ui.submitRewrite();
  assert.equal(ui.body.value,'还没发的修改');
  assert.equal(ui.instruction.value,'说明谁负责');
  assert.ok(ui.readyToRewrite.value);
});

test('restore is an editable local change and does not silently opt in to review', async t => {
  const {ui,calls,edits}=setup(t,{previousDraft:'上一稿'+marker});
  ui.body.value='最新手改';
  ui.restoreDraft();
  assert.equal(ui.body.value,'上一稿');
  assert.deepEqual(edits.at(-1),{body:'上一稿',learn:false,redo:{body:'最新手改',learn:true}});
  ui.restoreDraft();
  assert.equal(ui.body.value,'最新手改');
  assert.deepEqual(calls,[]);
  ui.restoreDraft();
  await ui.decide('approve',true);
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'draft-1',decision:'approve',
    replyText:'上一稿',review:false}]]);
});

test('a second click on the generate button cannot send the replacement approval',()=>{
  for (const [name,key] of [['OverviewPage','review'],['ConversationsPage','active']]) {
    const { descriptor }=parse(readFileSync(new URL('../../../client/pages/'+name+'.vue',import.meta.url),'utf8'));
    const wrapper=descriptor.template.content.split('<ConversationReview ')[0].split('<').findLast(tag=>tag.includes('guardTurnClick('));
    assert.ok(wrapper?.includes('@click.capture="guardTurnClick($event,'+key+'.key)"'),name);
  }
  const task={taskId:'turn',businessKey:'inbox:turn',chatId:approval.chatId,informationVersion:2,status:'waiting_owner'};
  const before=conversationQueue([task],[approval]).replies[0];
  const after=conversationQueue([{...task,informationVersion:3}],[{...approval,approvalId:'draft-2'}]).replies[0];
  assert.notEqual(before.key,after.key);
  let stopped=false;
  const guard=useTurnClickGuard();
  const click=(key,timeStamp)=>guard({timeStamp,detail:1,clientX:85,clientY:30,target:{closest:()=>true},
    preventDefault(){},stopPropagation(){stopped=true;}},key);
  click(before.key,100);
  click(after.key,230);
  assert.equal(stopped,true);
  assert.equal(progressLabel({...task,rewriting:true,status:'running'}),'正在按要求改写草稿');
});

test('switching conversations preserves the correction and both undo states within one approval',async t=>{
  const revised={previousDraft:'最初的正文'};
  const first=setup(t,revised);
  first.ui.body.value='改写后我手动改过';
  first.ui.restoreDraft();
  const other=setup(t,revised,first.edits.at(-1));
  assert.equal(other.ui.body.value,revised.previousDraft);
  assert.ok(other.ui.redo.value);
  other.ui.restoreDraft();
  assert.equal(other.ui.body.value,'改写后我手动改过');
  assert.equal(other.ui.learn.value,true);
  other.ui.startRewrite();
  other.ui.instruction.value='再修正指代';
  const returned=setup(t,revised,other.edits.at(-1));
  assert.ok(returned.ui.revising.value);
  assert.equal(returned.ui.instruction.value,'再修正指代');
  assert.deepEqual(returned.calls,[]);
});
