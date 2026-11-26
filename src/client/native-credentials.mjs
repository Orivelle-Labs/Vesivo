import { randomUUID } from 'node:crypto';
export const NATIVE_CREDENTIAL_TIMEOUT_MS=30000;
/** Private stdio protocol with the trusted native supervisor. Never exposed over product IPC. */
export class NativeCredentials {
 constructor(emit){this.emit=emit;this.pending=new Map();}
 request(operation,attemptId,value){
  if(!/^[a-f0-9-]{36}$/i.test(attemptId??'')||(value!==undefined&&(typeof value!=='string'||Buffer.byteLength(value)>16384)))return Promise.reject(Object.assign(Error('Invalid pending credential'),{kind:'validation'}));
  const requestId=randomUUID();return new Promise((resolve,reject)=>{
   const timer=setTimeout(()=>{this.pending.delete(requestId);reject(Object.assign(Error('Native secure storage unavailable'),{kind:'storage'}));},NATIVE_CREDENTIAL_TIMEOUT_MS);
   this.pending.set(requestId,{resolve,reject,timer});this.emit({event:'credential',requestId,operation,attemptId,...(value!==undefined?{value}:{})});
  });
 }
 receive(reply){
  const p=this.pending.get(reply?.requestId);if(!p)return false;this.pending.delete(reply.requestId);clearTimeout(p.timer);
  if(reply.ok===true&&(reply.value===undefined||typeof reply.value==='string'&&Buffer.byteLength(reply.value)<=16384))p.resolve(reply.value??null);
  else p.reject(Object.assign(Error('Native secure storage did not complete'),{kind:'storage'}));return true;
 }
 get(id){return this.request('get',id);}
 set(id,value){return this.request('set',id,value);}
 delete(id){return this.request('delete',id);}
 close(){for(const p of this.pending.values()){clearTimeout(p.timer);p.reject(Object.assign(Error('Secure operation stopped'),{kind:'process'}));}this.pending.clear();}
}
