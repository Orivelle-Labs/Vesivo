import test from 'node:test';
import assert from 'node:assert/strict';
import { assistanceOptions, confirmationIssue, delegationChats, delegationLabels, delegationReason, planIssue, recheckIssue, reminderSummary,
  resourceTaskOptions } from '../../../client/delegation.ts';
import { taskLists, taskTab } from '../../../client/tasks.ts';
import { externalActionBlock } from '../../../client/external-state.ts';
import { blocks, operationFor } from '../../../client/operations.ts';
import { conflictReason, recoverMutation } from '../../../client/revision.ts';

const now=1000, chatId='oc_project', taskId='task-1', profile='vesivo-owned-v1';
const task=(stage='first')=>({taskId,chatId,informationVersion:4,status:'waiting_owner',delegation:{stage,
  candidates:[{chatId,reason:'负责测试环境的同事'}]}});
const mutation=params=>({method:'tasks.delegate',params});
function state() {
  return {
    connection:{profile,identityState:'verified',independentStorageAccepted:true,readReady:true,
      scopeGranted:['im:message.send_as_user'],grantedCapabilities:['reply'],sendAvailable:false},
    runtime:{externalProfile:{profile,state:'ready'},paused:false,sleeping:false},
    model:{protocol:'openai-responses',ready:true,keyConfigured:true,fingerprint:'model'},
    data:{bodyCount:1},
    chats:[{chatId,selected:true,selectable:true,decision:'allowed'}],
    readGrants:[{grantId:'read',decision:'allowed',chatIds:[chatId]}],
    agent:{enabled:true,tasks:[task()],approvals:[],replySettings:{delivery:'review'},policies:[
      {chatId,readGrantId:'read',enabled:true,modelConsent:true,modelFingerprint:'model',actions:['reply']},
    ]},
  };
}

test('delegation stages map to exactly one existing task tab and search includes supporting chats',()=>{
  const groups={todo:['planning','waiting','sending','paused'],confirm:['first','clarify','observe','expand','follow','decision','manual','unknown','failed'],done:['completed']};
  assert.deepEqual(Object.values(groups).flat().sort(),Object.keys(delegationLabels).sort());
  for (const [name,stages] of Object.entries(groups)) {
    for (const stage of stages) assert.equal(taskTab(task(stage),new Set()),name);
  }
  assert.equal(taskTab({...task('completed'),status:'cancelled'},new Set()),null);
  assert.equal(taskTab({...task('follow'),bodyDeleted:true},new Set()),null);
  const work=task('waiting');
  work.delegation.contacts=[{chatId:'oc_support'}];
  work.delegation.blocker='联调环境不可用';
  const search=q=>taskLists([work],new Map([['oc_support','运维支持群']]),new Set(),q).todo;
  assert.equal(search('运维支持群')[0].task.taskId,taskId);
  assert.equal(search('联调环境').length,1);
});

test('only tracked conversations show the effective per-round reminder budget, including owner-only and defaults',()=>{
  assert.equal(reminderSummary({kind:'notify'}),'');
  assert.match(reminderSummary({kind:'track'}),/每轮.*2 次.*4 小时/);
  assert.match(reminderSummary({kind:'ask',reminderLimit:0}),/到期只提醒你/);
  assert.match(reminderSummary({kind:'coordinate',reminderLimit:1,reminderIntervalMinutes:270}),/1 次.*270 分钟/);
});

test('document and calendar tasks are limited to currently usable policies with explicit tool actions',()=>{
  assert.deepEqual(resourceTaskOptions(state(),now),[]);
  for (const action of ['search_documents','calendar_read','calendar_create','calendar_invite']) {
    const s=state();
    s.agent.policies[0].actions=[action];
    assert.deepEqual(resourceTaskOptions(s,now).map(o=>o.value),[chatId]);
    assert.ok(resourceTaskOptions(s,now)[0].detail);
  }
  for (const invalidate of [
    s=>s.runtime.paused=true, s=>s.runtime.sleeping=true, s=>s.agent.enabled=false,
    s=>s.agent.policies[0].revoked=true, s=>s.agent.policies[0].readBlocked=true, s=>s.agent.policies[0].draftOnly=true,
    s=>s.agent.policies[0].expiresAtMs=now, s=>s.agent.policies[0].modelConsent=false, s=>s.model.ready=false,
    s=>s.readGrants[0].collectionPaused=true, s=>s.chats[0].selected=false, s=>s.connection.readReady=false,
    s=>s.agent.policies[0].actions=['create_tasks','follow_up','reply'],
  ]) {
    const s=state();
    s.agent.policies[0].actions=['search_documents','calendar_create'];
    invalidate(s);
    assert.deepEqual(resourceTaskOptions(s,now),[]);
  }
});

