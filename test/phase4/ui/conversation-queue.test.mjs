import test from 'node:test';
import assert from 'node:assert/strict';
import { useTurnClickGuard } from '../../../client/composables/useTurnClickGuard.ts';
import { activityGroups, canRequestDraft, conversationQueue, inboxSections, nextIssueKey, noReplyDecision, progressLabel, reactionFor, reactionLabel, replyDirections, reviewIdentity, reviewLabel, sameReplyDraft, turnSize } from '../../../client/conversations.ts';
import { chatKind, issueThread, threadName, threadOptions } from '../../../client/conversations.ts';
import { approvalFields } from '../../../client/agent.ts';

const job = (taskId, status, options = {}) => ({
  taskId, businessKey:'inbox:' + taskId, chatId:'oc_shared', informationVersion:2,
  incoming:'合成消息', updatedAtMs:10, status, ...options,
});
const approval = (taskId, toolName='messages_reply') => ({
  approvalId:'approval-' + taskId, taskId, toolName, digest:'draft', policyVersion:1,
  chatId:'oc_shared', status:'pending', expiresAtMs:Number.MAX_SAFE_INTEGER,
});

test('topic group modes, simultaneous turns and temporary owner pauses keep each reply on its own target',()=>{
  const chat={chatId:'oc_shared',chatType:'group',chatMode:'topic',selectable:true,selected:true,decision:'allowed',takenOver:true};
  assert.equal(chatKind(chat),'话题群');
  assert.equal(chatKind({...chat,chatMode:'group',groupMessageType:'thread'}),'群聊 · 话题模式');
  assert.equal(chatKind({...chat,chatMode:'group'}),'群聊');
  assert.equal(chatKind({chatType:'p2p'}),'私聊');
  const policy={chatId:chat.chatId,policyId:'p',version:1,enabled:true,actions:['reply'],takenOver:true,autoUntil:500};
  const tasks=['A','B','plain'].map(id=>job(id,'waiting_owner',{
    ...(id!=='plain'?{threadId:'omt_'+id}:{}),source:{type:'message',messageIds:['om_'+id]},hasPendingCalls:true,
  }));
  const draft=id=>({...approval(id),callId:id,policyId:'p',informationVersion:2,
    arguments:{text:'草稿 '+id,chatId:chat.chatId,parentMessageId:'om_'+id,threadId:'omt_'+id}});
  const first=draft('A'), second={...draft('B'),expiresAtMs:100};
  const queue=conversationQueue(tasks,[first,second],[chat],[policy],200);
  assert.equal(queue.count,1);
  assert.deepEqual(queue.conversations[0].issues.map(i=>[issueThread(i),reviewLabel(i)]),[
    ['omt_A','待回复'],['omt_B','待回复'],['','待起草'],
  ]);
  assert.equal(queue.decisions[0].heldDraft,second);
  const manual=conversationQueue(tasks,[second],[chat],[{...policy,autoUntil:null}],200);
  assert.ok(manual.decisions.every(i=>!i.heldDraft && i.review.label==='由你回复'));
  const fields=approvalFields(first,()=>chat.chatId);
  assert.equal(fields.find(f=>f.label==='目标话题').value,'omt_A');
  assert.equal(fields.find(f=>f.label==='回复关系').value,'在原话题内回复消息 om_A');
  const renewed={...first,approvalId:'renewed'};
  assert.equal(sameReplyDraft(first,renewed),true);
  for(const change of [{threadId:'omt_B'},{parentMessageId:'om_B'}]){
    assert.equal(sameReplyDraft(first,{...renewed,arguments:{...first.arguments,...change}}),false);
  }
  assert.equal(threadName('omt_1','<b>网关模型上新和KW限免公告</b>'),'网关模型上新和KW限免公告');
  assert.equal(threadName('omt_0123456789','  '),'话题 #23456789');
  assert.deepEqual(threadOptions([{threadId:'omt_A'}, {}, {threadId:'omt_A',threadTitle:'发布计划'}, {threadId:'omt_B'}]),[
    {value:'omt_A',label:'发布计划'},{value:'',label:'普通消息'},{value:'omt_B',label:'话题 #B'}
  ]);
  assert.deepEqual(threadOptions(['A','B'].map(i=>({threadId:'omt_'+i,threadTitle:'发布计划'}))).map(o=>o.label),
    ['话题 #A · 发布计划','话题 #B · 发布计划']);
  for(const patch of [{threadId:'omt_B'},{threadId:undefined},{parentMessageId:null},{parentMessageId:'om_B'}]){
    const stale={...first,arguments:{...first.arguments,...patch}};
    const incoming=conversationQueue(tasks,[stale],[chat],[policy],200);
    assert.equal(incoming.replies.length,0);
    assert.equal(incoming.decisions.length,tasks.length);
  }
  const oldTask={...tasks[0],threadId:undefined};
  const oldReply={...first,arguments:{...first.arguments,threadId:undefined}};
  assert.equal(conversationQueue([oldTask],[first],[chat],[policy],200).replies.length,0);
  assert.equal(conversationQueue([oldTask],[oldReply],[chat],[policy],200).replies.length,0);
  assert.equal(conversationQueue([oldTask],[oldReply],[{...chat,chatMode:'group',groupMessageType:'thread'}],[policy],200).replies.length,0);
});

