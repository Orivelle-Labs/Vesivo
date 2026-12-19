import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { officialAuthorizationURL } from './connection.mjs';

// Protocol: larksuite/cli ac22a60.../internal/auth/{paths,app_registration}.go.
// Only the Feishu PersonalAgent flow is supported. No caller-selected URL or cross-brand fallback.
const ENDPOINT='https://accounts.feishu.cn/oauth/v1/app/registration';
const goodString=(x,max)=>typeof x==='string'&&x.length>0&&x.length<=max;
const abort=signal=>{if(signal?.aborted)throw Object.assign(Error('Provisioning cancelled'),{kind:'process'});};
const issue=(kind,reason)=>{throw Object.assign(Error('Official connection preparation did not complete'),{kind,...(reason?{reason}:{})});};
export async function registrationRequest(form,signal){
 const controller=AbortSignal.any([signal??new AbortController().signal,AbortSignal.timeout(30000)]);
 const r=await fetch(ENDPOINT,{method:'POST',headers:{'content-type':'application/x-www-form-urlencoded'},body:new URLSearchParams(form),signal:controller,redirect:'error'});
 if(!r.body)issue('protocol');let bytes=0,text='';const decoder=new TextDecoder();
 for await(const chunk of r.body){bytes+=chunk.byteLength;if(bytes>32768)issue('protocol');text+=decoder.decode(chunk,{stream:true});}
 text+=decoder.decode();let value;try{value=JSON.parse(text);}catch{issue('protocol');}
 if(!value||typeof value!=='object'||Array.isArray(value))issue('protocol');
 if(r.status>=400&&!value.error)issue('network');return value;
}
export class Provisioner {
 constructor({credentialStore,request=registrationRequest,invoke,configDir,now=Date.now,sleep=wait}){Object.assign(this,{credentialStore,request,invoke,configDir,now,sleep});}
 async configure({attemptId,recoverOnly=false,signal,onUrl=()=>{},onRemoteCreated=()=>{}}){
  if(!this.credentialStore)issue('storage');
  let pending=await this.credentialStore.get(attemptId);abort(signal);
  if(pending){try{pending=JSON.parse(pending);}catch{issue('storage');}}
  if(!pending){
   if(recoverOnly)issue('unknown');
   // Prove secure storage writable before beginning a remote operation. A started marker
   // survives unknown begin results; retry never silently sends another begin request.
   pending={stage:'begin_started',startedAtMs:this.now()};
   await this.credentialStore.set(attemptId,JSON.stringify(pending));abort(signal);
   const r=await this.request({action:'begin',archetype:'PersonalAgent',auth_method:'client_secret',request_user_info:'open_id tenant_brand'},signal);
   if(r.error)issue(r.error==='access_denied'?'permission':'auth');
   if(!goodString(r.device_code,8192)||!goodString(r.user_code,512))issue('protocol');
   const expires=Number.isSafeInteger(r.expire_in??r.expires_in)?(r.expire_in??r.expires_in):600;
   if(expires<1||expires>3600)issue('protocol');
   const url=new URL('https://open.feishu.cn/page/cli');url.searchParams.set('user_code',r.user_code);url.searchParams.set('lpv','1.0.100');url.searchParams.set('ocv','1.0.100');url.searchParams.set('from','cli');
   pending={stage:'awaiting_browser',deviceCode:r.device_code,url:url.href,expiresAtMs:this.now()+expires*1000,intervalSec:Number.isSafeInteger(r.interval)&&r.interval>0?Math.min(60,r.interval):5};
   await this.credentialStore.set(attemptId,JSON.stringify(pending));
  }
  if(pending.stage==='begin_started')issue('unknown');
  if(pending.stage==='awaiting_browser'){
   if(!officialAuthorizationURL(pending.url)||!goodString(pending.deviceCode,8192)||!Number.isSafeInteger(pending.expiresAtMs))issue('protocol');
   if(pending.expiresAtMs<=this.now())issue('expired');onUrl(pending.url,pending.expiresAtMs);
   let first=true;
   while(pending.stage==='awaiting_browser'){
    abort(signal);if(!first)await this.sleep(pending.intervalSec*1000,undefined,{signal});first=false;abort(signal);if(this.now()>=pending.expiresAtMs)issue('expired');
    let r;try{r=await this.request({action:'poll',device_code:pending.deviceCode},signal);}catch(e){abort(signal);if(e.kind==='protocol')throw e;pending.intervalSec=Math.min(60,pending.intervalSec+1);continue;}
    if(r.user_info?.tenant_brand&&r.user_info.tenant_brand!=='feishu')issue('unsupported');
    if(r.error==='authorization_pending')continue;
    if(r.error==='slow_down'){pending.intervalSec=Math.min(60,pending.intervalSec+5);await this.credentialStore.set(attemptId,JSON.stringify(pending));continue;}
    if(r.error==='access_denied')issue('permission','owner_declined');if(['expired_token','invalid_grant'].includes(r.error))issue('expired');if(r.error)issue('auth');
    if(!r.client_id||!r.client_secret)continue;
    if(!/^cli_[A-Za-z0-9]{1,120}$/.test(r.client_id)||!goodString(r.client_secret,4096)||/[\r\n]/.test(r.client_secret))issue('protocol');
    pending={stage:'created',appId:r.client_id,appSecret:r.client_secret,createdAtMs:this.now()};
    // This is the recovery point: no final CLI save happens before native secure persistence.
    await this.credentialStore.set(attemptId,JSON.stringify(pending));onRemoteCreated();
   }
  }
  if(pending.stage!=='created'||!/^cli_[A-Za-z0-9]{1,120}$/.test(pending.appId??'')||!goodString(pending.appSecret,4096))issue('protocol');
  onRemoteCreated();abort(signal);
  const result=await this.invoke(['config','init','--app-id',pending.appId,'--app-secret-stdin','--brand','feishu','--name','vesivo'],signal,30000,pending.appSecret+'\n');
  abort(signal);
  // CLI saves encrypted secret before this config. A later read-only probe failure must not
  // discard a successfully saved configuration or trigger another remote creation.
  let config;try{config=JSON.parse(readFileSync(join(this.configDir,'config.json'),'utf8'));}catch{}
  const app=config?.apps?.find(a=>a.appId===pending.appId&&a.name==='vesivo');
  if(result.exitCode!==0||result.spawnError||result.timedOut||result.aborted||result.outputLimit||result.signal)return {...result,recoverable:true};
  if(!app)return {...result,exitCode:5,recoverable:true};
  await this.credentialStore.delete(attemptId);return {exitCode:0,configurationSaved:true};
 }
}
