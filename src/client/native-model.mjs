import { stableId,object } from './schema.mjs';
const failures={process:'模型请求已停止，已有任务仍保留。',protocol:'模型不支持当前工具协议或返回格式无效。',permission:'模型传输许可或当前配置已失效。',network:'模型服务暂时不可用。',rate_limit:'模型服务限制了请求。',unsupported:'模型服务尚不支持当前工具调用。',auth:'模型凭据不可用，请检查当前配置。',storage:'模型安全存储暂时不可用。',conflict:'模型配置或当前请求已变化，请重新核验任务。',validation:'模型请求超出当前支持范围。'};
const failure=(callId,kind)=>({callId,ok:false,error:{kind:Object.hasOwn(failures,kind)?kind:'process',message:failures[kind]??failures.process}});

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
  else p.finish(failure(reply.callId,reply.ok===false?reply.error?.kind:'protocol'));
  return true;
 }
 cancelAll(){for(const p of [...this.pending.values()])p.cancel();}
 close(){this.closed=true;this.cancelAll();}
}
