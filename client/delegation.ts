import type { AgentTask, Delegation, DelegationFeedback, DelegationStage } from '../shared/agent';
import type { ClientSnapshot, DelegationRequest } from '../shared/ipc';
import { ownerHandles } from './conversations.ts';
import { canRunAgent, delegationActionBlock, externalActionBlock } from './external-state.ts';
import { actionLabels, legacyReplyFooter, withinTextLimit } from './agent.ts';
import { contactLabels } from './communication.ts';

export type DelegationPlan = Extract<DelegationRequest,{action:'plan'}>;
export interface DelegationSeed {
  source?: Omit<DelegationPlan,'action'|'instruction'>;
  context?: string;
  instruction?: string;
}

export const delegationLabels:Record<DelegationStage,string> = {
  planning:'正在拟定计划', first:'首次确认', clarify:'待选对象', observe:'确认跟进',
  expand:'新增联系对象', follow:'需确认追问', waiting:'跟进中', decision:'等你决定',
  manual:'待亲自办理', sending:'正在发送', completed:'已完成', paused:'已暂停',
  unknown:'待核对结果', failed:'未完成',
};
export function delegationTab(stage:DelegationStage) {
  if (stage==='completed') return 'done';
  if (['planning','waiting','sending','paused'].includes(stage)) return 'todo';
  return 'confirm';
}

export function delegationArchived(task:AgentTask) {
  const result=task.result as {evidence?:{confirmedBy?:string}}|null;
  return task.delegation?.stage==='completed' && result?.evidence?.confirmedBy==='owner_archive';
}

export function completedFeedback(task:AgentTask) {
  if (task.status==='completed' && task.delegation?.stage==='completed' && !task.bodyDeleted && !delegationArchived(task))
    return task.delegation.feedback;
}

export const feedbackLabels:Record<NonNullable<DelegationFeedback['state']>,string> = {
  acknowledged:'已知悉', planned:'已有安排', reported:'已反馈结果', blocked:'遇到问题',
  question:'对方有疑问', update:'有新进展', clue:'可能相关',
};
export function feedbackAttention(feedback?:DelegationFeedback) {
  return feedback?.state==='blocked' || feedback?.state==='question';
}

export function feedbackIssue(snapshot:ClientSnapshot|null,task:AgentTask,now:number) {
  const feedback=completedFeedback(task);
  if (!feedback || task.informationVersion==null) return '委托已变化，请重新核对。';
  const blocked=delegationActionBlock(snapshot,false);
  if (blocked) return blocked;
  const origin=task.delegation?.originChatId || task.chatId;
  if (!feedback.canReview || !delegationChats(snapshot,now).some(c=>c.chatId===origin))
    return '请先核对原会话授权和模型设置。';
  return '';
}

export function reminderSummary(plan:Delegation) {
  if (plan.kind==='notify') return '';
  const limit=plan.reminderLimit ?? 2, minutes=plan.reminderIntervalMinutes ?? 240;
  if (!limit) return '未收到有效回复时，到期只提醒你。';
  const interval=minutes%60===0 ? minutes/60+' 小时' : minutes+' 分钟';
  return '每轮未收到有效回复时，最多追问 '+limit+' 次，间隔至少 '+interval+'。';
}

export function delegationChats(snapshot:ClientSnapshot|null,now:number,readback=false) {
  if (!snapshot) return [];
  const policies=new Map(snapshot.agent.policies.map(p=>[p.chatId,p]));
  const grants=new Map(snapshot.readGrants.filter(g=>g.decision==='allowed' && (readback || !g.collectionPaused) && (g.expiresAtMs==null || g.expiresAtMs>now))
    .map(g=>[g.grantId,new Set(g.chatIds)]));
  return snapshot.chats.filter(chat=>{
    const policy=policies.get(chat.chatId);
    return chat.selected && chat.selectable && !chat.paused && chat.decision==='allowed'
      && (chat.expiresAtMs==null || chat.expiresAtMs>now)
      && !!policy?.enabled && !policy.revoked && !policy.readBlocked && policy.modelConsent
      && policy.modelFingerprint===snapshot.model?.fingerprint && (policy.expiresAtMs==null || policy.expiresAtMs>now)
      && grants.get(policy.readGrantId)?.has(chat.chatId);
  });
}

// The existing single-chat task executor also supports document and calendar
// tools. Expose that form only for currently authorized conversations.
export function resourceTaskOptions(snapshot:ClientSnapshot|null,now:number) {
  if (!snapshot?.agent.enabled || snapshot.runtime.paused || snapshot.runtime.sleeping || !canRunAgent(snapshot)) return [];
  const policies=new Map(snapshot.agent.policies.map(p=>[p.chatId,p]));
  const chats=delegationChats(snapshot,now);
  const names=new Set<string>(), duplicate=new Set<string>();
  for (const c of chats) {
    if (names.has(c.name)) duplicate.add(c.name);
    names.add(c.name);
  }
  return chats.flatMap(c=>{
    const policy=policies.get(c.chatId);
    if (!policy || policy.draftOnly) return [];
    const actions=policy.actions.filter(a=>['search_documents','calendar_read','calendar_create','calendar_invite'].includes(a));
    if (!actions.length) return [];
    const label=c.name+(duplicate.has(c.name)?' · '+c.chatId.slice(-6):'');
    const detail=[actions.map(a=>actionLabels[a]).join('、'),contactLabels(c)].filter(Boolean).join(' · ');
    const version=JSON.stringify([policy.policyId,policy.version,policy.readGrantId,policy.modelFingerprint,c.permissionRevision,actions]);
    return [{value:c.chatId,label,detail,version}];
  });
}

