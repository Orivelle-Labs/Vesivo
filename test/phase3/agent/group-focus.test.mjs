import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { localDay,parseFocus } from '../../../src/agent/focus.mjs';
import { validateRequest } from '../../../src/client/schema.mjs';

const A='oc_delivery', B='oc_support', C='oc_other', modelFingerprint='f'.repeat(64);
const report=(mid,patch={})=>({topic:'INC-426 发布风险',key:'INC-426',title:'发布需要复核',summary:'发布检查未通过',
 reason:'本人负责发布审核',suggestion:'核对发布检查项',status:'open',level:'important',sources:[mid],...patch});
const answer=(...items)=>({role:'assistant',content:JSON.stringify({items})});

async function setup(t){
 t.mock.timers.enable({apis:['setTimeout']});
 const db=new DatabaseSync(':memory:');
 let clock=1795420000000;
 const c={accountKey:'a'.repeat(64),verified:true,binding:{userOpenId:'ou_owner'},paused:false,sleeping:false,epoch:0,
  scopeGranted:['im:message.send_as_user'],model:{fingerprint:modelFingerprint,ready:true},
  chats:[A,B,C].map(chatId=>({chatId,chatType:'group',chatMode:'group',selectable:true,selected:true,paused:false,
    muted:true,readMode:'inherit',decision:'allowed',permissionRevision:0,expiresAtMs:null,actions:{read_context:true}}))};
 const grant={grantId:'global',chatIds:[A,B,C],scope:'global',decision:'allowed',automatic:true,approvedAtMs:clock-5000,
  earliestReadSec:Math.floor(clock/1000)-5,expiresAtMs:null,maxWindowsPerChat:null,usage:[]};
 const calls=[],sent=[],events=[],messages=[],responses=[],reads=[];
 const host={context:()=>c,readGrants:()=>[grant],listMessages:(chat,ids)=>{reads.push(chat);return messages.filter(m=>m.chatId===chat&&(!ids||ids.includes(m.messageId)));},
  assertBinding:async()=>{},tools:{messages_reply:async(args,ctx)=>{
    ctx.assertAuthorized();sent.push({args,auth:ctx.authorization});return {ok:true,status:'verified',data:{platformMessageId:'om_sent'},evidence:{}};
  }}};
 const model={complete:async(req,{signal})=>{
  calls.push(req);const response=responses.shift();
  const message=typeof response==='function'?await response(req,signal):response;
  return {ok:true,modelFingerprint,callId:req.callId,message,usage:{totalTokens:20}};
 }};
 const open=()=>new AgentRuntime({db,host,model,now:()=>clock,onChange:()=>{
  const alert=h.agent.snapshot().focus.alert;if(alert)events.push(alert);
 }});
 const h={c,calls,reads,grant,messages,events,sent,db,responses,agent:open(),now:()=>clock,
  handle:(method,p)=>h.agent.handle('agent.'+method,p),
  feed:(day='')=>h.handle('focusList',{day,offset:0}),
  act:(item,action)=>h.handle('focusAction',{itemId:item.itemId,version:item.version,action}),
  watch:(chatId=A,opts={})=>h.handle('focusSave',{chatId,until:null,modelFingerprint,confirm:true,notify:true,link:true,role:'发布审核',instruction:'留意延期',keywords:['检查未通过'],...opts}),
  advance:async(ms)=>{clock+=ms;t.mock.timers.tick(ms);await h.agent.settle();},
  add:(mid,text='INC-426 上线时间待定',extra={})=>{
   clock++;messages.push({chatId:A,messageId:mid,text,createTimeMs:clock,firstSeenMs:clock,source:'peer',sender:{type:'user',id:'ou_peer'},
    eligibleForReply:true,msgType:'text',...extra});h.agent.ingest(extra.chatId??A);
  },
  reopen:async()=>{await h.agent.close();h.agent=open();h.agent.kick();await h.agent.settle();}
 };
 t.after(async()=>{await h.agent.close();db.close();});
 await h.handle('drafts',{grantId:'global',modelFingerprint,confirm:true});
 await h.agent.settle();
 await h.watch();
 return h;
}

