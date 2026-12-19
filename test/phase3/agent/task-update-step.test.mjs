import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const CHAT='oc_step_fixture',PEER='om_step_delivery',OTHER_PEER='om_step_checked';
const NOW=1795400000000,UPDATE='fixture_self_update';
const tool=(name,args,id='fixture_'+name)=>({role:'assistant',content:null,toolCalls:[{id,name,arguments:args}]});
const updateArgs=taskId=>({taskId,title:'Synthetic delivery',dueAtMs:null,completionCriteria:'Actual peer acknowledgement.',status:'completed',completionMessageIds:[PEER]});
async function harness(t) {
 let clock=NOW;const db=new DatabaseSync(':memory:');
 const state={queue:[],requests:[],writes:[],reads:0,bindings:0,contexts:0};
 const context={accountKey:'a'.repeat(64),verified:true,paused:false,sleeping:false,epoch:0,chats:[{chatId:CHAT,selectable:true,selected:true,paused:false,marker:false,permissionRevision:1,decision:'allowed',expiresAtMs:NOW+3600000,actions:{read_context:true}}],model:{fingerprint:'f'.repeat(64),protocol:'codex-app-server',ready:true,hardOutputTokenLimit:false,requiresReportedUsage:true}};
 const messages=[];const grant={grantId:'fixture_step_grant',chatIds:[CHAT],decision:'allowed',expiresAtMs:NOW+3600000,earliestReadSec:NOW/1000-300,maxWindowsPerChat:1,minIntervalMs:1000,usage:[{chatId:CHAT,windowsUsed:1,requestsUsed:1,lastStartedAtMs:NOW}]};
 const host={context:()=>{state.contexts++;return context;},listMessages:()=>structuredClone(messages),readGrants:()=>[grant],readWindow:async()=>{state.reads++;assert.fail('No read window remains');},assertBinding:async()=>{state.bindings++;},tools:{messages_reply:async(args,ctx)=>{ctx.assertAuthorized();state.writes.push(args);return{ok:true,status:'verified',data:{platformMessageId:'om_step_sent'}};}}};
 const model={complete:async request=>{state.requests.push(structuredClone(request));const next=state.queue.shift();assert.ok(next,'A synthetic model response must be supplied');return{callId:request.callId,ok:true,modelFingerprint:request.modelFingerprint,message:typeof next==='function'?next(request):next,usage:{promptTokens:120,completionTokens:30,totalTokens:150}};}};
 let agent=new AgentRuntime({db,host,model,now:()=>clock});
 t.after(async()=>{await agent.close();db.close();});
 const policy={chatId:CHAT,enabled:true,expiresAtMs:NOW+3500000,readGrantId:grant.grantId,modelConsent:true,actions:['create_tasks','follow_up','reply'],documentIds:[],documentSources:{},disclosureDocumentIds:[],calendarId:null,attendeeIds:[],budget:{...DEFAULT_BUDGET,maxTokens:20000}};
 await agent.handle('agent.policy.save',policy);await agent.settle();
 return{db,state,messages,context,get agent(){return agent;},now:()=>clock,advance:ms=>{clock+=ms;},
  create:async()=>{await agent.handle('tasks.create',{chatId:CHAT,title:'Synthetic delivery',instruction:'Wait for an actual peer acknowledgement.',dueAtMs:null,completionCriteria:'Actual peer acknowledgement.'});await agent.settle();return agent.snapshot().tasks[0];},
  enable:async()=>{await agent.handle('agent.configure',{enabled:true});await agent.settle();},
  peer:async()=>{messages.push({messageId:PEER,chatId:CHAT,createTimeMs:clock,firstSeenMs:clock,msgType:'text',text:'Synthetic delivery acknowledged.',source:'peer',eligibleForReply:true,baseline:false});agent.kick();await agent.settle();},
  reopen:async()=>{await agent.close();agent=new AgentRuntime({db,host,model,now:()=>clock});},
 };
}

test('self tasks_update completes its own timeline step with peer evidence and never reopens or replays',async t=>{
 const h=await harness(t);h.state.queue.push(tool('tasks_wait',{reason:'Awaiting the real peer.',dueAtMs:null}));const created=await h.create();await h.enable();
 h.state.queue.push(request=>tool('tasks_update',updateArgs(request.taskId),UPDATE));await h.peer();
 let task=h.agent.storage.task(created.taskId);assert.equal(task.status,'completed');assert.deepEqual(task.result.evidence.messageIds,[PEER]);
 const step=task.steps.find(s=>s.stepId===UPDATE);assert.equal(step.status,'completed');assert.equal(step.completedAtMs,h.now());assert.match(step.result.summary,/已更新本机任务/);assert.deepEqual(step.result.evidence.messageIds,[PEER]);assert.ok(task.steps.every(s=>s.status!=='running'));
 assert.deepEqual(task.pendingCalls,[]);const receipts=h.agent.storage.context(task.taskId).filter(m=>m.role==='tool'&&m.toolCallId===UPDATE);assert.equal(receipts.length,1);assert.equal(JSON.parse(receipts[0].content).data.status,'completed');
 const usage=structuredClone(task.usage);h.state.queue.push(tool('messages_reply',{chatId:CHAT,text:'Must not replay.',parentMessageId:null,sourceDocumentIds:[]}));
 await assert.rejects(h.agent.handle('tasks.control',{taskId:task.taskId,action:'resume'}),/不能继续/);await h.reopen();h.agent.kick();await h.agent.settle();task=h.agent.storage.task(task.taskId);
 assert.equal(task.status,'completed');assert.equal(task.steps.find(s=>s.stepId===UPDATE).status,'completed');assert.deepEqual(task.usage,usage);assert.equal(h.state.requests.length,2);assert.equal(h.state.writes.length,0);assert.equal(h.state.bindings,0);
});

