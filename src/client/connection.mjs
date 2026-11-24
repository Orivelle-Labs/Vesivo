import { cliEnvironment,runProcess,parseEnvelope } from '../cli/adapter.js';

export const READ_SCOPES=['im:chat:read','im:message','im:message.p2p_msg:get_as_user','im:message.group_msg:get_as_user'];
export const TOOL_SCOPES=Object.freeze({documents:['docx:document:readonly'],wiki_nodes:['wiki:node:read'],reply:['im:message.send_as_user'],calendar_read:['calendar:calendar.free_busy:read','calendar:calendar:read'],calendar_create:['calendar:calendar.event:create','calendar:calendar.event:read','calendar:calendar:read'],calendar_invite:['calendar:calendar.event:update','calendar:calendar.event:read']});
export const LEGACY_TOOL_SCOPES=Object.freeze(['calendar:calendar:readonly','calendar:calendar']);
// Existing legacy grants remain usable; new requests prefer granular scopes.
export function missingToolScopes(capabilities,currentScopes=[]){
 const has=scope=>currentScopes.includes(scope)||scope.startsWith('calendar:')&&currentScopes.includes('calendar:calendar')||['calendar:calendar:read','calendar:calendar.free_busy:read','calendar:calendar.event:read'].includes(scope)&&currentScopes.includes('calendar:calendar:readonly');
 return [...new Set(capabilities.flatMap(name=>TOOL_SCOPES[name]??[]))].filter(scope=>!has(scope));
}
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
  let raw;try{raw=JSON.parse(p.stdout);}catch{}
  if(p.exitCode===0&&object(raw)&&typeof raw.device_code==='string'&&raw.device_code.length>0&&raw.device_code.length<8192&&Number.isSafeInteger(raw.expires_in)&&raw.expires_in>0&&raw.expires_in<=3600){
    const url=officialAuthorizationURL(raw.verification_url);if(!url)return {ok:false,kind:'permission'};
    return {ok:true,type:'pending',deviceCode:raw.device_code,url,expiresIn:raw.expires_in};
  }
  if([0,3].includes(p.exitCode)&&raw?.event==='authorization_complete'&&/^ou_[A-Za-z0-9_-]+$/.test(raw.user_open_id??'')&&scopes(raw.granted)&&scopes(raw.missing??[])){
    return {ok:true,type:'complete',userOpenId:raw.user_open_id,displayName:typeof raw.user_name==='string'?raw.user_name.slice(0,100):null,granted:raw.granted,missing:raw.missing??[],refreshIssued:raw.refresh_token_issued===true,expiresAt:typeof raw.expires_at==='string'?raw.expires_at:null};
  }
  let structured;
  try{const value=JSON.parse(p.stderr);if(value?.ok===false&&object(value.error))structured=value;}catch{
    // OAuth progress lines can precede its final structured error. This parser is
    // deliberately separate from the strict ordinary API envelope parser.
    for(const line of (p.stderr??'').split(/\r?\n/).reverse()){try{const value=JSON.parse(line);if(value?.ok===false&&object(value.error)){structured=value;break;}}catch{}}
  }
  structured??=raw?.ok===false&&object(raw.error)?raw:undefined;
  if(structured){const parsed=parseEnvelope({...p,stdout:'',stderr:JSON.stringify(structured)});
    const owner=structured.error.type==='authentication'&&structured.error.message==='authorization failed: Authorization denied by user';
    const expired=structured.error.subtype==='token_expired'||['authorization failed: Device code expired, please try again','authorization failed: Authorization timed out, please try again'].includes(structured.error.message);
    const storage=structured.error.type==='internal'&&structured.error.subtype==='storage';
    return {ok:false,kind:owner?'permission':expired?'expired':storage?'storage':parsed.kind,...(typeof parsed.subtype==='string'?{subtype:parsed.subtype}:{}),...(parsed.missingScopes?{missingScopes:parsed.missingScopes}:{}),...(owner?{reason:'owner_declined'}:{})};
  }
  if(raw?.event==='authorization_failed'&&typeof raw.error==='string'){
    if(raw.error==='Authorization denied by user')return{ok:false,kind:'permission',reason:'owner_declined'};
    if(['Device code expired, please try again','Authorization timed out, please try again'].includes(raw.error))return{ok:false,kind:'expired'};
    return {ok:false,kind:'auth'};
  }
  return {ok:false,kind:'protocol'};
}

export class ConnectionDriver {
  constructor({cliPath,configDir,runner=runProcess,credentialStore,request,now=Date.now}){Object.assign(this,{cliPath,configDir,runner,credentialStore,request,now});}
  invoke(args,signal,timeoutMs=30000,input=''){return this.runner({binaryPath:this.cliPath,args,env:cliEnvironment(this.configDir),cwd:this.configDir,input,signal,timeoutMs,maxOutputBytes:1024*1024});}
  async beginLogin(signal,requestedScopes=READ_SCOPES){
   const allowed=new Set([...READ_SCOPES,...Object.values(TOOL_SCOPES).flat(),...LEGACY_TOOL_SCOPES,'offline_access']);
   if(!Array.isArray(requestedScopes)||!requestedScopes.length||requestedScopes.some(s=>!allowed.has(s)))return{ok:false,kind:'validation'};
   return parseLoginResult(await this.invoke(['auth','login','--no-wait','--json','--scope',[...new Set(requestedScopes)].join(' ')],signal));
  }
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
