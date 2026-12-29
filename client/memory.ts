import type { AgentMemory, KnowledgeDetails, KnowledgeType, MemoryCategory, MemorySuggestion, RelatedMemory, Verification } from '../shared/agent';
import type { Chat, ClientSnapshot } from '../shared/ipc';

/** Only stored rows have independent versions. Quotes and learning samples
 * still depend on the current permissions, messages and learning context. */
export function memoryListVersion(snapshot: ClientSnapshot | null, section?: string) {
  if (section === 'proposals' || section === 'proposal') return snapshot?.data.proposalVersion;
  if (!section) return snapshot?.data.memoryVersion;
}

// A new message or a completed task need not invalidate an open review.
// Compare consent and list versions only after a rejected revision check.
export function sameReviewContext(before: ClientSnapshot, after: ClientSnapshot) {
  if (!before.data.proposalVersion || !before.data.memoryVersion || before.connection.identityState !== 'verified'
      || !Array.isArray(before.readGrants) || !Array.isArray(after.readGrants)
      || before.data.bodyCount > after.data.bodyCount) return false;
  const context = (s: ClientSnapshot) => JSON.stringify([
    s.data.proposalVersion, s.data.memoryVersion, s.connection, s.runtime.paused, s.runtime.sleeping,
    s.model?.fingerprint, s.agent.learning?.generation, s.agent.learning?.includeImages, s.agent.enabled,
    s.chats.map(({activity, lastMessageAtMs, ...chat}) => chat),
    s.readGrants.map(({usage, ...grant}) => grant),
    s.agent.policies.map(p => [p.policyId, p.version, p.takenOver, p.readBlocked, p.revoked]),
  ]);
  return context(before) === context(after);
}

export const memoryTypes = {
  knowledge: {label:'知识库', icon:'openbook'},
  preference: {label:'个人偏好', icon:'sliders'},
} as const satisfies Record<MemoryCategory, { label: string; icon: string }>;
export const memoryOptions = (Object.keys(memoryTypes) as MemoryCategory[])
  .map(value => ({ value, ...memoryTypes[value] }));

export const knowledgeTypes: Record<KnowledgeType,string> = {
  troubleshooting:'故障处理', investigation:'排查经验', procedure:'操作流程',
  rule:'业务规则', decision:'决策经验', fact:'事实信息',
};
export const verificationLabels: Record<Verification,string> = {
  pending:'待验证', executed:'已执行', verified:'已验证', invalidated:'已失效',
};
export const verificationHelp: Record<Verification,string> = {
  pending:'尚未核实效果，仅作为线索参考。',
  executed:'做法已执行，效果仍需核实。',
  verified:'已有明确依据证明结果或结论。',
  invalidated:'保留记录，停止引用和整理。',
};
export function knowledgeMeta(note:Pick<AgentMemory,'category'|'knowledgeType'|'verification'>) {
  if (note.category!=='knowledge') return '';
  return [note.knowledgeType && knowledgeTypes[note.knowledgeType],verificationLabels[note.verification??'pending']].filter(Boolean).join(' · ');
}
export function relationHint(related:RelatedMemory) {
  if (related.evidenceOnly) return '仅补充已有知识的依据。请保留原文、状态和范围，确认后在整理建议里核对。';
  const label=related.relation==='conflict'?'与已有知识有冲突':'补充已有知识';
  return label+'。确认后另存，保留原建议和范围时可在整理建议里核对。';
}

// The evidence status applies to a particular text. A revision cannot inherit
// a successful outcome, and changing the text alone cannot revive an invalid note.
export interface KnowledgeDraft {
  original:KnowledgeDetails & {text:string};
  knowledgeType?:KnowledgeType;
  choice?:{verification:Verification; text:string};
}
export function knowledgeDraft(note?:AgentMemory): KnowledgeDraft {
  return {original:{text:note?.text.trim()??'',verification:note?.verification,knowledgeType:note?.knowledgeType}};
}
export function verificationFor(draft:KnowledgeDraft,text:string):Verification {
  const row=draft.choice??draft.original;
  if (row.verification==='invalidated') return 'invalidated';
  if (row.text===text.trim()) return row.verification??'pending';
  return draft.original.verification==='invalidated'?'invalidated':'pending';
}
export function knowledgeChanges(category:MemoryCategory,draft:KnowledgeDraft,text:string):KnowledgeDetails {
  if (category!=='knowledge') return {};
  const verification=verificationFor(draft,text);
  const result:KnowledgeDetails={};
  if (draft.knowledgeType) result.knowledgeType=draft.knowledgeType;
  if (draft.choice || draft.original.verification && verification!==draft.original.verification) result.verification=verification;
  return result;
}

