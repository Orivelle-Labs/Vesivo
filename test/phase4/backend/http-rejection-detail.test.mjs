import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { NativeModel,modelResponseDiagnostic,modelAuthDiagnostic,codexProtocolDiagnostic } from '../../../src/client/native-model.mjs';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const RAW='synthetic-private-provider-body-url-key-request-id-never-retain';
const CODES=[
 'unknown','invalid_request','invalid_request_error','invalid_json','unsupported_parameter','invalid_stream','invalid_prompt_cache_context','previous_response_id_unsupported','context_length_exceeded','unprocessable_entity','model_required',
 'model_unavailable','upstream_model_not_authorized','execution_preflight_denied','execution_preflight_binding_changed','execution_already_finished','execution_request_conflict','subaccount_generation_admission_conflict','subaccount_generation_admission_expired',
 'reasoning_invalid_shape','reasoning_duplicate_control','reasoning_update_order_invalid','reasoning_update_invalid','reasoning_controls_too_large','reasoning_invalid_operation','reasoning_effort_denied','reasoning_effort_required','reasoning_effort_unsupported','reasoning_capability_unknown','reasoning_final_control_mismatch','reasoning_inheritance_unknown',
 'service_tier_invalid_shape','fast_mode_unsupported','fast_policy_unavailable','invalid_api_key','codex_client_version_too_old',
];
const PARAMETERS=['model','messages','tools_schema','tool_choice','parallel_tool_calls','max_tokens','stream','unknown'];
const message=status=>`模型服务返回 HTTP ${status}，本轮请求未完成。`;
const MODEL_UNAVAILABLE_REASON='模型服务返回 HTTP 422，当前模型不可用。请核对服务要求的精确模型名称及当前凭据的模型访问权限。任务和已用额度已保留。';
const kind=status=>status===401||status===403?'auth':status===429?'rate_limit':status>=500&&status<600?'network':'unsupported';
const error=(status=422,errorCode='invalid_request_error',parameter='tools_schema')=>({kind:kind(status),message:message(status),httpDiagnostic:{httpStatus:status,errorCode,parameter}});
const unknown=status=>({httpStatus:status,errorCode:'unknown',parameter:'unknown'});
const request=()=>({callId:'synthetic_http_detail_call',taskId:'synthetic_task',accountKey:'synthetic_account',chatId:'oc_synthetic_http_detail',policyId:'synthetic_policy',policyVersion:1,modelFingerprint:'f'.repeat(64),messages:[{role:'user',content:'synthetic'}],tools:[],maxOutputTokens:2048,timeoutMs:1000});

test('HTTP rejection details accept exactly the agreed code and parameter enums tied to non-2xx kind and fixed text',()=>{
 assert.equal(CODES.length,36);assert.equal(new Set(CODES).size,36);
 for(const errorCode of CODES)for(const parameter of PARAMETERS){
  const result=modelResponseDiagnostic(error(422,errorCode,parameter));
  assert.deepEqual(result,{code:'model_http_422',reason:errorCode==='model_unavailable'?MODEL_UNAVAILABLE_REASON:message(422)+'任务和已用额度已保留。',httpDiagnostic:{httpStatus:422,errorCode,parameter}});
  assert.equal(Object.isFrozen(result.httpDiagnostic),true);
 }
 let recognized=0;
 for(let status=100;status<=999;status++){
  const result=modelResponseDiagnostic(error(status));
  if(status>=200&&status<300)assert.equal(result,undefined);
  else{assert.equal(result.code,`model_http_${status}`);assert.equal(result.httpDiagnostic.httpStatus,status);recognized++;}
 }
 assert.equal(recognized,800);
});

