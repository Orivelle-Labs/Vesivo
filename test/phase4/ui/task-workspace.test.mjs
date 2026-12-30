import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { completedDeletion, localDay, dayName, taskDate, taskLists, taskGroups, taskSources, taskTab } from '../../../client/tasks.ts';

const today='2026-12-31';
const at = (day,h=12) => new Date(2026,11,day,h,0,0,0).getTime();
const task = (id,props={})=>({
  taskId:id,title:id,updatedAtMs:at(31),chatId:'oc_room',instruction:'',localOnly:true,
  businessKey:'local:'+id,source:{type:'owner_gui',messageIds:[]},status:'waiting_information',...props
});
const names = new Map([['oc_room','产品项目组']]);

test('local calendar days, timed work and undated items stay ordered across the new year',()=>{
  const jobs=[
    task('未设置'),task('仅日期',{dueDay:today}),task('明早',{dueAtMs:at(32,9)}),
    task('下午',{dueAtMs:at(31,16)}),task('昨天',{dueDay:'2026-12-30'}),task('上午',{dueAtMs:at(31,9)})
  ];
  const groups=taskGroups(taskLists(jobs,names,new Set(),'').todo,'todo',today);
  assert.deepEqual(groups.map(g=>g.label),['昨天','今天','明天','未设日期']);
  assert.deepEqual(groups.map(g=>g.overdue),[true,false,false,false]);
  assert.deepEqual(groups[1].rows.map(r=>r.task.taskId),['上午','下午','仅日期']);
  assert.equal(dayName(localDay(at(31),2),today),'2027年1月2日');
  assert.equal(taskDate(jobs[1],today),'今天截止');
  assert.equal(taskDate(jobs[2],today),'明天 09:00 截止');
  assert.equal(taskDate({...jobs[2],localOnly:false},today),'明天 09:00 跟进');
});

test('completed items group by completion time and search matches notes, conversation and original words',()=>{
  const jobs=[task('A',{status:'completed',dueDay:'2026-09-01',note:'备忘 Alpha'}),
    task('B',{status:'completed',updatedAtMs:at(30),instruction:'我的原话'}),
    task('C',{status:'completed',updatedAtMs:at(31,18)})];
  const find=q=>taskLists(jobs,names,new Set(),q).done;
  assert.deepEqual(find(' ALPHA ').map(r=>r.task.title),['A']);
  assert.deepEqual(find('原话').map(r=>r.task.title),['B']);
  assert.equal(find('产品').length,3);
  const groups=taskGroups(find(''),'done',today);
  assert.deepEqual(groups.map(g=>g.label),['今天完成','昨天完成']);
  assert.deepEqual(groups[0].rows.map(r=>r.task.title),['C','A']);
});

test('completed deletion binds exact IDs to the displayed version, including version zero',async()=>{
  const rows=[task('first',{status:'completed'}), task('reopened'),
    task('hidden',{status:'completed',bodyDeleted:true}),task('second',{status:'completed'})];
  const selection=['second','first'];
  assert.deepEqual(await completedDeletion(rows,selection,0),{workVersion:0,taskIds:selection});
  for (const ids of [[],['first','first'],['first','missing'],['first','reopened'],['first','hidden']]) {
    await assert.rejects(completedDeletion(rows,ids,0),/任务列表已变化/);
  }
});

test('oversized selections use the full work page order, including gaps for filtered and unchecked rows',async()=>{
  const rows=Array.from({length:800},(_,i)=>task('t'.repeat(150)+i,{
    title:i%8===0?'其他事项':'周报',status:i%8===1?'waiting_information':'completed',
    bodyDeleted:i%8===2,updatedAtMs:at(31)+i*1000,
  }));
  const matches=taskLists(rows,names,new Set(),'周报').done;
  const sorted=taskGroups(matches,'done',today).flatMap(group=>group.rows.map(row=>row.task.taskId));
  const selected=sorted.slice(0,-1); // The owner unchecks the oldest match.
  const expected=rows.filter((_,i)=>i%8>=3 && i!==3).map(t=>t.taskId);
  assert.deepEqual(selected,expected.toReversed());
  assert.ok(Buffer.byteLength(JSON.stringify(selected))>65536);
  const payload=await completedDeletion(rows,selected,27);
  assert.deepEqual(payload,{
    workVersion:27,
    selection:Buffer.from([0xf0,...Array(99).fill(0xf8)]).toString('base64'),
    selectionDigest:createHash('sha256').update(JSON.stringify(expected)).digest('hex'),
  });
  assert.ok(Buffer.byteLength(JSON.stringify(payload))<65536);
  const history=Array(60_001).fill(task('unrelated'));
  const across=await completedDeletion([...history,...rows],selected,27);
  const bits=Buffer.from(across.selection,'base64');
  assert.equal(bits.length,Math.ceil((history.length+rows.length)/8));
  assert.deepEqual([...history,...rows].filter((_,i)=>bits[i>>3] & (1<<(i%8))).map(t=>t.taskId),expected);
  assert.equal(across.selectionDigest,payload.selectionDigest);
  await assert.rejects(completedDeletion([...Array(360_000).fill(task('other')),...rows],selected,27),/分批删除/);
});

