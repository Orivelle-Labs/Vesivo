import type { AgentMemory, MemoryCategory, MemorySuggestion } from '../shared/agent';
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
    s.model?.fingerprint, s.agent.learning?.generation, s.agent.enabled,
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
      m.text.toLocaleLowerCase().includes(term)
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
  const byId = new Map(rows.filter(m => m.trust==='owner' && !m.disabled && !m.pending && m.text.trim()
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