test('malformed details collapse to unknown from fixed status while near messages, wrong kinds and non-HTTP errors grant no detail',()=>{
 const malformed=[undefined,null,[],RAW,{},
  {httpStatus:401,errorCode:'invalid_request',parameter:'model'},
  {httpStatus:'422',errorCode:'invalid_request',parameter:'model'},
  {httpStatus:422,errorCode:'invalid_request'},
  {httpStatus:422,parameter:'model'},
  {errorCode:'invalid_request',parameter:'model'},
  {...error().httpDiagnostic,requestId:RAW},
  {...error().httpDiagnostic,body:RAW},
  ...[RAW,' invalid_request','invalid_request\n','INVALID_REQUEST'].map(errorCode=>({...error().httpDiagnostic,errorCode})),
  ...[RAW,'tools','tools[0].function.parameters','messages[0].content','model\n'].map(parameter=>({...error().httpDiagnostic,parameter})),
 ];
 for(const httpDiagnostic of malformed){
  const result=modelResponseDiagnostic({...error(),httpDiagnostic,body:RAW,diagnosticCode:RAW});
  assert.deepEqual(result.httpDiagnostic,unknown(422));assert.equal(JSON.stringify(result).includes(RAW),false);
 }
 for(const candidate of [{...error(),kind:'network'},...[' '+message(422),message(422)+'\n',RAW+message(422),message(422)+RAW].map(value=>({...error(),message:value})),{...error(),message:message(200)}])assert.equal(modelResponseDiagnostic(candidate),undefined);
 for(const candidate of [
  {kind:'unsupported',message:'模型响应角色不符合当前协议。',httpDiagnostic:error().httpDiagnostic},
  {kind:'unsupported',message:'模型响应包含拒绝标记，计划未执行。',httpDiagnostic:error().httpDiagnostic},
  {kind:'unsupported',message:'当前接入模式不使用 API 密钥。',httpDiagnostic:error().httpDiagnostic},
 ])assert.equal(Object.hasOwn(modelResponseDiagnostic(candidate),'httpDiagnostic'),false);
});

test('NativeModel retains only private typed HTTP details, leaves legacy failures unchanged and ignores late cancelled replies',async t=>{
 const bridge=new NativeModel(()=>{});t.after(()=>bridge.close());
 for(const candidate of [error(),error(401,'invalid_api_key','model'),error(429,'unknown','unknown'),{...error(),httpDiagnostic:{httpStatus:200,errorCode:RAW,parameter:RAW}}]){
  const r=request(),pending=bridge.complete(r);bridge.receive({callId:r.callId,ok:false,error:{...candidate,raw:RAW,body:RAW,requestId:RAW,diagnosticCode:RAW}});
  const reply=await pending;assert.deepEqual(reply,{callId:r.callId,ok:false,error:{kind:candidate.kind,message:candidate.message,httpDiagnostic:modelResponseDiagnostic(candidate).httpDiagnostic}});assert.equal(JSON.stringify(reply).includes(RAW),false);
 }
 const legacy=[
  {kind:'unsupported',message:message(422)},
  {kind:'auth',message:'模型服务未接受当前凭据或权限。'},
  {kind:'auth',message:'模型凭据读取未完成（vault_call/timeout），模型请求未发送。'},
  {kind:'protocol',message:'本机 Codex 在等待事件阶段未收到完整且相容的用量，计划未执行。'},
 ];
 for(const candidate of legacy){
  const r=request(),pending=bridge.complete(r);bridge.receive({callId:r.callId,ok:false,httpDiagnostic:error().httpDiagnostic,error:{...candidate,diagnosticCode:RAW}});
  const reply=await pending;assert.deepEqual(reply.error,candidate);assert.equal(Object.hasOwn(reply.error,'httpDiagnostic'),false);
  const diagnostic=modelResponseDiagnostic(reply.error)??modelAuthDiagnostic(reply.error)??codexProtocolDiagnostic(reply.error);assert.ok(diagnostic?.code);assert.equal(Object.hasOwn(diagnostic,'httpDiagnostic'),false);
 }
 const r=request(),controller=new AbortController(),pending=bridge.complete(r,{signal:controller.signal});controller.abort();const cancelled=await pending;
 assert.equal(cancelled.error.kind,'process');assert.equal(Object.hasOwn(cancelled.error,'httpDiagnostic'),false);assert.equal(bridge.receive({callId:r.callId,ok:false,error:error()}),false);assert.equal(bridge.pending.size,0);
});