test('idle and unselected groups have no focus timers, model calls, daily work or repeat callbacks',async t=>{
 const h=await setup(t);
 const before=h.agent.snapshot().focus.version;
 h.add('om_old','old',{createTimeMs:h.now()-100});
 h.add('om_base','history',{baseline:true});
 h.add('om_system','system',{source:'system'});
 h.add('om_agent','echo',{source:'agent_echo'});
 h.add('om_empty','');
 h.add('om_deleted','deleted',{deleted:true});
 h.add('om_unwatched','urgent',{chatId:C});
 assert.equal(h.agent.focus.timer,null);
 await h.advance(7*86400000);
 assert.equal(h.agent.snapshot().focus.version,before);
 assert.equal(h.calls.length,0);assert.deepEqual((await h.feed()).days,[]);
 assert.equal(h.agent.timer,null);
});

test('first arrival fixes the deadline, batches survive restart, ordinary messages do not recur',async t=>{
 const h=await setup(t);
 h.add('om_1');await h.advance(150000);h.add('om_2');
 await h.reopen();h.responses.push(answer());
 h.reads.length=0;await h.advance(149997);assert.equal(h.calls.length,0);
 await h.advance(3);assert.equal(h.calls.length,1);assert.deepEqual([...new Set(h.reads)],[A]);
 assert.deepEqual(JSON.parse(h.calls[0].messages[1].content).incoming.map(x=>x.id),['om_1','om_2']);
 assert.equal(h.agent.focus.timer,null);
 await h.reopen();await h.advance(86400000);assert.equal(h.calls.length,1);
 assert.equal((await h.feed()).items.length,0);assert.equal(h.agent.snapshot().workCount,0);
});

test('urgent evidence, tracking, feedback, daily history, scoped memory and cross-group links stay local',async t=>{
 const h=await setup(t);
 await h.watch(B);
 await h.agent.handle('memory.save',{chatId:A,text:'负责审核上线时间',category:'experience',allowedChatIds:[A],expiresAtMs:null});
 await h.agent.settle();
 h.responses.push(answer(report('om_1',{level:'urgent'})));
 h.add('om_1','紧急 INC-426 检查未通过');await h.advance(0);
 const first=(await h.feed()).items[0];
 assert.equal(first.level,'urgent');assert.equal(h.agent.snapshot().focus.count,1);
 assert.equal(h.events.filter(x=>x==='urgent').length,1);
 assert.deepEqual(h.calls[0].tools.map(x=>x.name),['memory_search']);
 assert.deepEqual(JSON.parse(h.calls[0].messages[1].content).memories,['负责审核上线时间']);
 assert.deepEqual((await h.handle('focusSource',{day:'',itemId:first.itemId})).messages.map(m=>m.messageId),['om_1']);
 await h.act(first,'track');await h.act((await h.feed()).items[0],'useful');
 await assert.rejects(h.act(first,'seen'));
 h.responses.push(answer(report('om_b',{summary:'第二个群的原文不可外传'})));
 h.add('om_b','P0 INC-426',{chatId:B});await h.advance(0);
 assert.equal((await h.feed()).items[0].related.length,1);
 assert.doesNotMatch(JSON.stringify(h.calls[1]),/负责审核上线时间|发布检查未通过/);
 await h.advance(86400000);
 h.responses.push(answer(report('om_2',{level:'urgent',status:'resolved',summary:'已核实解决'})));
 h.add('om_2','INC-426 紧急故障已恢复');await h.advance(0);
 const input=JSON.parse(h.calls[2].messages[1].content);
 assert.equal(input.feedback[0].result,'useful');assert.equal(input.prior[0].tracking,true);
 assert.doesNotMatch(JSON.stringify(input),/第二个群的原文不可外传/);
 const result=await h.feed(),x=result.items.find(i=>i.chatId===A);
 assert.equal(result.days.length,2);assert.equal(result.days[0],localDay(h.now()));
 assert.equal(x.itemId,first.itemId);assert.equal(x.status,'resolved');assert.equal(x.level,'info');assert.equal(x.tracking,false);
 assert.equal((await h.feed(result.days[1])).items.find(i=>i.chatId===A).status,'open');
 await h.act(x,'ignore');assert.equal((await h.feed()).items.find(i=>i.chatId===B).related.length,0);
 assert.equal(h.sent.length,0);assert.equal(h.agent.snapshot().approvals.length,0);
});

