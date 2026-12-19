import { legacyGrant, legacyPolicy } from '../../phase2/legacy-defaults.mjs';
import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync,mkdtempSync,rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { ClientService } from '../../../src/client/service.mjs';
import { deferred,fixtureAdapter,ok,syntheticChats,syntheticMessage,syntheticScopes } from '../../phase2/fixtures.mjs';
const DOC='doc_fixture000',SOURCE='https://fixture.feishu.cn/docx/'+DOC,CAL='fixture@group.calendar.feishu.cn';
const tool=(name,args)=>({role:'assistant',content:null,toolCalls:[{id:'call-'+randomUUID(),name,arguments:args}]});
const final=content=>({role:'assistant',content});
async function harness(t,chatId=syntheticChats[0].chatId,{defaults=false}={}){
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
 await connect();await call('chats.discover',{chatType:chatId===syntheticChats[1].chatId?'group':'p2p'});
 if(!defaults){await call('chats.update',{chatId,selected:true,paused:false,marker:false,actions:{read_context:true,search_documents:false,reply:false,create_tasks:false},decision:'allowed',expiresAtMs:clock+3600000});await call('runtime.pause',{paused:false});
 await call('reading.grant',{chatIds:[chatId],earliestReadSec:Math.floor(clock/1000)-60,expiresAtMs:clock+3500000,maxWindowsPerChat:20,maxMessagesPerWindow:30,maxRequestsPerWindow:3,minIntervalMs:1000});const grant=service.grants()[0];await call('reading.run',{grantId:grant.grantId,chatId});
 await call('agent.policy.save',{chatId,enabled:true,expiresAtMs:clock+3000000,readGrantId:grant.grantId,modelConsent:true,actions:['reply','search_documents','create_tasks','follow_up','calendar_read','calendar_create','calendar_invite'],documentIds:[DOC],documentSources:{[DOC]:SOURCE},disclosureDocumentIds:[DOC],calendarId:CAL,attendeeIds:['ou_fixture_peer']});
 await call('agent.configure',{enabled:true});await service.agent.settle();}
 const tick=async()=>{service.agent.kick();await service.agent.settle();};
 const add=async(id,text)=>{clock+=2000;fixture.state.records.push({...syntheticMessage({id,chatId,atMs:clock-500,text}),mentionOpenIds:['ou_fixture_owner']});await tick();};
 return{get service(){return service;},call,connect,queue,models,effects,fixture,agentAdapter,add,tick,now:()=>clock,advance:ms=>{clock+=ms;},reopen:async()=>{await service.shutdown();service=new ClientService(options);}};
}
test('excluding a chat freezes pending work and revokes policy and read access even when re-included', async t => {
 const h=await harness(t),chatId=syntheticChats[0].chatId;
 h.queue.push(tool('tasks_wait',{reason:'Waiting for confirmation.',dueAtMs:null}));
 await h.add('om_fixture_before_exclusion','Follow up on this request.');
 assert.equal(h.service.snapshot().agent.tasks.length,1);
 const before=h.service.chats().find(c=>c.chatId===chatId);
 const update=selected=>h.call('chats.update',{chatId,selected,paused:false,marker:false,actions:{},decision:selected?'allowed':'denied',expiresAtMs:null});
 assert.equal(before.selected,true);
 await update(false);await h.tick();
 const stopped=h.service.snapshot();
 assert.equal(stopped.agent.tasks[0].status,'paused');
 assert.equal(stopped.agent.policies[0].revoked,true);
 assert.equal(stopped.readGrants[0].decision,'revoked');
 const reads=h.fixture.state.reads.length,calls=h.models.length;
 await h.add('om_fixture_excluded','Should not be fetched.');
 await update(true);await h.add('om_fixture_reincluded','Should still not be fetched.');
 assert.equal(h.fixture.state.reads.length,reads);assert.equal(h.models.length,calls);assert.equal(h.effects.sends,0);
 assert.equal(h.service.snapshot().agent.tasks[0].status,'paused');
 assert.equal(h.service.snapshot().autonomousEnabled,false);
});

