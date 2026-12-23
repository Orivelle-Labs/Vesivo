import type { IncomingTraffic, TrafficBucket, ClientSnapshot } from '../shared/ipc';
import type { UpcomingTask, LearnedNote } from '../shared/agent';

const pad = (n:number) => String(n).padStart(2,'0');
export function dueLabel(task:UpcomingTask, now:number) {
  const timed = task.dueAtMs != null;
  if (!timed && !task.dueDay) return '';
  const date = timed ? new Date(task.dueAtMs!) : new Date(task.dueDay+'T00:00:00');
  const today = new Date(now), tomorrow = new Date(now);
  tomorrow.setDate(today.getDate()+1);
  const day = date.toDateString() === today.toDateString() ? '今天'
    : date.toDateString() === tomorrow.toDateString() ? '明天'
    : (date.getFullYear() !== today.getFullYear() ? date.getFullYear()+'/' : '') + (date.getMonth()+1)+'/'+date.getDate();
  return day + (timed ? ' '+pad(date.getHours())+':'+pad(date.getMinutes()) : '');
}
export function noteLabel(note:LearnedNote) {
  return note.category ? ({style:'交流风格',experience:'经验',habit:'习惯',knowledge:'知识'})[note.category] : '回复复盘';
}
export function learningStatus(s: ClientSnapshot | null, now:number) {
  const cfg = s?.agent.learning;
  if (!s || !cfg?.enabled) return '回复学习未开启';
  if (!s.model?.ready || cfg.modelFingerprint !== s.model.fingerprint) return '请核对学习模型';
  if (cfg.running) return '正在总结';
  if (cfg.error) return '学习未完成，查看原因';
  const paused = s.runtime.paused || s.runtime.sleeping || !s.agent.enabled;
  if (cfg.scheduled === false) {
    if (!cfg.weekly) return '仅手动学习';
    if (paused) return '定期整理已暂停';
    return '每周'+'日一二三四五六'[cfg.weekDay]+' '+pad(cfg.weeklyHour??cfg.hour)+':00 整理';
  }
  if (paused) return '定期总结已暂停';
  const next = new Date(now).getHours() >= cfg.hour ? '明天' : '今天';
  return '下次学习　'+next+' '+pad(cfg.hour)+':00';
}

const total = (rows:TrafficBucket[]) => rows.reduce((sum,row) => ({
  p2p:sum.p2p+row.p2p, group:sum.group+row.group, mentions:sum.mentions+row.mentions,
}), {p2p:0,group:0,mentions:0});
export function trafficSeries(data:IncomingTraffic | undefined, week:boolean, now:number) {
  const today = new Date(now);
  today.setHours(0,0,0,0);
  const days = data?.days ?? Array.from({length:7},(_,i)=>{
    const d = new Date(today);
    return {p2p:0,group:0,mentions:0,start:d.setDate(today.getDate()+i-6)};
  });
  const hour = new Date(now).getHours();
  const hours = data?.hours ?? [];
  const first = hours.findIndex(r => r.group+r.p2p>0);
  // Cover the whole day, including early traffic, with at most eight labels.
  const start = Math.max(0, Math.min(hour-6, first < 0 ? hour : first));
  const step = Math.ceil((hour-start+1)/8);
  const bins = week ? days.map((row,i)=>{
    const d = new Date(row.start);
    return {...row,label:i===6?'今天':(d.getMonth()+1)+'/'+d.getDate(),range:d.toLocaleDateString('zh-CN')};
  }) : Array.from({length:Math.max(step===1 ? 7 : 1,Math.ceil((hour+1-start)/step))},(_,i)=>{
    const h = start+i*step;
    const label = pad(h)+':00';
    return {...total(hours.slice(h,h+step)),label,range:label+'–'+pad(Math.min(h+step,24))+':00'};
  });
  const counts = total(bins);
  const peak = Math.max(1,...bins.map(b=>b.p2p+b.group));
  const unit = 10**Math.max(0,Math.floor(Math.log10(peak/3)));
  const tick = Math.ceil(peak/(3*unit))*unit;
  return {...counts,bins,tick,active:(week?data?.activeWeek:data?.activeToday)??0};
}