test('in-flight messages are left queued, stale analysis and authority changes cannot publish',async t=>{
 const h=await setup(t);
 let release;
 h.responses.push(()=>new Promise(resolve=>{release=resolve;}));
 h.add('om_1','P0');t.mock.timers.tick(0);await new Promise(setImmediate);
 assert.equal(h.calls.length,1);
 h.add('om_2');release(answer(report('om_1')));await h.agent.settle();
 assert.equal(h.agent.snapshot().focus.rules[0].pending,1);
 h.responses.push(answer(report('om_2',{summary:'临时'})));
 h.grant.decision='revoked';await h.advance(300001);
 assert.equal(h.calls.length,1);assert.equal((await h.feed()).items.length,0);
 assert.equal(h.agent.focus.timer,null);
 h.grant.decision='allowed';
 await h.handle('focusManage',{chatId:A,action:'remove'});
 assert.deepEqual((await h.feed()).days,[]);
});

test('invalid responses cannot call tools or cite unknown messages, failure waits for owner retry',async t=>{
 const h=await setup(t);
 assert.throws(()=>parseFocus({...answer(),toolCalls:[{name:'messages_reply'}]},new Set()));
 h.responses.push(answer(report('om_forged')));
 h.add('om_1','P0');await h.advance(0);await h.advance(900000);
 assert.equal(h.agent.snapshot().focus.rules[0].failed,1);assert.equal(h.calls.length,1);
 assert.equal(h.agent.focus.timer,null);assert.equal(h.sent.length,0);
 h.responses.push(answer(report('om_1')));
 await h.handle('focusManage',{chatId:A,action:'retry'});await h.advance(0);
 assert.equal((await h.feed()).items.length,1);
 h.agent.deleteBodies();assert.equal((await h.feed()).items.length,0);
 assert.equal(h.db.prepare('SELECT count(*) n FROM focus_daily').get().n,0);
});

test('opt-in draft on a non-mention always waits for edited owner confirmation even in auto mode',async t=>{
 const h=await setup(t);
 await h.handle('replies',{scope:'both',delivery:'auto'});await h.agent.settle();
 h.responses.push(answer(report('om_1')),{role:'assistant',content:'我来核对。'});
 h.add('om_1','INC-426 紧急发布问题');await h.advance(0);
 const x=(await h.feed()).items[0];
 assert.equal(h.sent.length,0);await h.act(x,'draft');await h.agent.settle();
 const approval=h.agent.snapshot().approvals[0];
 assert.equal(approval.arguments.parentMessageId,'om_1');assert.equal(h.sent.length,0);
 await h.agent.handle('approvals.decide',{approvalId:approval.approvalId,decision:'approve',replyText:'我先核实一下。'});
 await h.agent.settle();assert.equal(h.sent.length,1);
 assert.equal(h.sent[0].args.text,'我先核实一下。');assert.equal(h.sent[0].auth.delegationType,'owner_exception');
});

test('temporary rules expire without work. Explicit mentions keep their normal route',async t=>{
 const h=await setup(t);
 await h.watch(A,{until:h.now()+5000});
 h.add('om_temp');await h.advance(300000);assert.equal(h.calls.length,0);
 assert.equal(h.agent.focus.timer,null);assert.equal(h.agent.snapshot().focus.rules[0].active,false);
 await h.watch();
 h.responses.push({role:'assistant',content:'{"skip":true}'});
 h.add('om_me','P0',{mentionOpenIds:['ou_owner']});h.agent.kick();await h.agent.settle();
 assert.equal(h.calls.length,1);assert.equal(h.calls[0].tools[0].name,'messages_reply');
 assert.equal(h.agent.focus.timer,null);
 assert.throws(()=>validateRequest({method:'agent.focusAction',requestId:'x',params:{action:'draft'}}));
});


test('a new group message invalidates the draft without empty wakeups or sending',async t=>{
 const h=await setup(t);
 h.responses.push(answer(report('om_a')),{role:'assistant',content:'我会检查。'});
 h.add('om_a','紧急 INC-426');await h.advance(0);
 await h.act((await h.feed()).items[0],'draft');await h.agent.settle();
 const approval=h.agent.snapshot().approvals[0];
 assert.ok(approval);
 h.add('om_b','已有人接手');
 await assert.rejects(h.agent.handle('approvals.decide',{approvalId:approval.approvalId,decision:'approve'}));
 assert.equal(h.sent.length,0);
 await h.handle('focusManage',{chatId:A,action:'remove'});
 assert.equal(h.agent.focus.timer,null);await h.advance(86400000);assert.equal(h.calls.length,2);
});

