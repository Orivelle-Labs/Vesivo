import { computed, ref, shallowRef } from 'vue';
import { defineStore } from 'pinia';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ClientSnapshot, ErrorKind, MethodMap, ProductMethod, ProductReply } from '../../shared/ipc';
import { STATE_EVENT } from '../../shared/ipc';
import { taskActivity } from '../agent';
import { modelDisplayLabel, modelProviderLabel, modelReady as configuredModelReady } from '../model-state';

const errorMessages: Record<ErrorKind, string> = {
  validation: '请检查填写的范围和配置。',
  conflict: '状态已发生变化，请查看最新状态后重试。',
  permission: '本次操作未获许可，或许可范围、期限、剩余额度不满足要求。',
  auth: '本人连接需要重新核对，请打开连接引导。',
  network: '暂时无法连接服务，现有数据与配置已保留。',
  protocol: '服务返回的格式不符合当前支持的协议。',
  process: '连接组件未能完成操作，请核对运行状态后重试。',
  rate_limit: '服务暂时限制了请求，请稍后在原许可范围内重试。',
  storage: '无法安全保存本机数据，请检查存储权限。',
  unsupported: '当前阶段或服务协议尚不支持此项操作。',
  unknown: '结果暂时无法确认，请先核对现有状态。',
};

function isSnapshot(value: unknown): value is ClientSnapshot {
  if (!value || typeof value !== 'object') return false;
  const v = value as Partial<ClientSnapshot>;
  return v.schemaVersion === 2 && v.phase === 3 && typeof v.revision === 'number'
    && !!v.connection && !!v.runtime && !!v.preferences && !!v.data && Array.isArray(v.chats)
    && !!v.agent && Array.isArray(v.agent.tasks) && Array.isArray(v.agent.memories)
    && Array.isArray(v.agent.policies) && Array.isArray(v.agent.approvals);
}

