import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setImmediate as settle } from 'node:timers/promises';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import * as agent from '../../../client/agent.ts';
import * as conversations from '../../../client/conversations.ts';
import * as memory from '../../../client/memory.ts';
import { componentScript } from './component-script-fixture.mjs';

const { descriptor } = parse(readFileSync(new URL('../../../client/components/ConversationSummary.vue', import.meta.url), 'utf8'));
const knowledge = {memoryId:'k',category:'knowledge',indices:[0,1]};
const preference = {memoryId:'p',category:'preference',indices:[1]};
const chatId='oc_summary';
const messages=['om_rule','om_other','om_reply'].map((messageId,i)=>({
  messageId,hash:String(i).repeat(64),bytes:50,text:['报销时间','午饭','我先回复结论'][i]
}));

async function fixture(t, proposals=[knowledge,preference], {running=false, rows={}, result={}, preview=messages, selectOnly=false, selectedSamples,maxImages}={}) {
  const modelFingerprint='stored', grantId='grant';
  const props=Vue.reactive({chat:{chatId,selected:true,permissionRevision:1,expiresAtMs:null}});
  const calls=[],writes=[],events=[],reads=[];
  const originals={
    ...rows,
    k:{chatId,memoryId:'k',category:'knowledge',pending:true,text:'报销须在本月内完成',scope:'chat',allowedChatIds:[chatId],
      source:{type:'conversation_summary',messageIds:['om_rule','om_reply']},...rows.k},
    p:{chatId,memoryId:'p',category:'preference',pending:true,text:'回复先说结论',scope:'chat',allowedChatIds:[chatId],
      source:{type:'conversation_summary',messageIds:['om_reply']},...rows.p},
  };
  const client=Vue.reactive({
    canRunAgent:true,now:10,busyFor:()=>false,notify(){},
    snapshot:{connection:{sessionId:'login',accountAlias:'owner'},runtime:{},model:{fingerprint:modelFingerprint},
      agent:{learning:{}},data:{bodyCount:3,proposalVersion:'start'},
      readGrants:[{grantId,decision:'allowed',chatIds:[chatId],expiresAtMs:null}]},
    async call(method,params,options){
      calls.push(method);
      if(method==='data.messages')return {chatId,modelFingerprint,grantId,scope:'range',messages:preview,total:preview.length,maxBytes:1000,maxImages};
      if(method==='agent.learnNow'){
        const id=params.selection.id;
        assert.deepEqual(params,{modelFingerprint,selection:{id,chatId,grantId,scope:'range',
          samples:selectedSamples??[messages[0],messages[2]].map(({messageId,hash})=>({id:messageId,hash}))}});
        client.snapshot.agent.learning={running,conversation:{id,chatId,status:'completed',reason:null,proposals,...result}};
        return true;
      }
      if(method==='memory.list'){
        assert.equal(params.section,'proposal');
        assert.equal(options.isCurrent(),true);
        reads.push(params.memoryId);
        return {...originals[params.memoryId],version:client.snapshot.data.proposalVersion};
      }
      assert.equal(method,'memory.manage');
      writes.push(params);
      assert.equal(options.canRetryConfirm(),true);
      client.snapshot.data.proposalVersion='changed-'+writes.length;
      return true;
    },
  });
  const stub={default:()=>null};
  const component=componentScript(descriptor,{
    vue:{...Vue,onBeforeUnmount:Vue.onScopeDispose,onMounted(){}},
    '../stores/client':{useClientStore:()=>client},'../agent':agent,'../memory':memory,'../conversations':conversations,
    '../model-state':{savedModelName:()=>''},'../composables/useMemorySource':{sourceDate:()=>''},
    './ChoiceMenu.vue':stub,'./Icon.vue':stub,'./MemoryScopePicker.vue':stub,'./MessageText.vue':stub,'./Modal.vue':stub,
  });
  const scope=Vue.effectScope();
  t.after(()=>scope.stop());
  const ui=scope.run(()=>component.setup(props,{expose(){},emit:e=>events.push(e)}));
  await ui.currentConversation();
  if(selectOnly)return {ui,calls};
  ui.checked.value=['om_rule','om_reply'];
  await ui.generate();
  await settle();
  return {ui,client,props,calls,reads,writes,events,originals,close:()=>scope.stop()};
}

