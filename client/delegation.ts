import type { AgentTask, DelegationStage } from '../shared/agent';
import type { ClientSnapshot, DelegationRequest } from '../shared/ipc';
import { ownerHandles } from './conversations.ts';
import { externalActionBlock } from './external-state.ts';
import { withinTextLimit } from './agent.ts';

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

export function delegationChats(snapshot:ClientSnapshot|null,now:number) {
  if (!snapshot) return [];
  const policies=new Map(snapshot.agent.policies.map(p=>[p.chatId,p]));
  const grants=new Map(snapshot.readGrants.filter(g=>g.decision==='allowed' && !g.collectionPaused && (g.expiresAtMs==null || g.expiresAtMs>now))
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

export function planIssue(snapshot:ClientSnapshot|null, source:DelegationSeed['source'], now:number) {
  const blocked=externalActionBlock(snapshot,'tasks.delegate',{action:'plan',instruction:'',...source});
  if (blocked) return blocked;
  if (!delegationChats(snapshot,now).some(chat=>!source?.chatId || source.chatId===chat.chatId))
    return source?.chatId ? '来源会话目前不可读，请核对会话授权和模型设置。' : '请先确认会话授权和模型设置。';
  return '';
}

export function confirmationIssue(snapshot:ClientSnapshot|null, task:AgentTask, text:string, now:number) {
  const version=task.informationVersion, stage=task.delegation?.stage;
  if (version==null || task.status!=='waiting_owner' || task.bodyDeleted || !stage || !['first','follow','expand','observe'].includes(stage))
    return '委托已变化，请重新核对。';
  const blocked=externalActionBlock(snapshot,'tasks.delegate',{action:'confirm',taskId:task.taskId,version,...(stage==='observe'?{}:{text})});
  if (blocked) return blocked;
  const chat=delegationChats(snapshot,now).find(c=>c.chatId===task.chatId);
  if (!chat || !snapshot) return '联系对象不可用，请先核对会话授权和模型设置。';
  const policy=snapshot.agent.policies.find(p=>p.chatId===chat.chatId);
  if (stage==='observe') return '';
  if (!policy?.actions.includes('reply')) return '请先核对会话回复权限。';
  if (ownerHandles(policy,task.threadId,chat.takenOver)) return '你已接管此会话，青雀不会发送。';
  if (!text.trim()) return '请填写消息正文。';
  if (text.includes('（由 Vesivo 代回复）')) return '请移除正文中的代回复标识。';
  if (!withinTextLimit(text,4000)) return '消息正文最多 4000 字节。';
  return '';
}
