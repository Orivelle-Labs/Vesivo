import { stableId,object } from './schema.mjs';
const failures={process:'模型请求已停止，已有任务仍保留。',protocol:'模型不支持当前工具协议或返回格式无效。',permission:'模型传输许可或当前配置已失效。',network:'模型服务暂时不可用。',rate_limit:'模型服务限制了请求。',unsupported:'模型服务尚不支持当前工具调用。',auth:'模型凭据不可用，请检查当前配置。',storage:'模型安全存储暂时不可用。',conflict:'模型配置或当前请求已变化，请重新核验任务。',validation:'模型请求超出当前支持范围。'};
const codexProtocolDiagnostics=new Map();
for(const [phase,label] of [['precontext','准备上下文'],['thread_start','创建会话'],['turn_start','启动本轮'],['stream','等待事件'],['final_check','结束核对']]) {
 for(const [reason,description] of [['dynamic_second_call','收到第二个动态工具调用'],['shape','收到不符合约定的请求或事件'],['usage','未收到完整且相容的用量'],['completion_missing','缺少完成事件'],['completion_repeated','收到重复完成事件'],['terminal','工具调用结束状态不符合约定'],['event_limit','超过事件数量上限'],['byte_limit','超过消息字节上限']]) {
  const message=`本机 Codex 在${label}阶段${description}，计划未执行。`;
  codexProtocolDiagnostics.set(message,Object.freeze({code:`model_codex_protocol_${phase}_${reason}`,message}));
 }
}
/** Only this fixed native vocabulary is safe to retain; supplied diagnostic fields are ignored. */
export const codexProtocolDiagnostic=error=>error?.kind==='protocol'&&typeof error.message==='string'?codexProtocolDiagnostics.get(error.message):undefined;
const modelAuthDiagnostics=new Map([
 ['暂时无法访问已保存的模型密钥。请检查钥匙串授权，或在设置中重新保存密钥。', {code:'model_auth_keychain_read',reason:'模型凭据读取未完成，请核对系统钥匙串授权和模型设置。任务和已用额度已保留。'}],
 ['模型密钥不可用，请重新保存。', {code:'model_auth_key_encoding',reason:'模型凭据格式不可用，请在模型设置中重新保存。任务和已用额度已保留。'}],
 ['模型服务未接受当前凭据或权限。', {code:'model_auth_http_401_403',reason:'模型服务返回了认证或权限拒绝，请核对模型设置中的凭据与访问权限。任务和已用额度已保留。'}],
].map(([message,diagnostic])=>[message,Object.freeze({...diagnostic,message})]));
const credentialReasons={
 timeout:'等待模型凭据超时，请核对钥匙串授权。任务和已用额度已保留。',
 job_failure:'模型凭据暂时无法读取。任务和已用额度已保留。',
 returned_item_not_found:'未找到已保存的模型密钥，请在模型设置中重新保存。任务和已用额度已保留。',
 returned_user_cancelled:'模型凭据访问已取消。任务和已用额度已保留。',
 returned_interaction_not_allowed:'系统未允许读取模型凭据，请核对钥匙串授权。任务和已用额度已保留。',
 returned_auth_failed:'模型凭据的系统授权未通过，请核对钥匙串授权。任务和已用额度已保留。',
 returned_other:'模型凭据读取失败，请核对系统钥匙串授权和模型设置。任务和已用额度已保留。',
};
for(const stage of ['not_started','gate_wait','metadata_check','vault_call','result_fence']) {
 for(const termination of ['timeout','job_failure',...(stage==='vault_call'?['returned_item_not_found','returned_user_cancelled','returned_interaction_not_allowed','returned_auth_failed','returned_other']:[])]) {
  const message=`模型凭据读取未完成（${stage}/${termination}），模型请求未发送。`;
  modelAuthDiagnostics.set(message,Object.freeze({code:`model_auth_credential_${stage}_${termination}`,reason:credentialReasons[termination],message}));
 }
}
/** Only exact native auth vocabulary identifies a cause; supplied codes are never trusted. */
export const modelAuthDiagnostic=error=>error?.kind==='auth'&&typeof error.message==='string'?modelAuthDiagnostics.get(error.message):undefined;
const httpErrorCodes=new Set([
 'unknown','invalid_request','invalid_request_error','invalid_json','unsupported_parameter','invalid_stream','invalid_prompt_cache_context','previous_response_id_unsupported','context_length_exceeded','unprocessable_entity','model_required',
 'model_unavailable','upstream_model_not_authorized','execution_preflight_denied','execution_preflight_binding_changed','execution_already_finished','execution_request_conflict','subaccount_generation_admission_conflict','subaccount_generation_admission_expired',
 'reasoning_invalid_shape','reasoning_duplicate_control','reasoning_update_order_invalid','reasoning_update_invalid','reasoning_controls_too_large','reasoning_invalid_operation','reasoning_effort_denied','reasoning_effort_required','reasoning_effort_unsupported','reasoning_capability_unknown','reasoning_final_control_mismatch','reasoning_inheritance_unknown',
 'service_tier_invalid_shape','fast_mode_unsupported','fast_policy_unavailable','invalid_api_key','codex_client_version_too_old',
]);
const httpParameters=new Set(['model','messages','tools_schema','tool_choice','parallel_tool_calls','max_tokens','stream','unknown']);
const modelResponseDiagnostics=new Map();
for(let status=100;status<=999;status++) {
 if(status>=200&&status<300)continue;
 const kind=status===401||status===403?'auth':status===429?'rate_limit':status>=500&&status<600?'network':'unsupported';
 modelResponseDiagnostics.set(`模型服务返回 HTTP ${status}，本轮请求未完成。`,{kind,httpStatus:status,diagnostic:Object.freeze({code:`model_http_${status}`,reason:`模型服务返回 HTTP ${status}，本轮请求未完成。任务和已用额度已保留。`})});
}
for(const [message,code,reason] of [
 ['模型响应角色不符合当前协议。','model_response_role_invalid','模型响应角色不符合当前协议。任务和已用额度已保留。'],
 ['模型响应包含拒绝标记，计划未执行。','model_response_refusal','模型响应包含拒绝标记，计划未执行。任务和已用额度已保留。'],
 ['当前接入模式不使用 API 密钥。','model_request_mode_not_api','当前接入模式不使用 API 密钥。任务和已用额度已保留。'],
])modelResponseDiagnostics.set(message,{kind:'unsupported',diagnostic:Object.freeze({code,reason})});
/** Private HTTP details are closed enums bound to the existing exact native HTTP vocabulary. */
const httpDiagnostic=(error,httpStatus)=>{
 if(!httpStatus||!Object.hasOwn(error,'httpDiagnostic'))return undefined;
 const value=error.httpDiagnostic;
 const valid=object(value)&&Object.keys(value).length===3&&['httpStatus','errorCode','parameter'].every(key=>Object.hasOwn(value,key))&&value.httpStatus===httpStatus&&httpErrorCodes.has(value.errorCode)&&httpParameters.has(value.parameter);
 return Object.freeze({httpStatus,errorCode:valid?value.errorCode:'unknown',parameter:valid?value.parameter:'unknown'});
};
/** Exact native kind/text first; raw provider fields confer no authority. Legacy failures remain unchanged. */
export const modelResponseDiagnostic=error=>{
 const entry=typeof error?.message==='string'?modelResponseDiagnostics.get(error.message):undefined;
 if(entry?.kind!==error?.kind||!entry)return undefined;
 const detail=httpDiagnostic(error,entry.httpStatus);
 const reason=detail?.httpStatus===422&&detail.errorCode==='model_unavailable'?'模型服务返回 HTTP 422，当前模型不可用。请核对服务要求的精确模型名称及当前凭据的模型访问权限。任务和已用额度已保留。':entry.diagnostic.reason;
 return detail?Object.freeze({...entry.diagnostic,reason,httpDiagnostic:detail}):entry.diagnostic;
};
const failure=(callId,kind,message,source)=>{
 const safeKind=Object.hasOwn(failures,kind)?kind:'process';
 const diagnostic=modelResponseDiagnostic({kind,message,...(source&&Object.hasOwn(source,'httpDiagnostic')?{httpDiagnostic:source.httpDiagnostic}:{})});
 const safeMessage=diagnostic?message:modelAuthDiagnostic({kind,message})?.message??codexProtocolDiagnostic({kind,message})?.message??failures[safeKind];
 return {callId,ok:false,error:{kind:safeKind,message:safeMessage,...(diagnostic?.httpDiagnostic?{httpDiagnostic:diagnostic.httpDiagnostic}:{})}};
};
/** Current native providers use ready; keyConfigured is accepted only for older API metadata. */
export const modelReady=model=>typeof model?.ready==='boolean'?model.ready:model?.protocol!=='codex-app-server'&&model?.keyConfigured===true;
const apiLocalStages=new Set(['credential_not_started','gate_wait','metadata_check','vault_call','result_fence','http_prepare','http_wait_entered','response_headers_received']);
const apiLocalTerminations=new Set(['stopped','deadline','returned_error']);
/** Last observed local point only; http_wait_entered does not prove OS transmission. */
export const apiLocalDiagnostic=value=>object(value)&&Reflect.ownKeys(value).length===2&&Object.hasOwn(value,'stage')&&Object.hasOwn(value,'termination')&&apiLocalStages.has(value.stage)&&apiLocalTerminations.has(value.termination)?Object.freeze({stage:value.stage,termination:value.termination}):undefined;

