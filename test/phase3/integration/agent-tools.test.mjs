import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { createHash } from 'node:crypto';
import { AgentTools } from '../../../src/client/agent-tools.mjs';
import { StateStore } from '../../../src/state/store.js';
import { SendService } from '../../../src/messages/send-service.js';
import { canonical } from '../../../src/client/schema.mjs';
const now=()=>Date.parse('2026-11-23T10:00:00Z');
const hash=x=>createHash('sha256').update(JSON.stringify(canonical(x))).digest('hex');
const ok=data=>({ok:true,identity:'user',data});
function fixture(t,adapter={}){
 const db=new DatabaseSync(':memory:');const binding={platform:'feishu',tenantId:'fixture_tenant',appId:'fixture_app',userOpenId:'ou_fixture_owner',configInstance:'fixture'};
 const store=new StateStore({dbPath:':memory:',binding,now});store.selectChat({chatId:'oc_fixture',chatType:'p2p'},{historyStartSec:100});
 const p={policyId:'policy_fixture',version:1,accountKey:store.accountKey,chatId:'oc_fixture',enabled:true,revoked:false,takenOver:false,expiresAtMs:now()+60000,modelConsent:true,modelFingerprint:'model_fixture',actions:['search_documents','reply','calendar_read','calendar_create','calendar_invite'],documentIds:['doc_fixture000'],documentSources:{doc_fixture000:'https://fixture.feishu.cn/docx/doc_fixture000'},disclosureDocumentIds:['doc_fixture000'],calendarId:'fixture@group.calendar.feishu.cn',attendeeIds:['ou_fixture_peer']};
 const c={accountKey:store.accountKey,binding,verified:true,paused:false,sleeping:false,model:{fingerprint:'model_fixture'},chats:[{chatId:'oc_fixture',selected:true,selectable:true,paused:false,decision:'allowed',expiresAtMs:null}],scopeGranted:['im:message','im:message.send_as_user','docx:document:readonly','calendar:calendar','calendar:calendar.event:read','calendar:calendar.free_busy:read']};
 const control=new AbortController();let valid=true;const ctx={task:{taskId:'task_fixture',accountKey:store.accountKey,chatId:'oc_fixture'},policy:p,operationId:'op_fixture',signal:control.signal,assertAuthorized(){if(!valid)throw Object.assign(Error('Synthetic revocation'),{kind:'permission'});}};
 const tools=new AgentTools({db,adapter,messages:adapter,store:()=>store,context:()=>c,now});t.after(()=>{store.close();db.close();});
 return {db,store,p,c,ctx,tools,control,revoke:()=>{valid=false;}};
}
test('policy delegation requires a live backend verifier and rechecks after parent lookup',async t=>{
 let sends=0;let f;const adapter={getMessage:async()=>{f.revoke();return ok({message:{messageId:'om_parent',chatId:'oc_fixture'}});},replyText:async()=>{sends++;return ok({});}};f=fixture(t,adapter);
 const args={chatId:'oc_fixture',text:'synthetic reply',parentMessageId:'om_parent',sourceDocumentIds:[]};
 f.ctx.authorization={approvalId:'approval_fixture',approvedBy:'policy',source:'policy_delegation',identity:'user',accountKey:f.store.accountKey,chatId:args.chatId,text:args.text,parentMessageId:args.parentMessageId,maxUses:1,approvedAt:new Date(now()).toISOString(),expiresAt:new Date(now()+60000).toISOString(),policyId:f.p.policyId,policyVersion:1,parametersSha256:hash({toolName:'messages_reply',arguments:args})};
 confirmSend(f,args);
 const plain=new SendService({store:f.store,adapter,now});assert.throws(()=>plain.prepare({operationId:'other',chatId:args.chatId,text:args.text,parentMessageId:args.parentMessageId,authorization:f.ctx.authorization}),/authorization/);
 assert.equal((await f.tools.messages_reply(args,f.ctx)).ok,false);assert.equal(sends,0);assert.equal(f.store.getOperation('op_fixture').status,'prepared');
});
test('documents returned to a task cannot be relabeled away to bypass disclosure or cite invented sources',async t=>{
 let reads=0;const f=fixture(t,{readDocument:async({documentId,sourceUrl})=>{reads++;return ok({documentId,sourceUrl,title:'Synthetic',content:'actual synthetic fact'});}});
 await f.tools.documents_read({documentId:'doc_fixture000'},f.ctx);assert.equal(reads,1);
 assert.throws(()=>f.tools.checkDisclosure({chatId:'oc_fixture',text:'fact',sourceDocumentIds:[]},f.ctx),/资料/);
 assert.throws(()=>f.tools.checkDisclosure({chatId:'oc_fixture',text:'wrong source',sourceDocumentIds:['doc_fixture000']},f.ctx),/来源/);
 f.tools.checkDisclosure({chatId:'oc_fixture',text:'fact '+f.p.documentSources.doc_fixture000,sourceDocumentIds:['doc_fixture000']},f.ctx);
 await assert.rejects(f.tools.documents_read({documentId:'outside_fixture'},f.ctx));assert.equal(reads,1);
 f.tools.deleteBodies();assert.equal(f.db.prepare('SELECT count(*) n FROM agent_document_access').get().n,0);
});
const calendarArgs={calendarId:'fixture@group.calendar.feishu.cn',summary:'Synthetic meeting',startTime:'2026-11-24T10:00:00+08:00',endTime:'2026-11-24T10:30:00+08:00',timeZone:'Asia/Shanghai',attendeeIds:['ou_fixture_peer']};
function calendarAdapter(extra={}){const counts={create:0,invite:0,read:0};return {counts,adapter:{getCalendar:async()=>ok({type:'primary',role:'owner'}),freeBusy:async()=>ok({busy:[]}),createEvent:async()=>{counts.create++;return ok({eventId:'fixture_event_0'});},inviteAttendees:async()=>{counts.invite++;return ok({accepted:true});},getEvent:async()=>{counts.read++;return ok({eventId:'fixture_event_0',summary:calendarArgs.summary,startTimeSec:Date.parse(calendarArgs.startTime)/1000,endTimeSec:Date.parse(calendarArgs.endTime)/1000,timeZone:calendarArgs.timeZone,endTimeZone:calendarArgs.timeZone});},listAttendees:async()=>ok({attendees:[{userId:'ou_fixture_peer',rsvpStatus:'needs_action'}],hasMore:false,nextPageToken:null}),...extra}};}
test('calendar event and invitation are persisted separately and a repeated business input cannot create a second meeting',async t=>{
 const {adapter,counts}=calendarAdapter();const f=fixture(t,adapter);
 const r=await f.tools.calendar_create(calendarArgs,f.ctx);assert.equal(r.status,'verified');assert.equal(r.data.invitationsAcceptedByParticipants,false);assert.equal(counts.create,1);assert.equal(counts.invite,1);
 f.ctx.operationId='duplicate_input';assert.equal((await f.tools.calendar_create(calendarArgs,f.ctx)).status,'verified');assert.equal(counts.create,1);assert.equal(counts.invite,1);
});
test('lost event response and lost invitation response remain unknown across recovery without retry',async t=>{
 for(const which of ['createEvent','inviteAttendees']){
  let writes=0;const {adapter}=calendarAdapter({[which]:async()=>{writes++;return {ok:false,kind:'network',resultUnknown:true};}});const f=fixture(t,adapter);
  assert.equal((await f.tools.calendar_create(calendarArgs,f.ctx)).status,'unknown');
  const restarted=new AgentTools({db:f.db,adapter,messages:adapter,store:()=>f.store,context:()=>f.c,now});
  if(which==='inviteAttendees')adapter.listAttendees=async()=>ok({attendees:[],hasMore:false,nextPageToken:null});
  const after=await restarted.calendar_create(calendarArgs,f.ctx);assert.equal(after.status,'unknown');assert.equal(writes,1);
 }
});
test('calendar revocation after event creation stops invitations and retains created event receipt',async t=>{
 let f;const {adapter,counts}=calendarAdapter({createEvent:async()=>{counts.create++;f.revoke();return ok({eventId:'fixture_event_0'});}});f=fixture(t,adapter);
 await assert.rejects(f.tools.calendar_create(calendarArgs,f.ctx));assert.equal(counts.create,1);assert.equal(counts.invite,0);
 const row=f.db.prepare('SELECT event_status,event_id,invite_status FROM agent_calendar_operations').get();assert.deepEqual({...row},{event_status:'accepted',event_id:'fixture_event_0',invite_status:'not_started'});
});
test('calendar recovery rejects time, timezone and attendee readback mismatches',async t=>{
 const {adapter}=calendarAdapter({listAttendees:async()=>ok({attendees:[{userId:'ou_unapproved',rsvpStatus:'accepted'}],hasMore:false,nextPageToken:null})});const f=fixture(t,adapter);assert.equal((await f.tools.calendar_create(calendarArgs,f.ctx)).status,'unknown');
 f.tools.deleteBodies();assert.equal(f.db.prepare('SELECT params_json FROM agent_calendar_operations').get().params_json.includes(calendarArgs.summary),false);
});
test('calendar readback mismatch stops before any participant is invited',async t=>{
 const {adapter,counts}=calendarAdapter({getEvent:async()=>ok({eventId:'fixture_wrong',summary:'different event',startTimeSec:1,endTimeSec:2,timeZone:'Asia/Shanghai',endTimeZone:'Asia/Shanghai'})});const f=fixture(t,adapter);assert.equal((await f.tools.calendar_create(calendarArgs,f.ctx)).status,'unknown');assert.equal(counts.create,1);assert.equal(counts.invite,0);
});
test('an accepted send after account switch remains an accepted old-account receipt and never reports not dispatched',async t=>{
 let f;const adapter={sendText:async({text})=>{f.c.accountKey='different_fixture_account';return ok({message:{messageId:'om_fixture_accepted',chatId:'oc_fixture',text}});}};f=fixture(t,adapter);
 const args={chatId:'oc_fixture',text:'Synthetic exact body',parentMessageId:null,sourceDocumentIds:[]};f.ctx.authorization={approvalId:'approval_fixture',approvedBy:'policy',source:'policy_delegation',identity:'user',accountKey:f.store.accountKey,chatId:args.chatId,text:args.text,parentMessageId:null,maxUses:1,approvedAt:new Date(now()).toISOString(),expiresAt:new Date(now()+60000).toISOString(),policyId:f.p.policyId,policyVersion:1,parametersSha256:hash({toolName:'messages_reply',arguments:args})};
 confirmSend(f,args);
 // The active store changes at the same time as the active account.
 f.tools.store=key=>key===f.store.accountKey?f.store:{accountKey:'different_fixture_account',getOperation:()=>null};
 await assert.rejects(f.tools.messages_reply(args,f.ctx));assert.equal(f.store.getOperation(f.ctx.operationId).status,'accepted');assert.equal(f.store.getOperation(f.ctx.operationId).platformMessageId,'om_fixture_accepted');
});
test('calendar read requires an owner primary calendar and never reads another selected shared calendar',async t=>{
 let reads=0;const {adapter}=calendarAdapter({getCalendar:async()=>ok({type:'shared',role:'owner'}),freeBusy:async()=>{reads++;return ok({busy:[]});}});const f=fixture(t,adapter);
 assert.equal((await f.tools.calendar_free_busy(calendarArgs,f.ctx)).kind,'unsupported');assert.equal(reads,0);const r=await f.tools.calendar_create(calendarArgs,f.ctx);assert.equal(r.notDispatched,true);assert.equal(reads,0);
});
test('body-deleted calendar receipts retain only digest and routing dimensions for exact read-only verification',async t=>{
 const {adapter,counts}=calendarAdapter();const f=fixture(t,adapter);await f.tools.calendar_create(calendarArgs,f.ctx);f.tools.deleteBodies();
 const r=await f.tools.calendar_reconcile({operationId:f.ctx.operationId},f.ctx);assert.equal(r.status,'verified');assert.equal(r.data.summary,undefined);assert.equal(counts.create,1);assert.equal(counts.invite,1);assert.equal(f.db.prepare('SELECT params_json FROM agent_calendar_operations').get().params_json.includes(calendarArgs.summary),false);
});