test('pausing defers pending work, cancelling in flight discards even a late urgent result',async t=>{
 const h=await setup(t);
 h.add('om_1');
 await h.handle('configure',{enabled:false});await h.agent.settle();
 await h.advance(500000);assert.equal(h.agent.focus.timer,null);assert.equal(h.calls.length,0);
 let release;
 h.responses.push(()=>new Promise(resolve=>{release=resolve;}));
 await h.handle('configure',{enabled:true});await h.agent.settle();
 t.mock.timers.tick(0);await new Promise(setImmediate);
 assert.equal(h.calls.length,1);
 await h.handle('focusManage',{chatId:A,action:'remove'});
 release(answer(report('om_1',{level:'urgent'})));await h.agent.settle();
 assert.deepEqual((await h.feed()).items,[]);
 assert.equal(h.events.includes('urgent'),false);
 assert.equal(h.agent.focus.timer,null);
});

test('read-only scope allows analysis with group replies disabled. Related ids require bilateral consent and source evidence',async t=>{
 const h=await setup(t);await h.watch(B,{link:false});
 await h.handle('replies',{scope:'direct',delivery:'review'});await h.agent.settle();
 for(const [chat,mid] of [[A,'om_a'],[B,'om_b']]){
  h.responses.push(answer(report(mid)));
  h.add(mid,'P0 INC-426',{chatId:chat});await h.advance(0);
 }
 const x=(await h.feed()).items[0];
 assert.deepEqual(x.related,[]);await assert.rejects(h.act(x,'draft'));
 await h.watch(B);
 h.responses.push(answer(report('om_c',{topic:'无编号的另一个问题',summary:'没有对应编号'})));
 h.add('om_c','生产事故，编号待核对',{chatId:B});await h.advance(0);
 const other=(await h.feed()).items.find(i=>i.summary==='没有对应编号');
 assert.equal(other.key,'');assert.deepEqual(other.related,[]);
 assert.equal(h.sent.length,0);
});

test('agent-only settings do not backfill messages from before consent. Model actions cannot select other chats',async t=>{
 const h=await setup(t);
 h.add('om_old');await h.watch(A,{instruction:'只关注故障'});
 assert.equal(h.agent.focus.timer,null);
 h.responses.push(answer(report('om_now')),{role:'assistant',content:null,toolCalls:[{
   name:'messages_reply',id:'m1',arguments:{chatId:B,text:'越界',parentMessageId:'om_now',sourceDocumentIds:[]}
 }]});
 h.add('om_now','P0 INC-426');await h.advance(0);
 assert.doesNotMatch(h.calls[0].messages[1].content,/om_old/);
 await h.act((await h.feed()).items[0],'draft');await h.agent.settle();
 assert.equal(h.agent.snapshot().approvals.length,0);assert.equal(h.sent.length,0);
});

test('preparation failure is parked once and does not keep an overdue timer alive',async t=>{
 const h=await setup(t);
 h.add('om_bad','P0');
 const list=h.agent.host.listMessages;
 let attempts=0;
 h.agent.host.listMessages=()=>{attempts++;throw new Error('local message unavailable');};
 await h.advance(0);
 assert.equal(attempts,1);assert.equal(h.calls.length,0);assert.equal(h.agent.focus.timer,null);
 await h.advance(7*86400000);
 assert.equal(attempts,1);assert.equal(h.agent.snapshot().focus.rules[0].failed,1);
 h.agent.host.listMessages=list;
 h.responses.push(answer());
 await h.handle('focusManage',{chatId:A,action:'retry'});await h.advance(0);
 assert.equal(h.calls.length,1);assert.equal(h.agent.focus.timer,null);
});

test('configuration cleanup stops the watcher without erasing history. Erase-all also removes the historical digest',async t=>{
 const h=await setup(t);
 h.responses.push(answer(report('om_first')));
 h.add('om_first','P0 INC-426');await h.advance(0);
 h.add('om_waiting');
 h.agent.clearConfiguration(false);
 assert.equal(h.agent.focus.timer,null);
 for(const table of ['focus_rules','focus_pending'])assert.equal(h.db.prepare('SELECT count(*) n FROM '+table).get().n,0);
 for(const table of ['focus_items','focus_daily'])assert.equal(h.db.prepare('SELECT count(*) n FROM '+table).get().n,1);
 assert.equal((await h.feed()).items.length,0);
 h.agent.clearConfiguration(true);
 for(const table of ['focus_items','focus_daily'])assert.equal(h.db.prepare('SELECT count(*) n FROM '+table).get().n,0);
});
