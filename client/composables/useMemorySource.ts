import { computed, ref, shallowRef, watch, type Ref } from 'vue';
import type { AgentMemory } from '../../shared/agent';
import { useClientStore } from '../stores/client';

export interface QuotedMessage {
  sender: string;
  text: string;
  truncated: boolean;
  createTimeMs: number | null;
  kind?: 'message'|'image'|'task';
  imageCount?: number;
  role?: string;
}
interface Source {
  memoryId: string;
  chatId: string;
  updatedAtMs: number;
  expiresAtMs?: number;
  messages: QuotedMessage[];
  unavailableCount?: number;
  reason: 'cleared' | 'outcome' | 'unavailable' | null;
}

export function sourceDate(ms: number, full = false) {
  const d = new Date(ms);
  const year = full || d.getFullYear() !== new Date().getFullYear() ? `${d.getFullYear()} 年 ` : '';
  const two = (n: number) => String(n).padStart(2, '0');
  return `${year}${d.getMonth()+1} 月 ${d.getDate()} 日 ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** Quotes live only for this review. Never attach them to the editable proposal. */
export function useMemorySource(current: Ref<AgentMemory | undefined>) {
  const client = useClientStore();
  const source = shallowRef<Source>();
  const loading = ref(false), sourceOpen = ref(false);
  const chat = computed(() => client.snapshot?.chats.find(c => c.chatId === current.value?.chatId));
  const title = computed(() => !chat.value?.name ? '原会话' : chat.value.chatType === 'group'
    ? chat.value.name : `与${chat.value.name}的对话`);
  const scope = computed(() => {
    const s = client.snapshot, m = current.value, c = chat.value;
    if (!s?.connection.accountAlias || !m || !c) return;
    return JSON.stringify([s.connection.accountAlias, s.connection.sessionId, s.connection.identityState,
      s.connection.readReady, s.agent.modelFingerprint, s.agent.learning?.generation, s.agent.learning?.includeImages, m.memoryId,
      m.updatedAtMs, m.source, c.chatId, c.permissionRevision, c.decision, c.readMode, c.paused, c.selected,
      s.readGrants.filter(g => g.chatIds.includes(c.chatId)).map(g => [g.grantId,g.revision,g.decision])]);
  });
  watch([scope, () => client.snapshot?.revision], async ([key], [previous], onCleanup) => {
    if (!key || key !== previous) {
      source.value = undefined;
      sourceOpen.value = false;
      loading.value = false;
    }
    const m = current.value;
    if (!m || !key) return;
    let active = true;
    onCleanup(() => { active = false; });
    const isCurrent = () => active && key === scope.value;
    loading.value = !source.value;
    const result = await client.call('memory.list', {section:'source',memoryId:m.memoryId}, {isCurrent}) as Source | undefined;
    if (!isCurrent()) return;
    loading.value = false;
    source.value = result?.memoryId === m.memoryId && result.chatId === m.chatId
      && result.updatedAtMs === m.updatedAtMs && Array.isArray(result.messages) ? result : undefined;
  }, { immediate:true });

  const messages = computed(() => source.value?.messages ?? []);
  // Show a complete reply and its feedback before earlier background. Keep
  // every cited line in chronological order in the evidence dialog.
  const preview = computed(() => {
    const rows = messages.value;
    let pair = rows.findIndex((m, i) => m.role === '本人回复' && rows[i+1]?.role === '反馈');
    if (pair < 0) pair = rows.findIndex((m,i) => m.role === '关联上下文' && m.sender === '我'
      && rows[i+1]?.role === '关联上下文' && rows[i+1].sender !== m.sender);
    return pair >= 0 ? rows.slice(pair,pair+2) : rows.slice(0,2);
  });
  const unavailableCount = computed(() => source.value?.unavailableCount ?? 0);
  const time = computed(() => messages.value.find(m => m.createTimeMs)?.createTimeMs);
  watch(() => source.value?.expiresAtMs != null && source.value.expiresAtMs <= client.now, expired => {
    if (expired) source.value = undefined;
  });
  watch(messages, rows => { if (!rows.length) sourceOpen.value = false; });
  const missing = computed(() => {
    if (loading.value) return '正在读取对话片段…';
    if (source.value?.reason === 'cleared') return '原消息已清理，无法核对对话时间。';
    if (source.value?.reason === 'outcome') return '来自任务结果，没有对应的对话片段。';
    return '原对话暂不可用，无法核对对话时间。';
  });
  return { chat, title, messages, preview, time, missing, unavailableCount, sourceOpen };
}
