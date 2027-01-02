import type { AgentTask, TaskMessage } from '../shared/agent';
import type { MethodMap } from '../shared/ipc';
import { needsAttention } from './agent.ts';
import { completedFeedback, delegationTab } from './delegation.ts';

export const taskTabs = {todo:'待办', confirm:'待确认', done:'已完成'} as const;
export type TaskTab = keyof typeof taskTabs;

// The worker accepts a 64 KiB request. Large selections stay atomic by using
// the original tasks.work order (never the filtered or date-sorted UI order).
export async function completedDeletion(rows:readonly AgentTask[], taskIds:readonly string[],
    workVersion:number):Promise<MethodMap['tasks.deleteCompleted']> {
  const ids = new Set(taskIds);
  const ordered = rows.filter(t=>ids.has(t.taskId) && t.status==='completed' && !t.bodyDeleted);
  if (!ids.size || ids.size!==taskIds.length || ordered.length!==ids.size) throw new Error('任务列表已变化');
  const encodedSize = JSON.stringify(taskIds).length;
  if (encodedSize<=60000) return {workVersion,taskIds:[...taskIds]};
  // One bit per row, low bit first. Leave headroom for both the request
  // envelope and the returned snapshot with the committed row IDs.
  if (rows.length>360000 || encodedSize>4*1024*1024) throw new RangeError('所选任务过多，请分批删除。');
  const mask = new Uint8Array(Math.ceil(rows.length/8));
  rows.forEach((task,index)=>{ if (ids.has(task.taskId)) mask[index>>3]|=1<<(index%8); });
  const selection = btoa(String.fromCharCode(...mask));
  const bytes = new TextEncoder().encode(JSON.stringify(ordered.map(t=>t.taskId)));
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256',bytes));
  const selectionDigest = Array.from(hash,b=>b.toString(16).padStart(2,'0')).join('');
  return {workVersion,selection,selectionDigest};
}
export const taskTitle = (t:AgentTask) => t.bodyDeleted ? '任务正文已删除' : t.title || '待整理任务';
export const taskRoom = (t:AgentTask, names:Map<string,string>) => t.chatId ? names.get(t.chatId) || '关联会话' : t.delegation ? '青雀委托' : '手动创建';

// The same personal task can move between waiting, review and action. Its
// stored participation must not revive review controls after pause or closure.
type ParticipationTask = Pick<AgentTask,'status'|'participation'>;
export function participationReview(t:ParticipationTask) {
  return t.status==='waiting_information' && (t.participation==='confirm' || t.participation==='progress');
}
export function waitingForProgress(t:ParticipationTask) {
  return t.status==='waiting_information' && (t.participation==='waiting' || t.participation==='watch');
}
export function participationLabel(t:ParticipationTask) {
  if (t.status!=='waiting_information' || !t.participation) return '';
  return {action:'待我处理',confirm:'可能需要我跟进',waiting:'等待进展',watch:'等待结论',progress:'有新进展'}[t.participation];
}
export function taskTab(t:AgentTask, pending:Set<string>):TaskTab | null {
  if (t.legacyCandidate || t.status==='cancelled' || (t.bodyDeleted && t.status!=='unknown')) return null;
  if (t.status==='completed') return 'done';
  if (t.delegation) return delegationTab(t.delegation.stage);
  return participationReview(t) || needsAttention(t.status) || pending.has(t.taskId) ? 'confirm' : 'todo';
}

const pad = (n:number) => String(n).padStart(2,'0');
export function localDay(at:number, plus = 0) {
  const d = new Date(at);
  if (plus) d.setDate(d.getDate()+plus);
  return [d.getFullYear(), pad(d.getMonth()+1), pad(d.getDate())].join('-');
}
export function dayName(day:string, today:string) {
  if (!day) return '未设日期';
  if (day===today) return '今天';
  const anchor = new Date(today+'T12:00:00').getTime();
  if (day===localDay(anchor,1)) return '明天';
  if (day===localDay(anchor,-1)) return '昨天';
  const [y,m,d] = day.split('-');
  return (today.startsWith(y+'-') ? '' : y+'年')+Number(m)+'月'+Number(d)+'日';
}
export function timeName(at:number) {
  const d = new Date(at);
  return pad(d.getHours())+':'+pad(d.getMinutes());
}
export function fromOwnerReply(t:AgentTask) {
  return !!t.localOnly && t.businessKey.startsWith('local:');
}
function completionEvidence(t:AgentTask) {
  if (!fromOwnerReply(t) || t.status!=='completed') return;
  const evidence = (t.result as {evidence?:{source?:string;messageIds?:string[];atMs?:number}} | null)?.evidence;
  if (evidence?.source==='owner_message' && evidence.messageIds?.length===1
      && t.source.messageIds.includes(evidence.messageIds[0])) return evidence;
}
function completedAt(t:AgentTask) {
  // Neither a new reply nor marking it read changes when the assignment ended.
  const result=t.result as {evidence?:{confirmedAtMs?:number}}|null;
  const confirmed=t.delegation && result?.evidence?.confirmedAtMs;
  return confirmed ?? completionEvidence(t)?.atMs ?? t.updatedAtMs;
}
function timing(t:AgentTask) {
  const at = t.status==='completed' ? completedAt(t) : t.dueAtMs;
  return {day: at==null ? t.dueDay || '' : localDay(at), time:at==null ? '' : timeName(at)};
}
export function taskDate(t:AgentTask, today:string) {
  const {day,time} = timing(t);
  const kind = t.status==='completed' ? '完成' : t.localOnly && !t.participation ? '截止' : '跟进';
  if (!day) return '未设'+kind+'时间';
  return dayName(day,today) + (time ? ' '+time+' ' : '') + kind;
}