test('a time range with interleaved topics selects only one topic, never all search results',async t=>{
  const preview=messages.map((m,i)=>({...m,threadId:i===1?'omt_B':'omt_A'}));
  preview.push({...messages[0],messageId:'om_plain'});
  const {ui,calls}=await fixture(t,[],{preview,selectOnly:true});
  assert.deepEqual(ui.checked.value,['om_plain']);
  ui.chooseThread('omt_B');
  assert.deepEqual(ui.checked.value,['om_other']);
  ui.chooseThread('omt_A');
  assert.deepEqual(ui.checked.value,['om_rule','om_reply']);
  ui.checked.value.push('om_other');
  await ui.generate();
  assert.deepEqual(calls,['data.messages']);
  ui.tab.value='find';
  ui.query.value='全部';
  await ui.search();
  assert.equal(ui.rows.value.length,4);
  assert.deepEqual(ui.checked.value,[]);
  await ui.search('om_reply');
  assert.deepEqual(ui.checked.value,['om_rule','om_reply']);
  await ui.generate();
  assert.ok(calls.includes('agent.learnNow'));
});

test('one preference may cite only the second selected message and can be manually filed as save-only knowledge', async t=>{
  const {ui,writes,events}=await fixture(t,[preference]);
  assert.equal(ui.phase.value,'review');
  assert.deepEqual(ui.current.value.sources.map(m=>m.messageId),['om_reply']);
  assert.deepEqual(ui.current.value.scope,{scope:'chat',allowedChatIds:[chatId]});
  ui.current.value.category='knowledge';
  ui.current.value.scope={scope:'chat',allowedChatIds:[]};
  await ui.decide('confirm');
  assert.deepEqual(writes,[{memoryId:'p',action:'confirm',category:'knowledge',text:'回复先说结论',scope:'chat',allowedChatIds:[]}]);
  assert.deepEqual(events,['close']);
});

test('a legacy knowledge draft keeps its evidence when explicitly approved for all chats',async t=>{
  const text='规则　报销\n报销须在本月内完成';
  const {ui,writes,originals}=await fixture(t,[knowledge],{rows:{k:{text,verification:'verified',knowledgeType:'rule'}}});
  assert.equal(ui.current.value.draft,'报销须在本月内完成');
  assert.deepEqual(ui.current.value.scope,memory.chatScope(chatId));
  ui.current.value.scope.scope='global';
  await ui.decide('confirm');
  assert.deepEqual(writes,[{memoryId:'k',action:'confirm',category:'knowledge',text,scope:'global',allowedChatIds:[]}]);
  assert.equal(originals.k.text,text);
  assert.equal(originals.k.verification,'verified');
});

test('ignoring the second suggestion preserves the first local draft and closing leaves it pending', async t=>{
  const {ui,writes,events,originals,calls,close}=await fixture(t);
  ui.current.value.draft='本月内报销';
  ui.current.value.scope.allowedChatIds=[];
  ui.choose(1);
  assert.equal(ui.current.value.memoryId,'p');
  assert.deepEqual(ui.current.value.scope.allowedChatIds,[chatId]);
  ui.current.value.scope.scope='global';
  await ui.decide('dismiss');
  assert.deepEqual(events,[]);
  assert.equal(ui.current.value.memoryId,'k');
  assert.equal(ui.current.value.draft,'本月内报销');
  assert.deepEqual(ui.current.value.scope,{scope:'chat',allowedChatIds:[]});
  close();
  await ui.decide('confirm');
  assert.deepEqual(writes,[{memoryId:'p',action:'dismiss'}]);
  assert.equal(originals.k.pending,true);
  assert.equal(originals.k.text,'报销须在本月内完成');
  assert.equal(calls.filter(m=>m==='agent.learnNow').length,1);
});

test('a sibling decision rechecks the remaining original and cannot confirm stale content', async t=>{
  const {ui,writes,reads,originals}=await fixture(t);
  await ui.decide('dismiss');
  assert.equal(ui.current.value.memoryId,'p');
  originals.p.text='后来有新内容';
  await ui.decide('confirm');
  assert.deepEqual(reads,['k','p','p']);
  assert.deepEqual(writes,[{memoryId:'k',action:'dismiss'}]);
  assert.match(ui.error.value,/建议已变化/);
  assert.equal(ui.current.value.draft,'回复先说结论');
});