test('conversation badge counts each pending or unseen focus chat once without adding a pending decision', () => {
  const rules = [{chatId:'oc_shared',count:2}, {chatId:'oc_focus',count:3}, {chatId:'oc_seen',count:0}];
  const pending = [job('question','waiting_information',{question:'哪天？'})];
  const queue = tasks => conversationQueue(tasks, [], [], [], 100, {agent:{focus:{rules}}});
  assert.equal(queue([]).badgeCount, 2);
  assert.equal(queue(pending).badgeCount, 2);
  assert.equal(queue(pending).count, 1);
  assert.equal(queue([]).all.length, 0);
  rules[1].count = 0;
  assert.equal(queue(pending).badgeCount, 1);
  rules[0].count = 0;
  assert.equal(queue([]).badgeCount, 0);
  assert.equal(conversationQueue(pending, []).badgeCount, 1);
});

test('group pending drafts and owner decisions without counting work, removed bodies or the same approval twice', () => {
  const tasks = [
    job('reply','waiting_owner'), job('action','waiting_owner'), job('question','waiting_information',{question:'哪天？'}),
    job('expired','waiting_owner',{pendingCalls:[{}]}), job('unknown','unknown'), job('failed','failed'),
    job('work','waiting_information',{businessKey:'local:work'}), job('erased','waiting_owner',{bodyDeleted:true}),
    job('done','completed'), job('skipped','cancelled'), job('manual','paused',{pauseSource:'takeover'}),
    job('declined','paused',{pauseSource:'reply_declined'}), job('waiting','paused'),
  ];
  const queue = conversationQueue(tasks, [approval('reply'), approval('action','calendar_create'), approval('erased')]);
  assert.equal(queue.count, 1);
  assert.equal(queue.all.length,8);
  assert.equal(queue.conversations[0].issues.length,8);
  assert.deepEqual(queue.replies.map(r=>r.task.taskId), ['reply']);
  assert.deepEqual(queue.decisions.map(r=>r.task.taskId), ['action','question','expired','unknown','failed','declined','waiting']);
  assert.equal(queue.decisions[1].summary, '哪天？');
  assert.equal(queue.decisions[2].summary, '来信仍待处理，请查看详情。');
  assert.equal(queue.decisions[2].heldDraft,undefined);
  assert.equal(queue.done.length,1);
  assert.deepEqual(queue.done[0].records.map(t=>t.taskId),['done','skipped','manual']);
  assert.equal(new Set([...queue.replies,...queue.decisions].map(r=>r.key)).size,queue.all.length);
});

test('a reaction is bound to one original message and keeps its identifier through a timed review',()=>{
  const chat={chatId:'oc_shared',selectable:true,selected:true,decision:'allowed'};
  const policy={chatId:chat.chatId,policyId:'p1',version:1,enabled:true,actions:['reply']};
  const args={chatId:chat.chatId,parentMessageId:'om_1',emojiType:'OK'};
  const call={id:'reaction',name:'messages_react',arguments:args};
  const t=job('react','waiting_owner',{source:{type:'message',messageIds:['om_1']},pendingCalls:[call]});
  const a={...approval(t.taskId,call.name),policyId:'p1',informationVersion:2,arguments:args,callId:call.id,expiresAtMs:100};
  const queue=(task,approval,now=99)=>conversationQueue([task],[approval],[chat],[policy],now);
  const active=queue(t,a).replies[0];
  assert.equal(reactionFor(active),a);
  assert.equal(reviewLabel(active),'待回应');
  assert.equal(canRequestDraft(t,policy),true);
  assert.equal(noReplyDecision(active),undefined);
  const expired={...a,status:'expired',canRecheck:true};
  const old=queue({...t,pendingCalls:undefined,hasPendingCalls:true},expired,100).decisions[0];
  assert.equal(reactionFor(old),expired);
  assert.equal(old.approval,undefined);
  assert.equal(reviewIdentity(active),reviewIdentity(old));
  assert.equal(reviewLabel(old),'待回应');
  assert.equal(sameReplyDraft(a,{...a,approvalId:'next'}),false);
  for (const [type,display] of [['OK','👌 OK'],['THUMBSUP','👍 点赞'],['SMILE','🙂 微笑'],
    ['ok','ok'],['__proto__','__proto__'],['x'.repeat(64),'x'.repeat(64)],['Custom_01-Face','Custom_01-Face']]) {
    const record={...a,arguments:{...args,emojiType:type}};
    assert.equal(reactionLabel(type),display);
    assert.equal(reactionFor(queue({...t,pendingCalls:[{...call,arguments:record.arguments}]},record).replies[0]),record);
  }
  for (const step of ['messages_react','messages_react_reconcile']) {
    const done=queue({...t,status:'completed',steps:[{name:step,status:'completed'}]},a);
    assert.equal(done.count,0);
    assert.equal(done.done[0].task.reason,'已回应');
  }
  for (const patch of [
    {source:{type:'message',messageIds:['om_1','om_2']}},{source:{type:'message',messageIds:['om_2']}},
    {pendingCalls:[call,call]},{pendingCalls:[{...call,arguments:{...args,emojiType:'SMILE'}}]},
    {pendingCalls:[{...call,name:'messages_reply'}]},{pendingCalls:[{...call,id:'other'}]},
    {incoming:''},{bodyDeleted:true},{informationVersion:3},{businessKey:'focus-reply:synthetic'},
  ]) assert.equal(queue({...t,...patch},a).replies.length,0);
  for (const patch of [{parentMessageId:null},{chatId:'other'},{text:'extra'},{emojiType:''},
    {emojiType:'x'.repeat(65)},{emojiType:'ok?'},{emojiType:'👌'}]) {
    const record={...a,arguments:{...args,...patch}};
    assert.equal(queue({...t,pendingCalls:undefined,hasPendingCalls:true},record).replies.length,0);
  }
  assert.equal(queue(t,{...expired,canRecheck:false},100).all[0].heldDraft,undefined);
});

