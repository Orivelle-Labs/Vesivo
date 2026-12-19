import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { AgentFeishuCli,validDocumentSource } from '../../../src/cli/agent-adapter.mjs';
const env=data=>({exitCode:0,stdout:JSON.stringify({ok:true,identity:'user',data}),stderr:''});
const create=runner=>new AgentFeishuCli({binaryPath:'/fixture/lark-cli',configDir:'/project/test-data/external/v1/feishu/config',environment:syntheticRuntimeEnvironment('/project/test-data',{prepare:false}),runner});
const source='https://fixture.feishu.cn/docx/doc_fixture000';
test('document adapter reads actual body only through pinned user CLI endpoints and retains exact owner source',async()=>{
 const calls=[];const adapter=create(async x=>{calls.push(x);return env(calls.length===1?{document:{document_id:'doc_fixture000',title:'合成资料',revision_id:4}}:{content:'Synthetic authorized body'});});
 const r=await adapter.readDocument({documentId:'doc_fixture000',sourceUrl:source});assert.equal(r.ok,true);assert.equal(r.data.content,'Synthetic authorized body');assert.equal(r.data.sourceUrl,source);
 assert.equal(calls.length,2);for(const c of calls){assert.equal(c.args[c.args.indexOf('--as')+1],'user');assert.equal(c.args.includes('--enrich'),false);}assert.match(calls[1].args[2],/\/raw_content$/);
});
test('source, body limits, malformed identity and arbitrary route inputs fail closed before disclosure',async()=>{
 for(const url of [source+'?tracking=1',source+'#fragment','https://evil.test/docx/doc_fixture000','https://fixture.feishu.cn/docx/other','https://user:pw@fixture.feishu.cn/docx/doc_fixture000'])assert.equal(validDocumentSource('doc_fixture000',url),false);
 let calls=0;const a=create(async()=>{calls++;return env({});});assert.equal((await a.readDocument({documentId:'../secret',sourceUrl:source})).ok,false);assert.equal(calls,0);
 const b=create(async x=>env(x.args[2].endsWith('/raw_content')?{content:'x'.repeat(24001)}:{document:{document_id:'doc_fixture000',title:'fixture'}}));assert.equal((await b.readDocument({documentId:'doc_fixture000',sourceUrl:source})).kind,'unsupported');
});
test('document authority is rechecked after metadata wait before any body request',async()=>{
 let live=true,calls=0;const a=create(async()=>{calls++;live=false;return env({document:{document_id:'doc_fixture000',title:'Fixture'}});});
 await assert.rejects(a.readDocument({documentId:'doc_fixture000',sourceUrl:source,assertAuthorized:()=>{if(!live)throw Error('Fixture revoked');}}),/revoked/);assert.equal(calls,1);
});
test('calendar get consumes the pinned flat calendar response through the fixed user endpoint',async()=>{
 const calendarId='feishu.cn_fixture000@group.calendar.feishu.cn',calls=[];
 // ac22a60a calendar.get responseBody is the calendar itself, unlike calendar.primary's nested entries.
 const official={calendar_id:calendarId,summary:'Synthetic primary calendar',description:'Synthetic metadata',permissions:'private',color:-1,type:'primary',summary_alias:'',is_deleted:false,is_third_party:false,role:'owner'};
 const a=create(async x=>{calls.push(x);return env(official);});
 assert.deepEqual(await a.getCalendar({calendarId}),{ok:true,kind:'success',identity:'user',data:{calendarId,type:'primary',role:'owner'}});
 assert.equal(calls.length,1);assert.deepEqual(calls[0].args,['api','GET',`/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}`,'--as','user','--format','json']);assert.equal(calls[0].input,undefined);
});
test('calendar get rejects a wrong wrapper or malformed binding as protocol rather than permission',async()=>{
 const calendarId='feishu.cn_fixture000@group.calendar.feishu.cn',official={calendar_id:calendarId,type:'primary',role:'owner'};
 for(const data of [{calendar:official},{},{...official,calendar_id:'another@group.calendar.feishu.cn'},{...official,type:null},{...official,role:null}]){
  const r=await create(async()=>env(data)).getCalendar({calendarId});assert.equal(r.ok,false);assert.equal(r.kind,'protocol');
 }
 const denied=await create(async()=>env({...official,role:'reader'})).getCalendar({calendarId});assert.equal(denied.ok,false);assert.equal(denied.kind,'permission');
});
test('calendar creation and invitations are separate fixed requests with durable key, explicit notifications and ordinary user attendees',async()=>{
 const calls=[];const a=create(async x=>{calls.push(x);return env(x.args[2].endsWith('/attendees')?{}:{event:{event_id:'fixture_event_0'}});});
 const args={calendarId:'fixture@group.calendar.feishu.cn',summary:'合成会议',startTime:'2026-11-24T10:00:00+08:00',endTime:'2026-11-24T10:30:00+08:00',timeZone:'Asia/Shanghai',idempotencyKey:'00000000-0000-4000-8000-000000000000'};
 assert.equal((await a.createEvent(args)).ok,true);await a.inviteAttendees({calendarId:args.calendarId,eventId:'fixture_event_0',attendeeIds:['ou_fixture_peer']});
 assert.equal(JSON.parse(calls[0].args[calls[0].args.indexOf('--params')+1]).idempotency_key,args.idempotencyKey);
 const createBody=JSON.parse(calls[0].input),inviteBody=JSON.parse(calls[1].input);assert.equal(createBody.need_notification,false);assert.equal(createBody.attendee_ability,'none');assert.equal(inviteBody.need_notification,true);assert.deepEqual(inviteBody.attendees,[{type:'user',user_id:'ou_fixture_peer'}]);
 assert.equal((await a.inviteAttendees({calendarId:args.calendarId,eventId:'fixture_event_0',attendeeIds:['oc_fixture_group']})).ok,false);assert.equal(calls.length,2);
});
test('calendar partial success and absent availability remain uncertain rather than fabricated free or successful',async()=>{
 const a=create(async()=>env({}));assert.equal((await a.freeBusy({userId:'ou_fixture_owner',startTime:'2026-11-24T10:00:00+08:00',endTime:'2026-11-24T10:30:00+08:00'})).kind,'protocol');
 const r=await a.createEvent({calendarId:'fixture@group.calendar.feishu.cn',summary:'合成会议',startTime:'2026-11-24T10:00:00+08:00',endTime:'2026-11-24T10:30:00+08:00',timeZone:'Asia/Shanghai',idempotencyKey:'00000000-0000-4000-8000-000000000000'});assert.equal(r.ok,false);assert.equal(r.resultUnknown,true);
});