const NOW=1795580000000,HOLD=11200,OLD_CALL='synthetic_old_detail_call',OLD_TASK='synthetic_old_detail_task',CHAT='oc_synthetic_http_detail';
async function fixture(t,complete){
 const db=new DatabaseSync(':memory:'),state={requests:0,reads:0,identities:0};
 const context={accountKey:'a'.repeat(64),binding:{platform:'feishu',appId:'synthetic_app',tenantId:'synthetic_tenant',userOpenId:'ou_synthetic_owner',configInstance:'synthetic_instance'},verified:true,paused:false,sleeping:false,epoch:0,chats:[{chatId:CHAT,selected:true,selectable:true,paused:false,decision:'allowed',permissionRevision:1,expiresAtMs:NOW+1800000}],model:{fingerprint:'f'.repeat(64),protocol:'openai-chat-completions',ready:true}};
 const binding=structuredClone(context.binding),grant={grantId:'synthetic_spent_detail_grant',chatIds:[CHAT],decision:'allowed',expiresAtMs:NOW+1800000,earliestReadSec:NOW/1000-60,maxWindowsPerChat:1,minIntervalMs:1000,usage:[{chatId:CHAT,windowsUsed:1,requestsUsed:1,lastStartedAtMs:NOW}]};
 const agent=new AgentRuntime({db,now:()=>NOW,model:{complete:async(r,o)=>{state.requests++;return complete(r,o);}},host:{context:()=>context,listMessages:()=>[],readGrants:()=>[grant],readWindow:async()=>{state.reads++;assert.fail('No extra read window');},assertBinding:async()=>{state.identities++;assert.fail('No external tool');},tools:{}}});
 t.after(async()=>{await agent.close();db.close();});
 await agent.handle('agent.policy.save',{chatId:CHAT,enabled:true,expiresAtMs:NOW+1200000,readGrantId:grant.grantId,modelConsent:true,actions:[],documentIds:[],documentSources:{},disclosureDocumentIds:[],calendarId:null,attendeeIds:[],budget:{...DEFAULT_BUDGET,maxModelCalls:3,maxTaskModelCalls:2,maxToolCalls:1,maxTokens:32768,maxDurationMs:120000,maxWrites:0,maxFollowUps:0}});
 await agent.settle();const policy=agent.storage.policy(context.accountKey,CHAT);policy.usage={modelCalls:1,toolCalls:0,tokens:0,writes:0,reportedPromptTokens:80,reportedCompletionTokens:20,unreportedModelCalls:1};policy.reservedTokens=HOLD;agent.storage.savePolicy(policy);
 agent.storage.saveTask({taskId:OLD_TASK,accountKey:context.accountKey,chatId:CHAT,businessKey:'synthetic_old_detail_business',status:'cancelled',title:'Retained synthetic task',instruction:'Never resume.',completionCriteria:'Cancelled.',dueAtMs:null,source:{type:'owner_gui',messageIds:[]},steps:[],pendingCalls:[],result:null,informationVersion:0,usage:{modelCalls:1,toolCalls:0,tokens:0,writes:0,unknownTokenReservations:HOLD},createdAtMs:NOW-1000,updatedAtMs:NOW-1000});
 db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(OLD_CALL,OLD_TASK,policy.policyId,policy.version,'failed',HOLD,JSON.stringify({known:false,reservedTokens:HOLD,promptTokens:80,completionTokens:20}),NOW-1000);
 const oldCall=db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL),oldTask=db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK),oldBudget=structuredClone(policy.budget);
 await agent.handle('tasks.create',{chatId:CHAT,title:'Synthetic HTTP detail failure',instruction:'Only synthetic context.',completionCriteria:'Owner confirms.',dueAtMs:null});await agent.settle();const task=agent.snapshot().tasks.find(x=>x.taskId!==OLD_TASK);
 return {db,agent,state,context,taskId:task.taskId,start:async()=>{await agent.handle('agent.configure',{enabled:true});await agent.settle();},task:()=>agent.storage.task(task.taskId),policy:()=>agent.storage.policy(context.accountKey,CHAT),assertHistory:()=>{assert.deepEqual(db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL),oldCall);assert.deepEqual(db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK),oldTask);assert.deepEqual(agent.storage.policy(context.accountKey,CHAT).budget,oldBudget);assert.deepEqual(context.binding,binding);assert.equal(context.verified,true);assert.equal(state.reads,0);assert.equal(state.identities,0);assert.equal(db.prepare('SELECT count(*) n FROM agent_operations').get().n,0);}};
}
function assertFailed(h,candidate,status,reason=message(422)+'任务和已用额度已保留。'){
 const diagnostic=modelResponseDiagnostic(candidate),task=h.task(),policy=h.policy(),call=h.db.prepare('SELECT * FROM agent_calls WHERE call_id<>?').get(OLD_CALL);
 assert.equal(task.status,'waiting_owner');assert.equal(task.reason,reason);assert.equal(task.steps.length,1);assert.equal(task.steps[0].status,'failed');assert.equal(task.steps[0].result.summary,reason);assert.equal(call.status,status);
 assert.deepEqual(JSON.parse(call.usage_json),{known:false,reservedTokens:call.reserved_tokens,diagnosticCode:'model_http_422',httpDiagnostic:diagnostic.httpDiagnostic});
 assert.equal(h.state.requests,1);assert.equal(task.usage.modelCalls,1);assert.equal(policy.usage.modelCalls,2);assert.equal(task.usage.toolCalls,0);assert.equal(policy.usage.toolCalls,0);assert.equal(task.usage.tokens,0);assert.equal(policy.usage.tokens,0);assert.equal(policy.reservedTokens,HOLD+call.reserved_tokens);assert.ok(call.reserved_tokens>2048);assert.equal(policy.usage.reportedPromptTokens,80);assert.equal(policy.usage.reportedCompletionTokens,20);assert.equal(policy.usage.unreportedModelCalls,2);assert.equal(JSON.stringify(h.agent.snapshot()).includes(RAW),false);h.assertHistory();
}