export interface TaskRow { task:AgentTask; room:string; day:string; time:string; }
export function taskLists(tasks:AgentTask[], names:Map<string,string>, pending:Set<string>, search:string, labels?:Map<string,string>) {
  const results:Record<TaskTab,TaskRow[]> = {todo:[],confirm:[],done:[]};
  const q = search.trim().toLowerCase();
  for (const task of tasks) {
    const tab = taskTab(task,pending);
    if (!tab) continue;
    const room = taskRoom(task,names);
    if (q && ![taskTitle(task),room,task.instruction,task.note,task.completionCriteria,task.lastProgress,
      task.delegation?.summary,task.delegation?.blocker,labels?.get(task.chatId),
      ...(task.delegation?.contacts ?? []).flatMap(c=>[names.get(c.chatId),labels?.get(c.chatId)])]
      .some(s=>s?.toLowerCase().includes(q))) continue;
    results[tab].push({task,room,...timing(task)});
  }
  return results;
}
export function taskGroups(rows:TaskRow[], tab:TaskTab, today:string) {
  const buckets = new Map<string,TaskRow[]>(), unread:TaskRow[]=[], waiting:TaskRow[]=[];
  for (const row of rows) {
    if (tab==='todo' && waitingForProgress(row.task)) {
      waiting.push(row);
      continue;
    }
    const feedback=tab==='done' && completedFeedback(row.task);
    if (feedback && feedback.unread) {
      const at=feedback.atMs;
      const when=at==null?'':(localDay(at)===today?'':dayName(localDay(at),today)+' ')+timeName(at);
      unread.push({...row,time:when});
      continue;
    }
    const group = buckets.get(row.day) ?? [];
    group.push(row);
    buckets.set(row.day,group);
  }
  const byDay=(a:string,b:string)=>a===b ? 0 : !a ? 1 : !b ? -1 : tab==='done' ? b.localeCompare(a) : a.localeCompare(b);
  const byTime=(a:TaskRow,b:TaskRow)=>(a.time||'99').localeCompare(b.time||'99') || b.task.updatedAtMs-a.task.updatedAtMs;
  const groups=[...buckets].sort(([a],[b])=>byDay(a,b))
    .map(([day,items])=>({
      day, label:dayName(day,today)+(tab==='done'?'完成':''),
      overdue:tab!=='done' && !!day && day<today,
      rows:items.sort(tab==='done' ? (a,b)=>completedAt(b.task)-completedAt(a.task) : byTime)
    }));
  if (unread.length) {
    const latest=(row:TaskRow)=>row.task.delegation?.feedback?.atMs ?? row.task.updatedAtMs;
    groups.unshift({day:'feedback',label:'新反馈',overdue:false,rows:unread.sort((a,b)=>latest(b)-latest(a))});
  }
  if (waiting.length) {
    waiting.sort((a,b)=>byDay(a.day,b.day) || byTime(a,b));
    groups.push({day:'waiting',label:'等待进展',overdue:false,rows:waiting.map(row=>({
      ...row,time:row.day ? [dayName(row.day,today),row.time].filter(Boolean).join(' ') : '',
    }))});
  }
  return groups;
}

export function taskSources(t:AgentTask, messages:TaskMessage[], room:string, group:boolean) {
  if (t.bodyDeleted) return [];
  const mine = fromOwnerReply(t);
  const completion = completionEvidence(t)?.messageIds?.[0];
  const generated = !t.localOnly && (t.businessKey.startsWith('commitment:') || 'ownerApprovalId' in t.source);
  const manual = !t.localOnly && !generated && t.source.type==='owner_gui';
  // Peer progress is evidence, never an owner statement. It remains separate
  // even when two senders quote the same original text.
  const progress = t.participation==='progress' && t.contextMessageIds?.at(-1);
  const rows = messages.filter(m=>m.chatId===t.chatId && (!t.threadId || !m.threadId || m.threadId===t.threadId)).map(m=>{
    const me = m.source==='self_unattributed';
    const author = me ? '我' : m.source==='agent_echo' ? '青雀' : m.senderName || (group ? '群成员' : room);
    const tag = m.deleted || m.bodyDeleted ? '' : completion===m.messageId ? '完成依据'
      : progress===m.messageId && m.source==='peer' ? '最新进展'
      : me && t.source.messageIds.includes(m.messageId) ? '我的原话' : '';
    return {id:m.messageId,me,author,at:m.createTimeMs,tag,
      text:m.deleted || m.bodyDeleted ? '消息已删除' : m.text || (m.msgType==='image' ? '图片消息' : '暂无文字内容')};
  });
  // A client instruction is distinct from later evidence attached by a tool.
  // Captured peer messages must never be presented as something the owner wrote.
  if (t.instruction && (manual || generated || (!rows.length && !!t.chatId))) {
    rows.push({id:'instruction',me:!!(manual || mine),author:manual || mine ? '我' : generated ? '青雀' : '会话记录',
      tag:manual ? '我的要求' : generated ? '任务说明' : mine ? '我的原话' : '',at:manual || generated ? t.createdAtMs : 0,text:t.instruction});
  }
  return rows;
}

export function taskSourcePreview(t:AgentTask, rows:ReturnType<typeof taskSources>) {
  if (rows.length<=3) return rows;
  if (!t.participation) return [rows[0],...rows.slice(-2)];
  // Keep the owner's own words beside the new evidence, even after a long exchange.
  const owner=rows.find(r=>r.id===t.source.messageIds[0]);
  const evidence=rows.find(r=>r.tag==='最新进展' || r.tag==='完成依据');
  const priority=[owner,evidence,rows[0],rows.at(-1),rows.at(-2)];
  const preview=[...new Set(priority.filter(Boolean))].slice(0,3);
  return rows.filter(row=>preview.includes(row));
}