test('pending conversations follow unresolved turns, including a held draft before and after restart',()=>{
  const chat={chatId:'oc_shared',selectable:true,selected:true,decision:'allowed'};
  const policy={chatId:chat.chatId,policyId:'p1',version:1,enabled:true,actions:['reply']};
  const args={chatId:chat.chatId,parentMessageId:'om_1',text:'我先核对。'};
  const t=job('first','waiting_owner',{source:{type:'message',messageIds:['om_1']},
    pendingCalls:[{id:'reply',name:'messages_reply',arguments:args}]});
  const a={...approval(t.taskId),policyId:'p1',informationVersion:2,arguments:args,callId:'reply',expiresAtMs:100};
  const expired={...a,status:'expired',canRecheck:true};
  const queue=(tasks,approvals,now=100,scope=policy,chatState=chat)=>conversationQueue(tasks,approvals,[chatState],[scope],now);
  const before=queue([t],[a],99).replies[0];
  assert.equal(before.approval,a);
  for(const record of [a,expired]) {
    for(const turn of [t,{...t,pendingCalls:undefined,hasPendingCalls:true}]) {
      const q=queue([turn],[record]);
      assert.equal(q.count,1);
      assert.equal(q.replies.length,0);
      assert.equal(q.all[0].approval,undefined);
      assert.equal(q.all[0].heldDraft,record);
      assert.equal(q.all[0].review.kind,'recheck');
      assert.equal(q.all[0].key,before.key);
      assert.equal(reviewIdentity(q.all[0]),reviewIdentity(before));
      assert.equal(noReplyDecision(q.all[0]),undefined);
    }
  }
  const newer=job('next','waiting_owner',{incoming:'那明天呢？',updatedAtMs:20});
  const other=job('independent','waiting_owner',{chatId:'oc_other'});
  assert.equal(queue([t,newer,other],[expired]).count,2);
  for (const ended of [{status:'completed'},{status:'cancelled',reason:'你已发言，已取消本轮回复'},
    {status:'cancelled',reason:'本人确认无需处理'},{status:'paused',pauseSource:'takeover'},
    {bodyDeleted:true},{mergedInto:'next'},{handledClosed:'x'}]) {
    assert.equal(queue([{...t,...ended}],[expired]).count,0);
    assert.equal(queue([{...t,...ended}],[a],99).count,0);
    const next=queue([{...t,...ended},newer],[expired]);
    assert.equal(next.count,1);
    assert.deepEqual(next.all.map(r=>r.task.taskId),['next']);
  }
  for (const invalid of [{...expired,canRecheck:undefined},{...expired,status:'approved'},
    {...expired,toolName:'tasks_create'},{...expired,informationVersion:1},{...expired,callId:'wrong'},
    {...expired,chatId:'other'},{...expired,arguments:{...args,parentMessageId:'wrong'}},
    {...expired,policyVersion:2},{...expired,expiresAtMs:0}]) {
    const q=queue([t],[invalid]);
    assert.equal(q.count,1);
    assert.equal(q.all[0].heldDraft,undefined);
    assert.equal(q.all[0].approval,undefined);
  }
  for (const state of [{readBlocked:true},{version:2},{revoked:true},{takenOver:true},{expiresAtMs:100}])
    assert.equal(queue([t],[expired],100,{...policy,...state}).all[0].heldDraft,undefined);
  for (const state of [{selected:false},{paused:true},{decision:'denied'},{takenOver:true},{expiresAtMs:100}])
    assert.equal(queue([t],[expired],100,policy,{...chat,...state}).all[0].heldDraft,undefined);
  const uncertain=queue([{...t,status:'unknown'}],[expired]);
  assert.equal(uncertain.count,1);
  assert.equal(uncertain.all[0].review.kind,'unknown');
  assert.equal(uncertain.all[0].heldDraft,undefined);
  const next={...a,expiresAtMs:200,approvalId:'refreshed'};
  assert.equal(sameReplyDraft(expired,next),true);
  for (const field of ['chatId','taskId','policyId','policyVersion','callId','toolName','informationVersion','digest'])
    assert.equal(sameReplyDraft(expired,{...next,[field]:'changed'}),false,field);
  const renewed=queue([t],[expired,next]);
  assert.equal(renewed.all.length,1);
  assert.equal(renewed.all[0].approval,next);
  assert.notEqual(renewed.all[0].key,before.key);
});

test('upgraded group auto rules show one broadcast decision until the owner requests a draft',()=>{
  const task=job('broadcast','waiting_owner',{mentionsAll:true,ownerReview:'broadcast',incoming:'@所有人 什么时候交付？',
    source:{type:'message',messageIds:['one','two']}});
  const policy={chatId:task.chatId,actions:['reply'],draftOnly:true};
  const queue=conversationQueue([task],[],[],[policy]);
  assert.equal(queue.count,1);
  assert.equal(queue.decisions[0].review.kind,'broadcast');
  assert.equal(queue.decisions[0].review.label,'待处理');
  assert.deepEqual(replyDirections(task),[]);
  assert.equal(canRequestDraft(task,policy),true);
  assert.equal(conversationQueue([task],[],[],[{...policy,takenOver:true}]).decisions[0].review.kind,'owner');
  assert.equal(conversationQueue([{...task,status:'cancelled',reason:'本人确认无需处理'}],[]).count,0);
  assert.equal(conversationQueue([{...task,status:'queued',renewedAtMs:10}],[]).decisions[0].review.kind,'progress');
});

