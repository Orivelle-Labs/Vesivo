import { policyDeadline } from '../agent/schema.mjs';
import { createHash,randomUUID } from 'node:crypto';
import { SendService } from '../messages/send-service.js';
import { canonical,fail } from './schema.mjs';
import { validDocumentSource,wikiSourceNode } from '../cli/agent-adapter.mjs';
const digest=x=>createHash('sha256').update(JSON.stringify(canonical(x))).digest('hex');
const result=(status,data)=>({ok:status==='verified',kind:status==='unknown'?'unknown':'success',status,data});
const denied=(kind='permission')=>({ok:false,kind});

/** Only fixed product tools. Runtime checks are repeated at each async boundary. */
export class AgentTools {
 constructor({db,adapter,messages,store,context,now=Date.now}){
  Object.assign(this,{db,adapter,messages,store,context,now});this.locks=new Map();
  db.exec(`CREATE TABLE IF NOT EXISTS agent_document_access(account_key TEXT NOT NULL,task_id TEXT NOT NULL,document_id TEXT NOT NULL,content_sha TEXT NOT NULL,PRIMARY KEY(account_key,task_id,document_id));
   CREATE TABLE IF NOT EXISTS agent_calendar_operations(account_key TEXT NOT NULL,operation_id TEXT NOT NULL,business_key TEXT NOT NULL,params_json TEXT NOT NULL,params_sha TEXT NOT NULL,idempotency_key TEXT NOT NULL,event_id TEXT,event_status TEXT NOT NULL,invite_status TEXT NOT NULL,created_ms INTEGER NOT NULL,updated_ms INTEGER NOT NULL,PRIMARY KEY(account_key,operation_id),UNIQUE(account_key,business_key));
   UPDATE agent_calendar_operations SET event_status='unknown' WHERE event_status='executing';
   UPDATE agent_calendar_operations SET invite_status='unknown' WHERE invite_status='executing';`);
  this.tools=Object.fromEntries(['documents_search','documents_read','messages_reply','messages_reconcile','calendar_free_busy','calendar_create','calendar_reconcile'].map(n=>[n,(args,ctx)=>this[n](args,ctx)]));
 }
 check(ctx,action,scopes=[]){
  const grant=ctx.assertAuthorized();const exception=grant?.approval?.status==='approved'&&grant.approval.expiresAtMs>this.now();const c=this.context();const p=ctx.policy;
  if(ctx.signal?.aborted||!c.verified||c.paused||c.sleeping||c.accountKey!==ctx.task.accountKey||p.accountKey!==c.accountKey||p.chatId!==ctx.task.chatId||!p.enabled||p.revoked||p.takenOver||policyDeadline(p)<=this.now()||!p.modelConsent||p.modelFingerprint!==c.model?.fingerprint)fail('permission','当前账号、代理许可或运行状态已变化。');
  const chat=c.chats.find(x=>x.chatId===p.chatId);
  if(!chat?.selected||!chat.selectable||chat.paused||chat.decision!=='allowed'||chat.expiresAtMs!==null&&chat.expiresAtMs<=this.now())fail('permission','此会话已停止代理动作。');
  if(action&&!p.actions.includes(action)&&!exception)fail('permission','本次动作超出当前策略。');
  if(scopes.length&&!scopes.some(x=>c.scopeGranted.includes(x)))fail('permission','飞书尚未授予此项能力。');
  return c;
 }
 serialize(ctx,fn){const key=ctx.task.accountKey+':'+ctx.task.chatId;const prev=this.locks.get(key)??Promise.resolve();const next=prev.catch(()=>{}).then(fn);this.locks.set(key,next);return next.finally(()=>{if(this.locks.get(key)===next)this.locks.delete(key);});}
 documentAllowed(id,ctx){this.check(ctx,'search_documents',['docx:document:readonly','docx:document']);if(!ctx.policy.documentIds.includes(id)||!validDocumentSource(id,ctx.policy.documentSources?.[id]))fail('permission','文档不在本人选定的资料范围内。');if(wikiSourceNode(ctx.policy.documentSources[id])!==null)this.check(ctx,'search_documents',['wiki:node:read']);}
 async read(id,ctx){
  this.documentAllowed(id,ctx);const r=await this.adapter.readDocument({documentId:id,sourceUrl:ctx.policy.documentSources[id],signal:ctx.signal,assertAuthorized:()=>this.documentAllowed(id,ctx)});this.documentAllowed(id,ctx);
  if(r.ok){if(r.data.documentId!==id||r.data.sourceUrl!==ctx.policy.documentSources[id])return denied('protocol');this.db.prepare('INSERT INTO agent_document_access VALUES (?,?,?,?) ON CONFLICT(account_key,task_id,document_id) DO UPDATE SET content_sha=excluded.content_sha').run(ctx.task.accountKey,ctx.task.taskId,id,digest(r.data.content));}return r;
 }
 async documents_read({documentId},ctx){const r=await this.read(documentId,ctx);if(!r.ok)return r;const {content,...data}=r.data;return {...r,data:{...data,text:content},evidence:{documentId,sourceUrl:data.sourceUrl,revision:data.revision}};}
 async documents_search({query,documentIds},ctx){
  if(typeof query!=='string'||!query.trim()||query.length>300||!Array.isArray(documentIds)||!documentIds.length||documentIds.length>10||new Set(documentIds).size!==documentIds.length)return denied('validation');
  for(const id of documentIds)this.documentAllowed(id,ctx);
  const found=[];const terms=query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  for(const id of documentIds){const r=await this.read(id,ctx);if(!r.ok)return r;const content=r.data.content.toLocaleLowerCase();const positions=terms.map(t=>content.indexOf(t)).filter(x=>x>=0);if(!positions.length)continue;const at=Math.min(...positions);found.push({documentId:id,title:r.data.title,sourceUrl:r.data.sourceUrl,revision:r.data.revision,excerpt:r.data.content.slice(Math.max(0,at-160),at+1200),score:positions.length});}
  return {ok:true,data:{items:found.sort((a,b)=>b.score-a.score),searched:documentIds.length,scope:'selected_docx_bodies'},evidence:{documentIds:found.map(x=>x.documentId),sourceUrls:found.map(x=>x.sourceUrl)}};
 }
 checkDisclosure(args,ctx){
  this.check(ctx,'reply',['im:message.send_as_user']);
  if(args.chatId!==ctx.task.chatId||typeof args.text!=='string'||!args.text.trim()||Buffer.byteLength(args.text)>10000||!Array.isArray(args.sourceDocumentIds))fail('permission','回复目标或正文范围无效。');
  const read=this.db.prepare('SELECT document_id FROM agent_document_access WHERE account_key=? AND task_id=?').all(ctx.task.accountKey,ctx.task.taskId).map(x=>x.document_id);
  // A model cannot remove a source label to launder material read in this task.
  const approval=ctx.assertAuthorized()?.approval;const exception=approval?.status==='approved'&&approval.expiresAtMs>this.now()&&approval.toolName==='messages_reply'&&approval.digest===digest({toolName:'messages_reply',arguments:args});
  if(read.some(id=>!args.sourceDocumentIds.includes(id)||!ctx.policy.disclosureDocumentIds.includes(id)&&!exception))fail('permission','任务已读取的资料尚未获准向此会话披露，请本人调整披露范围。');
  if(args.sourceDocumentIds.some(id=>!read.includes(id)||!ctx.policy.disclosureDocumentIds.includes(id)&&!exception||!args.text.includes(ctx.policy.documentSources[id])))fail('permission','回复必须引用实际读取且获准披露的准确来源。');
 }
 checkReply(args,ctx){
  this.checkDisclosure(args,ctx);
  const {approval,automatic}=ctx.assertAuthorized()??{};
  const auth=ctx.authorization;
  if(auth?.delegationType==='automatic_reply'&&automatic?.id&&automatic.id===auth.replyRuleId
     &&automatic.expiresAtMs>this.now()&&ctx.task.autoRuleId===automatic.id&&ctx.task.businessKey?.startsWith('inbox:')
     &&ctx.task.trigger==='message'&&args.parentMessageId&&args.parentMessageId===ctx.task.source.messageIds.at(-1)
     &&auth.policyId===ctx.policy.policyId&&auth.policyVersion===ctx.policy.version
     &&auth.parametersSha256===digest({toolName:'messages_reply',arguments:args})&&!args.sourceDocumentIds.length)return;
  if(approval?.status!=='approved'||approval.expiresAtMs<=this.now()||approval.toolName!=='messages_reply'||approval.digest!==digest({toolName:'messages_reply',arguments:args})||ctx.authorization?.delegationType!=='owner_exception'||approval.approvalId!==ctx.authorization.approvalId||
     approval.taskId!==ctx.task.taskId||approval.chatId!==args.chatId||approval.policyId!==ctx.policy.policyId||approval.policyVersion!==ctx.policy.version)
   fail('permission','消息须由本人逐条确认。');
 }
 async messages_reply(args,ctx){const boundStore=this.store(ctx.task.accountKey);return this.serialize(ctx,async()=>{
  this.checkReply(args,ctx);const s=boundStore;if(s?.accountKey!==ctx.task.accountKey)return{...denied(),notDispatched:true};
  if(ctx.authorization?.parametersSha256!==digest({toolName:'messages_reply',arguments:args}))return denied();
  const sends=new SendService({adapter:this.messages,store:s,now:this.now,validateDelegation:operation=>{this.checkReply(args,ctx);const a=operation.authorization;return a.delegationType===ctx.authorization.delegationType&&a.replyRuleId===ctx.authorization.replyRuleId&&a.policyId===ctx.policy.policyId&&a.policyVersion===ctx.policy.version&&a.approvalId===ctx.authorization.approvalId&&a.parametersSha256===digest({toolName:'messages_reply',arguments:args});}});
  let op=s.getOperation(ctx.operationId);
  if(!op)op=sends.prepare({operationId:ctx.operationId,chatId:args.chatId,text:args.text,parentMessageId:args.parentMessageId??null,authorization:ctx.authorization});
  if(op.status==='prepared'){this.checkReply(args,ctx);const dispatched=await sends.dispatch(ctx.operationId,{signal:ctx.signal});op=s.getOperation(ctx.operationId);if(!dispatched.ok&&op?.status!=='accepted')return {...dispatched,status:op?.status??'rejected',...(op?.status==='prepared'?{notDispatched:true}:{})};}
  if(['accepted','unknown','verified'].includes(op.status)){
   this.checkReply(args,ctx);const r=await sends.reconcile(ctx.operationId,{signal:ctx.signal});return {...r,status:r.ok?'verified':op.status==='accepted'?'accepted':'unknown',data:{operationId:op.operationId,platformMessageId:op.platformMessageId,status:r.ok?'verified':op.status},evidence:{operationId:op.operationId,platformMessageId:op.platformMessageId,chatId:args.chatId,parentMessageId:args.parentMessageId,level:r.ok?'platform_readback':'unverified'}};
  }return denied('unknown');
 }).catch(e=>{const op=boundStore?.getOperation(ctx.operationId);if(!op||op.status==='prepared')return{ok:false,kind:e?.kind??'permission',notDispatched:true};throw e;});}
 async messages_reconcile({operationId},ctx){
  this.check(ctx,null,['im:message']);const s=this.store();const op=s?.getOperation(operationId??ctx.operationId);if(!op||op.chatId!==ctx.task.chatId)return denied();
  const r=await new SendService({adapter:this.messages,store:s,now:this.now}).reconcile(op.operationId,{signal:ctx.signal});this.check(ctx,null,['im:message']);return {...r,status:r.ok?'verified':'unknown',data:{operationId:op.operationId,platformMessageId:op.platformMessageId,status:r.ok?'verified':op.status},evidence:{operationId:op.operationId,platformMessageId:op.platformMessageId,chatId:op.chatId,parentMessageId:op.parentMessageId,level:r.ok?'platform_readback':'unverified'}};
 }
 async calendar_free_busy({calendarId,startTime,endTime,timeZone},ctx){
  let c=this.check(ctx,'calendar_read',['calendar:calendar.free_busy:read','calendar:calendar:readonly','calendar:calendar']);if(calendarId!==ctx.policy.calendarId)return denied();const binding=digest(c.binding);
  this.check(ctx,'calendar_read',['calendar:calendar:read','calendar:calendar:readonly','calendar:calendar']);
  const cal=await this.adapter.getCalendar({calendarId,signal:ctx.signal});c=this.calendarReadContext(ctx,binding);if(!cal.ok||cal.data.type!=='primary'||cal.data.role!=='owner')return denied('unsupported');
  const r=await this.adapter.freeBusy({userId:c.binding.userOpenId,startTime,endTime,signal:ctx.signal,verifiedOwnerPrimary:true});this.calendarReadContext(ctx,binding);
  return r.ok?{ok:true,data:{...r.data,calendarId,timeZone,scope:'owner_primary_availability_only'}}:r;
 }
 calendarReadContext(ctx,binding){
  this.check(ctx,'calendar_read',['calendar:calendar:read','calendar:calendar:readonly','calendar:calendar']);
  const c=this.check(ctx,'calendar_read',['calendar:calendar.free_busy:read','calendar:calendar:readonly','calendar:calendar']);
  if(!c.binding||digest(c.binding)!==binding)fail('permission','本人连接绑定已变化，日历核对已停止。');return c;
 }
 row(accountKey,operationId){return this.db.prepare('SELECT * FROM agent_calendar_operations WHERE account_key=? AND operation_id=?').get(accountKey,operationId);}
 update(row,column,status,eventId=null){if(!['event_status','invite_status'].includes(column))throw Error('Invalid calendar state');this.db.prepare(`UPDATE agent_calendar_operations SET ${column}=?,event_id=COALESCE(?,event_id),updated_ms=? WHERE account_key=? AND operation_id=?`).run(status,eventId,this.now(),row.account_key,row.operation_id);return this.row(row.account_key,row.operation_id);}
 calendarAllowed(args,ctx,invites=false){
  const c=this.check(ctx,'calendar_create',['calendar:calendar.event:create','calendar:calendar']);
  if(args.calendarId!==ctx.policy.calendarId||!Array.isArray(args.attendeeIds)||args.attendeeIds.some(id=>!ctx.policy.attendeeIds.includes(id)))fail('permission','日历或参会人不在本人选定范围。');
  if(args.attendeeIds.length||invites)this.check(ctx,'calendar_invite',['calendar:calendar.event:update','calendar:calendar']);
  return c;
 }
 async calendar_create(args,ctx){return this.serialize(ctx,async()=>{
  let c=this.calendarAllowed(args,ctx);const accountKey=ctx.task.accountKey;const business=digest({chatId:ctx.task.chatId,...args,attendeeIds:[...args.attendeeIds].sort()});
  let row=this.row(accountKey,ctx.operationId);if(!row)row=this.db.prepare('SELECT * FROM agent_calendar_operations WHERE account_key=? AND business_key=?').get(accountKey,business);
  if(row&&row.params_sha!==digest(args))return denied('conflict');
  if(!row){this.db.prepare('INSERT INTO agent_calendar_operations VALUES (?,?,?,?,?,?,NULL,?,?,?,?)').run(accountKey,ctx.operationId,business,JSON.stringify(args),digest(args),randomUUID(),'prepared','not_started',this.now(),this.now());row=this.row(accountKey,ctx.operationId);}
  if(row.event_status==='prepared'){
   const binding=digest(c.binding);
   this.check(ctx,'calendar_read',['calendar:calendar:read','calendar:calendar:readonly','calendar:calendar']);
   const cal=await this.adapter.getCalendar({calendarId:args.calendarId,signal:ctx.signal});this.calendarAllowed(args,ctx);if(!cal.ok)return{...cal,notDispatched:true};if(cal.data.type!=='primary'||cal.data.role!=='owner')return{...denied('unsupported'),notDispatched:true};
   c=this.calendarReadContext(ctx,binding);
   const free=await this.adapter.freeBusy({userId:c.binding.userOpenId,startTime:args.startTime,endTime:args.endTime,signal:ctx.signal,verifiedOwnerPrimary:true});c=this.calendarAllowed(args,ctx);this.calendarReadContext(ctx,binding);if(!free.ok)return{...free,notDispatched:true};
   if(free.data.busy.some(x=>Date.parse(x.startTime)<Date.parse(args.endTime)&&Date.parse(x.endTime)>Date.parse(args.startTime)))return{...denied('conflict'),notDispatched:true};
   row=this.update(row,'event_status','executing');
   let r;try{this.calendarAllowed(args,ctx);r=await this.adapter.createEvent({...args,idempotencyKey:row.idempotency_key,signal:ctx.signal});}catch{r=denied('unknown');r.resultUnknown=true;}
   row=this.update(row,'event_status',r.ok?'accepted':r.resultUnknown?'unknown':'rejected',r.ok?r.data.eventId:null);
   if(!r.ok)return {ok:false,kind:r.kind??'unknown',status:row.event_status,data:{operationId:row.operation_id,eventId:row.event_id}};
  }
  if(row.event_status==='unknown'||!row.event_id)return result('unknown',{operationId:row.operation_id,eventId:row.event_id});
  if(row.invite_status==='not_started'&&args.attendeeIds.length){
   // Verify the created target before any notifications; an ID alone is not proof.
   if(!await this.verifyEvent(row,args,ctx))return result('unknown',{operationId:row.operation_id,eventId:row.event_id});
   this.calendarAllowed(args,ctx,true);row=this.update(row,'invite_status','executing');let r;
   try{this.calendarAllowed(args,ctx,true);r=await this.adapter.inviteAttendees({calendarId:args.calendarId,eventId:row.event_id,attendeeIds:args.attendeeIds,signal:ctx.signal});}catch{r=denied('unknown');r.resultUnknown=true;}
   row=this.update(row,'invite_status',r.ok?'accepted':r.resultUnknown?'unknown':'rejected');
   if(!r.ok)return {ok:false,kind:r.kind??'unknown',status:row.invite_status==='rejected'?'accepted':'unknown',data:{operationId:row.operation_id,eventId:row.event_id,eventCreated:true,invitesVerified:false}};
  }
  return this.verifyCalendar(row,args,ctx);
 }).catch(e=>{const row=this.row(ctx.task.accountKey,ctx.operationId);if(!row||row.event_status==='prepared')return{ok:false,kind:e?.kind??'permission',notDispatched:true};throw e;});}
 async verifyCalendar(row,args,ctx){
  this.check(ctx,null,['calendar:calendar.event:read','calendar:calendar:readonly','calendar:calendar']);if(!row.event_id)return result('unknown',{operationId:row.operation_id,eventId:null});
  const r=await this.verifyEvent(row,args,ctx);if(!r)return result('unknown',{operationId:row.operation_id,eventId:row.event_id});
  const attendees=[];let pageToken;const seen=new Set();
  for(let page=0;page<5;page++){
   this.check(ctx,null);const a=await this.adapter.listAttendees({calendarId:args.calendarId,eventId:row.event_id,pageToken,signal:ctx.signal});this.check(ctx,null);
   if(!a.ok)return result('unknown',{operationId:row.operation_id,eventId:row.event_id});attendees.push(...a.data.attendees);
   if(!a.data.hasMore){pageToken=null;break;}if(seen.has(a.data.nextPageToken))return result('unknown',{operationId:row.operation_id,eventId:row.event_id});seen.add(a.data.nextPageToken);pageToken=a.data.nextPageToken;
  }
  if(pageToken||attendees.some(a=>!args.attendeeIds.includes(a.userId)&&a.userId!==this.context().binding.userOpenId))return result('unknown',{operationId:row.operation_id,eventId:row.event_id});
  if(args.attendeeIds.some(id=>!attendees.some(a=>a.userId===id)))return {...result('unknown',{operationId:row.operation_id,eventId:row.event_id}),...(row.invite_status==='not_started'&&!args.bodyDeleted?{resumeSafe:true,notDispatchedInvite:true}:{})};
  row=this.update(row,'event_status','verified');this.update(row,'invite_status','verified');
  return {...result('verified',{...r.data,operationId:row.operation_id,attendees,level:'platform_readback',invitationsAcceptedByParticipants:false}),evidence:{operationId:row.operation_id,eventId:row.event_id,calendarId:args.calendarId,startTime:args.startTime,endTime:args.endTime,timeZone:args.timeZone,attendeeIds:args.attendeeIds,level:'platform_readback'}};
 }
 async verifyEvent(row,args,ctx){
  this.check(ctx,null,['calendar:calendar.event:read','calendar:calendar:readonly','calendar:calendar']);const r=await this.adapter.getEvent({calendarId:args.calendarId,eventId:row.event_id,signal:ctx.signal});this.check(ctx,null);
  if(!r.ok||(args.bodyDeleted?digest(r.data.summary)!==args.summarySha256:r.data.summary!==args.summary)||r.data.startTimeSec!==Math.floor(Date.parse(args.startTime)/1000)||r.data.endTimeSec!==Math.floor(Date.parse(args.endTime)/1000)||r.data.timeZone!==args.timeZone||r.data.endTimeZone!==args.timeZone)return null;return r;
 }
 async calendar_reconcile({operationId},ctx){const row=this.row(ctx.task.accountKey,operationId??ctx.operationId);if(!row||!row.event_id)return result('unknown',{operationId:operationId??ctx.operationId});let args;try{args=JSON.parse(row.params_json);}catch{return denied('unknown');}if(args.calendarId!==ctx.policy.calendarId)return denied();const r=await this.verifyCalendar(row,args,ctx);if(args.bodyDeleted&&r.data){delete r.data.summary;}return r;}
 deleteBodies(){this.db.exec('DELETE FROM agent_document_access');for(const r of this.db.prepare('SELECT * FROM agent_calendar_operations').all()){const p=JSON.parse(r.params_json);if(p.bodyDeleted)continue;this.db.prepare('UPDATE agent_calendar_operations SET params_json=? WHERE account_key=? AND operation_id=?').run(JSON.stringify({bodyDeleted:true,summarySha256:digest(p.summary??''),calendarId:p.calendarId,startTime:p.startTime,endTime:p.endTime,timeZone:p.timeZone,attendeeIds:p.attendeeIds,eventId:r.event_id}),r.account_key,r.operation_id);}}
 clearConfiguration(erase){if(erase)this.db.exec('DELETE FROM agent_document_access;DELETE FROM agent_calendar_operations;');}
}
