import type { AgentMemory } from '../shared/agent';
import type { Chat } from '../shared/ipc';

export const groups = [
  {kind:'knowledge',label:'知识',icon:'openbook'}, {kind:'experience',label:'经验',icon:'light'},
  {kind:'habit',label:'习惯',icon:'repeat'}, {kind:'style',label:'交流风格',icon:'messages'},
] as const;
export const memoryOptions = groups.map(({kind:value,label}) => ({value,label}));
export const category=(m:AgentMemory)=>m.category??(m.kind==='owner_preference'?m.source.type==='reply_review'?'experience':'habit':'knowledge');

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