test('recipient options are the intersection of selected chats, current policies and live read grants',()=>{
  assert.deepEqual(delegationChats(state(),now).map(c=>c.chatId),[chatId]);
  for (const invalidate of [
    s=>s.chats[0].selected=false, s=>s.chats[0].decision='denied', s=>s.chats[0].paused=true,
    s=>s.chats[0].expiresAtMs=now, s=>s.agent.policies[0].readBlocked=true, s=>s.agent.policies[0].expiresAtMs=now,
    s=>s.agent.policies[0].revoked=true, s=>s.agent.policies[0].modelConsent=false, s=>s.model.fingerprint='other',
    s=>s.readGrants[0].decision='revoked', s=>s.readGrants[0].expiresAtMs=now, s=>s.readGrants[0].collectionPaused=true,
    s=>s.readGrants[0].chatIds=['oc_other'], s=>s.agent.policies[0].readGrantId='missing',
  ]) {
    const s=state();invalidate(s);
    assert.deepEqual(delegationChats(s,now),[]);
    assert.ok(planIssue(s,{chatId},now));
    assert.ok(confirmationIssue(s,task(),'确认排期',now));
  }
  assert.equal(planIssue(state(),{chatId},now),'');
  assert.ok(planIssue(state(),{chatId:'not-selected'},now));
});

test('first, follow and expanded-audience confirmations require an editable body and recheck handoff under either global setting',()=>{
  for (const delivery of ['review','auto']) {
    const s=state();s.agent.replySettings.delivery=delivery;
    for (const stage of ['first','follow','expand']) {
      const t=task(stage);
      assert.equal(confirmationIssue(s,t,'核对排期',now),'');
      for (const body of [' ', '（由 Vesivo 代回复）','请'.repeat(1334)]) assert.ok(confirmationIssue(s,t,body,now));
      s.agent.policies[0].takenOver=true;
      assert.match(confirmationIssue(s,t,'核对排期',now),/接管/);
      s.agent.policies[0].takenOver=false;
      s.agent.policies[0].actions=[];
      assert.match(confirmationIssue(s,t,'核对排期',now),/会话回复权限/);
      s.agent.policies[0].actions=['reply'];
    }
  }
  for (const invalid of [task('unknown'),task('paused'),task('manual'),{...task(),informationVersion:undefined},
    {...task(),status:'completed'},{...task(),bodyDeleted:true}]) assert.ok(confirmationIssue(state(),invalid,'消息',now));
});

test('stale initial and observe plans require regeneration, confirmed reviews keep their own refresh action',()=>{
  for (const stage of ['first','observe','follow','expand']) {
    const t=task(stage);
    t.delegation.needsRefresh=true;
    t.delegation.confirmed=stage==='follow' || stage==='expand';
    assert.match(confirmationIssue(state(),t,'核对排期',now),t.delegation.confirmed?/重新核对/:/重新生成计划/);
  }
});

test('only a verified reply grant allows a text confirmation, regardless of current dispatch availability',()=>{
  const s=state();
  for (const sendAvailable of [false,true]) {
    s.connection.sendAvailable=sendAvailable;
    for (const grantedCapabilities of [['reply'],['calendar_create'],undefined]) {
      s.connection.grantedCapabilities=grantedCapabilities;
      const expected=grantedCapabilities?.includes('reply')?'':'请先在飞书连接中补充发送权限。';
      for (const stage of ['first','follow','expand']) {
        assert.equal(confirmationIssue(s,task(stage),'请核对排期',now),expected);
      }
      assert.equal(planIssue(s,{chatId},now),'');
      assert.equal(confirmationIssue(s,task('observe'),'',now),'');
      assert.equal(externalActionBlock(s,'tasks.delegate',{action:'answer',taskId,version:4,note:'继续观察'}),null);
    }
  }
});