test('a completed empty summary offers no write, while a delayed result uses the submitted selection', async t=>{
  const empty=await fixture(t,[]);
  assert.equal(empty.ui.phase.value,'empty');
  assert.equal(empty.ui.error.value,'');
  assert.equal(empty.ui.emptyReason.value,'这次没有需要新增的记忆。');
  assert.deepEqual(empty.reads,[]);
  const reason='已有相似记忆，或这段来源已被忽略或删除。';
  const duplicate=await fixture(t,[],{result:{reason}});
  assert.equal(duplicate.ui.emptyReason.value,reason);
  assert.deepEqual(duplicate.reads,[]);
  const {ui,client,reads}=await fixture(t,[preference],{running:true});
  assert.equal(ui.phase.value,'running');
  ui.checked.value=['om_other'];
  client.snapshot.agent.learning.running=false;
  await settle();
  assert.deepEqual(reads,['p']);
  assert.deepEqual(ui.current.value.sources.map(m=>m.messageId),['om_reply']);
});

test('invalid request binding, duplicate preferences or IDs and invalid evidence never reach review', async t=>{
  for(const proposals of [
    [knowledge,preference,knowledge],[knowledge,knowledge],[preference,knowledge],
    [preference,{...preference,memoryId:'p2'}],Array.from({length:7},(_,i)=>({...knowledge,memoryId:'k'+i})),
    [knowledge,{...preference,memoryId:'k'}],[{...knowledge,category:'unknown'}],
    ...[[],[0,0],[1,0],[2],[-1],[0.5],['0']].map(indices=>[{...knowledge,indices}]),
  ]){
    const {ui,reads}=await fixture(t,proposals);
    assert.equal(ui.phase.value,'stopped');
    assert.deepEqual(reads,[]);
  }
  for(const result of [{id:'other'},{chatId:'other'},{status:'failed'},{proposals:null}]){
    const {ui,reads}=await fixture(t,[knowledge],{result});
    assert.equal(ui.phase.value,'stopped');
    assert.deepEqual(reads,[]);
  }
});

test('topic previews leave pictures unchecked and submit only the selected image digests',async t=>{
  const imageHash='a'.repeat(64);
  const preview=messages.map((row,i)=>i===2?row:{...row,imageHash,imageCount:i+1,text:i===0?'[图片]':'富文本含图片'});
  const {ui,calls}=await fixture(t,[],{preview,selectOnly:true,maxImages:1,selectedSamples:[
    {id:'om_rule',hash:messages[0].hash,imageHash,imageCount:1},
    {id:'om_reply',hash:messages[2].hash},
  ]});
  assert.equal(ui.hasImages.value,true);
  assert.deepEqual(ui.checked.value,['om_reply']);
  assert.equal(ui.imageCount.value,0);
  ui.checked.value.push('om_rule','om_other');
  assert.equal(ui.imageCount.value,3);
  assert.equal(ui.tooManyImages.value,true);
  await ui.generate();
  assert.deepEqual(calls,['data.messages']);
  ui.chooseThread('');
  assert.deepEqual(ui.checked.value,['om_reply']);
  ui.checked.value.push('om_rule');
  assert.equal(ui.imageCount.value,1);
  assert.equal(ui.tooManyImages.value,false);
  await ui.generate();
  assert.deepEqual(calls,['data.messages','agent.learnNow']);
  for(const bad of [{imageCount:1},{imageHash},{imageCount:-1,imageHash},{imageCount:1.5,imageHash},{imageCount:1,imageHash:'broken'}]){
    const broken=await fixture(t,[],{selectOnly:true,preview:[{...messages[0],...bad}]});
    assert.equal(broken.ui.preview.value,undefined);
    await broken.ui.generate();
    assert.deepEqual(broken.calls,['data.messages']);
  }
});

