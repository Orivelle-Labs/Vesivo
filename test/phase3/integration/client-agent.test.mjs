import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync,mkdtempSync,rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { ClientService } from '../../../src/client/service.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';
import { deferred,fixtureAdapter,ok,syntheticChats,syntheticMessage,syntheticScopes } from '../../phase2/fixtures.mjs';
const DOC='doc_fixture000',SOURCE='https://fixture.feishu.cn/docx/'+DOC,CAL='fixture@group.calendar.feishu.cn';
const tool=(name,args)=>({role:'assistant',content:null,toolCalls:[{id:'call-'+randomUUID(),name,arguments:args}]});
const final=content=>({role:'assistant',content});
async function harness(t,chatId=syntheticChats[0].chatId){
 mkdirSync('.local/phase3-test',{recursive:true,mode:0o700});const dataDir=mkdtempSync(resolve('.local/phase3-test','client-agent-'));let clock=Date.parse('2026-11-23T02:00:00Z');
 const fixture=fixtureAdapter({now:()=>clock,scopes:[...syntheticScopes,'im:message.send_as_user','docx:document:readonly','calendar:calendar','calendar:calendar.event:read','calendar:calendar.free_busy:read'],pageSize:50});
 const queue=[],models=[],effects={sends:0,creates:0,invites:0,documents:0};let event;
 const adapterFactory=o=>{const a=fixture.factory(o);const send=async({chatId:target=chatId,text,messageId})=>{effects.sends++;const m=syntheticMessage({id:'om_fixture_write_'+effects.sends,chatId:target,atMs:clock,senderId:'ou_fixture_owner',text});if(messageId)m.parentId=messageId;fixture.state.records.push(m);return ok({message:m});};return{...a,sendText:send,replyText:send,getMessage:async({messageId})=>{const m=fixture.state.records.find(m=>m.messageId===messageId);return m?ok({message:m}):{ok:false,kind:'protocol'};}};};
 const agentAdapter={readDocument:async({documentId,sourceUrl,assertAuthorized})=>{assertAuthorized();effects.documents++;return ok({documentId,sourceUrl,content:'The fixture retention period is 30 days.',title:'Fixture reference',revision:1});},getCalendar:async()=>ok({type:'primary',role:'owner'}),freeBusy:async()=>ok({busy:[]}),createEvent:async args=>{effects.creates++;event={eventId:'fixture_event_0',calendarId:CAL,summary:args.summary,startTimeSec:Date.parse(args.startTime)/1000,endTimeSec:Date.parse(args.endTime)/1000,timeZone:args.timeZone,endTimeZone:args.timeZone};return ok({eventId:event.eventId});},inviteAttendees:async()=>{effects.invites++;return ok({accepted:true});},getEvent:async()=>ok(event),listAttendees:async()=>ok({attendees:effects.invites?[{userId:'ou_fixture_peer',rsvpStatus:'needs_action'}]:[],hasMore:false,nextPageToken:null})};
 const modelClient={complete:async r=>{models.push(structuredClone(r));let message=queue.shift();if(typeof message==='function')message=message(r);return message?{callId:r.callId,ok:true,modelFingerprint:r.modelFingerprint,message,usage:{promptTokens:100,completionTokens:20,totalTokens:120}}:{callId:r.callId,ok:false,error:{kind:'unsupported',message:'fixture queue exhausted'}};}};
 const options={dataDir,environment:syntheticRuntimeEnvironment(dataDir),connectionDriver:{async requireDpop(){return {ok:true};}},cliPath:'/fixture/managed/lark-cli',adapterFactory,agentAdapterFactory:()=>agentAdapter,modelClient,modelMetadata:{fingerprint:'a'.repeat(64),keyConfigured:true},now:()=>clock};let service=new ClientService(options);
 t.after(async()=>{await service.shutdown();rmSync(dataDir,{recursive:true,force:true});});
 const call=async(method,params={})=>{const r=await service.handle({requestId:randomUUID(),method,params,...(!['snapshot','tasks.get','tasks.list','memory.list'].includes(method)?{expectedRevision:service.revision}:{})});assert.equal(r.ok,true,JSON.stringify(r));return r.data;};
 const connect=async()=>{await call('connection.prepare',{acceptIndependentStorage:true});await call('connection.start',{mode:'restore'});if(service.connection.identityState==='awaiting_confirmation')await call('connection.confirmIdentity');};
 await connect();await call('chats.discover',{chatType:chatId===syntheticChats[1].chatId?'group':'p2p'});await call('chats.update',{chatId,selected:true,paused:false,marker:false,actions:{read_context:true,search_documents:false,reply:false,create_tasks:false},decision:'allowed',expiresAtMs:clock+3600000});await call('runtime.pause',{paused:false});
 await call('reading.grant',{chatIds:[chatId],earliestReadSec:Math.floor(clock/1000)-60,expiresAtMs:clock+3500000,maxWindowsPerChat:20,maxMessagesPerWindow:30,maxRequestsPerWindow:3,minIntervalMs:1000});const grant=service.grants()[0];await call('reading.run',{grantId:grant.grantId,chatId});
 await call('agent.policy.save',{chatId,enabled:true,expiresAtMs:clock+3000000,readGrantId:grant.grantId,modelConsent:true,actions:['reply','search_documents','create_tasks','follow_up','calendar_read','calendar_create','calendar_invite'],documentIds:[DOC],documentSources:{[DOC]:SOURCE},disclosureDocumentIds:[DOC],calendarId:CAL,attendeeIds:['ou_fixture_peer'],budget:{...DEFAULT_BUDGET,maxTokens:200000,activeHoursStart:0,activeHoursEnd:24}});
 await call('agent.configure',{enabled:true});await service.agent.settle();
 const tick=async()=>{service.agent.kick();await service.agent.settle();};
 const add=async(id,text)=>{clock+=2000;fixture.state.records.push(syntheticMessage({id,chatId,atMs:clock-500,text}));await tick();};
 return{get service(){return service;},call,connect,queue,models,effects,fixture,agentAdapter,add,tick,now:()=>clock,advance:ms=>{clock+=ms;},reopen:async()=>{await service.shutdown();service=new ClientService(options);}};
}
test('actual ClientService polling -> durable agent -> source-bound delegated SendService readback works in private and ordinary group paths',async t=>{
 for(const chatId of [syntheticChats[0].chatId,syntheticChats[1].chatId])await t.test(chatId===syntheticChats[0].chatId?'private fixture':'ordinary group fixture',async t=>{
  const h=await harness(t,chatId);assert.equal(h.service.snapshot().data.taskCount,0);h.queue.push(tool('documents_search',{query:'retention',documentIds:[DOC]}),tool('documents_read',{documentId:DOC}),tool('messages_reply',{chatId,text:'30 days. '+SOURCE,parentMessageId:'om_fixture_question',sourceDocumentIds:[DOC]}),final('Answered from source.'));
  await h.add('om_fixture_question','What is the retention period?');const snapshot=h.service.snapshot();assert.equal(snapshot.agent.tasks[0].status,'completed');assert.equal(snapshot.data.taskCount,1);assert.equal(h.effects.sends,1);assert.equal(h.effects.documents,2);assert.equal(h.service.store().listOperations()[0].status,'verified');assert.equal(h.models.length,4);assert.ok(h.models[2].messages.some(x=>x.role==='tool'&&x.content.includes('30 days')));
  h.advance(2000);await h.tick();assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().data.taskCount,1);assert.equal(h.service.store().listMessages(chatId).find(m=>m.messageId==='om_fixture_write_1').source,'agent_echo');
 });
});
test('client-created commitment waits, follows up once, completes from later delivery and survives restart without automatic identity or replay',async t=>{
 const h=await harness(t);h.queue.push(tool('tasks_wait',{reason:'Waiting for the agreed report.',dueAtMs:h.now()+60000}));await h.call('tasks.create',{chatId:syntheticChats[0].chatId,title:'Deliver fixture report',instruction:'I will deliver the report. Follow up within the selected conversation if needed.',dueAtMs:null,completionCriteria:'Actual delivery or owner confirmation.'});await h.service.agent.settle();const id=h.service.snapshot().agent.tasks[0].taskId;
 h.advance(60001);h.queue.push(tool('messages_reply',{chatId:syntheticChats[0].chatId,text:'Please confirm the report delivery.',parentMessageId:null,sourceDocumentIds:[]}),tool('tasks_wait',{reason:'Awaiting actual delivery.',dueAtMs:null}));await h.tick();assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().agent.tasks[0].status,'waiting_information');
 h.queue.push(tool('tasks_update',{taskId:id,title:'Deliver fixture report',dueAtMs:null,completionCriteria:'Report delivered.',status:'completed',completionMessageIds:['om_fixture_delivery']}));await h.add('om_fixture_delivery','The report has been delivered and checked.');assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');
 const identities=h.fixture.state.identifyCalls,models=h.models.length;await h.reopen();assert.equal(h.fixture.state.identifyCalls,identities);assert.equal(h.models.length,models);assert.equal(h.service.snapshot().agent.tasks[0].taskId,id);assert.equal(h.effects.sends,1);
});
test('same production client coordinates across turns, verifies event before invitation and reports exact calendar outcome once',async t=>{
 const chatId=syntheticChats[1].chatId,h=await harness(t,chatId);h.queue.push(tool('tasks_wait',{reason:'Confirm time and the permitted attendee.',dueAtMs:null}));await h.add('om_fixture_meeting','Please arrange the permitted review meeting.');const id=h.service.snapshot().agent.tasks[0].taskId;
 const start=new Date(h.now()+3600000).toISOString(),end=new Date(h.now()+5400000).toISOString();h.queue.push(tool('calendar_free_busy',{calendarId:CAL,startTime:start,endTime:end,timeZone:'Asia/Shanghai'}),tool('calendar_create',{calendarId:CAL,summary:'Fixture review',startTime:start,endTime:end,timeZone:'Asia/Shanghai',attendeeIds:['ou_fixture_peer']}),tool('messages_reply',{chatId,text:'The meeting and invitation are verified; participant acceptance is pending.',parentMessageId:'om_fixture_confirm',sourceDocumentIds:[]}),final('Verified meeting.'));
 await h.add('om_fixture_confirm','Confirmed the specified time and participant.');assert.equal(h.service.snapshot().agent.tasks[0].taskId,id);assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');assert.deepEqual(h.effects,{sends:1,creates:1,invites:1,documents:0});assert.equal(h.service.db.prepare('SELECT event_status,invite_status FROM agent_calendar_operations').get().event_status,'verified');
 h.advance(2000);await h.tick();assert.equal(h.effects.creates,1);assert.equal(h.effects.invites,1);
});
test('product deletion removes task, model, tool and memory copies while preserving event and message tombstones',async t=>{
 const h=await harness(t);await h.call('memory.save',{chatId:syntheticChats[0].chatId,text:'Synthetic preference retained only for this task.',kind:'owner_preference',expiresAtMs:null,allowedChatIds:[syntheticChats[0].chatId]});await h.service.agent.settle();h.queue.push(tool('tasks_wait',{reason:'Wait for necessary detail.',dueAtMs:null}));await h.add('om_fixture_delete','Synthetic private task text.');assert.equal(h.service.snapshot().data.taskCount,1);
 await h.call('data.deleteBodies');const s=h.service.snapshot();assert.equal(s.data.memoryCount,0);assert.equal(s.agent.tasks[0].bodyDeleted,true);assert.equal(s.agent.tasks[0].instruction,'');assert.equal(h.service.db.prepare('SELECT count(*) n FROM agent_contexts').get().n,0);h.advance(2000);await h.tick();assert.equal(h.service.snapshot().data.taskCount,1);assert.equal(h.effects.sends,0);
});
test('cleanup holds a backend maintenance barrier until a real in-flight tool settles',async t=>{
 for(const [method,params]of [['data.deleteBodies',{}],['data.clearConfiguration',{confirm:'CLEAR_LOCAL_CONFIGURATION'}],['data.eraseAll',{confirm:'ERASE_ALL_LOCAL_DATA'}]])await t.test(method,async t=>{
  const h=await harness(t),entered=deferred(),release=deferred();const original=h.service.adapter.getMessage;h.service.adapter.getMessage=async p=>{entered.resolve();await release.promise;return original(p);};
  h.queue.push(tool('messages_reply',{chatId:syntheticChats[0].chatId,text:'Fixture send exactly once before cleanup.',parentMessageId:null,sourceDocumentIds:[]}));const addition=h.add('om_fixture_cleanup','Please reply once.');await entered.promise;
  const cleanup=h.call(method,params);assert.equal(h.service.maintenance,true);assert.equal(h.service.paused,true);const before=h.models.length;
  const mutate=(method,params)=>h.service.handle({requestId:randomUUID(),method,params,expectedRevision:h.service.revision});
  assert.equal((await mutate('runtime.pause',{paused:false})).error.kind,'conflict');assert.equal((await mutate('agent.configure',{enabled:true})).error.kind,'conflict');assert.equal((await mutate('tasks.create',{chatId:syntheticChats[0].chatId,title:'New during cleanup',instruction:'Must not start.',dueAtMs:null,completionCriteria:'No execution.'})).error.kind,'conflict');assert.equal(h.models.length,before);assert.equal(h.effects.sends,1);
  release.resolve();await cleanup;await addition;assert.equal(h.service.maintenance,false);assert.equal(h.service.paused,true);assert.equal(h.effects.sends,1);
 });
});
test('accepted event with definitely unstarted invitation recovers the same substep under current delegation without creating twice',async t=>{
 const chatId=syntheticChats[1].chatId,h=await harness(t,chatId),original=h.agentAdapter.createEvent;let stopOnce=true;
 h.agentAdapter.createEvent=async args=>{const receipt=await original(args);if(stopOnce){stopOnce=false;await h.call('runtime.pause',{paused:true});}return receipt;};
 const start=new Date(h.now()+3600000).toISOString(),end=new Date(h.now()+5400000).toISOString();h.queue.push(tool('calendar_create',{calendarId:CAL,summary:'Fixture recovery review',startTime:start,endTime:end,timeZone:'Asia/Shanghai',attendeeIds:['ou_fixture_peer']}),tool('messages_reply',{chatId,text:'The recovered meeting and invitation were verified.',parentMessageId:'om_fixture_partial_calendar',sourceDocumentIds:[]}),final('Meeting verified.'));
 await h.add('om_fixture_partial_calendar','Arrange the exact permitted meeting.');const task=h.service.snapshot().agent.tasks[0];assert.equal(task.status,'unknown');assert.equal(h.effects.creates,1);assert.equal(h.effects.invites,0);assert.equal(h.service.db.prepare('SELECT invite_status FROM agent_calendar_operations').get().invite_status,'not_started');
 await h.call('runtime.pause',{paused:false});await h.service.agent.settle();await h.call('tasks.control',{taskId:task.taskId,action:'resume'});await h.service.agent.settle();
 assert.equal(h.effects.creates,1);assert.equal(h.effects.invites,1);assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');assert.equal(h.service.snapshot().agent.policies[0].usage.writes,3);
});
test('product task, list and policy usage views mark missing and failed model usage as unknown without fabricating consumed tokens',async t=>{
 for(const mode of ['missing_usage','failed_request'])await t.test(mode,async t=>{
  const h=await harness(t);const original=h.service.agent.model.complete;h.service.agent.model.complete=async r=>{if(mode==='failed_request')return{callId:r.callId,ok:false,error:{kind:'network',message:'Fixture request interrupted'}};const reply=await original(r);reply.usage={};return reply;};
  h.queue.push(tool('tasks_wait',{reason:'Waiting for more information.',dueAtMs:null}));await h.add('om_fixture_usage','Handle the fixture request.');const s=h.service.snapshot(),task=s.agent.tasks[0];assert.ok(task.usage.unknownTokenReservations>0);assert.equal(task.usage.tokens,0);assert.ok(s.agent.policies[0].usage.unknownTokenReservations>0);assert.ok((await h.call('tasks.get',{taskId:task.taskId})).usage.unknownTokenReservations>0);assert.ok((await h.call('tasks.list',{})).tasks[0].usage.unknownTokenReservations>0);
 });
});
test('switching API and local Codex uses native readiness and requires renewed policy binding before the same production task path can run',async t=>{
 const h=await harness(t),fingerprint='b'.repeat(64);
 const native=async model=>h.service.handle({requestId:randomUUID(),method:'native.modelChanged',params:{model}},{internal:true});
 const codex={fingerprint,protocol:'codex-app-server',ready:false,hardOutputTokenLimit:false,requiresReportedUsage:true};
 assert.equal((await native({...codex,keyConfigured:true})).ok,false);
 assert.equal((await native({...codex,endpoint:'https://fixture.invalid'})).ok,false);
 assert.equal((await native(codex)).ok,true);assert.equal(h.service.snapshot().autonomousEnabled,false);assert.equal(h.service.snapshot().writesEnabled,false);
 assert.equal((await native({...codex,ready:true})).ok,true);assert.equal(h.service.snapshot().autonomousEnabled,false);
 const policy=h.service.snapshot().agent.policies[0],params=Object.fromEntries(['chatId','enabled','expiresAtMs','readGrantId','modelConsent','actions','documentIds','documentSources','disclosureDocumentIds','calendarId','attendeeIds','budget'].map(key=>[key,policy[key]]));
 await h.call('agent.policy.save',params);await h.call('agent.configure',{enabled:true});assert.equal(h.service.snapshot().autonomousEnabled,true);
 h.queue.push(tool('tasks_wait',{reason:'Waiting for the requested fixture information.',dueAtMs:null}));await h.add('om_fixture_codex_route','Please follow the permitted fixture task.');
 assert.equal(h.models.length,1);assert.equal(h.models[0].modelFingerprint,fingerprint);assert.equal(h.service.snapshot().agent.tasks[0].status,'waiting_information');assert.equal(h.effects.sends,0);assert.equal('executablePath' in h.models[0],false);
 const consumed=h.service.snapshot().agent.policies[0].usage.modelCalls;assert.equal(consumed,1);
 assert.equal((await native({fingerprint:'c'.repeat(64),protocol:'openai-chat-completions',ready:true,hardOutputTokenLimit:true,requiresReportedUsage:false})).ok,true);
 assert.equal(h.service.snapshot().autonomousEnabled,false);assert.equal(h.service.snapshot().agent.policies[0].usage.modelCalls,consumed);
});
