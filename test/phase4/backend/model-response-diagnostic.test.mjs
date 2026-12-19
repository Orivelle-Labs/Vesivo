import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { NativeModel, modelResponseDiagnostic } from '../../../src/client/native-model.mjs';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const RAW = 'synthetic-private-response-body-path-token-never-retain';
const HOLD = 11200;
const OLD_CALL = 'synthetic_old_response_call';
const OLD_TASK = 'synthetic_old_response_task';
const CHAT = 'oc_synthetic_response_diagnostic';
const NOW = 1795580000000;
const httpMessage = status => `模型服务返回 HTTP ${status}，本轮请求未完成。`;
const httpReason = status => httpMessage(status) + '任务和已用额度已保留。';
const cases = [
  ...[[100,'unsupported'],[199,'unsupported'],[300,'unsupported'],[400,'unsupported'],[401,'auth'],[403,'auth'],[404,'unsupported'],[429,'rate_limit'],[500,'network'],[599,'network'],[600,'unsupported'],[999,'unsupported']].map(([status,kind]) => ({ kind, message:httpMessage(status), code:`model_http_${status}`, reason:httpReason(status) })),
  { kind:'unsupported', message:'模型响应角色不符合当前协议。', code:'model_response_role_invalid', reason:'模型响应角色不符合当前协议。任务和已用额度已保留。' },
  { kind:'unsupported', message:'模型响应包含拒绝标记，计划未执行。', code:'model_response_refusal', reason:'模型响应包含拒绝标记，计划未执行。任务和已用额度已保留。' },
];
const runtimeCases = cases.filter(x => ['model_http_401','model_http_404','model_http_429','model_http_500','model_response_role_invalid','model_response_refusal'].includes(x.code));
const request = () => ({ callId:'synthetic_response_call', taskId:'synthetic_task', accountKey:'synthetic_account', chatId:CHAT, policyId:'synthetic_policy', policyVersion:1, modelFingerprint:'f'.repeat(64), messages:[{role:'user',content:'synthetic'}], tools:[], maxOutputTokens:2048, timeoutMs:1000 });

test('response diagnostics recognize only the finite native HTTP and response vocabulary', () => {
  for(const expected of cases) assert.deepEqual(modelResponseDiagnostic(expected), { code:expected.code, reason:expected.reason });
  let matched = 0;
  for(let status=100;status<=999;status++) {
    const kind=status===401||status===403?'auth':status===429?'rate_limit':status>=500&&status<=599?'network':'unsupported';
    const result=modelResponseDiagnostic({kind,message:httpMessage(status)});
    if(status>=200&&status<=299) assert.equal(result,undefined);
    else { assert.equal(result.code,`model_http_${status}`); assert.deepEqual(Object.keys(result).sort(),['code','reason']); matched++; }
  }
  assert.equal(matched,800);
});

test('response diagnostics reject near matches, wrong kinds and forged raw diagnostic fields', () => {
  for(const expected of cases) {
    for(const message of [RAW+expected.message,expected.message+RAW,expected.message+'\n',' '+expected.message,expected.message+' ']) assert.equal(modelResponseDiagnostic({...expected,message}),undefined);
    for(const kind of ['auth','network','rate_limit','unsupported','process','protocol',undefined].filter(kind=>kind!==expected.kind)) assert.equal(modelResponseDiagnostic({...expected,kind}),undefined);
    assert.deepEqual(modelResponseDiagnostic({...expected,diagnosticCode:RAW,body:RAW,raw:RAW,status:200}),{code:expected.code,reason:expected.reason});
  }
  for(const message of [httpMessage(0),httpMessage(99),httpMessage('099'),httpMessage(1000),httpMessage('4e2'),httpMessage('４０４'),RAW]) assert.equal(modelResponseDiagnostic({kind:'unsupported',message,diagnosticCode:'model_http_404',raw:RAW}),undefined);
  assert.equal(modelResponseDiagnostic({kind:'unsupported',diagnosticCode:'model_response_refusal',message:null}),undefined);
});

test('NativeModel retains exact fixed response text and removes all untrusted failure fields', async t => {
  const bridge=new NativeModel(()=>{}); t.after(()=>bridge.close());
  for(const expected of cases) {
    const r=request(),pending=bridge.complete(r);
    bridge.receive({callId:r.callId,ok:false,error:{kind:expected.kind,message:expected.message,diagnosticCode:RAW,body:RAW,raw:RAW}});
    assert.deepEqual(await pending,{callId:r.callId,ok:false,error:{kind:expected.kind,message:expected.message}});
  }
  for(const error of [{kind:'unsupported',message:RAW,diagnosticCode:'model_http_404'},{kind:'network',message:httpMessage(404),body:RAW},{kind:'unsupported',message:httpMessage(404)+'\n',raw:RAW}]) {
    const r=request(),pending=bridge.complete(r);bridge.receive({callId:r.callId,ok:false,error});const reply=await pending;
    assert.equal(modelResponseDiagnostic(reply.error),undefined);assert.equal(JSON.stringify(reply).includes(RAW),false);assert.equal(Object.hasOwn(reply.error,'diagnosticCode'),false);
  }
  assert.equal(bridge.pending.size,0);
});