test('six knowledge proposals keep independent drafts, citations and scopes without submitting evidence metadata',async t=>{
  const proposals=Array.from({length:6},(_,i)=>({...knowledge,memoryId:'k'+i,indices:[i%2]}));
  const rows=Object.fromEntries(proposals.map(({memoryId,indices:[index]},i)=>[memoryId,{
    memoryId,chatId,category:'knowledge',pending:true,text:'知识 '+i,scope:'chat',allowedChatIds:[chatId],
    verification:'executed',knowledgeType:'procedure',
    source:{type:'conversation_summary',messageIds:[index?'om_reply':'om_rule']},
  }]));
  const {ui,reads,writes,events,calls}=await fixture(t,proposals,{rows});
  assert.equal(ui.reviews.value.length,6);
  assert.deepEqual(reads,proposals.map(p=>p.memoryId));
  ui.current.value.draft='根据原始记录修正的知识';
  ui.choose(5);
  assert.deepEqual(ui.current.value.sources.map(m=>m.messageId),['om_reply']);
  assert.equal(ui.current.value.draft,'知识 5');
  ui.current.value.scope.scope='global';
  await ui.decide('confirm');
  assert.deepEqual(writes[0],{memoryId:'k5',action:'confirm',text:'知识 5',category:'knowledge',scope:'global',allowedChatIds:[]});
  assert.equal(ui.current.value.draft,'根据原始记录修正的知识');
  assert.deepEqual(ui.current.value.scope,memory.chatScope(chatId));
  await ui.decide('confirm');
  assert.deepEqual(writes[1],{memoryId:'k0',action:'confirm',text:'根据原始记录修正的知识',
    category:'knowledge',scope:'chat',allowedChatIds:[chatId]});
  assert.equal(ui.reviews.value.length,4);
  for(let i=0;i<4;i++)await ui.decide('dismiss');
  assert.deepEqual(writes.slice(2),[1,2,3,4].map(i=>({memoryId:'k'+i,action:'dismiss'})));
  assert.deepEqual(events,['close']);
  assert.equal(calls.filter(c=>c==='agent.learnNow').length,1);
});

test('a changed or misattributed proposal cannot replace its sibling or provide unrelated evidence', async t=>{
  for(const k of [
    {pending:false},{disabled:true},{category:'preference'},{chatId:'another'},{memoryId:'other'},
    {source:{type:'reply_review',messageIds:['om_rule','om_reply']}},
    ...[['om_rule','om_other'],['om_reply','om_rule'],['om_rule']].map(messageIds=>({source:{type:'conversation_summary',messageIds}})),
  ]){
    const {ui,writes}=await fixture(t,undefined,{rows:{k}});
    assert.deepEqual(ui.reviews.value.map(r=>r.memoryId),['p']);
    assert.match(ui.error.value,/建议已变化/);
    assert.deepEqual(writes,[]);
  }
});

test('changed permissions close the review before either item can be submitted', async t=>{
  const {ui,props,writes,events}=await fixture(t);
  props.chat.permissionRevision++;
  await Vue.nextTick();
  assert.deepEqual(events,['close']);
  await ui.decide('confirm');
  await ui.decide('dismiss');
  assert.deepEqual(writes,[]);
});

test('a pending recheck blocks a second decision and never writes after the dialog closes', async t=>{
  const {ui,client,writes,close}=await fixture(t);
  const gate=Promise.withResolvers();
  const call=client.call;
  client.call=async (...args)=>{
    const response=await call(...args);
    if(args[0]==='memory.list')await gate.promise;
    return response;
  };
  client.snapshot.data.proposalVersion='changed';
  const first=ui.decide('confirm');
  ui.choose(1);
  assert.equal(ui.current.value.memoryId,'k');
  assert.equal(ui.busy.value,true);
  await ui.decide('dismiss');
  close();
  gate.resolve();
  await first;
  assert.deepEqual(writes,[]);
});

test('a failed decision leaves both drafts intact and retrying does not repeat the model call', async t=>{
  const {ui,client,calls,writes}=await fixture(t);
  ui.current.value.draft='修改后的知识';
  ui.choose(1);
  ui.current.value.draft='修改后的偏好';
  const call=client.call;
  client.call=async ()=>undefined;
  await ui.decide('confirm');
  assert.match(ui.error.value,/未能保存/);
  assert.equal(ui.reviews.value.length,2);
  assert.equal(ui.current.value.draft,'修改后的偏好');
  client.call=call;
  await ui.decide('confirm');
  assert.equal(writes.length,1);
  assert.equal(writes[0].memoryId,'p');
  assert.equal(writes[0].text,'修改后的偏好');
  assert.equal(ui.current.value.draft,'修改后的知识');
  assert.equal(calls.filter(method=>method==='agent.learnNow').length,1);
});
