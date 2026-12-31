import test from 'node:test';
import assert from 'node:assert/strict';
import { assistanceOptions, completedFeedback, confirmationIssue, delegationChats, delegationLabels, delegationReason, feedbackAttention,
  feedbackIssue, feedbackLabels, planIssue, recheckIssue, reminderSummary,
  resourceTaskOptions } from '../../../client/delegation.ts';
import { taskDate, taskGroups, taskLists, taskTab } from '../../../client/tasks.ts';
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

function completedNotice(id,completedAt,feedback) {
  return {...task('completed'),status:'completed',taskId:id,title:id,updatedAtMs:completedAt,
    result:{evidence:{confirmedBy:'platform_readback',confirmedAtMs:completedAt}},
    delegation:{stage:'completed',kind:'notify',originChatId:chatId,feedback:{canReview:true,unread:false,...feedback}}};
}

test('unread feedback stays in completed work, sorts by feedback time and preserves the original completion date',()=>{
  const time=(day,hour)=>new Date(2026,11,day,hour).getTime();
  const notice=completedNotice('Vesivo',time(1,10),{unread:true,atMs:time(30,18),state:'planned',summary:'不应索引的原话'});
  const question=completedNotice('排期',time(26,9),{unread:true,atMs:time(31,9),state:'question'});
  const other=completedNotice('更新手册',time(31,10));
  const old=completedNotice('安排评审',time(1,11));
  notice.updatedAtMs=time(31,12); // A backfilled observation must not replace completion or feedback time.
  const rows=[old,notice,other,question];
  const lists=q=>taskLists(rows,new Map(),new Set(),q);
  const groups=(q='')=>taskGroups(lists(q).done,'done','2026-12-31');
  assert.equal(lists('').todo.length+lists('').confirm.length,0);
  assert.equal(lists('不应索引的原话').done.length,0);
  assert.deepEqual(groups().map(g=>g.label),['新反馈','今天完成','12月1日完成']);
  assert.deepEqual(groups()[0].rows.map(r=>[r.task.taskId,r.time]),[['排期','09:00'],['Vesivo','昨天 18:00']]);
  assert.deepEqual(groups('Vesivo').flatMap(g=>g.rows.map(r=>r.task.taskId)),['Vesivo']);
  assert.equal(taskDate(notice,'2026-12-31'),'12月1日 10:00 完成');
  notice.delegation.feedback.unread=question.delegation.feedback.unread=false;
  assert.deepEqual(groups().map(g=>g.label),['今天完成','12月26日完成','12月1日完成']);
  assert.deepEqual(groups().flatMap(g=>g.rows.map(r=>r.task.taskId)),['更新手册','排期','安排评审','Vesivo']);
  assert.equal(feedbackAttention(completedFeedback(question)),true,'marking read does not resolve an open question');
});

test('feedback labels distinguish acknowledgement, intent, a reported result and uncertain evidence',()=>{
  assert.equal(new Set(Object.values(feedbackLabels)).size,7);
  for (const state of ['acknowledged','planned','update','clue','reported','question','blocked']) {
    assert.ok(feedbackLabels[state]);
    assert.equal(feedbackAttention({state}),['question','blocked'].includes(state));
  }
  for (const state of ['acknowledged','planned','clue']) assert.doesNotMatch(feedbackLabels[state],/完成|办妥/);
});

test('only completed assignments with an active original grant support feedback review and follow-up planning',()=>{
  const notice=completedNotice(taskId,now,{unread:true});
  for (const changed of [
    {...notice,status:'cancelled'}, {...notice,bodyDeleted:true}, {...notice,delegation:{...notice.delegation,stage:'unknown'}},
    {...notice,result:{evidence:{confirmedBy:'owner_archive'}}}, {...notice,delegation:undefined},
  ]) {
    assert.equal(completedFeedback(changed),undefined);
    assert.ok(feedbackIssue(state(),changed,now));
  }
  const s=state();
  s.connection.grantedCapabilities=[];
  assert.equal(feedbackIssue(s,notice,now),'');
  assert.ok(feedbackIssue(s,{...notice,informationVersion:undefined},now));
  assert.ok(feedbackIssue(s,completedNotice(taskId,now,{canReview:false}),now));
  assert.ok(feedbackIssue(s,{...notice,delegation:{...notice.delegation,originChatId:'oc_other'}},now));
  for (const invalidate of [
    x=>x.agent.policies[0].revoked=true,x=>x.agent.policies[0].modelConsent=false,
    x=>x.model.fingerprint='new-model',x=>x.readGrants[0].collectionPaused=true,x=>x.readGrants[0].expiresAtMs=now,
    x=>x.connection.readReady=false,x=>x.runtime.paused=true,x=>x.runtime.sleeping=true,x=>x.agent.enabled=false,
  ]) {
    const changed=structuredClone(s);
    invalidate(changed);
    assert.ok(feedbackIssue(changed,notice,now));
  }
});

test('reviewing history and continuing require no send grant, never replay a stale operation or store a note in locks',async()=>{
  const s=state();
  s.connection.grantedCapabilities=[];
  const paused=structuredClone(s);
  paused.runtime.paused=true;
  for (const action of ['readFeedback','reviewFeedback','continue']) {
    const params={action,taskId,version:4,...(action==='continue'?{note:'请确认升级的结果。'}:{})};
    const request=mutation(params);
    assert.equal(externalActionBlock(s,'tasks.delegate',params),null);
    assert.equal(!!externalActionBlock(paused,'tasks.delegate',params),action!=='readFeedback');
    const lock=operationFor(request,s);
    assert.deepEqual(lock,{method:'tasks.delegate',area:'task',taskId});
    assert.ok(blocks(lock,'task',{taskId}));
    assert.ok(blocks(lock,'taskList'));
    assert.equal(await recoverMutation(request,s,structuredClone(s),{},false),undefined);
  }
  for (const message of ['委托或原会话已变化，请重新核对。','请先确认原会话的读取授权、联系对象和模型设置。','正在核对反馈，请稍后查看。']) {
    assert.equal(conflictReason('tasks.delegate',message),message);
    assert.equal(conflictReason('tasks.delegate',message+'模型消息'),undefined);
  }
});
