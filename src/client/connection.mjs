import { cliEnvironment,runProcess } from '../cli/adapter.js';

export const READ_SCOPES=['im:chat:read','im:message','im:message.p2p_msg:get_as_user','im:message.group_msg:get_as_user'];
const object=x=>!!x&&typeof x==='object'&&!Array.isArray(x);
const scopes=x=>Array.isArray(x)&&x.every(s=>typeof s==='string'&&/^[a-z0-9_.:-]{1,120}$/.test(s));
export function officialAuthorizationURL(value) {
  try {const u=new URL(value);if(u.protocol!=='https:'||u.username||u.password||u.port||u.hash)return null;
    if(u.hostname==='open.feishu.cn' && u.pathname==='/page/cli')return u.href;
    if(u.hostname==='accounts.feishu.cn' && u.pathname.startsWith('/oauth/'))return u.href;
  }catch{}return null;
}
/** Separate OAuth parser. Ordinary API envelopes remain untouched. No raw diagnostics escape. */
export function parseLoginResult(p) {
  if(p.spawnError||p.timedOut||p.outputLimit||p.signal||p.aborted)return {ok:false,kind:'process'};
  let raw;try{raw=JSON.parse(p.stdout);}catch{return {ok:false,kind:'protocol'};}
  if(p.exitCode===0&&object(raw)&&typeof raw.device_code==='string'&&raw.device_code.length>0&&raw.device_code.length<8192&&Number.isSafeInteger(raw.expires_in)&&raw.expires_in>0&&raw.expires_in<=3600){
    const url=officialAuthorizationURL(raw.verification_url);if(!url)return {ok:false,kind:'permission'};
    return {ok:true,type:'pending',deviceCode:raw.device_code,url,expiresIn:raw.expires_in};
  }
  if([0,3].includes(p.exitCode)&&raw?.event==='authorization_complete'&&/^ou_[A-Za-z0-9_-]+$/.test(raw.user_open_id??'')&&scopes(raw.granted)&&scopes(raw.missing??[])){
    return {ok:true,type:'complete',userOpenId:raw.user_open_id,displayName:typeof raw.user_name==='string'?raw.user_name.slice(0,100):null,granted:raw.granted,missing:raw.missing??[],refreshIssued:raw.refresh_token_issued===true,expiresAt:typeof raw.expires_at==='string'?raw.expires_at:null};
  }
  if(raw?.ok===false&&object(raw.error))return {ok:false,kind:raw.error.type==='network'?'network':raw.error.type==='policy'?'permission':raw.error.subtype==='token_expired'?'expired':'auth'};
  return {ok:false,kind:'protocol'};
}

export class ConnectionDriver {
  constructor({cliPath,configDir,runner=runProcess,credentialStore,request,now=Date.now}){Object.assign(this,{cliPath,configDir,runner,credentialStore,request,now});}
  invoke(args,signal,timeoutMs=30000,input=''){return this.runner({binaryPath:this.cliPath,args,env:cliEnvironment(this.configDir),cwd:this.configDir,input,signal,timeoutMs,maxOutputBytes:1024*1024});}
  async beginLogin(signal){return parseLoginResult(await this.invoke(['auth','login','--no-wait','--json','--scope',READ_SCOPES.join(' ')],signal));}
  async completeLogin(deviceCode,signal){return parseLoginResult(await this.invoke(['auth','login','--device-code',deviceCode,'--json'],signal,660000));}
  async createConfiguration(options) {
    const { Provisioner }=await import('./provisioning.mjs');
    return new Provisioner({credentialStore:this.credentialStore,request:this.request,configDir:this.configDir,now:this.now,invoke:(...args)=>this.invoke(...args)}).configure(options);
  }
  async finalizeConfiguration({attemptId,appId}) {
    if(!attemptId||!this.credentialStore)return;
    const value=await this.credentialStore.get(attemptId);if(!value)return;
    let pending;try{pending=JSON.parse(value);}catch{return;}
    if(pending.stage==='created'&&pending.appId===appId)await this.credentialStore.delete(attemptId);
  }
}
