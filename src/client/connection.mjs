import { cliEnvironment,runProcess,parseEnvelope } from '../cli/adapter.js';
import { dirname,join } from 'node:path';
import { openSync,closeSync,fstatSync,readSync,constants } from 'node:fs';
import { createHash } from 'node:crypto';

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
  constructor({cliPath,configDir,runner=runProcess,credentialStore,request,now=Date.now,environment=process.env}){Object.assign(this,{cliPath,configDir,runner,credentialStore,request,now,environment});}
  invoke(args,signal,timeoutMs=30000,input=''){return this.runner({binaryPath:this.cliPath,args,env:cliEnvironment(this.configDir,this.environment),cwd:join(dirname(this.configDir),'cwd'),input,signal,timeoutMs,maxOutputBytes:1024*1024});}
  managedConfiguration(){
   const fd=openSync(join(this.configDir,'config.json'),constants.O_RDONLY|constants.O_NOFOLLOW|constants.O_NONBLOCK);try{const m=fstatSync(fd);if(!m.isFile()||m.nlink!==1||m.size>262144||(m.mode&0o077)!==0||m.uid!==process.getuid())throw Error('Unmanaged independent configuration');const bytes=Buffer.alloc(262145);let used=0,n;while(used<bytes.length&&(n=readSync(fd,bytes,used,bytes.length-used,null))>0)used+=n;if(used>262144)throw Error('Independent configuration limit');const c=JSON.parse(bytes.subarray(0,used).toString('utf8'));if(!object(c)||!Array.isArray(c.apps)||c.apps.length!==1||!object(c.apps[0])||c.apps[0].name!=='vesivo'||typeof c.apps[0].appId!=='string'||!/^cli_[A-Za-z0-9]{1,120}$/.test(c.apps[0].appId)||(Object.hasOwn(c,'currentApp')&&!['','vesivo'].includes(c.currentApp)))throw Error('Unmanaged independent application');return c;}finally{closeSync(fd);}
  }
  configuredDpop(){return this.managedConfiguration().apps[0].dpopMode;}
  /** Local format proof only: no secret resolution, SDK, DPoP write or identity request. */
  async inspectSavedConfiguration(){
   try{
    const c=this.managedConfiguration(),app=c.apps[0],ref=app.appSecret;
    const optional=(o,k,predicate)=>!Object.hasOwn(o,k)||predicate(o[k]),text=x=>typeof x==='string',strict=x=>['','off','bot','user'].includes(x);
    // Pinned CLI config init stores ForStorage's keychain-labelled reference even
    // when its owned Darwin backend uses encrypted files. Other secret sources,
    // plaintext and unknown shapes cannot establish our interrupted preparation.
    if(Object.keys(c).some(k=>!['strictMode','riskControl','currentApp','previousApp','apps'].includes(k))||Object.keys(app).some(k=>!['name','appId','appSecret','brand','lang','defaultAs','strictMode','dpopMode','users'].includes(k))||app.brand!=='feishu'||!Array.isArray(app.users)||app.users.some(u=>!object(u)||Object.keys(u).some(k=>!['userOpenId','userName'].includes(k))||!text(u.userOpenId)||!/^ou_[A-Za-z0-9_-]+$/.test(u.userOpenId)||!text(u.userName))||!object(ref)||Object.keys(ref).length!==2||ref.source!=='keychain'||ref.id!=='appsecret:'+app.appId)return{ok:false};
    if(!optional(c,'strictMode',strict)||!optional(c,'riskControl',x=>typeof x==='boolean')||!optional(c,'previousApp',x=>['','vesivo'].includes(x))||!optional(app,'lang',text)||!optional(app,'defaultAs',x=>['','user','bot','auto'].includes(x))||!optional(app,'strictMode',x=>x===null||strict(x))||!optional(app,'dpopMode',x=>['','disabled','preferred','required'].includes(x)))return{ok:false};
    // Only stable application/ref identity is bound. Our later required-DPoP
    // write and OAuth user metadata must not invalidate a cancelled recovery.
    const fingerprint=createHash('sha256').update(JSON.stringify([app.name,app.appId,app.brand,ref.source,ref.id])).digest('hex');
    return{ok:true,fingerprint,appId:app.appId};
   }catch{return{ok:false};}
  }
  async requireDpop(signal,{checkOnly=false}={}){
   cliEnvironment(this.configDir,this.environment);
   try{if(this.configuredDpop()==='required')return{ok:true};}catch{return{ok:false,kind:'auth',subtype:'dpop_required'};}
   if(checkOnly)return{ok:false,kind:'auth',subtype:'dpop_required'};
   const result=await this.invoke(['config','set','dpop','required'],signal);
   if(result.exitCode!==0||result.spawnError||result.timedOut||result.outputLimit||result.signal||result.aborted)return{ok:false,kind:'auth',subtype:'dpop_required'};
   try{return this.configuredDpop()==='required'?{ok:true}:{ok:false,kind:'auth',subtype:'dpop_required'};}catch{return{ok:false,kind:'auth',subtype:'dpop_required'};}
  }
  async beginLogin(signal,requestedScopes=READ_SCOPES){
   const allowed=new Set([...READ_SCOPES,...Object.values(TOOL_SCOPES).flat(),...LEGACY_TOOL_SCOPES,'offline_access']);
   if(!Array.isArray(requestedScopes)||!requestedScopes.length||requestedScopes.some(s=>!allowed.has(s)))return{ok:false,kind:'validation'};
   const protectedResult=await this.requireDpop(signal);if(!protectedResult.ok)return protectedResult;
   return parseLoginResult(await this.invoke(['auth','login','--no-wait','--json','--scope',[...new Set(requestedScopes)].join(' ')],signal));
  }
  async completeLogin(deviceCode,signal){const protectedResult=await this.requireDpop(signal);if(!protectedResult.ok)return protectedResult;return parseLoginResult(await this.invoke(['auth','login','--device-code',deviceCode,'--json'],signal,660000));}
  async createConfiguration(options) {
    cliEnvironment(this.configDir,this.environment);
    const { Provisioner }=await import('./provisioning.mjs');
    return new Provisioner({credentialStore:this.credentialStore,request:this.request,configDir:this.configDir,now:this.now,invoke:(...args)=>this.invoke(...args)}).configure(options);
  }
  /** Local classification only. Never return, log, modify or remove the payload. */
  async classifyPreparation(attemptId){
    if(typeof this.credentialStore?.get!=='function')throw Error('Secure preparation unavailable');
    const raw=await this.credentialStore.get(attemptId);
    if(typeof raw!=='string'||Buffer.byteLength(raw)>16384)return 'unknown';
    let value;try{value=JSON.parse(raw);}catch{return 'unknown';}
    if(!object(value))return 'unknown';
    const appId=value.appId??value.client_id,appSecret=value.appSecret??value.client_secret;
    if(/^cli_[A-Za-z0-9]{1,120}$/.test(appId??'')&&typeof appSecret==='string'&&appSecret.length>0&&appSecret.length<=4096&&!/[\r\n]/.test(appSecret))return 'created';
    if(value.stage!=='awaiting_browser'||Object.keys(value).some(key=>!['stage','deviceCode','url','expiresAtMs','intervalSec'].includes(key))||typeof value.deviceCode!=='string'||!value.deviceCode.length||value.deviceCode.length>8192||/[\x00-\x1f\x7f]/.test(value.deviceCode)||typeof value.url!=='string'||value.url.length>8192||!Number.isSafeInteger(value.expiresAtMs)||value.expiresAtMs<=0||value.expiresAtMs>this.now()+3600000||!Number.isSafeInteger(value.intervalSec)||value.intervalSec<1||value.intervalSec>60)return 'unknown';
    const official=officialAuthorizationURL(value.url);if(!official||official!==value.url)return 'unknown';
    const url=new URL(official);
    const userCode=url.searchParams.get('user_code');
    if(url.hostname!=='open.feishu.cn'||url.pathname!=='/page/cli'||url.searchParams.getAll('user_code').length!==1||!userCode||userCode.length>512||/[\x00-\x1f\x7f]/.test(userCode)||[...url.searchParams.keys()].some(key=>!['user_code','lpv','ocv','from'].includes(key)))return 'unknown';
    return 'awaiting_browser';
  }
  async finalizeConfiguration({attemptId,appId}) {
    if(!attemptId||!this.credentialStore)return;
    const value=await this.credentialStore.get(attemptId);if(!value)return;
    let pending;try{pending=JSON.parse(value);}catch{return;}
    if(pending.stage==='created'&&pending.appId===appId)await this.credentialStore.delete(attemptId);
  }
}