test('a helper needs a reply grant and an eligible conversation even before the first approved send',()=>{
  const s=state(), t=task('decision');
  t.chatId='oc_original';
  t.delegation.canSelectContact=true;
  s.chats[0].name='项目组';
  const answer={action:'answer',taskId,version:4,note:'一起核对',chatId};
  assert.deepEqual(assistanceOptions(s,t,now).map(c=>c.value),[chatId]);
  assert.equal(externalActionBlock(s,'tasks.delegate',answer),null);
  for (const change of [
    s=>s.agent.policies[0].takenOver=true, s=>s.agent.policies[0].actions=[],
    s=>s.readGrants[0].decision='revoked', s=>s.connection.identityState='unverified',
    s=>s.runtime.paused=true, s=>s.runtime.sleeping=true, s=>s.agent.enabled=false, s=>s.model.ready=false,
  ]) {
    const changed=structuredClone(s);
    change(changed);
    assert.deepEqual(assistanceOptions(changed,t,now),[]);
  }
  s.connection.grantedCapabilities=[];
  s.connection.sendAvailable=true;
  assert.deepEqual(assistanceOptions(s,t,now),[]);
  assert.match(externalActionBlock(s,'tasks.delegate',answer),/发送权限/);
});

test('offline or paused agents may still decline, cancel and record personal handoff without allowing new deliveries',()=>{
  for (const change of [s=>s.runtime.sleeping=true,s=>s.runtime.paused=true,s=>s.agent.enabled=false,
    s=>s.model.ready=false,s=>s.connection.readReady=false]) {
    const s=state();change(s);
    for (const action of ['plan','resume','confirm','answer','recheck']) assert.ok(externalActionBlock(s,'tasks.delegate',{action}));
    for (const action of ['decline','pause','personal','complete','dismiss','cancel','archive']) assert.equal(externalActionBlock(s,'tasks.delegate',{action}),null);
  }
});

test('reconciliation requires a usable receipt, an active agent and the original conversation policy, without a new message send',()=>{
  const s=state(), t={...task('unknown'),status:'unknown'};
  s.connection.grantedCapabilities=[];
  s.readGrants[0].collectionPaused=true;
  assert.equal(recheckIssue(s,t,now),'');
  s.agent.policies[0].revoked=true;
  assert.match(recheckIssue(s,t,now),/原会话授权/);
  t.delegation.canRecheck=false;
  assert.match(recheckIssue(s,t,now),/平台未返回消息标识/);
  assert.ok(recheckIssue(s,task('first'),now));
});

test('expanded contact approval requires a reason for the exact recipient and topic',()=>{
  const s=state(), t={...task('expand'),threadId:'omt-one'};
  t.delegation.candidates.push({chatId,threadId:'omt-two',reason:'不同话题'});
  assert.equal(delegationReason(t),undefined);
  assert.match(confirmationIssue(s,t,'需要协助',now),/理由/);
  t.delegation.candidates.push({chatId,threadId:'omt-one',reason:'负责协调测试机'});
  assert.equal(delegationReason(t),'负责协调测试机');
  assert.equal(confirmationIssue(s,t,'需要协助',now),'');
});

test('a confirmation reserves the paged task and actual recipient without retaining text or replaying a stale click',async()=>{
  const s=state();s.agent.tasks=[];
  const request=mutation({action:'confirm',taskId,version:4,text:'仅这一条消息'});
  const op=operationFor(request,s,chatId);
  assert.deepEqual(op,{method:'tasks.delegate',area:'chat',taskId,chatId});
  assert.ok(blocks(op,'task',{taskId}));
  assert.ok(blocks(op,'chat',{chatId}));
  assert.ok(!blocks(op,'controls'),'the owner may still pause the agent');
  assert.ok(blocks({method:'agent.replies',area:'controls'},op.area,op),'a pending settings change blocks confirmation');
  assert.ok(!blocks(op,'chat',{chatId:'oc_other'}));
  assert.equal(await recoverMutation(request,s,structuredClone(s),{},false),undefined);
  assert.equal(conflictReason('tasks.delegate','委托已更新，请查看最新内容。'),'委托已更新，请查看最新内容。');
  assert.equal(conflictReason('tasks.delegate','unknown provider output'),undefined);
});