export function assistanceOptions(snapshot:ClientSnapshot|null,task:AgentTask,now:number) {
  const plan=task.delegation;
  if (!snapshot || plan?.stage!=='decision' || !plan.canSelectContact || delegationActionBlock(snapshot,true)) return [];
  const contacts=new Set([task.chatId,plan.originChatId,...(plan.contacts ?? []).map(c=>c.chatId)]);
  const policies=new Map(snapshot.agent.policies.map(p=>[p.chatId,p]));
  const chats=delegationChats(snapshot,now);
  const counts=new Map<string,number>();
  for (const c of chats) counts.set(c.name,(counts.get(c.name) ?? 0)+1);
  return chats.flatMap(c=>{
    const policy=policies.get(c.chatId);
    if (contacts.has(c.chatId) || !c.name?.trim() || c.name==='未命名会话' || c.chatMode==='topic' || c.groupMessageType==='thread'
      || !policy?.actions.includes('reply') || ownerHandles(policy,undefined,c.takenOver)) return [];
    const label=c.name+(counts.get(c.name)!>1?' · '+c.chatId.slice(-6):'');
    return [{value:c.chatId,label,detail:[c.chatType==='group'?'群聊':'私聊',contactLabels(c)].filter(Boolean).join(' · ')}];
  });
}

export function recheckIssue(snapshot:ClientSnapshot|null, task:AgentTask, now:number) {
  if (task.delegation?.canRecheck===false) return '平台未返回消息标识，请在原会话核实。本次不会补发。';
  if (task.delegation?.stage!=='unknown' || task.status!=='unknown' || task.informationVersion==null)
    return '委托已变化，请重新核对。';
  const blocked=externalActionBlock(snapshot,'tasks.delegate',{action:'recheck',taskId:task.taskId,version:task.informationVersion});
  if (blocked) return blocked;
  return delegationChats(snapshot,now,true).some(c=>c.chatId===task.chatId)?'':'请先核对原会话授权和模型设置。';
}

export function delegationReason(task:AgentTask) {
  return task.delegation?.candidates?.find(c=>c.chatId===task.chatId && (c.threadId || '')===(task.threadId || ''))?.reason.trim();
}

export function planIssue(snapshot:ClientSnapshot|null, source:DelegationSeed['source'], now:number) {
  const blocked=externalActionBlock(snapshot,'tasks.delegate',{action:'plan',instruction:'',...source});
  if (blocked) return blocked;
  if (!delegationChats(snapshot,now).some(chat=>!source?.chatId || source.chatId===chat.chatId))
    return source?.chatId ? '来源会话目前不可读，请核对会话授权和模型设置。' : '请先确认会话授权和模型设置。';
  return '';
}

export function confirmationIssue(snapshot:ClientSnapshot|null, task:AgentTask, text:string, now:number, needsRefresh=task.delegation?.needsRefresh) {
  const version=task.informationVersion, stage=task.delegation?.stage;
  if (version==null || task.status!=='waiting_owner' || task.bodyDeleted || !stage || !['first','follow','expand','observe'].includes(stage))
    return '委托已变化，请重新核对。';
  if (needsRefresh) return task.delegation?.confirmed
    ? '相关会话有变化，请重新核对后再发送。'
    : '相关会话或消息已变化，请重新生成计划。';
  const blocked=externalActionBlock(snapshot,'tasks.delegate',{action:'confirm',taskId:task.taskId,version,...(stage==='observe'?{}:{text})});
  if (blocked) return blocked;
  const chat=delegationChats(snapshot,now).find(c=>c.chatId===task.chatId);
  if (!chat || !snapshot) return '联系对象不可用，请先核对会话授权和模型设置。';
  const policy=snapshot.agent.policies.find(p=>p.chatId===chat.chatId);
  if (stage==='observe') return '';
  if (stage==='expand' && !delegationReason(task)) return '缺少新增联系对象的理由，请先核对委托。';
  if (!policy?.actions.includes('reply')) return '请先核对会话回复权限。';
  if (ownerHandles(policy,task.threadId,chat.takenOver)) return '你已接管此会话，青雀不会发送。';
  if (!text.trim()) return '请填写消息正文。';
  if (text.includes(legacyReplyFooter.trim())) return '请移除正文中的代回复标识。';
  if (!withinTextLimit(text,4000)) return '消息正文最多 4000 字节。';
  return '';
}