test('merge unread and pending by chat without merging individual drafts or losing collection-only activity',()=>{
  const chats=['oc_shared','other','quiet','discover'].map(chatId=>({chatId,muted:chatId==='quiet',
    activity:chatId==='discover'?{kind:'discovered'}:{kind:'message',unreadCount:2,atMs:1}}));
  const jobs=[job('first','waiting_owner'), job('second','waiting_owner'), job('busy','running'),job('next','queued')];
  const q=conversationQueue(jobs,[approval('first'),approval('second')],chats);
  assert.equal(q.replies.length,2);
  assert.equal(q.conversations[0].issues.length,4);
  assert.equal(q.count,1);
  const [work,others]=inboxSections(q,chats,[],false);
  assert.equal(work.title,'','the pending tab already labels these conversations');
  assert.equal(work.icon,undefined);
  assert.deepEqual(work.rows.map(r=>[r.chatId,r.unread]),[['oc_shared',2]]);
  assert.equal(others.title,'其他未读与新会话');
  assert.equal(others.collapsible,true);
  assert.deepEqual(others.rows.map(r=>r.chatId),['other','discover']);
  chats[0].activity.unreadCount=0;
  const read=conversationQueue(jobs,[],chats);
  assert.equal(read.count,1);
  assert.equal(read.conversations[0].unread,0);
  assert.equal(read.conversations[0].issues.length,4);
  const results=inboxSections(read,chats,[],true);
  assert.equal(results.flatMap(s=>s.rows).filter(r=>r.chatId==='oc_shared').length,1);
  assert.equal(results[0].title,'');
  assert.equal(results[1].title,'其他会话');
  assert.equal(results[1].collapsible,false);
});

test('one handled row per chat retains all turns, even alongside a pending reply',()=>{
  const tasks=[
    job('a1','completed',{updatedAtMs:5}),
    job('b1','completed',{chatId:'other',updatedAtMs:15,steps:[{name:'messages_reply',result:{status:'verified'}}]}),
    job('a3','cancelled',{updatedAtMs:20,reason:'已忽略',incoming:'第三条',threadId:'omt_a'}),
    job('a2','completed',{updatedAtMs:10,businessKey:'focus-reply:2',threadId:'omt_b'}),
    job('a4','waiting_owner',{updatedAtMs:25}),
    job('deleted','completed',{bodyDeleted:true,updatedAtMs:30}),
  ];
  const {done,replies,count}=conversationQueue(tasks,[approval('a4')]);
  assert.deepEqual(done.map(r=>[r.chatId,r.time]),[['oc_shared',20],['other',15]]);
  assert.deepEqual(done[0].records.map(t=>t.taskId),['a3','a2','a1']);
  assert.deepEqual(done[0].records.map(t=>issueThread(done[0],t)),['omt_a','omt_b','']);
  assert.equal(done[0].task.taskId,'a3');
  assert.equal(done[0].summary,'第三条');
  assert.equal(done[0].task.reason,'已忽略');
  assert.equal(done[1].summary,'合成消息');
  assert.equal(done[1].task.reason,'已回复');
  assert.equal(count,1);
  assert.equal(replies[0].task.taskId,'a4');
  const next=conversationQueue([...tasks,job('a5','completed',{updatedAtMs:35})],[]);
  assert.equal(next.done[0].key,done[0].key);
});

test('handled previews show only the message and keep the outcome in the original record',()=>{
  const incoming='<p>第一段</p><p>第二段</p>';
  const {done}=conversationQueue([job('old','cancelled',{reason:'本人确认无需处理',incoming})],[]);
  assert.equal(done[0].summary,'第一段\n第二段');
  assert.equal(done[0].records[0].reason,'无需回复');
  assert.equal(done[0].records[0].incoming,incoming);
});

test('a handled turn without message text does not show its outcome as a preview',()=>{
  const {done}=conversationQueue([job('empty','completed',{incoming:undefined})],[]);
  assert.equal(done[0].summary,'');
  assert.equal(done[0].task.reason,'已完成');
});

test('closed chats keep pending work and regain earlier records when a new result arrives',()=>{
  const archived=job('past','completed',{handledClosed:'batch'});
  const waiting=job('pending','waiting_owner');
  const pending=conversationQueue([archived,waiting],[approval('pending')]);
  assert.deepEqual(pending.done,[]);
  assert.equal(pending.replies.length,1);
  const next=conversationQueue([archived,job('new','completed',{updatedAtMs:15})],[]);
  assert.deepEqual(next.done[0].records.map(t=>t.taskId),['new','past']);
});

test('activity badges use local incoming counts, not a new contact, preview or last speech timestamp',()=>{
  const chats=[
    {chatId:'new',activity:{kind:'discovered',atMs:1}},
    {chatId:'legacy',activity:{kind:'message',atMs:2,preview:'old'}},
    {chatId:'group',activity:{kind:'message',atMs:3,unreadCount:104},lastMessageAtMs:6},
    {chatId:'muted',muted:true,activity:{kind:'message',atMs:4,unreadCount:12}},
  ];
  const rows=activityGroups(chats,[],false)[0].rows;
  assert.deepEqual(rows.map(r=>[r.chatId,r.unread]),[['group',104],['new',0]]);
  const read=chats.slice(0,3).map(c=>({...c,activity:{...c.activity,unreadCount:0}}));
  assert.deepEqual(activityGroups(read,[...read,{chatId:'old'}],false)[0].rows,[]);
  assert.deepEqual(activityGroups(read,[],true)[0].rows.map(r=>r.chatId),['group','legacy','new']);
});

