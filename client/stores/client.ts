import { computed, ref, shallowRef } from 'vue';
import { defineStore } from 'pinia';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ClientSnapshot, ErrorKind, MethodMap, ProductMethod, ProductReply } from '../../shared/ipc';
import { STATE_EVENT, QUIT_UNCONFIRMED_EVENT } from '../../shared/ipc';
import { taskActivity } from '../agent';
import { modelDisplayLabel, modelProviderLabel } from '../model-state';
import * as external from '../external-state';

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

// Only these exact local refusal messages may pass through for this method.
const archivePreparationRejections = new Set([
  '本次准备已保存过内部配置，不能归档或重新创建。当前配置与旧恢复材料均保留待核对。',
  '当前独立配置已经存在，请恢复已有连接，不归档准备。',
  '本次准备已取得应用凭据，请恢复同一准备；不会归档或重新创建。',
]);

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
  let unlistenQuit: UnlistenFn | undefined;
  let refreshing: Promise<unknown> | undefined;
  const busy = computed(() => pending.value.length > 0);
  const selectedChats = computed(() => snapshot.value?.chats.filter(chat => chat.selected) ?? []);
  const currentTasks = computed(() => (snapshot.value?.agent.tasks ?? []).filter(task => !['completed', 'cancelled'].includes(task.status)));
  const pendingApprovals = computed(() => (snapshot.value?.agent.approvals ?? []).filter(approval => approval.status === 'pending' && approval.expiresAtMs > now.value));
  const externalProfileReady = computed(() => external.externalProfileReady(snapshot.value));
  const ownedFeishuProfile = computed(() => external.ownedFeishuProfile(snapshot.value));
  const feishuReady = computed(() => external.feishuReady(snapshot.value));
  const modelReady = computed(() => external.configuredModelReady(snapshot.value));
  const canRunAgent = computed(() => external.canRunAgent(snapshot.value));
  const canResumeTask = (taskId: string) => external.canResumeTask(snapshot.value, taskId);
  const modelLabel = computed(() => modelDisplayLabel(snapshot.value?.model));
  const modelProvider = computed(() => modelProviderLabel(snapshot.value?.model));
  const connectionLabel = computed(() => {
    const c = snapshot.value?.connection;
    if (!c) return nativeAvailable.value ? '正在读取本机状态' : '需要原生客户端';
    if (!externalProfileReady.value) return '独立连接环境未就绪';
    if (!ownedFeishuProfile.value) return '需为 Vesivo 重新本人连接';
    if (c.identityState === 'mismatch') return '账号已变化，等待核对';
    if (c.identityState === 'awaiting_confirmation') return '请确认本人账号';
    if (feishuReady.value) return 'Vesivo 本人账号已连接';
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
    if (!feishuReady.value) return '独立本人连接未就绪，活动保持停止';
    if (runtime.activeReads > 0) return '正在执行获准读取';
    if (!snapshot.value?.agent.enabled) return '自主代理未启用';
    if (!canRunAgent.value) return '模型接入未就绪，自主代理保持停止';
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

  async function call<M extends ProductMethod>(method: M, params: MethodMap[M], options: { isCurrent?: () => boolean; onRequestId?: (id: string) => void } = {}): Promise<unknown | undefined> {
    if (!nativeAvailable.value) {
      error.value = '请从 Vesivo macOS 客户端打开。浏览器中无法访问本机连接、模型密钥或数据。';
      return undefined;
    }
    const blocked = external.externalActionBlock(snapshot.value, method, params);
    if (blocked) { error.value = blocked; return undefined; }
    const requestId = crypto.randomUUID();
    const credentialCommand = method === 'model.credential.check' || method === 'model.credential.cancel';
    const readsOnly = ['snapshot', 'connection.authDiagnostics', 'data.messages', 'data.operations', 'tasks.get', 'tasks.list', 'memory.list'].includes(method);
    const alias = snapshot.value?.connection.accountAlias;
    const accountBound = /^(agent\.|tasks\.|memory\.|approvals\.|documents\.)/.test(method);
    pending.value = [...pending.value, method];
    error.value = null;
    try {
      options.onRequestId?.(requestId);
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
        error.value = method === 'connection.archivePreparation' && reply.error.kind === 'permission' && archivePreparationRejections.has(reply.error.message)
          ? reply.error.message
          : method.startsWith('model.') && reply.error.kind === 'auth'
          ? codex ? 'Vesivo 的 Codex 独立登录需要重新核对，请在模型连接中操作。' : '模型凭据或访问权限需要核对，请检查模型设置。'
          // Model commands return static native messages, without provider diagnostics.
          : codex && (reply.error.kind === 'unsupported' || reply.error.kind === 'process') ? reply.error.message : errorMessages[reply.error.kind] ?? errorMessages.unknown;
        if (reply.error.kind === 'conflict' && method !== 'connection.authDiagnostics' && !credentialCommand) await refresh();
        return undefined;
      }
      if (method !== 'connection.authDiagnostics' && !credentialCommand) {
        acceptSnapshot(reply.data);
        if (reply.data && typeof reply.data === 'object' && 'snapshot' in reply.data) acceptSnapshot(reply.data.snapshot);
      }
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
    try {
      unlistenQuit = await listen<unknown>(QUIT_UNCONFIRMED_EVENT, event => {
        const payload = event.payload;
        if (payload && typeof payload === 'object' && !Array.isArray(payload) && Object.keys(payload).length === 1
          && Object.hasOwn(payload, 'message') && 'message' in payload && typeof payload.message === 'string'
          && payload.message === '退出尚未确认。新活动已关闭，请稍后再次退出。') error.value = payload.message;
      }, { target: { kind: 'WebviewWindow', label: 'main' } });
    } catch {
      error.value = '无法接收本机退出反馈。';
    }
    await refresh();
  }

  function dispose() { unlisten?.(); unlisten = undefined; unlistenQuit?.(); unlistenQuit = undefined; if (clock) clearInterval(clock); }
  function notify(message: string) { notice.value = message; }
  function isPending(method: ProductMethod) { return pending.value.includes(method); }

  return { snapshot, nativeAvailable, initialized, pending, busy, error, notice, connectionOpen, now,
    selectedChats, currentTasks, pendingApprovals, externalProfileReady, ownedFeishuProfile, feishuReady, modelReady, canRunAgent, canResumeTask, modelLabel, modelProvider, connectionLabel, runtimeLabel, call, refresh, initialize, dispose, notify, isPending };
});
