import { computed, ref, shallowRef, watch } from 'vue';
import { defineStore } from 'pinia';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { Chat, ClientSnapshot, ErrorKind, MethodMap, ProductMethod, ProductReply } from '../../shared/ipc';
import { STATE_EVENT, QUIT_UNCONFIRMED_EVENT, PAUSE_UNCONFIRMED_EVENT } from '../../shared/ipc';
import { conversationQueue, hasNewActivity, unreadCount, type ConversationPanel, type ReplyEdit } from '../conversations';
import { taskActivity } from '../agent';
import { memoryListVersion, sameReviewContext } from '../memory';
import { decodeCatalog, modelDisplayLabel, type ModelOption } from '../model-state';
import * as external from '../external-state';

const errorMessages: Record<ErrorKind, string> = {
  validation: '请检查输入和配置。',
  conflict: '状态已变化，请核对后重试。',
  permission: '操作受限，请检查授权范围和期限。',
  auth: '请在「管理连接」中核对账号。',
  network: '无法连接服务，数据和配置已保留。',
  protocol: '暂不支持此响应格式。',
  process: '连接失败，请检查状态后重试。',
  rate_limit: '请求过于频繁，请稍后重试。',
  storage: '无法安全保存本机数据，请检查存储权限。',
  unsupported: '暂不支持此操作。',
  unknown: '结果暂时无法确认，请先核对现有状态。',
};
const feedbackDuration = 4000;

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

function sameLogin(before: ClientSnapshot['connection'] | undefined, after: ClientSnapshot['connection']) {
  return !!before?.accountAlias && !!before.sessionId && before.accountAlias === after.accountAlias
    && before.sessionId === after.sessionId && before.identityState === after.identityState;
}

// Unread counters and poll usage can advance between rendering and clicking.
// A new message, policy, grant, pending plan or delivery mode needs a fresh decision.
function replyContext(s: ClientSnapshot, chatId: string, takenOver: boolean) {
  const chat = s.chats.find(c => c.chatId === chatId);
  const policy = s.agent.policies.find(p => p.chatId === chatId);
  const grant = s.readGrants?.find(g => g.grantId === policy?.readGrantId);
  if (!chat?.selected || !chat.selectable || chat.paused || chat.decision !== 'allowed'
      || !policy || policy.takenOver !== takenOver || !policy.enabled || policy.revoked || policy.readBlocked
      || grant?.decision !== 'allowed' || !grant.chatIds.includes(chatId) || !external.canRunAgent(s)) return null;
  const { activity, ...target } = chat;
  const { usage: _usage, chatIds, ...scope } = grant;
  const { usage: _calls, ...settings } = policy;
  const tasks = [...s.agent.tasks, ...(s.agent.extraDecisions ?? [])].filter(t => t.chatId === chatId)
    .map(t => [t.taskId, t.status, t.pauseSource, t.informationVersion, t.updatedAtMs, t.source?.messageIds, t.ownerReview]);
  return JSON.stringify([target, activity?.id, activity?.messageId, activity?.atMs, settings, scope, [...chatIds].sort(), tasks,
    s.agent.approvals.filter(a => a.chatId === chatId).map(a => [a.approvalId, a.status, a.digest]),
    s.connection.scopeGranted, s.connection.sendAvailable, s.model?.fingerprint, s.agent.enabled, s.agent.replySettings,
    s.runtime.paused, s.runtime.sleeping]);
}