test('only the open activity survives acknowledgement and it stays in speech order', () => {
  const chats = ['first','reading','last'].map((chatId,i) => ({
    chatId,activity:{kind:'message',atMs:3-i,unreadCount:1},
  }));
  const visible = key => activityGroups(chats,[],false,key)[0].rows.map(row=>[row.chatId,row.unread]);
  chats[1].activity.unreadCount=0;
  assert.deepEqual(visible('chat/reading'),[['first',1],['reading',0],['last',1]]);
  assert.deepEqual(visible('chat/last'),[['first',1],['last',1]]);
  assert.deepEqual(visible(),visible('chat/last'));
  chats[1].activity.unreadCount=2;
  assert.deepEqual(visible('chat/reading'),[['first',1],['reading',2],['last',1]]);
  chats[1].muted=true;
  assert.deepEqual(visible('chat/reading'),[['first',1],['last',1]]);
  const discovered={chatId:'new',activity:{kind:'discovered',atMs:1,unreadCount:0}};
  assert.deepEqual(activityGroups([discovered],[],false,'chat/new')[0].rows.map(r=>r.key),['chat/new']);
  assert.deepEqual(activityGroups([discovered],[],false)[0].rows,[]);
  assert.deepEqual(activityGroups([],[],false,'chat/new')[0].rows,[]);
});

test('a change in approval digest, policy or information version discards the old edit identity', () => {
  const a = approval('same');
  const key = item => conversationQueue([], [item]).replies[0].key;
  for (const change of [{digest:'new'}, {policyVersion:2}, {approvalId:'new'}]) assert.notEqual(key(a),key({...a,...change}));
  const note = version => conversationQueue([job('question','waiting_information',{informationVersion:version})],[]).decisions[0].key;
  assert.notEqual(note(1),note(2));
});

test('only an explicit search includes selected muted groups, without unread badges or duplicate pending rows', () => {
  const group={chatId:'oc_shared',chatType:'group',muted:true,selectable:true,selected:true,
    activity:{kind:'message',atMs:5,unreadCount:7}};
  const quiet={...group,chatId:'quiet',activity:undefined};
  const chats=[group,quiet,{...group,chatId:'private',chatType:'p2p'},
    {...group,chatId:'excluded',selected:false},{...group,chatId:'unsupported',selectable:false}];
  const queue=conversationQueue([],[],chats);
  const results=inboxSections(queue,chats,[],true);
  assert.deepEqual(results[1].rows.map(r=>[r.chatId,r.unread]),[['oc_shared',0],['quiet',0]]);
  assert.equal(queue.badgeCount,0);
  assert.deepEqual(activityGroups(chats,[quiet],false,'chat/quiet')[0].rows,[]);
  const active={chatId:'normal',chatType:'group',activity:{kind:'message',atMs:1,unreadCount:2}};
  assert.deepEqual(activityGroups([...chats,active],[],false,'chat/oc_shared')[0].rows.map(r=>r.chatId),['normal']);
  const pending=conversationQueue([job('first','waiting_owner')],[approval('first')],chats);
  const [work,others]=inboxSections(pending,chats,[],true);
  assert.deepEqual(work.rows.map(r=>[r.chatId,r.unread]),[['oc_shared',0]]);
  assert.deepEqual(others.rows.map(r=>r.chatId),['quiet']);
});

test('temporary group pins keep the original turn, counts and mute state until their deadline',()=>{
  const make=chatId=>({chatId,chatType:'group',selected:true,selectable:true,decision:'allowed',pinnedUntilMs:100});
  const group={...make('oc_shared'),activity:{kind:'message',unreadCount:3,atMs:20}};
  const quiet={...make('silent'),muted:true,activity:{kind:'message',unreadCount:7,atMs:12}};
  const chats=[group,quiet,make('empty'),{...make('expired'),expiresAtMs:99},{...make('paused'),paused:true},
    {...make('direct'),chatType:'p2p'},{...make('excluded'),selected:false},{...make('revoked'),decision:'revoked'}];
  const queue=conversationQueue([job('first','waiting_owner'),job('second','waiting_owner')],[approval('first')],chats);
  const sections=(now,search=false)=>inboxSections(queue,chats,[],search,'',now);
  const pins=sections(99)[0];
  assert.equal(pins.title,'临时置顶');
  assert.deepEqual(pins.rows.map(r=>[r.chatId,r.unread]),[['silent',0],['oc_shared',3],['empty',0]]);
  assert.match(pins.rows[0].summary,/^免打扰 · 置顶至 /);
  assert.match(pins.rows[2].summary,/^置顶至 /);
  assert.equal(pins.rows[1],queue.conversations[0]);
  assert.equal(pins.rows[1].issues.length,2);
  assert.equal(queue.count,1);
  assert.equal(queue.badgeCount,1);
  for(const groups of [sections(99),sections(99,true),sections(100)]) {
    assert.equal(groups.flatMap(s=>s.rows).filter(r=>r.chatId==='oc_shared').length,1);
  }
  assert.ok(!sections(99,true).some(s=>s.title==='临时置顶'));
  assert.deepEqual(sections(100).flatMap(s=>s.rows.map(r=>r.chatId)),['oc_shared']);
  assert.equal(quiet.activity.unreadCount,7);
});

test('activity mixes groups and contacts in last speech order, without showing unselected muted groups', () => {
  const item = (chatId,chatType,atMs) => ({chatId,chatType,activity:atMs?{kind:'message',atMs,unreadCount:1,preview:'合成摘要'}:undefined});
  const recent = [item('old','p2p')];
  const groups = activityGroups([item('a','group',5),item('b','group',10),item('c','p2p',7)], recent, false);
  assert.deepEqual(groups.map(g=>g.rows.map(r=>r.chatId)),[['b','c','a']]);
  assert.equal(groups[0].rows[0].summary,'合成摘要');
  const own={...item('a','group',5),lastMessageAtMs:12};
  const muted={...item('silent','group',14),muted:true,selectable:true,selected:false};
  const discovered={chatId:'new',chatType:'p2p',activity:{kind:'discovered',atMs:20}};
  for(const search of [true,false]){
    const rows=activityGroups([muted,discovered,item('c','p2p',7),own],recent,search)[0].rows;
    assert.deepEqual(rows.map(r=>[r.chatId,r.time]),[['a',12],['c',7],['new',0]]);
  }
  const order=[muted,item('g','group'),item('p','p2p'),item('h','group')];
  assert.deepEqual(activityGroups([muted],order,false)[0].rows.map(r=>r.chatId),['g','p','h']);
  const many=Array.from({length:12},(_,i)=>item('g'+i,'group'));
  assert.deepEqual(activityGroups([],many,false)[0].rows.map(r=>r.chatId),many.slice(0,10).map(c=>c.chatId));
  assert.equal(activityGroups([],recent,false)[0].rows[0].chatId,'old');
  assert.equal(activityGroups([],recent,true)[0].rows.length,0);
});