test('self tasks_update without actual peer evidence cannot complete the task',async t=>{
 for(const completionMessageIds of [[],['om_missing_peer']])await t.test(JSON.stringify(completionMessageIds),async t=>{
  const h=await harness(t);h.state.queue.push(request=>tool('tasks_update',{...updateArgs(request.taskId),completionMessageIds},UPDATE));const created=await h.create();await h.enable();
  const task=h.agent.storage.task(created.taskId);assert.equal(task.status,'waiting_owner');assert.equal(task.result,null);assert.match(task.reason,/实际后续信息/);assert.equal(task.steps.find(s=>s.stepId===UPDATE).status,'failed');assert.equal(h.state.writes.length,0);
 });
});

function history() {
 const task={taskId:'fixture_historical_task',accountKey:'a'.repeat(64),chatId:CHAT,businessKey:'fixture_history',title:'Historical delivery',instruction:'Synthetic historic owner instruction.',completionCriteria:'Both peer receipts verified.',source:{type:'owner_gui',messageIds:[PEER,OTHER_PEER]},status:'completed',reason:'Original completed reason.',dueAtMs:null,createdAtMs:NOW-60000,updatedAtMs:NOW-1000,steps:[{stepId:'fixture_prior_step',name:'model',status:'completed',startedAtMs:NOW-30000,completedAtMs:NOW-20000},{stepId:UPDATE,name:'tasks_update',status:'running',startedAtMs:NOW-10000}],result:{summary:'Original business completion.',evidence:{messageIds:[PEER,OTHER_PEER]}},usage:{modelCalls:3,toolCalls:3,tokens:450,writes:1},informationVersion:1,pendingCalls:[],documentEvidence:{}};
 const args={...updateArgs(task.taskId),title:task.title,completionCriteria:task.completionCriteria,completionMessageIds:[PEER,OTHER_PEER]};
 const reply={ok:true,data:{taskId:task.taskId,status:'completed'},evidence:{messageIds:[OTHER_PEER,PEER]}};
 const messages=[{role:'user',content:'Synthetic historic input.'},tool('tasks_update',args,UPDATE),{role:'tool',toolCallId:UPDATE,content:JSON.stringify(reply)}];
 return{task,messages,reply};
}
function seed(h,fixture) {
 h.agent.storage.saveTask(fixture.task);h.agent.storage.saveContext(fixture.task.taskId,fixture.messages);
 const policy=h.agent.storage.policy(h.context.accountKey,CHAT);policy.usage={modelCalls:5,toolCalls:3,tokens:450,writes:1};policy.reservedTokens=40000;h.agent.storage.savePolicy(policy);
 h.db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run('fixture_previous_model',fixture.task.taskId,policy.policyId,policy.version,'completed',40000,JSON.stringify({known:false,allowanceFrozen:true,reservedTokens:40000}),NOW-20000);
 h.agent.storage.saveOperation({operationId:'fixture_previous_write',taskId:fixture.task.taskId,accountKey:fixture.task.accountKey,chatId:CHAT,businessKey:'fixture_previous_write',toolName:'messages_reply',digest:'d'.repeat(64),arguments:{chatId:CHAT,text:'Original synthetic message.',parentMessageId:null,sourceDocumentIds:[]},status:'verified',policyId:policy.policyId,policyVersion:policy.version});
 h.agent.storage.finishOperation('fixture_previous_write','verified',{ok:true,status:'verified',data:{platformMessageId:'om_previous_fixture'}});
}
const preserved=h=>JSON.stringify({policies:h.db.prepare('SELECT * FROM agent_policies').all(),calls:h.db.prepare('SELECT * FROM agent_calls').all(),operations:h.db.prepare('SELECT * FROM agent_operations').all(),contexts:h.db.prepare('SELECT * FROM agent_contexts').all()});
test('startup recovers only a proved completed self-update step, preserves accounting and is idempotent',async t=>{
 const h=await harness(t),fixture=history();seed(h,fixture);const before=preserved(h),business={...fixture.task};delete business.steps;const contexts=h.state.contexts;
 h.advance(5000);await h.reopen();assert.equal(h.state.contexts,contexts);const task=h.agent.storage.task(fixture.task.taskId),step=task.steps.find(s=>s.stepId===UPDATE);const afterBusiness={...task};delete afterBusiness.steps;
 assert.deepEqual(afterBusiness,business);assert.equal(step.status,'completed');assert.equal(step.result.recoveredAtMs,h.now());assert.match(step.result.summary,/补记/);assert.match(step.result.summary,/原执行完成时刻未知/);assert.equal(Object.hasOwn(step,'completedAtMs'),false);assert.deepEqual(task.steps[0],fixture.task.steps[0]);assert.equal(preserved(h),before);
 const once=JSON.stringify(task);h.advance(5000);await h.reopen();assert.equal(JSON.stringify(h.agent.storage.task(task.taskId)),once);assert.equal(preserved(h),before);assert.equal(h.state.requests.length,0);assert.equal(h.state.writes.length,0);assert.equal(h.state.reads,0);assert.equal(h.state.bindings,0);
});