export const useClientStore = defineStore('client', () => {
  const snapshot = shallowRef<ClientSnapshot | null>(null);
  const nativeAvailable = ref(isTauri());
  const initialized = ref(false);
  const pending = ref<ProductMethod[]>([]);
  const error = ref<string | null>(null);
  const notice = ref<string | null>(null);
  const connectionOpen = ref(false);
  const now = ref(Date.now());
  let clock: ReturnType<typeof setInterval> | undefined;
  let unlisten: UnlistenFn | undefined;
  let refreshing: Promise<unknown> | undefined;
  const busy = computed(() => pending.value.length > 0);
  const selectedChats = computed(() => snapshot.value?.chats.filter(chat => chat.selected) ?? []);
  const currentTasks = computed(() => (snapshot.value?.agent.tasks ?? []).filter(task => !['completed', 'cancelled'].includes(task.status)));
  const pendingApprovals = computed(() => (snapshot.value?.agent.approvals ?? []).filter(approval => approval.status === 'pending' && approval.expiresAtMs > now.value));
  const modelReady = computed(() => configuredModelReady(snapshot.value?.model));
  const modelLabel = computed(() => modelDisplayLabel(snapshot.value?.model));
  const modelProvider = computed(() => modelProviderLabel(snapshot.value?.model));
  const connectionLabel = computed(() => {
    const c = snapshot.value?.connection;
    if (!c) return nativeAvailable.value ? '正在读取本机状态' : '需要原生客户端';
    if (c.identityState === 'mismatch') return '账号已变化，等待核对';
    if (c.identityState === 'awaiting_confirmation') return '请确认本人账号';
    if (c.readReady) return '本人账号已连接';
    if (c.oauthState === 'partial') return '已连接，部分能力受限';
    if (['waiting_browser', 'polling'].includes(c.oauthState)) return '等待本人授权';
    if (c.oauthState === 'expired') return '本次授权已过期';
    if (c.oauthState === 'organization_blocked') return '需要组织允许';
    if (c.oauthState === 'capability_limited') return '访问能力受限';
    if (c.oauthState === 'security_confirmation_required') return '需要本人安全确认';
    if (c.oauthState === 'declined_by_owner') return '本人已拒绝本次连接';
    return '尚未连接';
  });
  const runtimeLabel = computed(() => {
    const runtime = snapshot.value?.runtime;
    if (!runtime) return '客户端尚未就绪';
    if (runtime.sleeping) return '休眠暂停';
    if (runtime.paused) return '全部活动已暂停';
    if (runtime.activeReads > 0) return '正在执行获准读取';
    if (!snapshot.value?.agent.enabled) return '自主代理未启用';
    const task = snapshot.value.agent.tasks.find(task => task.status === 'running');
    if (task) return taskActivity(task);
    if (snapshot.value.agent.tasks.some(task => task.status === 'unknown')) return '有操作结果待核对';
    if (pendingApprovals.value.length) return '等待你决定';
    if (!snapshot.value.autonomousEnabled) return '等待有效会话授权或剩余额度';
    return '按当前许可关注会话';
  });

  function acceptSnapshot(value: unknown) {
    if (isSnapshot(value) && (!snapshot.value || value.revision >= snapshot.value.revision)) snapshot.value = value;
  }

  async function call<M extends ProductMethod>(method: M, params: MethodMap[M], options: { isCurrent?: () => boolean } = {}): Promise<unknown | undefined> {
    if (!nativeAvailable.value) {
      error.value = '请从 Vesivo macOS 客户端打开。浏览器中无法访问本机连接、模型密钥或数据。';
      return undefined;
    }
    const requestId = crypto.randomUUID();
    const readsOnly = ['snapshot', 'data.messages', 'data.operations', 'tasks.get', 'tasks.list', 'memory.list'].includes(method);
    const alias = snapshot.value?.connection.accountAlias;
    const accountBound = /^(agent\.|tasks\.|memory\.|approvals\.|documents\.)/.test(method);
    pending.value = [...pending.value, method];
    error.value = null;
    try {
      const reply = await invoke<ProductReply>('vesivo_call', {
        request: { requestId, method, params, ...(!readsOnly && snapshot.value ? { expectedRevision: snapshot.value.revision } : {}) },
      });
      if (options.isCurrent && !options.isCurrent()) return undefined;
      if (reply.requestId !== requestId) {
        error.value = errorMessages.protocol;
        return undefined;
      }
      if (accountBound && alias !== snapshot.value?.connection.accountAlias) return undefined;
      if (readsOnly && method !== 'snapshot' && snapshot.value && reply.revision < snapshot.value.revision) return undefined;
      if (!reply.ok) {
        const codex = method.startsWith('model.codex.') || method === 'model.saveCodex' || method === 'model.test' && snapshot.value?.model?.protocol === 'codex-app-server';
        error.value = method.startsWith('model.') && reply.error.kind === 'auth'
          ? codex ? '本机 Codex 登录需要本人核对，请在 Codex 中完成后重新检查。' : '模型服务未接受当前凭据，请核对 API 设置。'
          // Model commands return static native messages, without provider diagnostics.
          : codex && (reply.error.kind === 'unsupported' || reply.error.kind === 'process') ? reply.error.message : errorMessages[reply.error.kind] ?? errorMessages.unknown;
        if (reply.error.kind === 'conflict') await refresh();
        return undefined;
      }
      acceptSnapshot(reply.data);
      if (reply.data && typeof reply.data === 'object' && 'snapshot' in reply.data) acceptSnapshot(reply.data.snapshot);
      return reply.data;
    } catch {
      if (options.isCurrent && !options.isCurrent()) return undefined;
      error.value = '原生服务暂时不可用，请重新读取状态或重启客户端。';
      return undefined;
    } finally {
      const index = pending.value.indexOf(method);
      if (index >= 0) pending.value = pending.value.filter((_, i) => i !== index);
    }
  }

  async function refresh() {
    if (!refreshing) refreshing = call('snapshot', {}).finally(() => { refreshing = undefined; });
    return refreshing;
  }

  async function initialize() {
    if (initialized.value) return;
    initialized.value = true;
    clock = setInterval(() => { now.value = Date.now(); }, 1000);
    if (!nativeAvailable.value) return;
    try {
      unlisten = await listen<unknown>(STATE_EVENT, event => {
        if (isSnapshot(event.payload)) acceptSnapshot(event.payload);
        else void refresh();
      });
    } catch {
      error.value = '无法接收本机状态更新。';
    }
    await refresh();
  }

  function dispose() { unlisten?.(); if (clock) clearInterval(clock); }
  function notify(message: string) { notice.value = message; }
  function isPending(method: ProductMethod) { return pending.value.includes(method); }

  return { snapshot, nativeAvailable, initialized, pending, busy, error, notice, connectionOpen, now,
    selectedChats, currentTasks, pendingApprovals, modelReady, modelLabel, modelProvider, connectionLabel, runtimeLabel, call, refresh, initialize, dispose, notify, isPending };
});
