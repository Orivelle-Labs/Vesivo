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
  knowledge: { label: '业务知识', icon: 'openbook' },
  experience: { label: '处理经验', icon: 'light' },
  habit: { label: '做事习惯', icon: 'repeat' },
  style: { label: '交流风格', icon: 'messages' },
} as const satisfies Record<MemoryCategory, { label: string; icon: string }>;

// Columns are a view over the original categories. Save and review still use
// the category of each record, including its own scope and source checks.
const memoryGroups = [
  { id: 'library', label: '知识库', icon: 'openbook', types: ['knowledge', 'experience'] },
  { id: 'preferences', label: '个人偏好', icon: 'sliders', types: ['habit', 'style'] },
] as const;
export type MemoryGroup = typeof memoryGroups[number]['id'];
export type MemoryFilters = Partial<Record<MemoryGroup, MemoryCategory>>;
export const memoryOptions = memoryGroups.flatMap(group =>
  group.types.map(value => ({ value, label: memoryTypes[value].label })));
export const category=(m:AgentMemory)=>m.category??(m.kind==='owner_preference'?m.source.type==='reply_review'?'experience':'habit':'knowledge');

const sourceTypes: Record<string,string> = {
  owner_gui:'手动记录', scheduled:'回复学习', reply_review:'回复复盘', conversation_summary:'会话总结', merged:'合并记忆',
};
export function memorySourceLabel(origin:{chatId:string;type:string}, chats:ReadonlyMap<string,string>) {
  return (chats.get(origin.chatId) || '不可用会话')+' · '+(sourceTypes[origin.type] || '已确认记忆');
}

export function memorySections(items: AgentMemory[], proposals: AgentMemory[], filters: MemoryFilters,
  query: string, chatNames: ReadonlyMap<string, string>) {
  const term = query.trim().toLocaleLowerCase();
  return memoryGroups.map(group => {
    const belongs = (m: AgentMemory) => group.types.some(type => type === category(m));
    const all = items.filter(belongs);
    const selected = filters[group.id];
    const saved = all.filter(m => (!selected || category(m) === selected) && (
      !term || m.text.toLocaleLowerCase().includes(term) || memoryTypes[category(m)].label.includes(term)
      || m.allowedChatIds.some(id => chatNames.get(id)?.toLocaleLowerCase().includes(term))
    ));
    // Preserve the review queue's original order and count across saved-list filters.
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
export const canUseGlobal = (kind: AgentMemory['category']) => kind === 'style' || kind === 'habit';
export const chatScope = (chatId: string): MemoryScope => ({scope:'chat', allowedChatIds:chatId ? [chatId] : []});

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
    if (!a || !b || a===b || a.accountKey!==b.accountKey || a.kind!==b.kind || category(a)!==category(b)
        || a.expiresAtMs!==b.expiresAtMs || scopeKey(a)!==scopeKey(b)) continue;
    pairs.push({...suggestion,rows:[a,b]});
  }
  return pairs;
}

export function suggestedMerge(pair: SuggestionPair) {
  if (pair.kind==='conflict') return '';
  if (pair.kind==='duplicate') return pair.rows[0].text;
  // Keep the original wording and line breaks. Only drop repeated sentences,
  // never clip a long result or infer that two differently worded facts agree.
  const seen = new Set<string>();
  return pair.rows.map(row => row.text.split(/(?<=[。！？\n])|(?<=[.!?])(?=\s)/u).filter(part => {
    const key = part.trim().replace(/[。.]$/u,'');
    if (!key) return true;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  }).join('').trim()).filter(Boolean).join('\n');
}