const sourceTypes: Record<string,string> = {
  owner_gui:'手动记录', scheduled:'回复学习', reply_review:'回复复盘', conversation_summary:'会话总结', merged:'合并记忆',
};
export function memorySourceLabel(origin:{chatId:string;type:string}, chats:ReadonlyMap<string,string>) {
  return (chats.get(origin.chatId) || '不可用会话')+' · '+(sourceTypes[origin.type] || '已确认记忆');
}

export function memorySections(items: AgentMemory[], proposals: AgentMemory[], query: string,
  chatNames: ReadonlyMap<string, string>) {
  const term = query.trim().toLocaleLowerCase();
  return memoryOptions.map(group => {
    const belongs = (m: AgentMemory) => m.category === group.value;
    const all = items.filter(belongs);
    const saved = !term || group.label.includes(term) ? all : all.filter(m =>
      m.text.toLocaleLowerCase().includes(term) || knowledgeMeta(m).includes(term)
      || m.allowedChatIds.some(id => chatNames.get(id)?.toLocaleLowerCase().includes(term))
    );
    // Search never changes the order or size of the review queue.
    return { ...group, total: all.length, saved, pending: proposals.filter(belongs) };
  });
}

export interface MemoryScope {
  scope: 'chat' | 'global';
  allowedChatIds: string[];
}

export function availableMemoryChats(selected: Chat[], now: number) {
  return selected.filter(c => !c.paused && c.decision === 'allowed'
    && (c.expiresAtMs == null || c.expiresAtMs > now));
}
export const canUseGlobal = (category: MemoryCategory) => category === 'preference';
export const chatScope = (chatId: string): MemoryScope => ({scope:'chat', allowedChatIds:chatId ? [chatId] : []});

// Recover a pending row's exact chat selection. Even a legacy proposal must
// receive explicit approval before it can be used in all conversations.
export function proposalScope(note: AgentMemory): MemoryScope {
  if (note.allowedChatIds === undefined) return chatScope(note.chatId);
  return {scope:'chat', allowedChatIds:[...note.allowedChatIds]};
}

// A global draft retains the previous chat selection so it can be restored.
// Global writes must never carry chat IDs across IPC.
export function copyScope(value: Pick<AgentMemory,'scope'|'allowedChatIds'>): MemoryScope {
  return {scope:value.scope ?? 'chat', allowedChatIds:[...value.allowedChatIds]};
}
export function scopeParams(value: MemoryScope): MemoryScope {
  return value.scope === 'global' ? {scope:'global',allowedChatIds:[]} : copyScope(value);
}
export function scopeLabel(value: Pick<AgentMemory,'scope'|'allowedChatIds'>, chatId?: string) {
  if (value.scope === 'global') return '全部会话';
  const ids = value.allowedChatIds;
  if (!ids.length) return '仅保存';
  if (ids.length === 1 && ids[0] === chatId) return '仅此会话';
  return ids.length + ' 个会话';
}

export const suggestionKinds = [
  {kind:'duplicate', label:'内容重复', icon:'copy'},
  {kind:'complement', label:'内容互补', icon:'merge'},
  {kind:'conflict', label:'内容冲突', icon:'warning'},
] as const;
export type SuggestionPair = MemorySuggestion & { rows:[AgentMemory, AgentMemory] };

// The snapshot only contains the first page of confirmed notes. Join to the
// full saved list, never the filtered columns or the pending learning queue.
export function suggestionPairs(suggestions: MemorySuggestion[], rows: AgentMemory[], now: number): SuggestionPair[] {
  if (!suggestions.length) return [];
  const byId = new Map(rows.filter(m => m.trust==='owner' && !m.disabled && !m.pending && m.verification!=='invalidated' && m.text.trim()
    && (m.expiresAtMs==null || m.expiresAtMs>now)).map(m => [m.memoryId,m]));
  const scopeKey = (m: AgentMemory) => m.scope==='global' ? 'global' : JSON.stringify([...new Set(m.allowedChatIds)].sort());
  const pairs: SuggestionPair[] = [];
  for (const suggestion of suggestions) {
    const a=byId.get(suggestion.memoryIds[0]), b=byId.get(suggestion.memoryIds[1]);
    if (!a || !b || a===b || a.accountKey!==b.accountKey || a.kind!==b.kind || a.category!==b.category
        || a.expiresAtMs!==b.expiresAtMs || scopeKey(a)!==scopeKey(b)) continue;
    pairs.push({...suggestion,rows:[a,b]});
  }
  return pairs;
}