async function fixture(t,complete) {
  const db=new DatabaseSync(':memory:'),state={requests:0,reads:0,identities:0};
  const context={accountKey:'a'.repeat(64),binding:{platform:'feishu',appId:'synthetic_app',tenantId:'synthetic_tenant',userOpenId:'ou_synthetic_owner',configInstance:'synthetic_instance'},verified:true,paused:false,sleeping:false,epoch:0,
    chats:[{chatId:CHAT,selected:true,selectable:true,paused:false,decision:'allowed',permissionRevision:1,expiresAtMs:NOW+1800000}],model:{fingerprint:'f'.repeat(64),protocol:'openai-chat-completions',ready:true}};
  const binding=structuredClone(context.binding),grant={grantId:'synthetic_spent_grant',chatIds:[CHAT],decision:'allowed',expiresAtMs:NOW+1800000,earliestReadSec:NOW/1000-60,maxWindowsPerChat:1,minIntervalMs:1000,usage:[{chatId:CHAT,windowsUsed:1,requestsUsed:1,lastStartedAtMs:NOW}]};
  const agent=new AgentRuntime({db,now:()=>NOW,model:{complete:async(r,o)=>{state.requests++;return complete(r,o);}},host:{context:()=>context,listMessages:()=>[],readGrants:()=>[grant],readWindow:async()=>{state.reads++;assert.fail('No new synthetic read window');},assertBinding:async()=>{state.identities++;assert.fail('No external tool is authorized');},tools:{}}});
  t.after(async()=>{await agent.close();db.close();});
  await agent.handle('agent.policy.save',{chatId:CHAT,enabled:true,expiresAtMs:NOW+1200000,readGrantId:grant.grantId,modelConsent:true,actions:[],documentIds:[],documentSources:{},disclosureDocumentIds:[],calendarId:null,attendeeIds:[],budget:{...DEFAULT_BUDGET,maxModelCalls:3,maxTaskModelCalls:2,maxToolCalls:1,maxTokens:32768,maxDurationMs:120000,maxWrites:0,maxFollowUps:0}});
  await agent.settle();const policy=agent.storage.policy(context.accountKey,CHAT);policy.usage={modelCalls:1,toolCalls:0,tokens:0,writes:0,reportedPromptTokens:80,reportedCompletionTokens:20,unreportedModelCalls:1};policy.reservedTokens=HOLD;agent.storage.savePolicy(policy);
  agent.storage.saveTask({taskId:OLD_TASK,accountKey:context.accountKey,chatId:CHAT,businessKey:'synthetic_old_business',status:'cancelled',title:'Retained synthetic task',instruction:'Never resume.',completionCriteria:'Cancelled.',dueAtMs:null,source:{type:'owner_gui',messageIds:[]},steps:[],pendingCalls:[],result:null,informationVersion:0,usage:{modelCalls:1,toolCalls:0,tokens:0,writes:0,unknownTokenReservations:HOLD},createdAtMs:NOW-1000,updatedAtMs:NOW-1000});
  db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(OLD_CALL,OLD_TASK,policy.policyId,policy.version,'failed',HOLD,JSON.stringify({known:false,reservedTokens:HOLD,promptTokens:80,completionTokens:20}),NOW-1000);
  const oldCall=db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL),oldTask=db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK),oldBudget=structuredClone(policy.budget);
  await agent.handle('tasks.create',{chatId:CHAT,title:'Synthetic response failure',instruction:'Use only synthetic context.',completionCriteria:'Owner confirms.',dueAtMs:null});await agent.settle();const task=agent.snapshot().tasks.find(x=>x.taskId!==OLD_TASK);
  const start=async()=>{await agent.handle('agent.configure',{enabled:true});await agent.settle();};
  const assertHistory=()=>{assert.deepEqual(db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL),oldCall);assert.deepEqual(db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK),oldTask);assert.deepEqual(agent.storage.policy(context.accountKey,CHAT).budget,oldBudget);assert.deepEqual(context.binding,binding);assert.equal(context.verified,true);assert.equal(state.reads,0);assert.equal(state.identities,0);assert.equal(db.prepare('SELECT count(*) n FROM agent_operations').get().n,0);};
  return {db,agent,state,context,taskId:task.taskId,start,assertHistory,task:()=>agent.storage.task(task.taskId),policy:()=>agent.storage.policy(context.accountKey,CHAT)};
}