const withoutProof=[
 ['deleted body',f=>{f.task.bodyDeleted=true;}],
 ['unfinished task',f=>{f.task.status='waiting_information';}],
 ['different step tool',f=>{f.task.steps[1].name='messages_reply';}],
 ['step already failed',f=>{f.task.steps[1].status='failed';}],
 ['missing business evidence',f=>{delete f.task.result.evidence;}],
 ['missing argument',f=>{delete f.messages[1].toolCalls[0].arguments.dueAtMs;}],
 ['wrong target',f=>{f.messages[1].toolCalls[0].arguments.taskId='other_task';}],
 ['wrong title',f=>{f.messages[1].toolCalls[0].arguments.title='Other title';}],
 ['wrong criteria',f=>{f.messages[1].toolCalls[0].arguments.completionCriteria='Other criteria';}],
 ['wrong due date',f=>{f.messages[1].toolCalls[0].arguments.dueAtMs=NOW+1000;}],
 ['not a completion request',f=>{f.messages[1].toolCalls[0].arguments.status='waiting_information';}],
 ['empty source evidence',f=>{f.messages[1].toolCalls[0].arguments.completionMessageIds=[];}],
 ['wrong source evidence',f=>{f.messages[1].toolCalls[0].arguments.completionMessageIds=['om_other'];}],
 ['repeated source evidence',f=>{f.messages[1].toolCalls[0].arguments.completionMessageIds=[PEER,PEER,OTHER_PEER];}],
 ['duplicate assistant call',f=>{f.messages.splice(2,0,structuredClone(f.messages[1]));}],
 ['user text is not an assistant call',f=>{f.messages[1].role='user';}],
 ['different call tool',f=>{f.messages[1].toolCalls[0].name='tasks_wait';}],
 ['no tool receipt',f=>{f.messages.pop();}],
 ['user text is not a tool receipt',f=>{f.messages[2].role='user';}],
 ['duplicate receipt',f=>{f.messages.push(structuredClone(f.messages[2]));}],
 ['receipt before request',f=>{f.messages.splice(1,0,f.messages.pop());}],
 ['failed receipt',f=>{f.reply.ok=false;f.messages[2].content=JSON.stringify(f.reply);}],
 ['wrong receipt target',f=>{f.reply.data.taskId='other_task';f.messages[2].content=JSON.stringify(f.reply);}],
 ['wrong receipt status',f=>{f.reply.data.status='waiting_information';f.messages[2].content=JSON.stringify(f.reply);}],
 ['missing receipt evidence',f=>{delete f.reply.evidence;f.messages[2].content=JSON.stringify(f.reply);}],
 ['wrong receipt evidence',f=>{f.reply.evidence.messageIds=[PEER];f.messages[2].content=JSON.stringify(f.reply);}],
 ['duplicate timeline step',f=>{f.task.steps.push(structuredClone(f.task.steps[1]));}],
];
test('startup skips missing, duplicate or conflicting completion proof without a model or external call',async t=>{
 for(const [name,mutate]of withoutProof)await t.test(name,async t=>{
  const h=await harness(t),fixture=history();mutate(fixture);seed(h,fixture);const before=preserved(h);await h.reopen();
  const task=h.agent.storage.task(fixture.task.taskId);for(const step of task.steps.filter(s=>s.stepId===UPDATE)){assert.notEqual(step.status,'completed');assert.equal(step.result?.recoveredAtMs,undefined);}
  assert.deepEqual(task.result,fixture.task.result);assert.deepEqual(task.usage,fixture.task.usage);assert.equal(preserved(h),before);assert.equal(h.state.requests.length,0);assert.equal(h.state.writes.length,0);assert.equal(h.state.reads,0);assert.equal(h.state.bindings,0);
 });
});
