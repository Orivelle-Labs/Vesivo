import test from 'node:test';
import assert from 'node:assert/strict';
import { activityGroups, conversationQueue, decisionChoices } from '../../../client/conversations.ts';

const job = (taskId, status, options = {}) => ({
  taskId, businessKey:'inbox:' + taskId, chatId:'oc_shared', informationVersion:2,
  incoming:'合成消息', updatedAtMs:10, status, ...options,
});
const approval = (taskId, toolName='messages_reply') => ({
  approvalId:'approval-' + taskId, taskId, toolName, digest:'draft', policyVersion:1,
  chatId:'oc_shared', status:'pending',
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
  assert.equal(queue.count, 6);
  assert.deepEqual(queue.replies.map(r=>r.task.taskId), ['reply']);
  assert.deepEqual(queue.decisions.map(r=>r.task.taskId), ['action','question','expired','unknown','failed']);
  assert.equal(queue.decisions[1].summary, '哪天？');
  assert.equal(queue.decisions[2].summary, '草稿已过期');
  assert.deepEqual(queue.done.map(r=>r.task.taskId),['done','skipped','manual','declined']);
  assert.equal(new Set([...queue.replies,...queue.decisions].map(r=>r.key)).size,queue.count);
});

test('a change in approval digest, policy or information version discards the old edit identity', () => {
  const a = approval('same');
  const key = item => conversationQueue([], [item]).replies[0].key;
  for (const change of [{digest:'new'}, {policyVersion:2}, {approvalId:'new'}]) assert.notEqual(key(a),key({...a,...change}));
  const note = version => conversationQueue([job('question','waiting_information',{informationVersion:version})],[]).decisions[0].key;
  assert.notEqual(note(1),note(2));
});

test('activity mixes groups and contacts in last speech order, without showing muted groups', () => {
  const item = (chatId,chatType,atMs) => ({chatId,chatType,activity:atMs?{kind:'message',atMs,preview:'合成摘要'}:undefined});
  const recent = [item('old','p2p')];
  const groups = activityGroups([item('a','group',5),item('b','group',10),item('c','p2p',7)], recent, false);
  assert.deepEqual(groups.map(g=>g.rows.map(r=>r.chatId)),[['b','c','a']]);
  assert.equal(groups[0].rows[0].summary,'合成摘要');
  const own={...item('a','group',5),lastMessageAtMs:12};
  const muted={...item('silent','group',14),muted:true};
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

test('quick choices are present in the incoming message and never invented for open questions', () => {
  assert.deepEqual(decisionChoices('周二上午和周三下午，你哪个时间方便？'),['周二上午','周三下午']);
  assert.deepEqual(decisionChoices('方案 A 还是方案 B？'),['方案 A','方案 B']);
  assert.deepEqual(decisionChoices('下周什么时候方便？'),[]);
  assert.deepEqual(decisionChoices('明天还是明天？'),[]);
});