async function assertFailed(h,expected,status) {
  const task=h.task(),policy=h.policy(),call=h.db.prepare('SELECT * FROM agent_calls WHERE call_id<>?').get(OLD_CALL);
  assert.equal(task.status,'waiting_owner');assert.equal(task.reason,expected.reason);assert.equal(task.steps.length,1);assert.equal(task.steps[0].status,'failed');assert.equal(task.steps[0].result.summary,expected.reason);
  assert.equal(call.status,status);assert.deepEqual(JSON.parse(call.usage_json),{known:false,reservedTokens:call.reserved_tokens,diagnosticCode:expected.code});
  assert.equal(h.state.requests,1);assert.equal(task.usage.modelCalls,1);assert.equal(policy.usage.modelCalls,2);assert.equal(task.usage.toolCalls,0);assert.equal(policy.usage.toolCalls,0);assert.equal(task.usage.tokens,0);assert.equal(policy.usage.tokens,0);assert.equal(policy.reservedTokens,HOLD+call.reserved_tokens);assert.ok(call.reserved_tokens>2048);assert.equal(policy.usage.reportedPromptTokens,80);assert.equal(policy.usage.reportedCompletionTokens,20);assert.equal(policy.usage.unreportedModelCalls,2);
  assert.equal(JSON.stringify(h.agent.snapshot()).includes(RAW),false);h.assertHistory();h.agent.kick();await h.agent.settle();assert.equal(h.state.requests,1);
  await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});await h.agent.settle();assert.equal(h.task().status,'cancelled');assert.equal(h.policy().reservedTokens,HOLD+call.reserved_tokens);assert.equal(h.state.requests,1);h.assertHistory();
}

test('normalized NativeModel response failures persist exact diagnostics without tools, retry or historical refunds',async t=>{
  for(const expected of runtimeCases){let bridge;bridge=new NativeModel(frame=>{if(frame.event==='model')bridge.receive({callId:frame.request.callId,ok:false,error:{kind:expected.kind,message:expected.message,diagnosticCode:RAW,raw:RAW}});});t.after(()=>bridge.close());const h=await fixture(t,(r,o)=>bridge.complete(r,o));await h.start();await assertFailed(h,expected,'failed');}
});

test('rejected model response failures persist the same safe code and task reason in the exception chain',async t=>{
  for(const expected of runtimeCases){const h=await fixture(t,async()=>{throw Object.assign(new Error(expected.message),{kind:expected.kind,diagnosticCode:RAW,body:RAW});});await h.start();await assertFailed(h,expected,'interrupted');}
});

test('owner cancellation is not overwritten by a late fixed response rejection and retains its hold',async t=>{
  let entered,reject;const called=new Promise(resolve=>{entered=resolve;}),pending=new Promise((_,fail)=>{reject=fail;});const h=await fixture(t,()=>{entered();return pending;}),starting=h.start();await called;const hold=h.policy().reservedTokens;
  await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});reject(Object.assign(new Error(httpMessage(500)),{kind:'network',raw:RAW}));await starting;
  assert.equal(h.task().status,'cancelled');assert.notEqual(h.task().reason,httpReason(500));assert.equal(h.policy().reservedTokens,hold);assert.equal(h.state.requests,1);assert.equal(JSON.stringify(h.agent.snapshot()).includes(RAW),false);h.assertHistory();
});

test('fixed non-API mode diagnosis is exact and survives both failure paths without changing holds',async t=>{
  const expected={kind:'unsupported',message:'当前接入模式不使用 API 密钥。',code:'model_request_mode_not_api',reason:'当前接入模式不使用 API 密钥。任务和已用额度已保留。'};
  assert.deepEqual(modelResponseDiagnostic({...expected,diagnosticCode:RAW}),{code:expected.code,reason:expected.reason});
  for(const error of [{...expected,message:RAW+expected.message},{...expected,message:expected.message+'\n'},{...expected,kind:'auth'},{kind:'unsupported',message:RAW,diagnosticCode:expected.code}])assert.equal(modelResponseDiagnostic(error),undefined);
  let bridge;bridge=new NativeModel(frame=>{if(frame.event==='model')bridge.receive({callId:frame.request.callId,ok:false,error:{kind:expected.kind,message:expected.message,body:RAW}});});t.after(()=>bridge.close());
  const replied=await fixture(t,(r,o)=>bridge.complete(r,o));await replied.start();await assertFailed(replied,expected,'failed');
  const rejected=await fixture(t,async()=>{throw Object.assign(new Error(expected.message),{kind:expected.kind,raw:RAW});});await rejected.start();await assertFailed(rejected,expected,'interrupted');
});