test('review candidates are isolated, unfinished operations and unknown receipts remain discoverable',()=>{
  const pending = new Set(['p']);
  for (const status of ['waiting_owner','failed','unknown']) assert.equal(taskTab(task('u',{status}),pending),'confirm');
  assert.equal(taskTab(task('p'),pending),'confirm');
  assert.equal(taskTab(task('a',{status:'paused'}),pending),'todo');
  assert.equal(taskTab(task('u',{bodyDeleted:true,status:'unknown'}),pending),'confirm');
  for (const props of [{bodyDeleted:true},{legacyCandidate:true},{status:'cancelled'}]) assert.equal(taskTab(task('c',props),pending),null);
});

test('only same-chat references are rendered. Captured messages and assistant echoes are not attributed to the owner',()=>{
  const t=task('a',{businessKey:'saved:x',instruction:'提取内容'});
  const refs=[
    {messageId:'outside',chatId:'oc_other',text:'其他会话'},
    {messageId:'p',chatId:'oc_room',source:'peer',senderName:'江林',text:'确认一下'},
    {messageId:'e',chatId:'oc_room',source:'agent_echo',text:'代为回复'},
    {messageId:'m',chatId:'oc_room',source:'self_unattributed',text:'原本的内容',bodyDeleted:true}
  ];
  const rows=taskSources(t,refs,'产品项目组',true);
  assert.deepEqual(rows.map(m=>m.author),['江林','青雀','我']);
  const threaded=refs.map(m=>({...m,threadId:m.messageId==='p'?'omt_A':'omt_B'}));
  assert.deepEqual(taskSources({...t,threadId:'omt_A'},threaded,'产品项目组',true).map(m=>m.id),['p']);
  assert.equal(rows[2].text,'消息已删除');
  assert.equal(taskSources(t,[],'产品项目组',true)[0].me,false);
  assert.equal(taskSources({...t,localOnly:false},refs,'产品项目组',true).at(-1).tag,'我的要求');
  const generated=taskSources({...t,localOnly:false,businessKey:'commitment:1'},refs,'产品项目组',true);
  assert.equal(generated.at(-1).me,false);
  assert.equal(generated.at(-1).tag,'任务说明');
  assert.deepEqual(taskSources({...t,bodyDeleted:true},refs,'产品项目组',true),[]);
});

test('a completed automatic task retains the promise and marks the exact reply until reopened',()=>{
  const source={type:'owner_gui',messageIds:['promise','done']};
  const result={evidence:{messageIds:['done'],source:'owner_message',atMs:at(30,10)}};
  const t=task('check',{status:'completed',source,result});
  const refs=[
    {messageId:'ask',chatId:'oc_room',source:'peer',text:'归属需要调整吗？'},
    {messageId:'promise',chatId:'oc_room',source:'self_unattributed',text:'我看看'},
    {messageId:'done',chatId:'oc_room',source:'self_unattributed',text:'这个已更新了'},
  ];
  const rows=taskSources(t,refs,'项目',false);
  assert.deepEqual(rows.map(r=>r.tag),['','我的原话','完成依据']);
  assert.equal(taskTab(t,new Set()),'done');
  assert.equal(taskDate(t,today),'昨天 10:00 完成');
  const reopened={...t,status:'waiting_information',result:null};
  assert.equal(taskTab(reopened,new Set()),'todo');
  assert.equal(taskSources(reopened,refs,'项目',false)[2].tag,'我的原话');
  assert.equal(taskSources(t,[{...refs[2],deleted:true}],'项目',false)[0].text,'消息已删除');
});