test('a question without model choices never infers consent or options from peer wording', () => {
  for (const incoming of ['周二上午和周三下午，你哪个时间方便？','方案 A 还是方案 B？',
    '下周什么时候方便？','明天还是明天？','授权之后还是这样','授权之后还是这样。',
    '开会吗？','你负责交付和验收？','@所有人 大家有无问题']) {
    const t=job('choice','waiting_owner',{incoming,question:'你怎么决定？'});
    assert.deepEqual(replyDirections(t),[]);
    assert.deepEqual(replyDirections({...t,suggestions:['自定义方向']}),['自定义方向']);
  }
});

test('the current handoff controls a held message, even with a reason saved by an older version', () => {
  const held=job('held','waiting_owner',{incoming:'授权之后还是这样',ownerReview:'owner_speaking',
    reason:'本人正在会话中，请核对这条新来信。'});
  const row=(takenOver,autoUntil)=>conversationQueue([held],[],[],[
    {chatId:held.chatId,takenOver,autoUntil,draftOnly:true}]).decisions[0];
  const timed=row(true,1000);
  assert.equal(timed.review.kind,'owner');
  assert.equal(timed.review.label,'待起草');
  assert.doesNotMatch(timed.summary,/本人正在|暂停|重新起草|补充/);
  assert.deepEqual(replyDirections(held),[]);
  assert.equal(row(true,null).review.label,'由你回复');
  const resumed=row(false,null);
  assert.equal(resumed.review.kind,'pending');
  assert.doesNotMatch(resumed.summary,/本人正在|暂停|重新起草|补充/);
  assert.equal(resumed.key,timed.key);
});

test('owner speech on older versions is a single reply check even for a custom reply policy', () => {
  const task=job('held','waiting_owner',{ownerReview:'owner_speaking',reason:'检测到本人发言，尚未确认已回复此事项。',
    source:{type:'message',messageIds:['a']},pendingCalls:[]});
  for(const takenOver of [true,false]){
    const policy={chatId:task.chatId,takenOver,autoUntil:1000,draftOnly:false,actions:['reply']};
    const row=conversationQueue([task],[],[],[policy]).decisions[0];
    assert.deepEqual(row.review,{kind:'check-reply',label:'待确认',prompt:'这条消息还需要回复吗？'});
    assert.ok(canRequestDraft(task,policy));
    assert.equal(canRequestDraft({...task,pendingCalls:[{name:'calendar_create'}]},policy),false);
    const merged={...task,source:{type:'message',messageIds:['a','b','c']}};
    assert.equal(turnSize(merged),3);
    assert.equal(conversationQueue([merged],[],[],[policy]).decisions[0].summary,'这 3 条消息还需要回复吗？');
  }
});

test('merged messages have one visible decision and a single history entry when handled',()=>{
  const old=job('old','cancelled',{mergedInto:'next'});
  const next=job('next','waiting_owner',{source:{type:'message',messageIds:['a','b']}});
  const queue=conversationQueue([old,next],[]);
  assert.equal(queue.all.length,1);
  assert.equal(queue.done.length,0);
  assert.equal(turnSize(queue.all[0].task),2);
  const handled=conversationQueue([old,{...next,status:'completed'}],[]);
  assert.equal(handled.count,0);
  assert.deepEqual(handled.done[0].records.map(t=>t.taskId),['next']);
});

test('the card keeps its turn through reorder and draft changes, then advances to an existing neighbour',()=>{
  const rows=(...ids)=>conversationQueue(ids.map((id,index)=>job(id,'waiting_owner',{
    source:{type:'message',messageIds:['om_'+id]},updatedAtMs:50-index,
  })),[]).all;
  const before=rows('first','current','third');
  const key=before[1].key;
  assert.equal(nextIssueKey(before,''),before[0].key);
  assert.equal(nextIssueKey(rows('new','third','current','first'),key,before),key);
  const draft=conversationQueue([before[1].task],[approval('current')]).all[0];
  assert.equal(nextIssueKey([before[0],draft,before[2]],key,before),draft.key);
  assert.equal(nextIssueKey(rows('new','first','third'),key,before),before[2].key);
  assert.equal(nextIssueKey(rows('new','first'),key,before),before[0].key);
  assert.equal(nextIssueKey([],key,before),'');
  const approvals=conversationQueue([before[1].task],[approval('current'),{
    ...approval('current','calendar_create'),approvalId:'other-approval',
  }]).all;
  assert.equal(nextIssueKey(approvals,approvals[1].key,approvals),approvals[1].key);
});

