import { computed, ref, shallowRef, watch } from 'vue';
import { defineStore } from 'pinia';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { Chat, ClientSnapshot, ErrorKind, MethodMap, ProductMethod, ProductReply } from '../../shared/ipc';
import { STATE_EVENT, QUIT_UNCONFIRMED_EVENT, PAUSE_UNCONFIRMED_EVENT } from '../../shared/ipc';
import { conversationQueue, hasNewActivity, needsGlobalModelReview, noReplyDecision, pendingApproval, unreadCount, type ConversationItem, type ConversationPanel, type ReplyEdit } from '../conversations';
import { taskActivity } from '../agent';
import { memoryListVersion } from '../memory';
import { beforeClaim, conflictReason, recoverMutation, revisionMessage, sameLogin, type Mutation, type RevisionChecks } from '../revision';
import { decodeCatalog, modelDisplayLabel, type ModelOption } from '../model-state';
import * as external from '../external-state';
import { isWindows } from '../platform';
import { blocks, operationFor, type Operation, type OperationTarget } from '../operations';
import type { DelegationSeed } from '../delegation';
import { contactMatches, contactTitles, editableContact } from '../communication';

const errorMessages: Record<ErrorKind, string> = {
  validation: '请检查输入和配置。',
  conflict: '请先核对最新结果，避免重复操作。',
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
  const operations = shallowRef<Operation[]>([]);
  const pending = computed(() => operations.value.map(op => op.method));
  const error = ref<string | null>(null);
  const notice = ref<string | null>(null);
  let feedbackPage = 0;
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let errorTimer: ReturnType<typeof setTimeout> | undefined;
  // Replacing a transient hint must never time out a subsequent warning
  // (for example an unconfirmed quit or pause).
  watch(error, () => {
    clearTimeout(errorTimer);
    errorTimer = undefined;
  }, { flush: 'sync' });
  function clearPageFeedback() {
    feedbackPage++;
    clearTimeout(noticeTimer);
    notice.value = null;
    if (errorTimer !== undefined) error.value = null;
  }
  const connectionOpen = ref(false);
  const showDocumentPermissions = ref(false);
  function openDocumentPermissions() {
    showDocumentPermissions.value = true;
    connectionOpen.value = true;
  }
  const diagnostics = ref<{id?:string} | null>(null);
  // A one-shot source for the task page. Keep message text out of URLs and history.
  const delegationSeed = shallowRef<DelegationSeed>();
  watch([() => snapshot.value?.connection.accountAlias, () => snapshot.value?.connection.sessionId,
    () => snapshot.value?.connection.identityState], () => { diagnostics.value = null; delegationSeed.value=undefined; }, {flush:'sync'});
  watch(()=>snapshot.value?.data?.bodyCount,(n,old)=>{ if ((n??0)<(old??0)) delegationSeed.value=undefined; },{flush:'sync'});
  const conversationPanel = ref<ConversationPanel | null>(null);
  watch([() => snapshot.value?.connection.sessionId, () => snapshot.value?.connection.identityState], () => {
    if (conversationPanel.value?.kind==='directory') conversationPanel.value=null;
  });
  const conversationTarget = ref<'待处理' | '未读' | '列表' | null>(null);
  const now = ref(Date.now());
  let clock: ReturnType<typeof setInterval> | undefined;
  let unlisten: UnlistenFn | undefined;
  let unlistenQuit: UnlistenFn | undefined;
  let unlistenPause: UnlistenFn | undefined;
  let refreshing: Promise<unknown> | undefined;
  // Aggregate only for maintenance, account changes and background scheduling.
  const installingUpdate = ref(false);
  const busy = computed(() => installingUpdate.value || operations.value.length > 0);
  function busyFor(area: Operation['area'], target?: OperationTarget) {
    return operations.value.some(op => blocks(op, area, target));
  }
  function reviewBusy(item: ConversationItem) {
    const approval = item.approval ?? item.heldDraft;
    return busyFor('chat', {
      chatId:item.chatId, taskId:item.task?.taskId ?? approval?.taskId, approvalId:approval?.approvalId,
    });
  }
  const selectedChats = computed(() => snapshot.value?.chats.filter(chat => chat.selectable && chat.selected) ?? []);
  const contactNames = computed(()=>contactTitles(selectedChats.value));
  const pendingApprovals = computed(() => (snapshot.value?.agent?.approvals ?? []).filter(approval => pendingApproval(approval,now.value)));
  const feishuReady = computed(() => external.feishuReady(snapshot.value));
  const missingFeishuPermissions = computed(() => {
    const c = snapshot.value?.connection;
    const missing = c?.scopeMissing ?? [];
    const reactions = 'im:message.reactions:read';
    return {
      reactions: feishuReady.value && c?.assetState === 'verified' && c.configState === 'ready'
        && c.oauthState === 'partial' && !c.replacingApp && missing.includes(reactions) && !c.scopeGranted?.includes(reactions),
      other: missing.filter(scope => scope !== reactions),
    };
  });
  const queue = computed(() => {
    const agent = snapshot.value?.agent;
    const tasks = agent?.tasks ?? [];
    return conversationQueue(agent?.extraDecisions ? [...tasks, ...agent.extraDecisions] : tasks, agent?.approvals ?? [], snapshot.value?.chats, agent?.policies, now.value, snapshot.value ?? undefined);
  });
  // Keep unsent edits in this session only, bound to an exact approval or decision.
  // Recreate review forms as well as clearing the edit cache on reauthorization.
  // An approval can survive a new Feishu session with the same account and ID.
  function reviewKey(id: string) {
    const login = snapshot.value?.connection;
    return JSON.stringify([login?.accountAlias, login?.sessionId, login?.identityState, feishuReady.value, id]);
  }
  const replyEdits = ref<Record<string, ReplyEdit>>({});
  const decisionNotes = ref<Record<string, string>>({});
  function quickNoReply(item?: ConversationItem) {
    return item && noReplyDecision(item,decisionNotes.value[item.key]);
  }
  async function confirmNoReply(item: ConversationItem) {
    const decision = quickNoReply(item);
    if (!decision || reviewBusy(item) || !queue.value.all.includes(item)) return;
    if (await call('tasks.inbox',decision)) notify('已标记为无需回复。');
  }
  watch([queue, () => snapshot.value?.connection, feishuReady], ([items, login, verified], [, previous]) => {
    if (!verified || !login || !sameLogin(previous,login)) {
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
  function canEditCommunication(chat:Chat | null | undefined) {
    return !!snapshot.value?.communicationAvailable && feishuReady.value && editableContact(chat,now.value);
  }
  const modelReady = computed(() => external.configuredModelReady(snapshot.value));
  const canRunAgent = computed(() => external.canRunAgent(snapshot.value));
  const canResumeTask = (taskId: string) => external.canResumeTask(snapshot.value, taskId);
  const modelLabel = computed(() => modelDisplayLabel(snapshot.value?.model));
  const connectionInterrupted = computed(() => {
    const c = snapshot.value?.connection;
    if (!ownedFeishuProfile.value || !c?.accountAlias || c.replacingApp || c.configState !== 'ready'
        || c.identityState !== 'unverified') return false;
    // A newly issued grant still awaits the normal identity check.
    if (c.oauthState === 'complete' || c.oauthState === 'partial') return c.refresh?.status !== 'reported';
    return ['network_error','expired','needs_authorization','security_confirmation_required'].includes(c.oauthState);
  });
  const canRestoreOriginal = computed(() => {
    const c = snapshot.value?.connection;
    return connectionInterrupted.value && c?.assetState === 'verified' && c.oauthState === 'needs_authorization'
      && c.dpopPinned && c.dpopFailure === 'issuance' && !!c.bearerRecovery && c.canRestoreOriginal === true;
  });
  const connectionPrompt = computed(() => {
    const c = snapshot.value?.connection;
    if (c?.identityState === 'restoring') return { action: '正在自动登录…', note: '正在核对飞书账号…' };
    if (c?.identityState === 'awaiting_confirmation' || c?.identityState === 'mismatch')
      return { action: '核对账号', note: '请核对飞书账号后继续。' };
    if (c?.oauthState === 'security_confirmation_required') return { action: '安全确认', note: '请先在飞书完成安全确认。' };
    if (c?.oauthState === 'network_error') return { action: '重试连接', note: '暂时无法连接飞书，请检查网络。' };
    if (canRestoreOriginal.value) return { action: '恢复原连接', note: '请核对原飞书账号，尝试恢复连接。' };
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
    if (canRestoreOriginal.value) return '待恢复原连接';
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
  const pendingAuthorization = computed(() => {
    const s = snapshot.value;
    if (needsGlobalModelReview(s, now.value)) return '等待模型授权';
    return s?.readGrants?.some(g => g.decision === 'allowed' && (g.expiresAtMs === null || g.expiresAtMs > now.value))
      ? null : '等待会话授权';
  });
  const agentState = computed(() => {
    const s = snapshot.value;
    if (!s) return '待就绪';
    if (s.runtime.paused || s.runtime.sleeping || !s.agent.enabled) return '已暂停';
    if (!feishuReady.value) return '待连接';
    if (!modelReady.value) return '待配置';
    return s.autonomousEnabled ? '运行中' : pendingAuthorization.value ? '待授权' : '待就绪';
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
    if (!snapshot.value.autonomousEnabled) return pendingAuthorization.value ?? '暂无可处理的会话，请检查会话设置。';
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
      || c.identityState === 'restoring' || !c.sessionId || !c.canOpenBrowser || !['preparing', 'ready'].includes(c.configState)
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

  async function call<M extends ProductMethod>(method: M, params: MethodMap[M], options: RevisionChecks & {
    isCurrent?: () => boolean;
    onListError?: (message: string) => void;
    onMemoryError?: (message: string) => void;
    onCommunicationError?: (message:string) => void;
    backgroundDiscovery?: boolean;
    focusChatId?: string;
    taskChatId?: string;
    communicationChatId?: string;
    retried?: boolean;
    memoryRetryOf?: string;
  } = {}): Promise<unknown | undefined> {
    if (!nativeAvailable.value) {
      error.value = '请在 Vesivo 客户端中操作。';
      return undefined;
    }
    const communication = method.startsWith('communication.');
    const blocked = external.externalActionBlock(snapshot.value, method, params);
    if (blocked) {
      if (method.startsWith('memory.') && options.onMemoryError) options.onMemoryError(blocked);
      else if (communication && options.onCommunicationError) options.onCommunicationError(blocked);
      else error.value = blocked;
      return undefined;
    }
    const discovery = method === 'chats.discover' && options.backgroundDiscovery;
    const startsConnection = method === 'connection.start' || method === 'connection.authorizeTools';
    const requestId = options.memoryRetryOf && method.startsWith('memory.')
      ? options.memoryRetryOf + '.retry' : crypto.randomUUID();
    const page = feedbackPage;
    const reportError = (message: string, kind?: ErrorKind) => {
      if (discovery) return;
      else if (method === 'model.list' && options.onListError) options.onListError(message);
      else if (method.startsWith('memory.') && options.onMemoryError) options.onMemoryError(message);
      else if (communication && options.onCommunicationError) options.onCommunicationError(message);
      else if ((kind !== 'validation' && kind !== 'conflict') || page === feedbackPage) {
        error.value = message;
        if (kind === 'validation' || kind === 'conflict') {
          clearTimeout(errorTimer);
          errorTimer = setTimeout(() => { error.value = null; }, feedbackDuration);
        }
      }
    };
    const connectionDraft = method === 'model.list' || method.startsWith('model.login.');
    const readsOnly = connectionDraft || ['snapshot', 'agent.focusList', 'agent.focusSource', 'data.messages', 'data.topics', 'data.operations', 'tasks.get', 'tasks.list', 'tasks.work', 'memory.list', 'communication.get', 'communication.suggestions'].includes(method);
    const before = snapshot.value;
    const connection = before?.connection;
    const alias = connection?.accountAlias;
    const revision = before?.revision;
    // Attach the version of the saved list read by this click. Proposals use
    // their own independent list and must not accept a saved-memory token.
    const saved = method==='memory.manage' && 'action' in params
      && ['global','chat','disable','enable'].includes(params.action);
    const wireParams = saved && before?.data.memoryVersion && !('memoryVersion' in params)
      ? {...params,memoryVersion:before.data.memoryVersion} : params;
    const listSection = method === 'memory.list' && 'section' in params ? params.section : undefined;
    const listVersion = method === 'memory.list' ? memoryListVersion(before, listSection) : undefined;
    const accountBound = communication || /^(reading\.|chats\.|agent\.|tasks\.|memory\.|approvals\.|documents\.)/.test(method);
    // These queries rerun on every collector revision. They have their own
    // loading state and must not disable a dialog or clear a save error.
    const background = (readsOnly && (method !== 'snapshot' || !!before)) || method === 'chats.markRead' || !!discovery;
    // A pre-registration retry is still the same click. Keep its original
    // reservation until the outer call settles, including the refresh.
    const operation = background || options.retried ? null : operationFor({method,params} as Mutation, before,
      options.focusChatId ?? options.taskChatId ?? options.communicationChatId);
    if (operation) {
      // Cancelling an in-flight login must remain possible.
      if (method === 'connection.cancel' ? isPending(method) : busyFor(operation.area, operation)) return;
      if (startsConnection || method === 'connection.cancel' || method === 'connection.disconnect') guidedSession.value = null;
      operations.value = [...operations.value, operation];
      error.value = null;
    }
    try {
      // Reject a changed form object even if its original target is still valid.
      const intent = !readsOnly && !method.startsWith('model.') ? JSON.stringify(params) : undefined;
      const reply = await invoke<ProductReply>('vesivo_call', {
        request: { requestId, method, params:wireParams, ...(!readsOnly && revision !== undefined ? { expectedRevision: revision } : {}) },
      });
      if (options.isCurrent && !options.isCurrent()) return undefined;
      if (reply.requestId !== requestId) {
        reportError(errorMessages.protocol);
        return undefined;
      }
      if (accountBound && alias !== snapshot.value?.connection.accountAlias) return undefined;
      if (communication && (connection?.sessionId !== snapshot.value?.connection.sessionId
          || connection?.identityState !== snapshot.value?.connection.identityState)) return undefined;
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
        // Refresh first. Only a proved refusal before registration can be reconsidered.
        const conflict = reply.error.kind === 'conflict' && !connectionDraft && method !== 'snapshot';
        const advanced = !readsOnly && snapshot.value && reply.revision > snapshot.value.revision;
        const refreshed = conflict || advanced ? await refreshAfter(reply.revision) : undefined;
        if (options.isCurrent && !options.isCurrent()) return undefined;
        if (conflict && before && intent!==undefined && page===feedbackPage && beforeClaim(reply, method)
            && intent===JSON.stringify(params)
            && (reply.revision>before.revision || (reply.error.code==='memory_changed' && reply.revision===before.revision))
            && isSnapshot(refreshed) && refreshed.revision>=reply.revision && sameLogin(connection,refreshed.connection)) {
          const latest=snapshot.value;
          if (latest && latest.revision>=refreshed.revision && sameLogin(connection,latest.connection)) {
            const recovery=await recoverMutation({method,params} as Mutation,before,latest,options,!!options.retried);
            if (options.isCurrent && !options.isCurrent()) return undefined;
            if (page===feedbackPage && snapshot.value?.revision===latest.revision && sameLogin(connection,snapshot.value.connection)
                && intent===JSON.stringify(params)) {
              if (recovery==='complete') return latest;
              if (recovery==='retry' && !options.retried) {
                return await call(method,params,{...options,retried:true, memoryRetryOf:method.startsWith('memory.') ? requestId : undefined});
              }
              if (recovery && typeof recovery==='object') {
                reportError(recovery.message,'conflict');
                return undefined;
              }
            }
          }
        }
        if (discovery || (conflict && method==='chats.markRead')) return undefined;
        if (connectionDraft || method === 'model.saveChatGPT') {
          // Native model setup returns only fixed local messages, never provider text.
          reportError(reply.error.message, reply.error.kind);
          return undefined;
        }
        if (conflict) {
          const message = beforeClaim(reply,method)
            ? revisionMessage(method,params,!!options.retried)
            : conflictReason(method,reply.error.message) ?? errorMessages.conflict;
          reportError(message,'conflict');
          return undefined;
        }
        if (method==='tasks.delegate' && ['validation','permission','protocol'].includes(reply.error.kind)) {
          // Only display exact local guidance, never model output or service diagnostics.
          const reason=conflictReason(method,reply.error.message);
          if (reason) { reportError(reason,reply.error.kind); return undefined; }
        }
        if (isWindows && (method === 'data.clearConfiguration' || method === 'data.eraseAll')
            && (reply.error.kind === 'unsupported' || reply.error.kind === 'storage')) {
          reportError(reply.error.kind === 'unsupported'
            ? '飞书专用服务未就绪，尚未开始清理。请修复 Vesivo 安装并重新打开应用。'
            : '本地清理未完成。请检查飞书专用服务和本地目录，重新打开应用后核对清理结果。', reply.error.kind);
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
      if (operation) operations.value = operations.value.filter(op => op !== operation);
    }
  }

  function saveLearning(params: MethodMap['agent.learning'], stillEditing: () => boolean) {
    return call('agent.learning',params,{stillEditing});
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

  async function refreshAfter(revision:number) {
    const pendingRead=refreshing;
    const result=await refresh();
    // An in-flight snapshot may have been captured before the rejection.
    // Read past that barrier at most once. Never relabel a stale snapshot.
    if (pendingRead && isSnapshot(result) && result.revision<revision) return refresh();
    return result;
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
  // The group finder has its own cursor. It must not replace the mixed
  // recent list or advance the page the owner opened in conversation settings.
  async function directoryPage(chatType:'all'|'group', cursor?:string, active=()=>true) {
    const key = chatSyncKey.value, generation = syncGeneration;
    if (!key || syncingChats.value || busy.value) return;
    const current = () => key === chatSyncKey.value && generation === syncGeneration && active();
    syncingChats.value = true;
    try {
      const params = { chatType, recent: true, ...(cursor ? { pageToken: cursor } : {}) } as const;
      const result = await call('chats.discover', params, {isCurrent:current,backgroundDiscovery:true});
      if (!current()) return;
      const page = result && typeof result === 'object' && 'page' in result
        ? result.page as { items?: Chat[]; hasMore?: boolean; nextPageToken?: string } | null : null;
      const next = page?.nextPageToken;
      if (Array.isArray(page?.items) && (page.hasMore === false ||
          (page.hasMore === true && typeof next === 'string' && next && next !== cursor && next.length <= 4096))) {
        return {items:page.items, next:page.hasMore ? next : undefined};
      }
    } finally {
      syncingChats.value = false;
    }
  }
  async function syncChats(older = false) {
    const key = chatSyncKey.value, generation = syncGeneration;
    const cursor = older ? nextPageToken.value : undefined;
    if (!key || syncingChats.value || busy.value || (older && !cursor)) return;
    syncedKey = key;
    paginating = older;
    chatSyncError.value = '';
    const page = await directoryPage('all',cursor);
    if (generation !== syncGeneration) return;
    if (!page) { chatSyncError.value = '会话未同步完整，请刷新重试。'; return; }
    if (!older) recentIds.value = page.items.map(chat => chat.chatId);
    nextPageToken.value = page.next;
  }
  function discoverGroups(cursor:string|undefined, current:()=>boolean) {
    return directoryPage('group',cursor,current);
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
        const next=event.payload;
        if (!isSnapshot(next)) {void refresh();return;}
        const previous=snapshot.value;
        acceptSnapshot(next);
        // Only a newer push for the same verified account can announce a
        // change. Keep personal instructions and contact names out of banners.
        const alert=next.agent.delegationAlert;
        if (!alert || !previous || previous.revision>=next.revision || next.connection.identityState!=='verified'
          || !sameLogin(previous.connection,next.connection)) return;
        if (alert.kind==='attention') notify(alert.feedback?'委托反馈需要你处理，请到任务中查看。':'有委托需要你确认，请查看任务。');
        if (alert.kind==='progress') notify(alert.feedback?'已完成的委托有新反馈，请到任务中查看。':'委托有新进展，请查看任务。');
        if (alert.kind==='done') notify('有委托已完成，请在任务中查看结果。');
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
      error.value = isWindows ? '无法接收系统托盘暂停反馈。' : '无法接收菜单栏暂停反馈。';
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

  return { snapshot, isWindows, transitionRequired, transitionAction, queue, reviewKey, replyEdits, decisionNotes, quickNoReply, confirmNoReply, replies, inReplyScope, globalRead, collecting, conversationPanel, delegationSeed, nativeAvailable, initialized, pending, busy, busyFor, reviewBusy, error, notice, clearPageFeedback, connectionOpen, showDocumentPermissions, openDocumentPermissions, diagnostics, openFeishuWindow, now,
    installingUpdate, canSyncChats, syncChats, discoverGroups, syncingChats, chatSyncError, conversationTarget, missingFeishuPermissions,
    selectedChats, newChats, unread, recentChats, hasOlderChats, pendingApprovals, externalProfileReady, ownedFeishuProfile, feishuReady, modelReady, canRunAgent, canResumeTask, modelLabel, connectionPrompt, connectionInterrupted, connectionLabel, runtimeLabel, agentState, collectionState, apiCatalog, rememberApiCatalog, call, saveLearning, refresh, initialize, dispose, notify, isPending,
    contactNames, canEditCommunication, contactMatches };
});