test('wiki document reads require both separate grants and keep the actual docx ID with the original wiki citation',async t=>{
 let reads=0;const f=fixture(t,{readDocument:async({documentId,sourceUrl,assertAuthorized})=>{assertAuthorized();reads++;return ok({documentId,sourceUrl,title:'Synthetic wiki source',content:'Actual selected fixture evidence'});}});
 const url='https://fixture.feishu.cn/wiki/wikiNodeFixture01';f.p.documentSources.doc_fixture000=url;
 await assert.rejects(f.tools.documents_read({documentId:'doc_fixture000'},f.ctx),e=>e.kind==='permission');assert.equal(reads,0);
 f.c.scopeGranted.push('wiki:node:read');const r=await f.tools.documents_read({documentId:'doc_fixture000'},f.ctx);assert.equal(r.ok,true);assert.equal(r.evidence.documentId,'doc_fixture000');assert.equal(r.evidence.sourceUrl,url);assert.equal(reads,1);
 assert.throws(()=>f.tools.checkDisclosure({chatId:'oc_fixture',text:'Fixture evidence without the original link',sourceDocumentIds:['doc_fixture000']},f.ctx),/来源/);
 f.tools.checkDisclosure({chatId:'oc_fixture',text:'Fixture evidence '+url,sourceDocumentIds:['doc_fixture000']},f.ctx);
});
test('wiki scope revoked during a document read cannot commit content access or return the late body',async t=>{
 let f;f=fixture(t,{readDocument:async({documentId,sourceUrl})=>{f.c.scopeGranted=f.c.scopeGranted.filter(x=>x!=='wiki:node:read');return ok({documentId,sourceUrl,title:'Synthetic',content:'Late body'});}});
 f.p.documentSources.doc_fixture000='https://fixture.feishu.cn/wiki/wikiNodeFixture01';f.c.scopeGranted.push('wiki:node:read');
 await assert.rejects(f.tools.documents_read({documentId:'doc_fixture000'},f.ctx),e=>e.kind==='permission');assert.equal(f.db.prepare('SELECT count(*) n FROM agent_document_access').get().n,0);
});

function confirmSend(f,args){
 const original=f.ctx.assertAuthorized;
 const a=f.ctx.authorization;
 a.delegationType='owner_exception';
 f.ctx.assertAuthorized=()=>{original();return {approval:{approvalId:a.approvalId,taskId:f.ctx.task.taskId,chatId:args.chatId,policyId:a.policyId,policyVersion:a.policyVersion,status:'approved',expiresAtMs:now()+60000,toolName:'messages_reply',digest:a.parametersSha256}};};
}