test('actual ClientService polling -> durable agent -> source-bound delegated SendService readback works in private and ordinary group paths',async t=>{
 for(const chatId of [syntheticChats[0].chatId,syntheticChats[1].chatId])await t.test(chatId===syntheticChats[0].chatId?'private fixture':'ordinary group fixture',async t=>{
  const h=await harness(t,chatId);assert.equal(h.service.snapshot().data.taskCount,0);h.queue.push(tool('documents_search',{query:'retention',documentIds:[DOC]}),tool('documents_read',{documentId:DOC}),tool('messages_reply',{chatId,text:'30 days. '+SOURCE,parentMessageId:'om_fixture_question',sourceDocumentIds:[DOC]}),final('Answered from source.'));
  await h.add('om_fixture_question','What is the retention period?');await confirmSend(h);const snapshot=h.service.snapshot();assert.equal(snapshot.agent.tasks[0].status,'completed');assert.equal(snapshot.data.taskCount,1);assert.equal(h.effects.sends,1);assert.equal(h.effects.documents,2);assert.equal(h.service.store().listOperations()[0].status,'verified');assert.equal(h.models.length,4);assert.ok(h.models[2].messages.some(x=>x.role==='tool'&&x.content.includes('30 days')));
  h.advance(2000);await h.tick();assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().data.taskCount,1);assert.equal(h.service.store().listMessages(chatId).find(m=>m.messageId==='om_fixture_write_1').source,'agent_echo');
 });
});
test('client-created commitment waits, follows up once, completes from later delivery and survives restart without automatic identity or replay',async t=>{
 const h=await harness(t);h.queue.push(tool('tasks_wait',{reason:'Waiting for the agreed report.',dueAtMs:h.now()+60000}));await h.call('tasks.create',{chatId:syntheticChats[0].chatId,title:'Deliver fixture report',instruction:'I will deliver the report. Follow up within the selected conversation if needed.',dueAtMs:null,completionCriteria:'Actual delivery or owner confirmation.'});await h.service.agent.settle();const id=h.service.snapshot().agent.tasks[0].taskId;
 h.advance(60001);h.queue.push(tool('messages_reply',{chatId:syntheticChats[0].chatId,text:'Please confirm the report delivery.',parentMessageId:null,sourceDocumentIds:[]}),tool('tasks_wait',{reason:'Awaiting actual delivery.',dueAtMs:null}));await h.tick();await confirmSend(h);assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().agent.tasks[0].status,'waiting_information');
 h.queue.push(tool('tasks_update',{taskId:id,title:'Deliver fixture report',dueAtMs:null,completionCriteria:'Report delivered.',status:'completed',completionMessageIds:['om_fixture_delivery']}));await h.add('om_fixture_delivery','The report has been delivered and checked.');assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');
 const identities=h.fixture.state.identifyCalls,models=h.models.length;await h.reopen();assert.equal(h.fixture.state.identifyCalls,identities);assert.equal(h.models.length,models);assert.equal(h.service.snapshot().agent.tasks[0].taskId,id);assert.equal(h.effects.sends,1);
});
test('same production client coordinates across turns, verifies event before invitation and reports exact calendar outcome once',async t=>{
 const chatId=syntheticChats[1].chatId,h=await harness(t,chatId);h.queue.push(tool('tasks_wait',{reason:'Confirm time and the permitted attendee.',dueAtMs:null}));await h.add('om_fixture_meeting','Please arrange the permitted review meeting.');const id=h.service.snapshot().agent.tasks[0].taskId;
 const start=new Date(h.now()+3600000).toISOString(),end=new Date(h.now()+5400000).toISOString();h.queue.push(tool('calendar_free_busy',{calendarId:CAL,startTime:start,endTime:end,timeZone:'Asia/Shanghai'}),tool('calendar_create',{calendarId:CAL,summary:'Fixture review',startTime:start,endTime:end,timeZone:'Asia/Shanghai',attendeeIds:['ou_fixture_peer']}),tool('messages_reply',{chatId,text:'The meeting and invitation are verified; participant acceptance is pending.',parentMessageId:'om_fixture_confirm',sourceDocumentIds:[]}),final('Verified meeting.'));
 await h.add('om_fixture_confirm','Confirmed the specified time and participant.');await confirmSend(h);assert.equal(h.service.snapshot().agent.tasks[0].taskId,id);assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');assert.deepEqual(h.effects,{sends:1,creates:1,invites:1,documents:0});assert.equal(h.service.db.prepare('SELECT event_status,invite_status FROM agent_calendar_operations').get().event_status,'verified');
 h.advance(2000);await h.tick();assert.equal(h.effects.creates,1);assert.equal(h.effects.invites,1);
});
test('product deletion removes task, model, tool and memory copies while preserving event and message tombstones',async t=>{
 const h=await harness(t);await h.call('memory.save',{chatId:syntheticChats[0].chatId,text:'Synthetic preference retained only for this task.',kind:'owner_preference',expiresAtMs:null,allowedChatIds:[syntheticChats[0].chatId]});await h.service.agent.settle();h.queue.push(tool('tasks_wait',{reason:'Wait for necessary detail.',dueAtMs:null}));await h.add('om_fixture_delete','Synthetic private task text.');assert.equal(h.service.snapshot().data.taskCount,1);
 await h.call('data.deleteBodies');const s=h.service.snapshot();assert.equal(s.data.memoryCount,0);assert.equal(s.agent.tasks[0].bodyDeleted,true);assert.equal(s.agent.tasks[0].instruction,'');assert.equal(h.service.db.prepare('SELECT count(*) n FROM agent_contexts').get().n,0);h.advance(2000);await h.tick();assert.equal(h.service.snapshot().data.taskCount,1);assert.equal(h.effects.sends,0);
});
test('cleanup holds a backend maintenance barrier until a real in-flight tool settles',async t=>{
 for(const [method,params]of [['data.deleteBodies',{}],['data.clearConfiguration',{confirm:'CLEAR_LOCAL_CONFIGURATION'}],['data.eraseAll',{confirm:'ERASE_ALL_LOCAL_DATA'}]])await t.test(method,async t=>{
  const h=await harness(t),entered=deferred(),release=deferred();const original=h.service.adapter.getMessage;h.service.adapter.getMessage=async p=>{entered.resolve();await release.promise;return original(p);};
  h.queue.push(tool('messages_reply',{chatId:syntheticChats[0].chatId,text:'Fixture send exactly once before cleanup.',parentMessageId:null,sourceDocumentIds:[]}));await h.add('om_fixture_cleanup','Please reply once.');const addition=confirmSend(h);await entered.promise;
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
 await h.call('runtime.pause',{paused:false});await h.service.agent.settle();await h.call('tasks.control',{taskId:task.taskId,action:'resume'});await h.service.agent.settle();await confirmSend(h);
 assert.equal(h.effects.creates,1);assert.equal(h.effects.invites,1);assert.equal(h.effects.sends,1);assert.equal(h.service.snapshot().agent.tasks[0].status,'completed');assert.equal(h.service.snapshot().agent.policies[0].usage.writes,3);
});
test('product task, list and policy usage views mark missing and failed model usage as unknown without fabricating consumed tokens',async t=>{
 for(const mode of ['missing_usage','failed_request'])await t.test(mode,async t=>{
  const h=await harness(t);const original=h.service.agent.model.complete;h.service.agent.model.complete=async r=>{if(mode==='failed_request')return{callId:r.callId,ok:false,error:{kind:'network',message:'Fixture request interrupted'}};const reply=await original(r);reply.usage={};return reply;};
  h.queue.push(tool('tasks_wait',{reason:'Waiting for more information.',dueAtMs:null}));await h.add('om_fixture_usage','Handle the fixture request.');const s=h.service.snapshot(),task=s.agent.tasks[0];assert.ok(task.usage.unreportedModelCalls===1);assert.equal(task.usage.tokens,0);assert.ok(s.agent.policies[0].usage.unreportedModelCalls===1);assert.ok((await h.call('tasks.get',{taskId:task.taskId})).usage.unreportedModelCalls===1);assert.ok((await h.call('tasks.list',{})).tasks[0].usage.unreportedModelCalls===1);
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
 const policy=h.service.snapshot().agent.policies[0],params=Object.fromEntries(['chatId','enabled','expiresAtMs','readGrantId','modelConsent','actions','documentIds','documentSources','disclosureDocumentIds','calendarId','attendeeIds'].map(key=>[key,policy[key]]));
 await h.call('agent.policy.save',params);await h.call('agent.configure',{enabled:true});assert.equal(h.service.snapshot().autonomousEnabled,true);
 h.queue.push(tool('tasks_wait',{reason:'Waiting for the requested fixture information.',dueAtMs:null}));await h.add('om_fixture_codex_route','Please follow the permitted fixture task.');
 assert.equal(h.models.length,1);assert.equal(h.models[0].modelFingerprint,fingerprint);assert.equal(h.service.snapshot().agent.tasks[0].status,'waiting_information');assert.equal(h.effects.sends,0);assert.equal('executablePath' in h.models[0],false);
 const consumed=h.service.snapshot().agent.policies[0].usage.modelCalls;assert.equal(consumed,1);
 assert.equal((await native({fingerprint:'c'.repeat(64),protocol:'openai-chat-completions',ready:true,hardOutputTokenLimit:true,requiresReportedUsage:false})).ok,true);
 assert.equal(h.service.snapshot().autonomousEnabled,false);assert.equal(h.service.snapshot().agent.policies[0].usage.modelCalls,consumed);
});

async function defaultHarness(t) {
 const h=await harness(t,syntheticChats[0].chatId,{defaults:true});
 const read={scope:'global',chatIds:[],earliestReadSec:Math.floor(h.now()/1000)-60,expiresAtMs:h.now()+3600000,maxWindowsPerChat:10,maxMessagesPerWindow:20,maxRequestsPerWindow:3,minIntervalMs:1000};
 legacyGrant(h.service,read);
 const grant=h.service.grants()[0];
 const policy={enabled:true,modelConsent:true,readGrantId:grant.grantId,expiresAtMs:h.now()+3000000,actions:['reply'],documentIds:[],documentSources:{},disclosureDocumentIds:[],calendarId:null,attendeeIds:[]};
 legacyPolicy(h.service,policy);
 const lookup=id=>h.service.snapshot().agent.policies.find(p=>p.chatId===id);
 const change=(chatId,mode='inherit',selected=true)=>h.call('chats.update',{chatId,selected,decision:selected?'allowed':'denied',readMode:mode,actions:{},paused:false,marker:false,expiresAtMs:null});
 const attempt=(method,params)=>h.service.handle({requestId:randomUUID(),expectedRevision:h.service.revision,method,params});
 return {h,read,policy,lookup,change,attempt};
}

test('inherited policy runs synthetic reads and model, exclusion stops work, restoring defaults preserves spend',async t=>{
 const {h,read,policy,lookup,change}=await defaultHarness(t),person=syntheticChats[0].chatId,group=syntheticChats[1].chatId;
 assert.equal(lookup(person).inherited,true);
 assert.equal(h.service.snapshot().agent.policies.length,1);
 assert.equal(h.fixture.state.reads.length,0);assert.equal(h.models.length,0);
 await h.call('runtime.pause',{paused:false});await h.call('agent.configure',{enabled:true});await h.tick();
 assert.equal(h.fixture.state.reads.length,1);
 h.queue.push(tool('messages_reply',{chatId:person,parentMessageId:'om_inherited',text:'Synthetic inherited reply.',sourceDocumentIds:[]}),final('Finished'));
 await h.add('om_inherited','new peer message');await confirmSend(h);
 assert.ok(h.models.length);assert.equal(h.effects.sends,1);
 await h.call('agent.configure',{enabled:false});
 const before=lookup(person);
 await h.call('chats.discover',{chatType:'group'});
 assert.equal(lookup(group).inherited,true);
 assert.notEqual(lookup(group).policyId,before.policyId);
 assert.equal(lookup(group).usage.writes,0);
 assert.equal(lookup(person).version,before.version);
 await change(person,'inherit',false);
 assert.equal(lookup(person).revoked,true);
 legacyPolicy(h.service,{...policy,actions:['create_tasks']});
 assert.equal(lookup(person).revoked,true);
 assert.deepEqual(lookup(group).actions,['create_tasks']);
 await change(person);
 assert.equal(lookup(person).revoked,false);
 assert.equal(lookup(person).policyId,before.policyId);
 assert.deepEqual(lookup(person).actions,['create_tasks']);
 assert.equal(lookup(person).usage.writes,1);
 await h.call('reading.grant',{...read,scope:'chat',chatIds:[person],maxWindowsPerChat:3});
 assert.equal(lookup(person).readGrantId,h.service.grants()[0].grantId);
 assert.equal(lookup(group).readGrantId,policy.readGrantId);
 await change(person,'off');
 assert.equal(lookup(person).readBlocked,true);
 await h.call('agent.configure',{enabled:true});await h.tick();
 const reads=h.fixture.state.reads.length,models=h.models.length;
 await h.add('om_blocked_inheritance','No disclosure.');
 assert.ok(h.fixture.state.reads.slice(reads).every(r=>r.chatId===group));
 assert.equal(h.models.length,models);
 await h.call('agent.configure',{enabled:false});
 await h.reopen();await h.connect();
 assert.equal(lookup(person).readBlocked,true);
 await change(person);
 assert.equal(lookup(person).readGrantId,policy.readGrantId);
 assert.equal(lookup(person).readBlocked,false);
 assert.equal(lookup(person).usage.writes,1);
});

test('policy overrides, individual disable and takeover survive edits until reset, revoking the template leaves custom policy intact',async t=>{
 const {h,read,policy,lookup,attempt}=await defaultHarness(t),person=syntheticChats[0].chatId,group=syntheticChats[1].chatId;
 await h.call('chats.discover',{chatType:'group'});
 await h.call('agent.policy.save',{...policy,chatId:person,actions:['create_tasks']});
 await h.call('agent.takeover',{chatId:group,takenOver:true});
 const separate=lookup(person);
 legacyPolicy(h.service,{...policy,actions:['follow_up']});
 assert.deepEqual(lookup(person),separate);
 assert.equal(lookup(group).takenOver,true);assert.deepEqual(lookup(group).actions,['follow_up']);
 await h.call('agent.policy.revoke',{policyId:lookup(group).policyId});
 legacyPolicy(h.service,policy);assert.equal(lookup(group).revoked,true);
 await h.call('agent.policy.inherit',{chatId:group});
 assert.equal(lookup(group).revoked,false);assert.equal(lookup(group).takenOver,true);
 legacyGrant(h.service,{...read,maxWindowsPerChat:7});
 const next=h.service.grants()[0];
 assert.equal(lookup(group).readGrantId,next.grantId);assert.equal(lookup(person).readGrantId,next.grantId);
 assert.deepEqual(lookup(person).actions,['create_tasks']);
 const global=h.service.snapshot().agent.defaultPolicy;
 await h.call('agent.policy.revoke',{policyId:global.policyId});
 assert.equal(lookup(group).revoked,true);assert.equal(lookup(person).revoked,false);
 assert.equal(h.service.snapshot().agent.defaultPolicy,null);
 await h.call('agent.policy.inherit',{chatId:person});
 assert.equal(lookup(person).revoked,true);
 legacyPolicy(h.service,{...policy,readGrantId:next.grantId});
 assert.deepEqual(lookup(person).actions,['reply']);
 for(const bad of [{...policy},{...policy,chatId:person},{...policy,readGrantId:next.grantId,actions:['admin']}])assert.equal((await attempt('agent.policy.default',bad)).ok,false);
 await h.call('reading.revoke',{grantId:next.grantId});
 assert.ok(h.service.snapshot().agent.policies.every(p=>p.readBlocked));
 await h.call('runtime.pause',{paused:false});await h.call('agent.configure',{enabled:true});await h.tick();
 assert.equal(h.fixture.state.reads.length,0);assert.equal(h.models.length,0);
});

test('700 inherited policies keep distinct usage ledgers and one resource list, including after restart and model changes',async t=>{
 const {h,policy}=await defaultHarness(t);
 h.service.adapter.listChats=async()=>ok({items:Array.from({length:699},(_,i)=>({...syntheticChats[1],chatId:'oc_team_'+i})),hasMore:false});
 await h.call('chats.discover',{chatType:'group'});
 const documents=Array.from({length:10},(_,i)=>'doc_'+i+'_'+ 'a'.repeat(140));
 const documentSources=Object.fromEntries(documents.map(d=>[d,'https://fixture.feishu.cn/docx/'+d]));
 const attendeeIds=Array.from({length:20},(_,i)=>'ou_'+i+'_'+ 'p'.repeat(140));
 legacyPolicy(h.service,{...policy,documentIds:documents,documentSources,disclosureDocumentIds:documents,
   calendarId:CAL,attendeeIds,actions:['calendar_read','search_documents']});
 const s=h.service.snapshot(),wire=JSON.stringify(s);
 assert.equal(s.agent.policies.length,700);
 assert.equal(new Set(s.agent.policies.map(p=>p.policyId)).size,700);
 assert.equal(wire.split(documentSources[documents[0]]).length,2);
 assert.equal(wire.split(attendeeIds[0]).length,2);
 assert.ok(Buffer.byteLength(wire)<2*1024*1024);
 await h.reopen();await h.connect();
 const p=h.service.agent.storage.policy(h.service.activeKey,'oc_team_692');
 assert.deepEqual(p.documentSources,documentSources);assert.deepEqual(p.attendeeIds,attendeeIds);
 assert.equal(p.modelFingerprint,'a'.repeat(64));
 const changed=await h.service.handle({requestId:randomUUID(),method:'native.modelChanged',params:{model:{keyConfigured:true,fingerprint:'b'.repeat(64)}}},{internal:true});
 assert.equal(changed.ok,true);
 await h.call('runtime.pause',{paused:false});await h.call('agent.configure',{enabled:true});await h.tick();
 assert.equal(h.service.snapshot().autonomousEnabled,false);
 assert.equal(h.fixture.state.reads.length,0);assert.equal(h.models.length,0);
});

async function confirmSend(h){
 const pending=h.service.snapshot().agent.approvals.filter(a=>a.toolName==='messages_reply'&&a.status==='pending');
 assert.equal(pending.length,1);assert.equal(h.effects.sends,0);
 await h.call('approvals.decide',{approvalId:pending[0].approvalId,decision:'approve'});
 await h.service.agent.settle();
}

async function inboxHarness(t, index = 0) {
 const chatId=syntheticChats[index].chatId;
 const h=await harness(t,chatId,{defaults:true});
 await h.call('reading.inbox',{confirm:true,drafts:false,modelFingerprint:null});
 const grant=h.service.globalRead();
 await h.call('agent.drafts',{confirm:true,grantId:grant.grantId,modelFingerprint:h.service.modelMetadata.fingerprint});
 await h.call('runtime.pause',{paused:false});await h.service.settle();
 const receive=async(id,mention=true)=>{
  h.advance(31000);
  h.fixture.state.records.push({...syntheticMessage({id,chatId,atMs:h.now()-1000,text:'请问今天下午是否方便？'}),mentionOpenIds:mention?['ou_fixture_owner']:[]});
  // Each window reads one chat. Let both the group and direct chat take a turn.
  await h.service.inbox.run();await h.service.settle();
  h.advance(2100);await h.service.inbox.run();await h.service.settle();
  assert.ok(h.service.store().listMessages(chatId).some(m=>m.messageId===id));
 };
 const save=(scope,delivery)=>h.call('agent.replies',{scope,delivery});
 return {h,receive,save,chatId,grant};
}
test('auto dispatch is opt-in, bound to a new message and a current account, and never sweeps existing drafts', async t=>{
 const {h,receive,save,chatId,grant}=await inboxHarness(t);
 const pending=()=>h.service.snapshot().agent.approvals.filter(a=>a.status==='pending');
 assert.deepEqual(h.service.snapshot().agent.replySettings,{scope:'both',delivery:'review'});
 h.queue.push(final('请把议程发一下。'));
 await receive('om_original');
 assert.equal(pending().length,1);assert.equal(h.effects.sends,0);
 const old=pending()[0];
 await save('direct','auto');await h.tick();
 assert.equal(h.effects.sends,0);assert.equal(pending()[0].approvalId,old.approvalId);
 assert.deepEqual(h.service.globalRead(),grant);
 h.queue.push(final('可以先把议程发给我。'));
 await receive('om_auto');
 assert.equal(h.effects.sends,1,JSON.stringify(h.service.snapshot().agent.tasks));
 assert.equal(pending().length,0);
 const sent=h.fixture.state.records.find(m=>m.messageId==='om_fixture_write_1');
 assert.equal(sent.chatId,chatId);assert.equal(sent.parentId,'om_auto');
 assert.equal(h.service.snapshot().agent.tasks.find(t=>t.businessKey.startsWith('inbox:')).status,'completed');
 await h.tick();assert.equal(h.effects.sends,1);
 await h.call('agent.configure',{enabled:false});
 await save('both','review');assert.equal(h.service.snapshot().agent.enabled,false);
 await h.reopen();await h.connect();
 assert.deepEqual(h.service.snapshot().agent.replySettings,{scope:'both',delivery:'review'});
 assert.equal(h.effects.sends,1);
});
test('reply scope filters generation, cancels stale drafts and still requires an explicit group mention after restart',async t=>{
 const {h,receive,save}=await inboxHarness(t,1);
 await save('direct','auto');
 await receive('om_group_excluded');
 assert.equal(h.models.length,0);assert.equal(h.effects.sends,0);
 assert.ok(h.service.store().listMessages(syntheticChats[1].chatId).some(m=>m.messageId==='om_group_excluded'));
 await save('mentioned','review');
 h.queue.push(final('好，发我看看。'));await receive('om_group_review');
 const approval=h.service.snapshot().agent.approvals.find(a=>a.status==='pending');
 assert.ok(approval);
 await save('direct','review');
 const result=await h.service.handle({requestId:randomUUID(),expectedRevision:h.service.revision,method:'approvals.decide',params:{approvalId:approval.approvalId,decision:'approve'}});
 assert.equal(result.ok,false);
 await save('mentioned','auto');
 await h.reopen();await h.connect();
 assert.deepEqual(h.service.snapshot().agent.replySettings,{scope:'mentioned',delivery:'auto'});
 await receive('om_group_not_addressed',false);assert.equal(h.models.length,1);
 h.queue.push(final('请发议程。'));await receive('om_group_addressed');
 assert.equal(h.effects.sends,1);assert.equal(h.models.length,2);
 assert.equal(h.fixture.state.records.find(m=>m.messageId==='om_fixture_write_1').parentId,'om_group_addressed');
});
test('changing back to review during parent verification prevents the delegated send',async t=>{
 const {h,receive,save}=await inboxHarness(t);
 await save('both','auto');
 const get=h.service.adapter.getMessage;
 let checked=false;
 h.service.adapter.getMessage=async args=>{
  if(!checked){checked=true;await save('both','review');}
  return get(args);
 };
 h.queue.push(final('请把议程发给我。'));await receive('om_race');
 assert.ok(checked);assert.equal(h.effects.sends,0);
 await save('both','auto');await h.tick();
 assert.equal(h.effects.sends,0,'a re-enabled rule cannot reuse the previous authorization');
});
test('reply rule rejects unsupported actions, mismatched models and disabled grants without starting any work',async t=>{
 const h=await harness(t,syntheticChats[0].chatId,{defaults:true});
 const invalid=async(method,params)=>assert.equal((await h.service.handle({method,params,expectedRevision:h.service.revision,requestId:randomUUID()})).ok,false);
 await h.call('reading.inbox',{confirm:true,drafts:false,modelFingerprint:null});
 const g=h.service.globalRead(),bind={confirm:true,grantId:g.grantId,modelFingerprint:h.service.modelMetadata.fingerprint};
 for(const p of [{scope:'group',delivery:'auto'},{scope:'direct',delivery:'other'},{scope:'both',delivery:'auto',enabled:true}])await invalid('agent.replies',p);
 await invalid('agent.drafts',{...bind,modelFingerprint:'b'.repeat(64)});
 await invalid('agent.drafts',{...bind,confirm:false});
 await h.call('reading.revoke',{grantId:g.grantId});await invalid('agent.drafts',bind);
 assert.equal(h.service.snapshot().agent.enabled,false);assert.equal(h.effects.sends,0);assert.equal(h.models.length,0);
});

test('auto delivery skips closed turns and never dispatches a conflicting or malformed reply decision',async t=>{
 const {h,receive,save,chatId}=await inboxHarness(t);
 await save('direct','auto');
 h.queue.push(final('```json\n{"skip":true}\n```'));
 await receive('om_skipped');
 const inbox=()=>h.service.snapshot().agent.tasks.filter(x=>x.businessKey.startsWith('inbox:'));
 assert.equal(inbox()[0].reason,'无需回复');
 const reply=id=>tool('messages_reply',{chatId,text:'一条矛盾的回复',parentMessageId:id,sourceDocumentIds:[]});
 const invalid=[
  final('{"skip":true,"decision":"仍需确认？"}'),
  final('{"skip":false}'),
  final('{"skip":true'),
  {...reply('om_bad_choice_3'),content:'{"skip":true}'},
  tool('messages_reply',{chatId,text:'{"skip":true}',parentMessageId:'om_bad_choice_4',sourceDocumentIds:[]}),
 ];
 for(const [i,message] of invalid.entries()){
  h.queue.push(message);await receive('om_bad_choice_'+i);
  const blocked=inbox().find(task=>task.status==='waiting_owner');
  assert.match(blocked?.reason??'',/未明确是否需要回复/);
  assert.equal(h.effects.sends,0);
  assert.equal(h.service.snapshot().agent.approvals.filter(a=>a.status==='pending').length,0);
 }
});