test('normalized HTTP details persist separately from the unchanged status code/reason without tools, refunds or retries',async t=>{
 for(const candidate of [error(),error(422,'codex_client_version_too_old','model'),{...error(),httpDiagnostic:{...error().httpDiagnostic,errorCode:RAW,parameter:RAW}}]){
  let bridge;bridge=new NativeModel(frame=>{if(frame.event==='model')bridge.receive({callId:frame.request.callId,ok:false,error:{...candidate,raw:RAW}});});t.after(()=>bridge.close());
  const h=await fixture(t,(r,o)=>bridge.complete(r,o));await h.start();assertFailed(h,candidate,'failed');const hold=h.policy().reservedTokens;
  h.agent.kick();await h.agent.settle();assert.equal(h.state.requests,1);await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});await h.agent.settle();assert.equal(h.task().status,'cancelled');assert.equal(h.policy().reservedTokens,hold);h.assertHistory();
 }
});

test('exception HTTP details use the same closed accounting path while cancelled late errors never replace the owner stop',async t=>{
 for(const candidate of [error(),{...error(),httpDiagnostic:{...error().httpDiagnostic,body:RAW}}]){
  const h=await fixture(t,async()=>{throw Object.assign(new Error(candidate.message),{...candidate,raw:RAW});});await h.start();assertFailed(h,candidate,'interrupted');
 }
 let entered,reject;const called=new Promise(resolve=>{entered=resolve;}),pending=new Promise((_,fail)=>{reject=fail;});const h=await fixture(t,()=>{entered();return pending;}),starting=h.start();await called;const hold=h.policy().reservedTokens;
 await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});reject(Object.assign(new Error(message(422)),error()));await starting;
 assert.equal(h.task().status,'cancelled');assert.notEqual(h.task().reason,message(422)+'任务和已用额度已保留。');assert.equal(h.policy().reservedTokens,hold);assert.equal(h.state.requests,1);h.assertHistory();
});