test('a repeated pointer click cannot act on a replacement turn even if the webview restarts its click count',()=>{
  const guard=useTurnClickGuard();
  function click(key,timeStamp,clientX,detail=1,action=true) {
    let cancelled=false,stopped=false;
    guard({target:{closest:()=>action},timeStamp,clientX,clientY:70,detail,
      preventDefault(){cancelled=true;},stopPropagation(){stopped=true;}},key);
    assert.equal(cancelled,stopped);
    return !cancelled;
  }
  assert.ok(click('skip',100,20));
  assert.ok(!click('draft',180,22));
  assert.ok(!click('draft',250,20,2));
  assert.ok(click('draft',275,20,0),'keyboard activation');
  assert.ok(click('draft',300,100),'a different target position');
  assert.ok(click('draft',310,100),'same turn');
  assert.ok(click('another',1500,100),'deliberate later click');
  assert.ok(click('another',1550,16,1,false),'explicit navigation');
  assert.ok(click('selected',1600,100),'intentional click after navigation');
});

test('quick no-reply confirms only the displayed skip decision, including a merged turn',()=>{
  const skip=job('current','waiting_owner',{ownerReview:'skip',source:{type:'message',messageIds:['a','b']},informationVersion:7});
  const other=job('other','waiting_owner',{updatedAtMs:1});
  const row=conversationQueue([skip,other],[]).conversations[0];
  assert.equal(row.issues.length,2);
  const shown=row.issues[0];
  assert.equal(turnSize(shown.task),2);
  assert.deepEqual(noReplyDecision(shown),{action:'dismiss',taskId:'current',version:7,note:''});
  assert.equal(noReplyDecision(shown,'有未提交的补充'),undefined);
  assert.deepEqual(noReplyDecision(shown,'  '),noReplyDecision(shown));
  assert.equal(noReplyDecision({...shown,heldDraft:approval('current')}),undefined);
  assert.equal(noReplyDecision(row.issues[1]),undefined);
  assert.equal(noReplyDecision(undefined),undefined);
  for (const patch of [
    {ownerReview:'aged',reason:shown.summary},{ownerReview:'broadcast'},{ownerReview:'owner_speaking'},
    {question:'你希望何时回复？'},{hasPendingCalls:true},{status:'unknown'},{status:'queued'},
    {status:'failed'},{informationVersion:undefined},{bodyDeleted:true},
  ]) assert.equal(noReplyDecision(conversationQueue([{...skip,...patch}],[]).all[0]),undefined,JSON.stringify(patch));
  assert.equal(noReplyDecision(conversationQueue([skip],[approval(skip.taskId)]).all[0]),undefined);
  assert.equal(noReplyDecision(conversationQueue([skip],[],[{chatId:skip.chatId,takenOver:true}]).all[0]),undefined);
});

test('a real question, a first draft, a discarded draft and an unknown result are distinct', () => {
  const review=(options,status='waiting_owner')=>conversationQueue([job('item',status,options)],[]).decisions[0].review;
  assert.equal(review({question:'周几方便？'}).kind,'question');
  assert.equal(review({question:'   '}).kind,'pending');
  assert.equal(review({ownerReview:'skip'}).kind,'pending');
  assert.equal(review({ownerReview:'aged'}).kind,'pending');
  assert.equal(review({ownerReview:'declined'}).kind,'redraft');
  assert.equal(review({ownerReview:'draft_failed'}).kind,'retry');
  assert.equal(review({ownerReview:'draft_failed',question:'尚未回答的问题'}).kind,'question');
  assert.equal(review({pauseSource:'reply_declined'},'paused').kind,'redraft');
  assert.equal(review({hasPendingCalls:true}).kind,'redraft');
  assert.equal(review({question:'旧问题'},'unknown').kind,'unknown');
});

test('personal handling holds one turn through takeover and a verified reply without hiding requested assistance', () => {
  const humanHandling={kind:'physicalAction',necessity:'required',summary:'现场查验设备',reason:'需要在场核对实物。'};
  const item=job('onsite','waiting_owner',{humanHandling,ownerReview:'human'});
  const second=job('other','waiting_owner',{question:'几点开会？'});
  const stale=approval(item.taskId);
  const queue=conversationQueue([item,second],[stale]);
  assert.equal(queue.count,1);
  assert.equal(queue.replies.length,0);
  assert.deepEqual(queue.conversations[0].issues.map(i=>i.review.kind),['human','question']);
  assert.equal(noReplyDecision(queue.decisions[0]),undefined);
  const view=patch=>conversationQueue([{...item,...patch}],[stale]).all[0];
  assert.equal(view({}).review.prompt,'需要你亲自处理');
  assert.equal(view({humanHandling:{...humanHandling,necessity:'recommended'}}).review.prompt,'建议你亲自处理');
  const handling=view({ownerReview:'handling',humanReplied:true});
  assert.equal(handling.review.prompt,'已回复，事项仍待处理');
  assert.equal(canRequestDraft(handling.task,{draftOnly:true}),false);
  assert.equal(view({ownerReview:undefined,question:'几点过去？'}).review.kind,'question');
  assert.equal(view({ownerReview:undefined}).approval,stale);
  assert.equal(view({status:'unknown'}).review.kind,'unknown');
  const done=conversationQueue([{...item,status:'completed'}],[]);
  assert.equal(done.count,0);
  assert.equal(done.done.length,1);
  assert.equal(done.done[0].task.humanHandling,undefined);
});