export const useClientStore = defineStore('client', () => {
  const snapshot = shallowRef<ClientSnapshot | null>(null);
  const transitionRequired = ref(false);
  async function transitionAction(action: 'open' | 'quit') {
    if (!transitionRequired.value || snapshot.value) return;
    error.value = null;
    try { await invoke('vesivo_transition', { action }); }
    catch {
      error.value = action === 'open'
        ? '无法打开发行页。请检查网络，或使用已下载的 Vesivo 1.1.0 安装包。'
        : '退出尚未确认，请稍后再次退出。';
    }
  }
  const nativeAvailable = ref(isTauri());
  const initialized = ref(false);
  const pending = ref<ProductMethod[]>([]);
  const error = ref<string | null>(null);
  const notice = ref<string | null>(null);
  let feedbackPage = 0;
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let validationTimer: ReturnType<typeof setTimeout> | undefined;
  // Replacing a validation hint must never time out a subsequent warning
  // (for example an unconfirmed quit or pause).
  watch(error, () => {
    clearTimeout(validationTimer);
    validationTimer = undefined;
  }, { flush: 'sync' });
  function clearPageFeedback() {
    feedbackPage++;
    clearTimeout(noticeTimer);
    notice.value = null;
    if (validationTimer !== undefined) error.value = null;
  }
  const connectionOpen = ref(false);
  const conversationPanel = ref<ConversationPanel | null>(null);
  const conversationTarget = ref<'待处理' | '未读' | null>(null);
  const now = ref(Date.now());
  let clock: ReturnType<typeof setInterval> | undefined;
  let unlisten: UnlistenFn | undefined;
  let unlistenQuit: UnlistenFn | undefined;
  let unlistenPause: UnlistenFn | undefined;
  let refreshing: Promise<unknown> | undefined;
  const busy = computed(() => pending.value.length > 0);
  const selectedChats = computed(() => snapshot.value?.chats.filter(chat => chat.selectable && chat.selected) ?? []);
  const pendingApprovals = computed(() => (snapshot.value?.agent?.approvals ?? []).filter(approval => approval.status === 'pending' && approval.expiresAtMs > now.value));
  const feishuReady = computed(() => external.feishuReady(snapshot.value));
  const queue = computed(() => {
    const agent = snapshot.value?.agent;
    const tasks = agent?.tasks ?? [];
    return conversationQueue(agent?.extraDecisions ? [...tasks, ...agent.extraDecisions] : tasks, pendingApprovals.value, snapshot.value?.chats, agent?.policies);
  });
  // Keep unsent edits in this session only, bound to an exact approval or decision.
  const replyEdits = ref<Record<string, ReplyEdit>>({});
  const decisionNotes = ref<Record<string, string>>({});
  watch([queue, () => snapshot.value?.connection.accountAlias, feishuReady], ([items, alias, verified], [, previous]) => {
    if (!verified || alias !== previous) {
      replyEdits.value = {};
      decisionNotes.value = {};
      return;
    }
    const pending = new Set([...items.replies, ...items.decisions].map(item => item.key));
    for (const drafts of [replyEdits.value, decisionNotes.value]) {
      for (const key of Object.keys(drafts)) if (!pending.has(key)) delete drafts[key];
    }
  });
  const replies = computed(() => snapshot.value?.agent?.replySettings ?? {scope:'both', delivery:'review'} as const);
  const inReplyScope = (type: 'p2p' | 'group') => replies.value.scope === 'both'
    || replies.value.scope === (type === 'p2p' ? 'direct' : 'mentioned');
  const globalRead = computed(() => snapshot.value?.readGrants?.find(g => g.scope === 'global'
    && g.decision === 'allowed' && (g.expiresAtMs === null || g.expiresAtMs > now.value)));
  const collecting = computed(() => !!snapshot.value?.runtime.inbox && feishuReady.value
    && !snapshot.value.runtime.paused && !snapshot.value.runtime.sleeping && !snapshot.value.runtime.inbox.error
    && !!globalRead.value?.automatic && !globalRead.value.collectionPaused);
  watch(() => snapshot.value?.connection.accountAlias, () => { conversationPanel.value = null; });
  const externalProfileReady = computed(() => external.externalProfileReady(snapshot.value));
  const ownedFeishuProfile = computed(() => external.ownedFeishuProfile(snapshot.value));
  const modelReady = computed(() => external.configuredModelReady(snapshot.value));
  const canRunAgent = computed(() => external.canRunAgent(snapshot.value));
  const canResumeTask = (taskId: string) => external.canResumeTask(snapshot.value, taskId);
  const modelLabel = computed(() => modelDisplayLabel(snapshot.value?.model));
  const connectionPrompt = computed(() => {
    const c = snapshot.value?.connection;
    if (c?.identityState === 'restoring') return { action: '正在自动登录…', note: '正在核对飞书账号…' };
    if (c?.identityState === 'awaiting_confirmation' || c?.identityState === 'mismatch')
      return { action: '核对账号', note: '请核对飞书账号后继续。' };
    if (c?.oauthState === 'security_confirmation_required') return { action: '安全确认', note: '请先在飞书完成安全确认。' };
    if (c?.oauthState === 'network_error') return { action: '重试连接', note: '暂时无法连接飞书，请检查网络。' };
    if (c?.accountAlias && ['expired', 'needs_authorization'].includes(c.oauthState))
      return { action: '重新授权', note: '请重新授权飞书账号。' };
    return { action: '开始连接', note: '连接飞书后查看会话和任务。' };
  });
  const connectionLabel = computed(() => {
    const c = snapshot.value?.connection;
    if (!c) return nativeAvailable.value ? '正在读取本机状态' : '需要原生客户端';
    if (!externalProfileReady.value) return '独立连接环境未就绪';
    if (!ownedFeishuProfile.value) return '请重新连接飞书';
    if (c.identityState === 'restoring') return '正在自动登录…';
    if (c.identityState === 'mismatch') return '账号已变更，待核对';
    if (c.identityState === 'awaiting_confirmation') return '请确认本人账号';
    if (feishuReady.value) return '已连接';
    if (c.identityState === 'unverified' && ['complete', 'partial'].includes(c.oauthState)) return '待重新连接';
    if (c.oauthState === 'network_error') return '网络不可用，待重试';
    if (c.oauthState === 'needs_authorization') return '待授权';
    if (c.oauthState === 'partial') return '已连接，部分能力受限';
    if (['waiting_browser', 'polling'].includes(c.oauthState)) return '等待本人授权';
    if (c.oauthState === 'expired') return '授权已过期';
    if (c.oauthState === 'organization_blocked') return '需组织审批';
    if (c.oauthState === 'capability_limited') return '访问能力受限';
    if (c.oauthState === 'security_confirmation_required') return '需要本人安全确认';
    if (c.oauthState === 'declined_by_owner') return '已拒绝连接';
    return '尚未连接';
  });
  const agentState = computed(() => {
    const s = snapshot.value;
    if (!s) return '待就绪';
    if (s.runtime.paused || s.runtime.sleeping || !s.agent.enabled) return '已暂停';
    if (!feishuReady.value) return '待连接';
    if (!modelReady.value) return '待配置';
    return s.autonomousEnabled ? '运行中' : '待授权';
  });
  const collectionState = computed(() => {
    const runtime = snapshot.value?.runtime;
    if (!runtime) return '待就绪';
    if (runtime.paused || runtime.sleeping) return '已暂停';
    if (!feishuReady.value) return '待连接';
    const grant = snapshot.value?.readGrants?.find(g => g.automatic && g.decision !== 'revoked');
    if (!grant) return '未开启';
    if (grant.decision === 'expired' || (grant.expiresAtMs !== null && grant.expiresAtMs <= now.value)) return '已到期';
    if (grant.collectionPaused) return '已暂停';
    if (runtime.inbox?.error) return '异常';
    return collecting.value ? '运行中' : '准备中';
  });
  const runtimeLabel = computed(() => {
    const runtime = snapshot.value?.runtime;
    if (!runtime) return '客户端尚未就绪';
    if (runtime.sleeping) return '休眠暂停';
    if (runtime.paused) return '全部活动已暂停';
    if (!feishuReady.value) return '等待飞书连接';
    if (runtime.activeReads > 0) return '正在读取消息';
    if (!snapshot.value?.agent.enabled) return collecting.value ? '仅收集 · 处理已暂停' : '自主代理未启用';
    if (!canRunAgent.value) return '模型未就绪，代理已停止';
    const task = snapshot.value.agent.tasks.find(task => task.status === 'running');
    if (task) return taskActivity(task);
    if (snapshot.value.agent.tasks.some(task => task.status === 'unknown')) return '有操作结果待核对';
    if (pendingApprovals.value.length) return '等待你决定';
    if (!snapshot.value.autonomousEnabled) return '等待会话授权';
    return '正在处理会话';
  });

  function acceptSnapshot(value: unknown) {
    if (!isSnapshot(value) || (snapshot.value && value.revision < snapshot.value.revision)) return;
    const source = value.agent.defaultPolicy;
    if (!source) { snapshot.value = value; return; }
    // The native snapshot transmits shared document and attendee lists once.
    const policies = value.agent.policies.map(p => p.inherited && !p.revoked && p.accountKey === source.accountKey
      && p.templateId === source.policyId && p.templateVersion === source.version
      ? { ...p, documentIds: source.documentIds, documentSources: source.documentSources,
        disclosureDocumentIds: source.disclosureDocumentIds, attendeeIds: source.attendeeIds } : p);
    snapshot.value = { ...value, agent: { ...value.agent, policies } };
  }

  // Only a successful, user-initiated connection in this dialog can drive the
  // handoff. A restored snapshot or a manually closed window cannot restart it.
  const guidedSession = ref<string | null>(null);
  let openedStep: string | undefined;
  const browserStep = computed(() => {
    const c = snapshot.value?.connection;
    if (!connectionOpen.value || !nativeAvailable.value || !ownedFeishuProfile.value || c?.assetState !== 'verified'
      || !c.sessionId || !c.canOpenBrowser || !['preparing', 'ready'].includes(c.configState)
      || !['waiting_browser', 'polling'].includes(c.oauthState) || isPending('connection.cancel')) return;
    return c.sessionId + '/' + c.configState;
  });
  watch(connectionOpen, open => { if (!open) guidedSession.value = null; }, { flush: 'sync' });
  watch([browserStep, guidedSession, busy], ([step, session, pending]) => {
    const c = snapshot.value?.connection;
    if (!pending && step && step !== openedStep && session && session === c?.sessionId && c.oauthState === 'waiting_browser') {
      void openFeishuWindow();
    }
  });
  async function openFeishuWindow() {
    const step = browserStep.value;
    if (!step || busy.value) return;
    openedStep = step;
    const current = () => browserStep.value === step;
    const opened = await call('connection.openBrowser', {}, { isCurrent: current });
    const c = snapshot.value?.connection;
    if (opened && current() && c?.configState === 'ready' && c.oauthState === 'waiting_browser') {
      await call('connection.complete', {});
    }
  }

  async function call<M extends ProductMethod>(method: M, params: MethodMap[M], options: {
    isCurrent?: () => boolean;
    onListError?: (message: string) => void;
    onDeleteError?: (message: string) => void;
    onDiscoveryError?: (kind: ErrorKind) => void;
    onRevisionConflict?: () => void;
    canRetryDismiss?: () => Promise<boolean>;
    canRetryDelete?: () => Promise<boolean>;
    canRetryConfirm?: () => boolean;
    retriedReply?: boolean;
  } = {}): Promise<unknown | undefined> {
    if (!nativeAvailable.value) {
      error.value = '请在 Vesivo 客户端中操作。';
      return undefined;
    }
    const blocked = external.externalActionBlock(snapshot.value, method, params);
    if (blocked) { error.value = blocked; return undefined; }
    const discovery = method === 'chats.discover' && options.onDiscoveryError;
    const startsConnection = method === 'connection.start' || method === 'connection.authorizeTools';
    if (startsConnection || method === 'connection.cancel' || method === 'connection.disconnect') guidedSession.value = null;
    const requestId = crypto.randomUUID();
    const page = feedbackPage;
    const reportError = (message: string, kind?: ErrorKind) => {
      if (discovery) discovery('protocol');
      else if (method === 'model.list' && options.onListError) options.onListError(message);
      else if (method === 'memory.delete' && options.onDeleteError) options.onDeleteError(message);
      else if (kind !== 'validation' || page === feedbackPage) {
        error.value = message;
        if (kind === 'validation') {
          clearTimeout(validationTimer);
          validationTimer = setTimeout(() => { error.value = null; }, feedbackDuration);
        }
      }
    };
    const connectionDraft = method === 'model.list' || method.startsWith('model.login.');
    const readsOnly = connectionDraft || ['snapshot', 'agent.focusList', 'agent.focusSource', 'data.messages', 'data.operations', 'tasks.get', 'tasks.list', 'tasks.work', 'memory.list'].includes(method);
    const before = snapshot.value;
    const connection = before?.connection;
    const alias = connection?.accountAlias;
    const revision = before?.revision;
    const listSection = method === 'memory.list' && 'section' in params ? params.section : undefined;
    const listVersion = method === 'memory.list' ? memoryListVersion(before, listSection) : undefined;
    const accountBound = /^(reading\.|chats\.|agent\.|tasks\.|memory\.|approvals\.|documents\.)/.test(method);
    // These queries rerun on every collector revision. They have their own
    // loading state and must not disable a dialog or clear a save error.
    const background = (readsOnly && (method !== 'snapshot' || !!before)) || method === 'chats.markRead' || !!discovery;
    if (!background) {
      pending.value = [...pending.value, method];
      error.value = null;
    }
    try {
      const reply = await invoke<ProductReply>('vesivo_call', {
        request: { requestId, method, params, ...(!readsOnly && revision !== undefined ? { expectedRevision: revision } : {}) },
      });
      if (options.isCurrent && !options.isCurrent()) return undefined;
      if (reply.requestId !== requestId) {
        reportError(errorMessages.protocol);
        return undefined;
      }
      if (accountBound && alias !== snapshot.value?.connection.accountAlias) return undefined;
      if (!connectionDraft && readsOnly && method !== 'snapshot' && snapshot.value && reply.revision < snapshot.value.revision) {
        // A collector tick can advance the global revision while a work list
        // spans several pages. Only accept an unchanged, same-login list.
        const sameWork = method === 'tasks.work' && reply.ok && reply.data && typeof reply.data === 'object'
          && 'workVersion' in reply.data && reply.data.workVersion != null
          && before?.agent.workVersion === reply.data.workVersion && snapshot.value.agent.workVersion === reply.data.workVersion
          && before.data.bodyCount <= snapshot.value.data.bodyCount && sameLogin(connection, snapshot.value.connection);
        if (sameWork && reply.ok) return reply.data;
        if (!listVersion || !reply.ok || !reply.data || typeof reply.data !== 'object' || !('version' in reply.data)
          || reply.data.version !== listVersion || memoryListVersion(snapshot.value, listSection) !== listVersion
          || connection?.sessionId !== snapshot.value.connection.sessionId || connection.identityState !== snapshot.value.connection.identityState) return undefined;
      }
      if (!reply.ok) {
        if (method === 'snapshot' && !snapshot.value && reply.revision === 0
          && reply.error.kind === 'unsupported'
          && reply.error.message === '请先安装并打开 Vesivo 1.1.0，完成数据接管后再安装当前版本。') {
          transitionRequired.value = true;
          return undefined;
        }
        // A failed command can still advance the worker's receipt ledger.
        // Recover the full state before the next click, without replaying it.
        const conflict = reply.error.kind === 'conflict' && !connectionDraft && method !== 'snapshot';
        const advanced = !readsOnly && snapshot.value && reply.revision > snapshot.value.revision;
        const refreshed = conflict || advanced ? await refresh() : undefined;
        if (options.isCurrent && !options.isCurrent()) return undefined;
        if (discovery) {
          discovery(reply.error.kind);
          return undefined;
        }
        if (connectionDraft || method === 'model.saveChatGPT') {
          // Native model setup returns only fixed local messages, never provider text.
          reportError(reply.error.message, reply.error.kind);
          return undefined;
        }
        if (conflict) {
          if (refreshed) options.onRevisionConflict?.();
          if (method === 'chats.markRead') return undefined;
          // The revision rejection precedes request registration. Never replay
          // an ambiguous result, an approval, or a second failed attempt.
          if (before && page === feedbackPage
              && reply.error.message === '状态已变化，请刷新后再确认。'
              && reply.revision > before.revision && isSnapshot(refreshed) && refreshed.revision >= reply.revision
              && snapshot.value && snapshot.value.revision >= refreshed.revision
              && sameLogin(connection, refreshed.connection) && sameLogin(connection, snapshot.value.connection)) {
            const latest = snapshot.value;
            if (method === 'tasks.inbox' && 'taskId' in params && 'version' in params && 'action' in params
                && (params.action === 'redraft' || params.action === 'answer')) {
              const task = [...before.agent.tasks, ...(before.agent.extraDecisions ?? [])]
                .find(t => t.taskId === params.taskId && t.informationVersion === params.version);
              const context = task && replyContext(before, task.chatId, false);
              const unchanged = task && context && context === replyContext(latest, task.chatId, false);
              if (unchanged && !options.retriedReply) {
                return await call(method, params, { ...options, retriedReply: true });
              }
              reportError(unchanged ? '会话仍在更新，请稍后再起草。' : '来信或权限已变化，请核对后再起草。');
              return undefined;
            }
            if (method === 'agent.takeover' && 'takenOver' in params && params.takenOver === false) {
              const context = replyContext(before, params.chatId, true);
              const policy = latest.agent.policies.find(p => p.chatId === params.chatId);
              if (context && policy?.takenOver === false && policy.policyId === before.agent.policies.find(p => p.chatId === params.chatId)?.policyId) {
                if (params.draft) {
                  reportError('此会话已恢复代理回复，请核对这条消息后再起草。');
                  return undefined;
                }
                return latest;
              }
              const unchanged = context && context === replyContext(latest, params.chatId, true);
              if (unchanged && !options.retriedReply) {
                return await call(method, params, { ...options, retriedReply: true });
              }
              const previous = before.chats.find(c => c.chatId === params.chatId)?.activity;
              const current = latest.chats.find(c => c.chatId === params.chatId)?.activity;
              const newMessage = current?.kind === 'message' && (current.id !== previous?.id || current.messageId !== previous?.messageId);
              const action = params.draft ? '起草' : '恢复代理回复';
              reportError(newMessage ? '会话有新消息，请查看后再'+action+'。'
                : unchanged ? '会话仍在更新，请稍后再'+action+'。'
                : '会话或权限已变化，请核对后再'+action+'。');
              return undefined;
            }
          }
          // Only this rejection occurs before the worker claims the request.
          // Keep the confirmation pending through at most one verified retry.
          if ((method === 'memory.manage' || method === 'memory.delete') && before && page === feedbackPage
              && reply.error.message === '状态已变化，请刷新后再确认。'
              && reply.revision > before.revision && isSnapshot(refreshed)
              && refreshed.revision >= reply.revision && sameLogin(connection, refreshed.connection)) {
            let unchanged = false;
            if (method === 'memory.delete') {
              // Only the still-open confirmation can compare its original
              // record with the complete, refreshed list (including its tail).
              unchanged = !!(await options.canRetryDelete?.());
            } else if ('action' in params) {
              unchanged = params.action === 'dismiss' ? !!(await options.canRetryDismiss?.())
                : params.action === 'confirm' && !!options.canRetryConfirm?.() && !!snapshot.value
                  && sameReviewContext(before, snapshot.value);
            }
            const latest = snapshot.value;
            if (unchanged && page === feedbackPage && latest?.revision === refreshed.revision && sameLogin(connection, latest.connection)) {
              return await call(method, params, { onDeleteError: options.onDeleteError });
            }
          }
        }
        if (method === 'memory.manage' && reply.error.kind === 'conflict'
          && ['这条建议已处理。', '已有相同记忆。'].includes(reply.error.message)) {
          reportError(reply.error.message);
          return undefined;
        }
        const message = method === 'connection.archivePreparation' && reply.error.kind === 'permission' && archivePreparationRejections.has(reply.error.message)
          ? reply.error.message
          : method.startsWith('model.') && reply.error.kind === 'auth'
          ? '模型凭据或权限需重新确认。'
          // Model commands return static native messages, without provider diagnostics.
          : errorMessages[reply.error.kind] ?? errorMessages.unknown;
        reportError(message, reply.error.kind);
        return undefined;
      }
      if (connectionDraft) return reply.data;
      acceptSnapshot(reply.data);
      if (reply.data && typeof reply.data === 'object' && 'snapshot' in reply.data) acceptSnapshot(reply.data.snapshot);
      if (startsConnection && connectionOpen.value && !isPending('connection.cancel') && isSnapshot(reply.data)) {
        guidedSession.value = reply.data.connection.sessionId;
      }
      return reply.data;
    } catch {
      if (options.isCurrent && !options.isCurrent()) return undefined;
      reportError('本机服务不可用，请刷新状态或重启客户端。');
      return undefined;
    } finally {
      const index = background ? -1 : pending.value.indexOf(method);
      if (index >= 0) pending.value = pending.value.filter((_, i) => i !== index);
    }
  }

  // A completed read can invalidate the worker revision without changing
  // learning consent. Retry only an explicit conflict, once, never learnNow.
  async function saveLearning(params: MethodMap['agent.learning'], stillEditing: () => boolean) {
    const binding = () => {
      const s = snapshot.value, cfg = s?.agent.learning;
      if (!s?.connection.accountAlias || !s.connection.sessionId || !cfg) return null;
      return JSON.stringify([s.connection.accountAlias, s.connection.sessionId, s.connection.identityState,
        s.model?.fingerprint, s.model?.ready, cfg.generation, cfg.enabled, cfg.scheduled, cfg.modelFingerprint,
        cfg.hour, cfg.weekly, cfg.weekDay, cfg.weeklyHour, s.agent.enabled, s.runtime.paused, s.runtime.sleeping]);
    };
    const before = binding();
    let conflict = false;
    const result = await call('agent.learning', params, { onRevisionConflict: () => { conflict = true; } });
    if (result || !conflict || !before || binding() !== before || !stillEditing()) return result;
    return call('agent.learning', params);
  }

  // Refresh only the saved API connection. Never retain a key or send a
  // draft, inference request or ChatGPT login attempt from a timer.
  const catalogInterval = 30 * 60_000;
  const apiCatalog = shallowRef<{ models: ModelOption[]; tested: boolean } | null>(null);
  const savedApi = computed(() => {
    const m = snapshot.value?.model;
    if (!m?.ready || m.protocol !== 'openai-responses'
        || !m.keyConfigured || !m.endpoint || !/^[a-f0-9]{64}$/.test(m.fingerprint)) return null;
    return { endpoint: m.endpoint, modelFingerprint: m.fingerprint };
  });
  let nextCatalogAt = Infinity, catalogGeneration = 0;
  function rememberApiCatalog(models: ModelOption[] | null) {
    catalogGeneration++;
    apiCatalog.value = savedApi.value && models?.length ? { models, tested: true } : null;
    nextCatalogAt = savedApi.value ? now.value + catalogInterval : Infinity;
  }
  watch([() => savedApi.value?.modelFingerprint, () => savedApi.value?.endpoint, () => snapshot.value?.connection.accountAlias],
    () => rememberApiCatalog(null), { flush: 'sync' });
  watch(now, async time => {
    const params = savedApi.value;
    if (time < nextCatalogAt || !params || !initialized.value || !nativeAvailable.value
      || busy.value || snapshot.value?.runtime.sleeping || snapshot.value?.runtime.paused) return;
    nextCatalogAt = time + catalogInterval;
    const generation = ++catalogGeneration;
    const current = () => generation === catalogGeneration && initialized.value;
    const reply = await call('model.list', {...params, background:true}, { isCurrent: current, onListError: () => {} });
    if (!current()) return;
    const data = decodeCatalog(reply, false);
    // A background outage must not erase a user's selection or unlock the form.
    if (data?.models.length) apiCatalog.value = { models: data.models, tested: !!apiCatalog.value?.tested };
  });

  async function refresh() {
    if (!refreshing) refreshing = call('snapshot', {}).finally(() => { refreshing = undefined; });
    return refreshing;
  }

  // Only the recent metadata page is automatic. Fetch older pages on demand.
  const chatSyncKey = computed(() => {
    const c = snapshot.value?.connection;
    return initialized.value && nativeAvailable.value && external.canListChats(snapshot.value) && c?.accountAlias && c.sessionId
      ? c.accountAlias + '/' + c.sessionId : '';
  });
  const syncingChats = ref(false);
  const nextPageToken = ref<string>();
  // Resolve IDs against the current snapshot. Muting hides the row without
  // removing any read grants or active reviews.
  const recentIds = ref<string[]>([]);
  const recentChats = computed(() => {
    const byId = new Map(selectedChats.value.map(chat => [chat.chatId, chat]));
    const inbox = snapshot.value?.runtime.inbox;
    const ids = inbox?.lastDiscoveryMs && canSyncChats.value && (collectorSync.value || !recentIds.value.length)
      ? inbox.recentIds : recentIds.value;
    return ids.map(id => byId.get(id)).filter((chat): chat is Chat => !!chat && !chat.muted);
  });
  const hasOlderChats = computed(() => !!nextPageToken.value);
  const newChats = computed(() => selectedChats.value.filter(hasNewActivity));
  const unread = computed(() => newChats.value.reduce((count, chat) => count + unreadCount(chat), 0));
  let recentTimer: ReturnType<typeof setInterval> | undefined;
  const chatSyncError = ref('');
  const canSyncChats = computed(() => !!chatSyncKey.value);
  const collectorSync = computed(() => !!globalRead.value?.automatic && !globalRead.value.collectionPaused
    && !snapshot.value?.runtime.paused && !snapshot.value?.runtime.sleeping);
  let paginating = false;
  let syncGeneration = 0;
  let syncedKey = '';
  watch(chatSyncKey, () => {
    paginating = false;
    nextPageToken.value = undefined;
    recentIds.value = [];
    syncGeneration++;
    syncedKey = '';
    chatSyncError.value = '';
  }, { flush: 'sync' });
  watch([chatSyncKey, collectorSync, () => snapshot.value?.runtime.inbox?.lastDiscoveryMs], ([key, collecting, at]) => {
    if (!key || !collecting || !at || paginating || syncingChats.value) return;
    nextPageToken.value = snapshot.value?.runtime.inbox?.nextPageToken;
    chatSyncError.value = '';
    syncedKey = key;
  }, { flush: 'sync' });
  watch([chatSyncKey, busy, syncingChats, collectorSync], ([key, pending, running, collecting]) => {
    if (key && !collecting && key !== syncedKey && !pending && !running) void syncChats();
  });
  async function syncChats(older = false) {
    const key = chatSyncKey.value, generation = syncGeneration;
    if (!key || syncingChats.value || busy.value) return;
    const current = () => key === chatSyncKey.value && generation === syncGeneration;
    syncedKey = key;
    paginating = older;
    syncingChats.value = true;
    chatSyncError.value = '';
    try {
      const cursor = older ? nextPageToken.value : undefined;
      if (older && !cursor) return;
      const params = { chatType: 'all', recent: true, ...(cursor ? { pageToken: cursor } : {}) } as const;
      let result: unknown;
      // A collector commit can advance the revision. Replay discovery at
      // most once, within this exact login.
      for (let attempt = 0; attempt < 2; attempt++) {
        let conflict = false;
        result = await call('chats.discover', params, { isCurrent: current, onDiscoveryError: kind => { conflict = kind === 'conflict'; } });
        if (!current()) return;
        if (!conflict) break;
      }
      const page = result && typeof result === 'object' && 'page' in result
        ? result.page as { items?: Chat[]; hasMore?: boolean; nextPageToken?: string } | null : null;
      const next = page?.nextPageToken;
      if (Array.isArray(page?.items) && (page.hasMore === false ||
          (page.hasMore === true && typeof next === 'string' && next && next !== cursor && next.length <= 4096))) {
        if (!older) recentIds.value = page.items.map(chat => chat.chatId);
        nextPageToken.value = page.hasMore ? next : undefined;
      } else {
        chatSyncError.value = '会话未同步完整，请刷新重试。';
      }
    } finally {
      syncingChats.value = false;
    }
  }

  async function initialize() {
    if (initialized.value) return;
    initialized.value = true;
    clock = setInterval(() => { now.value = Date.now(); }, 1000);
    if (!nativeAvailable.value) return;
    recentTimer = setInterval(() => {
      if (collectorSync.value) return;
      if (document.visibilityState === 'visible' && !snapshot.value?.runtime.paused && !snapshot.value?.runtime.sleeping && !connectionOpen.value && !document.querySelector('[role="dialog"]')) void syncChats();
    }, 60_000);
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
    try {
      unlistenPause = await listen<unknown>(PAUSE_UNCONFIRMED_EVENT, ({ payload }) => {
        if (!payload || typeof payload !== 'object' || Array.isArray(payload) || Object.keys(payload).length !== 1
          || !Object.hasOwn(payload, 'paused') || !('paused' in payload) || typeof payload.paused !== 'boolean') return;
        error.value = payload.paused
          ? '尚未确认全部停止，青雀可能仍在处理来信。请在概览中核对后重试。'
          : '尚未确认继续活动。请在概览中核对后重试。';
      }, { target: { kind: 'WebviewWindow', label: 'main' } });
    } catch {
      error.value = '无法接收菜单栏暂停反馈。';
    }
    await refresh();
  }

  function dispose() {
    rememberApiCatalog(null);
    clearPageFeedback();
    if (recentTimer) clearInterval(recentTimer);
    initialized.value = false;
    unlisten?.(); unlisten = undefined;
    unlistenQuit?.(); unlistenQuit = undefined;
    unlistenPause?.(); unlistenPause = undefined;
    if (clock) clearInterval(clock);
  }
  function notify(message: string) {
    clearTimeout(noticeTimer);notice.value = message;
    noticeTimer=setTimeout(()=>{notice.value=null;},feedbackDuration);
  }
  function isPending(method: ProductMethod) { return pending.value.includes(method); }

  return { snapshot, transitionRequired, transitionAction, queue, replyEdits, decisionNotes, replies, inReplyScope, globalRead, collecting, conversationPanel, nativeAvailable, initialized, pending, busy, error, notice, clearPageFeedback, connectionOpen, openFeishuWindow, now,
    canSyncChats, syncChats, syncingChats, chatSyncError, conversationTarget,
    selectedChats, newChats, unread, recentChats, hasOlderChats, pendingApprovals, externalProfileReady, ownedFeishuProfile, feishuReady, modelReady, canRunAgent, canResumeTask, modelLabel, connectionPrompt, connectionLabel, runtimeLabel, agentState, collectionState, apiCatalog, rememberApiCatalog, call, saveLearning, refresh, initialize, dispose, notify, isPending };
});
