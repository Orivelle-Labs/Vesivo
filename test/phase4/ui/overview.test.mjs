import test from 'node:test';
import assert from 'node:assert/strict';
import { trafficSeries, learningStatus, dueLabel } from '../../../client/overview.ts';

test('today and week keep early messages, distinct active chats, and an integral scale at any hour',()=>{
 for(let hour=0;hour<24;hour++) {
  const d=new Date(2026,11,18,hour);
  const hours=Array.from({length:24},(_,i)=>({p2p:i<=hour?3:0,group:i<=hour?5:0,mentions:i<=hour?1:0}));
  const days=Array.from({length:7},(_,i)=>({p2p:9,group:3,mentions:2,start:new Date(2026,11,12+i).getTime()}));
  const data={hours,days,activeToday:3,activeWeek:9};
  const today=trafficSeries(data,false,d.getTime());
  assert.equal(today.p2p,3*(hour+1));assert.equal(today.group,5*(hour+1));
  assert.equal(today.active,3);assert.equal(today.mentions,hour+1);
  assert.ok(today.bins.length<=8 && today.bins.every(b=>b.label<'24:00' && b.p2p+b.group<=today.tick*3));
  const week=trafficSeries(data,true,d.getTime());
  assert.equal(week.active,9);assert.equal(week.mentions,14);assert.equal(week.bins.at(-1).label,'今天');
 }
 assert.equal(trafficSeries(undefined,false,Date.now()).tick,1);
});
test('overview dates retain day precision and reflect the processing switch and actual learning configuration',()=>{
 const now=new Date(2026,11,18,14,0).getTime();
 assert.equal(dueLabel({dueDay:'2026-12-19'},now),'明天');
 assert.equal(dueLabel({dueAtMs:now},now),'今天 14:00');
 const s={model:{fingerprint:'m',ready:true},runtime:{paused:false},agent:{enabled:true,learning:{enabled:true,modelFingerprint:'m',hour:19,used:1,limit:3}}};
 assert.match(learningStatus(s,now),/今天 19:00/);
 s.agent.learning.used=3;assert.match(learningStatus(s,now),/今天 19:00/);
 assert.match(learningStatus(s,now+6*3600000),/明天 19:00/);
 s.agent.enabled=false;assert.match(learningStatus(s,now),/已暂停/);
 s.agent.enabled=true;s.runtime.paused=true;assert.match(learningStatus(s,now),/已暂停/);
});

test('weekly organization and manual failures do not advertise a disabled daily run',()=>{
 const now=new Date(2026,11,18,14,0).getTime();
 const learning={enabled:true,scheduled:false,weekly:true,weekDay:1,weeklyHour:10,hour:19,modelFingerprint:'m'};
 const s={model:{fingerprint:'m',ready:true},runtime:{paused:false},agent:{enabled:true,learning}};
 assert.match(learningStatus(s,now),/周一 10:00.*整理/);
 learning.weekly=false;
 assert.equal(learningStatus(s,now),'仅手动学习');
 learning.error='本批学习未完成';
 assert.match(learningStatus(s,now),/未完成/);
});
