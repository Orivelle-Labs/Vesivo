import { computed, onBeforeUnmount, onMounted, watch, type Ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { Router } from 'vue-router';
import type { useClientStore } from './stores/client';

export type MenuAction = 'ready' | 'hide' | 'open' | 'inbox' | 'pending' | 'tasks' | 'settings' | 'pause' | 'resume' | 'quit';
type Client = ReturnType<typeof useClientStore>;

// Keep the same expiry, unread and permission rules as the main window.
// Never forward a conversation, a reply or the full preferences object.
export function menuSummary(client: Client, dark: boolean) {
  const snapshot = client.snapshot;
  if (!snapshot) return null;
  return {
    dark, paused: snapshot.runtime.paused, sleeping: !!snapshot.runtime.sleeping,
    badge: client.queue.badgeCount, pending: client.queue.count, replies: client.queue.replies.length, decisions: client.queue.decisions.length,
    unread: client.unread, due: snapshot.agent.overview?.dueToday ?? 0,
    collection: client.collectionState === '运行中' ? '收信中' : client.collectionState,
    agent: client.agentState === '运行中'
      ? (client.replies.delivery === 'auto' ? '自动发送' : '发送前逐条确认')
      : client.agentState,
  };
}
export type MenuSummary = NonNullable<ReturnType<typeof menuSummary>>;

export function useMenubar(client: Client, router: Router, dark: Ref<boolean>) {
  if (!client.nativeAvailable) return;
  let stop: UnlistenFn | undefined, disposed = false;
  const summary = computed(() => menuSummary(client, dark.value));
  function publish() {
    if (summary.value) void invoke('menubar_publish', { summary: summary.value }).catch(() => {
      // The native tray keeps its regular menu when the popover is unavailable.
    });
  }
  // The expiry clock ticks every second. Publish only visible changes.
  watch(() => JSON.stringify(summary.value), publish, { immediate: true });
  onMounted(async () => {
    const unlisten = await listen<MenuAction>('vesivo://menubar', ({ payload }) => {
      switch (payload) {
        case 'ready': publish(); break;
        case 'settings': void router.push('/settings'); break;
        case 'tasks': void router.push('/tasks'); break;
        case 'inbox':
        case 'pending':
          client.conversationTarget = payload === 'inbox' ? '未读' : '待处理';
          void router.push('/conversations');
          break;
      }
    }, { target: { kind: 'WebviewWindow', label: 'main' } }).catch(() => undefined);
    if (disposed) unlisten?.();
    else stop = unlisten;
  });
  onBeforeUnmount(() => { disposed = true; stop?.(); });
}
