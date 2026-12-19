import { isAbsolute,dirname,join } from 'node:path';
import { cliEnvironment,parseEnvelope,runProcess } from './adapter.js';
const ok=data=>({ok:true,kind:'success',identity:'user',data});
const fail=(kind='validation',extra={})=>({ok:false,kind,...extra});
const token=x=>typeof x==='string'&&/^[A-Za-z0-9_-]{8,128}$/.test(x);
const calendar=x=>typeof x==='string'&&x.length<=256&&/^[A-Za-z0-9_.@-]+$/.test(x)&&x!=='primary';
const event=x=>typeof x==='string'&&/^[A-Za-z0-9_-]{1,256}$/.test(x);
const user=x=>typeof x==='string'&&/^ou_[A-Za-z0-9_-]+$/.test(x);
const time=x=>typeof x==='string'&&/^\d{4}-\d\d-\d\dT\d\d:\d\d(?::\d\d(?:\.\d{1,3})?)?(?:Z|[+-]\d\d:\d\d)$/.test(x)&&Number.isFinite(Date.parse(x));
const range=(start,end)=>time(start)&&time(end)&&Date.parse(end)>Date.parse(start)&&Date.parse(end)-Date.parse(start)<=31*86400000;
const zone=x=>{try{return typeof x==='string'&&x.length<=80&&!!new Intl.DateTimeFormat('en',{timeZone:x});}catch{return false;}};
export function wikiSourceNode(url){try{const u=new URL(url);const match=u.pathname.match(/^\/wiki\/([A-Za-z0-9_-]{8,128})$/);return typeof url==='string'&&u.href===url&&u.protocol==='https:'&&(u.hostname==='feishu.cn'||u.hostname.endsWith('.feishu.cn'))&&!u.username&&!u.password&&!u.port&&!u.search&&!u.hash&&match?match[1]:null;}catch{return null;}}
export function validDocumentSource(id,url){try{const u=new URL(url);return token(id)&&u.protocol==='https:'&&(u.hostname==='feishu.cn'||u.hostname.endsWith('.feishu.cn'))&&!u.username&&!u.password&&!u.port&&!u.search&&!u.hash&&(u.pathname===`/docx/${id}`||wikiSourceNode(url)!==null);}catch{return false;}}

