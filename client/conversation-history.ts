import { computed, nextTick, ref, watch, type ComputedRef } from 'vue';
import type { Chat, MessageView } from '../shared/ipc';
import { useClientStore } from './stores/client';

export function useConversationHistory(chat: ComputedRef<Chat | undefined>, target: ComputedRef<string>) {
  const client = useClientStore();
  const scroller = ref<HTMLElement>();
  const history = ref<MessageView[]>([]);
  const loading = ref(false), more = ref(false), failed = ref(false);
  const identity = computed(() => client.feishuReady && chat.value?.selected
    ? [client.snapshot?.connection.accountAlias, chat.value.chatId].join('/') : '');
  let generation = 0;

  async function load(older = false) {
    const chatId = chat.value?.chatId;
    if (!chatId || !identity.value) return;
    const offset = older ? history.value.length : 0;
    const token = ++generation, key = identity.value;
    const current = () => generation === token && identity.value === key;
    const el = scroller.value;
    const nearEnd = !el || el.scrollHeight - el.scrollTop - el.clientHeight < 64;
    loading.value = true;
    const result = await client.call('data.messages', {chatId, offset, limit:30}, {isCurrent:current});
    if (!current()) return;
    loading.value = false;
    if (!result || typeof result !== 'object' || !('messages' in result) || !Array.isArray(result.messages)) {
      failed.value = true;
      return;
    }
    failed.value = false;
    const page = (result.messages as MessageView[]).filter(m => m.chatId === chatId).reverse();
    const first = history.value[0]?.messageId;
    const top = el?.scrollTop ?? 0, height = el?.scrollHeight ?? 0;
    // Preserve previously loaded pages if a fresh page overlaps them.
    const overlap = history.value.findIndex(m => m.messageId === page[0]?.messageId);
    const rows = older ? [...page, ...history.value] : [...history.value.slice(0, Math.max(0,overlap)), ...page];
    history.value = [...new Map(rows.map(m => [m.messageId, m])).values()];
    more.value = page.length > 0 && 'total' in result && history.value.length < Number(result.total);
    await nextTick();
    const view = scroller.value;
    if (!view || !current()) return;
    if (older) view.scrollTop = top + view.scrollHeight - height;
    else if (!first || nearEnd) {
      const focus = view.querySelector('.msg.current');
      if (focus && focus !== view.lastElementChild) focus.scrollIntoView({block:'nearest'});
      else view.scrollTop = view.scrollHeight;
    }
  }

  watch([identity, target, () => chat.value?.activity?.id,
    () => client.snapshot?.data.messageCount, () => client.snapshot?.data.bodyCount,
    () => client.snapshot?.data.operationCount],
  ([key, message, , count, bodies], [previous, oldMessage, , oldCount, oldBodies]) => {
    generation++;
    if (key !== previous || message !== oldMessage || (bodies ?? 0) < (oldBodies ?? 0) || (count ?? 0) < (oldCount ?? 0)) {
      history.value = [];
      more.value = failed.value = loading.value = false;
    }
    if (key) void load();
  }, {immediate:true});
  return { scroller, history, loading, failed, more, load };
}

export const outgoing = (message: MessageView) => ['agent_echo','self_unattributed'].includes(message.source);
export function sender(message: MessageView, chat: Chat) {
  if (outgoing(message)) return '我';
  if (message.source === 'system') return '系统';
  return chat.chatType === 'group' ? message.senderName || '群成员' : chat.name;
}
export function day(time: number) {
  const date = new Date(time);
  return date.toDateString() === new Date().toDateString() ? '今天' : date.toLocaleDateString('zh-CN');
}
export function timeLabel(time: number, date = false) {
  if (!time) return '';
  if (date && day(time) !== '今天') return day(time);
  return new Date(time).toLocaleTimeString('zh-CN', {hour:'2-digit', minute:'2-digit', hour12:false});
}
