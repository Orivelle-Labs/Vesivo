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
const failure=(callId,kind,message)=>{
 const safeKind=Object.hasOwn(failures,kind)?kind:'process';
 return {callId,ok:false,error:{kind:safeKind,message:codexProtocolDiagnostic({kind,message})?.message??failures[safeKind]}};
};
/** Current native providers use ready; keyConfigured is accepted only for older API metadata. */
export const modelReady=model=>typeof model?.ready==='boolean'?model.ready:model?.protocol!=='codex-app-server'&&model?.keyConfigured===true;

/** Dedicated supervisor channel. A request never contains credentials or endpoint overrides. */
export class NativeModel {
 constructor(emit){this.emit=emit;this.pending=new Map();this.closed=false;}
 complete(request,{signal}={}){
  const callId=request?.callId;
  if(this.closed||signal?.aborted)return Promise.resolve(failure(callId,'process'));
  if(!object(request)||!stableId(callId)||this.pending.has(callId)||!Array.isArray(request.messages)||!Array.isArray(request.tools)||Buffer.byteLength(JSON.stringify(request))>65536||!Number.isSafeInteger(request.timeoutMs)||request.timeoutMs<1||request.timeoutMs>60000)return Promise.resolve(failure(callId,'protocol'));
  return new Promise(resolve=>{
   const finish=value=>{const p=this.pending.get(callId);if(!p)return;this.pending.delete(callId);clearTimeout(p.timer);signal?.removeEventListener('abort',cancel);resolve(value);};
   const cancel=()=>{this.emit({event:'model_cancel',callId});finish(failure(callId,'process'));};
   const timer=setTimeout(cancel,request.timeoutMs+1500);
   this.pending.set(callId,{finish,timer,modelFingerprint:request.modelFingerprint,cancel});
   signal?.addEventListener('abort',cancel,{once:true});
   this.emit({event:'model',request});
  });
 }
 receive(reply){
  const p=this.pending.get(reply?.callId);if(!p)return false;
  if(reply.ok===true&&reply.modelFingerprint===p.modelFingerprint&&object(reply.message)&&reply.message.role==='assistant'&&object(reply.usage)&&Buffer.byteLength(JSON.stringify(reply))<=131072)p.finish(reply);
  else p.finish(failure(reply.callId,reply.ok===false?reply.error?.kind:'protocol',reply.ok===false?reply.error?.message:undefined));
  return true;
 }
 cancelAll(){for(const p of [...this.pending.values()])p.cancel();}
 close(){this.closed=true;this.cancelAll();}
}