/** Dedicated supervisor channel. A request never contains credentials or endpoint overrides. */
export class NativeModel {
 #cancelled=new Map();
 constructor(emit){this.emit=emit;this.pending=new Map();this.closed=false;}
 #retainCancelled(callId,p){
  if(this.closed||!p.localDiagnosticEnabled)return;
  while(this.#cancelled.size>=64){const first=this.#cancelled.keys().next().value;clearTimeout(this.#cancelled.get(first).retireTimer);this.#cancelled.delete(first);}
  p.retireTimer=setTimeout(()=>{if(this.#cancelled.get(callId)===p)this.#cancelled.delete(callId);},5000);p.retireTimer.unref?.();this.#cancelled.set(callId,p);
 }
 #localDiagnostic(reply,p){
  if(this.closed||!p?.localDiagnosticEnabled||p.diagnosticReceived||Object.hasOwn(reply,'modelFingerprint')&&reply.modelFingerprint!==p.modelFingerprint)return false;
  const only=!Object.hasOwn(reply,'ok');
  if(only?Reflect.ownKeys(reply).length!==2||!Object.hasOwn(reply,'callId')||!Object.hasOwn(reply,'apiLocalDiagnostic'):reply.ok!==false||Reflect.ownKeys(reply).some(key=>!['callId','ok','error','modelFingerprint','apiLocalDiagnostic'].includes(key)))return false;
  const value=apiLocalDiagnostic(reply.apiLocalDiagnostic);if(!value)return false;
  p.diagnosticReceived=true;const callback=p.onLocalDiagnostic;p.onLocalDiagnostic=null;
  try{callback(value);}catch{/* Diagnostics never change completion, cancellation, or usage. */}return true;
 }
 complete(request,{signal,onLocalDiagnostic}={}){
  const callId=request?.callId;
  if(this.closed||signal?.aborted)return Promise.resolve(failure(callId,'process'));
  if(!object(request)||!stableId(callId)||this.pending.has(callId)||this.#cancelled.has(callId)||!Array.isArray(request.messages)||!Array.isArray(request.tools)||Buffer.byteLength(JSON.stringify(request))>65536||!Number.isSafeInteger(request.timeoutMs)||request.timeoutMs<1||request.timeoutMs>60000)return Promise.resolve(failure(callId,'protocol'));
  return new Promise(resolve=>{
   const finish=value=>{const p=this.pending.get(callId);if(!p)return;this.pending.delete(callId);clearTimeout(p.timer);signal?.removeEventListener('abort',cancel);if(p.cancelled)this.#retainCancelled(callId,p);resolve(value);};
   const cancel=()=>{const p=this.pending.get(callId);if(!p)return;p.cancelled=true;this.emit({event:'model_cancel',callId});finish(failure(callId,'process'));};
   const timer=setTimeout(cancel,request.timeoutMs+1500);
   this.pending.set(callId,{finish,timer,modelFingerprint:request.modelFingerprint,cancel,onLocalDiagnostic,localDiagnosticEnabled:typeof onLocalDiagnostic==='function'&&typeof request.modelFingerprint==='string',diagnosticReceived:false});
   signal?.addEventListener('abort',cancel,{once:true});
   this.emit({event:'model',request});
  });
 }
 receive(reply){
  if(this.closed||!object(reply)||!stableId(reply.callId))return false;
  const p=this.pending.get(reply.callId);
  if(!p)return this.#localDiagnostic(reply,this.#cancelled.get(reply.callId));
  if(Object.hasOwn(reply,'apiLocalDiagnostic')&&!Object.hasOwn(reply,'ok'))return this.#localDiagnostic(reply,p);
  if(reply.ok===false)this.#localDiagnostic(reply,p);
  if(reply.ok===true&&reply.modelFingerprint===p.modelFingerprint&&object(reply.message)&&reply.message.role==='assistant'&&object(reply.usage)&&Buffer.byteLength(JSON.stringify(reply))<=131072)p.finish(reply);
  else p.finish(failure(reply.callId,reply.ok===false?reply.error?.kind:'protocol',reply.ok===false?reply.error?.message:undefined,reply.ok===false?reply.error:undefined));
  return true;
 }
 cancelAll(){for(const p of [...this.pending.values()])p.cancel();}
 close(){this.closed=true;try{this.cancelAll();}finally{for(const p of this.#cancelled.values())clearTimeout(p.retireTimer);this.#cancelled.clear();}}
}