/** Pinned raw CLI adapters only. No shortcut enrichment, auto-pagination or bot fallback. */
export class AgentFeishuCli {
 constructor({binaryPath,configDir,runner=runProcess,environment=process.env}){if(!isAbsolute(binaryPath??'')||!isAbsolute(configDir??''))throw TypeError('Managed paths required');Object.assign(this,{binaryPath,configDir,runner,environment});}
 async #call(method,path,{params,body,write=false,signal}={}){
  if(signal?.aborted)return fail('process');
  const args=['api',method,path,'--as','user','--format','json'];if(params)args.push('--params',JSON.stringify(params));if(body)args.push('--data','-');
  let env;try{env=cliEnvironment(this.configDir,this.environment);}catch{return fail('unsupported',{resultUnknown:false});}
  try{return parseEnvelope(await this.runner({binaryPath:this.binaryPath,args,input:body?JSON.stringify(body):undefined,env,cwd:join(dirname(this.configDir),'cwd'),timeoutMs:20000,maxOutputBytes:256*1024,signal}),{write});}catch{return fail(write?'unknown':'process',{resultUnknown:write});}
 }
 async resolveWiki({sourceUrl,signal,assertAuthorized=()=>{}}={}){
  const nodeToken=wikiSourceNode(sourceUrl);if(!nodeToken)return fail();
  if(signal?.aborted)return fail('process');assertAuthorized();
  const r=await this.#call('GET','/open-apis/wiki/v2/spaces/get_node',{params:{token:nodeToken},signal});
  if(signal?.aborted)return fail('process');assertAuthorized();if(!r.ok)return r;
  const n=r.data.node;if(!n||n.node_token!==nodeToken||!['origin','shortcut'].includes(n.node_type)||!token(n.obj_token)||typeof n.title!=='string'||n.title.length>1000||typeof n.obj_type!=='string')return fail('protocol');
  if(n.obj_type!=='docx')return fail('unsupported');
  return ok({documentId:n.obj_token,sourceUrl,sourceType:'wiki',nodeToken,title:n.title});
 }
 async readDocument({documentId,sourceUrl,signal,assertAuthorized=()=>{}}={}){
  if(!validDocumentSource(documentId,sourceUrl))return fail();
  if(wikiSourceNode(sourceUrl)!==null){const resolution=await this.resolveWiki({sourceUrl,signal,assertAuthorized});if(!resolution.ok)return resolution;if(resolution.data.documentId!==documentId)return fail('permission');}
  assertAuthorized();
  const meta=await this.#call('GET',`/open-apis/docx/v1/documents/${documentId}`,{signal});if(!meta.ok)return meta;
  if(signal?.aborted)return fail('process');
  assertAuthorized();
  const d=meta.data.document;if(d?.document_id!==documentId||typeof d.title!=='string'||d.title.length>1000)return fail('protocol');
  const r=await this.#call('GET',`/open-apis/docx/v1/documents/${documentId}/raw_content`,{signal});if(!r.ok)return r;
  if(signal?.aborted)return fail('process');assertAuthorized();
  if(typeof r.data.content!=='string'||r.data.content.length>24000)return fail('unsupported');
  return ok({documentId,title:d.title,content:r.data.content,sourceUrl,revision:typeof d.revision_id==='number'?d.revision_id:null});
 }
 async getCalendar({calendarId,signal}={}){
  if(!calendar(calendarId))return fail();const r=await this.#call('GET',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}`,{signal});if(!r.ok)return r;
  const c=r.data;if(c?.calendar_id!==calendarId||typeof c.type!=='string'||typeof c.role!=='string')return fail('protocol');
  if(!['primary','shared'].includes(c.type)||!['owner','writer'].includes(c.role))return fail('permission');return ok({calendarId,type:c.type,role:c.role});
 }
 async freeBusy({userId,startTime,endTime,signal,verifiedOwnerPrimary=false}={}){
  if(!user(userId)||!range(startTime,endTime))return fail();
  const r=await this.#call('POST','/open-apis/calendar/v4/freebusy/batch',{params:{user_id_type:'open_id'},body:{time_min:startTime,time_max:endTime,user_ids:[userId],need_rsvp_status:false},signal});if(!r.ok)return r;
  const lists=r.data.freebusy_lists,keys=Object.keys(r.data);
  // Only the host's freshly verified owner-primary path may interpret these
  // exact empty successes. Ordinary callers still require an explicit owner row.
  if(verifiedOwnerPrimary===true){
   const row=Array.isArray(lists)&&lists.length===1?lists[0]:null;
   const omittedItems=row&&typeof row==='object'&&!Array.isArray(row)&&Object.keys(row).length===1&&row.user_id===userId;
   if(keys.length===0||keys.length===1&&keys[0]==='freebusy_lists'&&Array.isArray(lists)&&(lists.length===0||omittedItems))return ok({userId,busy:[],startTime,endTime,source:'empty_success',scope:'owner_primary_availability_only'});
  }
  if(!Array.isArray(lists)||lists.length!==1||lists[0]?.user_id!==userId||!Array.isArray(lists[0].freebusy_items))return fail('protocol');
  const busy=[];for(const x of lists[0].freebusy_items){if(!range(x.start_time,x.end_time))return fail('protocol');busy.push({startTime:x.start_time,endTime:x.end_time});}if(busy.length>500)return fail('unsupported');return ok({userId,busy,startTime,endTime});
 }
 async createEvent({calendarId,summary,startTime,endTime,timeZone,idempotencyKey,signal}={}){
  if(!calendar(calendarId)||typeof summary!=='string'||!summary.trim()||summary.length>300||!range(startTime,endTime)||!zone(timeZone)||typeof idempotencyKey!=='string'||!/^[A-Za-z0-9-]{32,128}$/.test(idempotencyKey))return fail();
  const r=await this.#call('POST',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}/events`,{params:{user_id_type:'open_id',idempotency_key:idempotencyKey},body:{summary,start_time:{timestamp:String(Math.floor(Date.parse(startTime)/1000)),timezone:timeZone},end_time:{timestamp:String(Math.floor(Date.parse(endTime)/1000)),timezone:timeZone},visibility:'default',attendee_ability:'none',free_busy_status:'busy',need_notification:false},write:true,signal});
  if(!r.ok)return r;const e=r.data.event;if(!event(e?.event_id))return fail('protocol',{resultUnknown:true});return ok({eventId:e.event_id});
 }
 async inviteAttendees({calendarId,eventId,attendeeIds,signal}={}){
  if(!calendar(calendarId)||!event(eventId)||!Array.isArray(attendeeIds)||attendeeIds.length<1||attendeeIds.length>20||new Set(attendeeIds).size!==attendeeIds.length||!attendeeIds.every(user))return fail();
  const r=await this.#call('POST',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}/events/${eventId}/attendees`,{params:{user_id_type:'open_id'},body:{attendees:attendeeIds.map(user_id=>({type:'user',user_id})),need_notification:true},write:true,signal});return r.ok?ok({accepted:true}):r;
 }
 async getEvent({calendarId,eventId,signal}={}){
  if(!calendar(calendarId)||!event(eventId))return fail();const r=await this.#call('GET',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}/events/${eventId}`,{params:{user_id_type:'open_id'},signal});if(!r.ok)return r;
  const e=r.data.event;if(e?.event_id!==eventId||typeof e.summary!=='string'||!/^\d+$/.test(e.start_time?.timestamp??'')||!/^\d+$/.test(e.end_time?.timestamp??'')||e.status==='cancelled')return fail('protocol');
  return ok({eventId,calendarId,summary:e.summary,startTimeSec:Number(e.start_time.timestamp),endTimeSec:Number(e.end_time.timestamp),timeZone:e.start_time.timezone??null,endTimeZone:e.end_time.timezone??null,...(typeof e.app_link==='string'&&e.app_link.startsWith('https://applink.feishu.cn/')?{sourceUrl:e.app_link}:{})});
 }
 async listAttendees({calendarId,eventId,pageToken,signal}={}){
  if(!calendar(calendarId)||!event(eventId)||pageToken!==undefined&&(typeof pageToken!=='string'||pageToken.length>4096))return fail();
  const r=await this.#call('GET',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}/events/${eventId}/attendees`,{params:{user_id_type:'open_id',page_size:100,...(pageToken?{page_token:pageToken}:{})},signal});if(!r.ok)return r;
  const d=r.data;if(!Array.isArray(d.items)||typeof d.has_more!=='boolean'||d.has_more&&(typeof d.page_token!=='string'||!d.page_token))return fail('protocol');
  const attendees=[];for(const x of d.items){if(x.type!=='user'||!user(x.user_id)||typeof x.rsvp_status!=='string')return fail('protocol');attendees.push({userId:x.user_id,rsvpStatus:x.rsvp_status});}return ok({attendees,hasMore:d.has_more,nextPageToken:d.has_more?d.page_token:null});
 }
}