test('model unavailable reason requires exact normalized HTTP 422 and rejects near or private lookalikes',()=>{
 for(const parameter of PARAMETERS){
  const candidate=error(422,'model_unavailable',parameter),result=modelResponseDiagnostic(candidate);
  assert.deepEqual(result,{code:'model_http_422',reason:MODEL_UNAVAILABLE_REASON,httpDiagnostic:candidate.httpDiagnostic});
 }
 const legacy={kind:'unsupported',message:message(422)};
 for(const candidate of [
  legacy,{...legacy,errorCode:'model_unavailable',httpStatus:422,diagnosticCode:'model_unavailable'},
  error(422,'unknown','model'),
  {...error(422,'model_unavailable','model'),httpDiagnostic:{httpStatus:401,errorCode:'model_unavailable',parameter:'model'}},
  {...error(422,'model_unavailable','model'),httpDiagnostic:{httpStatus:422,errorCode:'model_unavailable',parameter:RAW}},
  {...error(422,'model_unavailable','model'),httpDiagnostic:{...error(422,'model_unavailable','model').httpDiagnostic,requestId:RAW}},
  ...['model_unavailable ',RAW+'model_unavailable','model_unavailable'+RAW,'MODEL_UNAVAILABLE'].map(errorCode=>error(422,errorCode,'model')),
 ]){const result=modelResponseDiagnostic(candidate);assert.equal(result.reason,message(422)+'任务和已用额度已保留。');assert.equal(result.code,'model_http_422');assert.equal(JSON.stringify(result).includes(RAW),false);}
 for(const status of [400,401,403,404,429,500,999])assert.equal(modelResponseDiagnostic(error(status,'model_unavailable','model')).reason,message(status)+'任务和已用额度已保留。');
 for(const candidate of [
  {...error(422,'model_unavailable','model'),kind:'auth'},
  ...[message(422)+'\n',RAW+message(422),message(422)+RAW].map(value=>({...error(422,'model_unavailable','model'),message:value})),
 ])assert.equal(modelResponseDiagnostic(candidate),undefined);
});

test('model unavailable reason reaches reply and exception tasks while unknown holds and owner cancellation remain intact',async t=>{
 const unavailable=error(422,'model_unavailable','model'),malformed={...unavailable,httpDiagnostic:{...unavailable.httpDiagnostic,body:RAW}};
 for(const candidate of [unavailable,malformed])for(const rejected of [false,true]){
  let bridge;bridge=new NativeModel(frame=>{if(frame.event==='model')bridge.receive({callId:frame.request.callId,ok:false,error:{...candidate,raw:RAW}});});t.after(()=>bridge.close());
  const h=await fixture(t,rejected?async()=>{throw Object.assign(new Error(candidate.message),{...candidate,raw:RAW});}:(r,o)=>bridge.complete(r,o));await h.start();
  assertFailed(h,candidate,rejected?'interrupted':'failed',candidate===unavailable?MODEL_UNAVAILABLE_REASON:message(422)+'任务和已用额度已保留。');
  const hold=h.policy().reservedTokens;h.agent.kick();await h.agent.settle();assert.equal(h.state.requests,1);
  await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});await h.agent.settle();assert.equal(h.task().status,'cancelled');assert.equal(h.policy().reservedTokens,hold);h.assertHistory();
 }
 let entered,reject;const called=new Promise(resolve=>{entered=resolve;}),pending=new Promise((_,fail)=>{reject=fail;});const h=await fixture(t,()=>{entered();return pending;}),starting=h.start();await called;const hold=h.policy().reservedTokens;
 await h.agent.handle('tasks.control',{taskId:h.taskId,action:'cancel'});reject(Object.assign(new Error(unavailable.message),unavailable));await starting;
 assert.equal(h.task().status,'cancelled');assert.notEqual(h.task().reason,MODEL_UNAVAILABLE_REASON);assert.equal(h.policy().reservedTokens,hold);assert.equal(h.state.requests,1);h.assertHistory();
});