test('only current model options are offered and stale approvals cannot replace a question', () => {
  const question = job('release','waiting_owner',{question:'什么时候可以上线？', incoming:'有两项还没测完，怎么安排？'});
  const status=(t,draftOnly)=>conversationQueue([t],[],[],[{chatId:t.chatId,draftOnly}]).decisions[0].review.label;
  assert.equal(status(question,true),'待你决定');
  const fact = {...question,questionKind:'fact',question:'你去税务了吗？',suggestions:['去了','没去']};
  assert.equal(status(fact,true),'待你补充');
  assert.deepEqual(replyDirections(fact),['去了','没去']);
  const waiting = conversationQueue([fact],[approval('release')]);
  assert.equal(waiting.replies.length,0);
  assert.equal(waiting.decisions[0].review.prompt,fact.question);
  assert.equal(status(question,false),'待补充');
  assert.equal(status({...question,status:'waiting_information'},true),'待你决定');
  assert.equal(conversationQueue([question],[],[],[{chatId:question.chatId,actions:['reply']}]).decisions[0].review.label,'待你决定');
  const suggestions = ['核实剩余两项测试再定日期', '先安排不受影响的部分'];
  assert.deepEqual(replyDirections({...question,suggestions}),suggestions);
  assert.deepEqual(replyDirections({...question,incoming:'周一还是周二？'}),[]);
  assert.deepEqual(replyDirections(question),[]);
  assert.deepEqual(replyDirections({...question,status:'unknown',suggestions}),[]);
  assert.deepEqual(replyDirections({...question,status:'running',suggestions}),[]);
  const expired = replyDirections({...question,question:undefined,suggestions});
  assert.deepEqual(expired,[]);
  assert.deepEqual(replyDirections({...question,suggestions:[' A ','A',' B ','C','D']}),['A','B','C']);
  const current=conversationQueue([question],[approval('release')]);
  assert.equal(current.replies.length,0);
  assert.equal(current.decisions[0].review.kind,'question');
  assert.deepEqual(replyDirections({...question,question:undefined,incoming:'开会吗？'}),[]);
  assert.deepEqual(replyDirections({...question,bodyDeleted:true}),[]);
  assert.deepEqual(replyDirections({...question,status:'cancelled'}),[]);
});

test('a viewer stays on one source throughout drafting while edits stay version-bound',()=>{
  const source={type:'message',messageIds:['om_request']};
  const t=job('question','waiting_owner',{source,question:'日期？'});
  const updates=[t,...['queued','running','waiting_owner'].map(status=>({...t,status,question:undefined,
    renewedAtMs:5,informationVersion:3,pendingCalls:[]}))];
  const items=updates.map((task,i)=>{
    const q=conversationQueue([task],i===3?[approval('question')]:[]);
    assert.equal(q.count,1);
    assert.equal(q.done.length,0);
    assert.equal(q.all.length,1);
    if (progressLabel(task)) assert.equal(q.conversations[0].summary,t.incoming);
    return q.all[0];
  });
  assert.equal(new Set(items.map(reviewIdentity)).size,1);
  assert.notEqual(items[0].key,items[1].key);
  assert.notEqual(items[2].key,items[3].key);
  assert.match(items[1].summary,/等待起草，尚未发送/);
  assert.equal(items[2].summary,'正在生成草稿。');
  assert.equal(progressLabel({...updates[2],hasPendingCalls:true}),'处理中');
  assert.equal(progressLabel({...updates[2],pendingCalls:[{}]}),'处理中');
  assert.equal(progressLabel(items[3].task),'');
  const next=conversationQueue([{...t,source:{...source,messageIds:['om_request','om_new']}}],[]).all[0];
  assert.notEqual(reviewIdentity(items[0]),reviewIdentity(next));
});

test('document progress, deduplication and draft remain on the same conversation', () => {
  const t=job('materials','running',{incoming:'请比较这两份方案',cloudDocuments:[]});
  const current = () => conversationQueue([t],[]).conversations[0].summary;
  assert.equal(current(),'正在读取云文档');
  t.cloudDocuments=[{status:'read'},{sameAs:1},{status:'permission'}];
  assert.equal(current(),'已核对 2 份云文档，正在分析。');
  t.status='queued';
  t.reason='正在读取云文档，稍后自动继续。';
  assert.equal(current(),t.reason);
  t.status='waiting_owner';
  assert.equal(conversationQueue([t],[approval('materials')]).conversations[0].summary,t.incoming);
});

test('image read progress stays visible in pending until the one draft arrives', () => {
  const reason = '已读取 3/6 张图片，稍后自动继续。';
  const t = job('photos', 'queued', {reason, incoming:'[图片]', imageSources:Array(6).fill('om_one')});
  const pending = conversationQueue([t], []);
  assert.equal(pending.count, 1);
  assert.equal(pending.decisions[0].summary, reason);
  assert.equal(pending.conversations[0].summary, reason);
  const running = conversationQueue([{...t, status:'running', reason:null}], []);
  assert.equal(running.conversations[0].summary, '正在处理 6 张图片');
  const review = conversationQueue([{...t, status:'waiting_owner'}], [approval('photos')]);
  assert.equal(review.count, 1);
  assert.equal(review.decisions.length, 0);
  assert.equal(review.replies.length, 1);
  assert.equal(review.conversations[0].summary, '[图片]');
});

test('owner speech retires drafts and decisions even with a lagging approval page', () => {
  const reason = '你已发言，已取消本轮回复';
  const older = ['draft','choice','focus'].map(id=>job(id,'cancelled',{
    reason, businessKey:id==='focus'?'focus-reply:focus':'inbox:'+id, ownerReview:'owner_speaking',
  }));
  const follow = job('next','waiting_owner',{question:'哪个时间合适？'});
  const receipt = job('receipt','unknown');
  const pending = [approval('draft'),approval('focus'),approval('receipt'),{...approval('next'),informationVersion:1}];
  const queue = conversationQueue([...older,follow,receipt],pending);
  assert.equal(queue.replies.length,0);
  assert.deepEqual(queue.decisions.map(row=>row.task.taskId),['next','receipt']);
  assert.equal(queue.decisions[0].summary,'哪个时间合适？');
  assert.deepEqual(queue.done[0].records.map(t=>t.reason),[reason,reason,reason]);
  assert.equal(conversationQueue(older,pending.slice(0,2)).count,0);
});
