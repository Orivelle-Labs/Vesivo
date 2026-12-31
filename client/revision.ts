import type { ClientSnapshot, MethodMap, ProductMethod, ProductReply } from '../shared/ipc';
import { canRunAgent } from './external-state.ts';
import { sameReviewContext } from './memory.ts';
import { ownerHandles } from './conversations.ts';
import { editableContact } from './communication.ts';

type Failed = Extract<ProductReply,{ok:false}>;
export type Mutation = { [M in ProductMethod]: {method:M; params:MethodMap[M]} }[ProductMethod];
export interface RevisionChecks {
  canRetryDismiss?: () => Promise<boolean>;
  canRetryDelete?: () => Promise<boolean>;
  canRetryConfirm?: () => boolean;
  canRetrySaved?: () => Promise<boolean>;
  stillEditing?: () => boolean;
  stillReading?: () => boolean;
}

export function beforeClaim(reply:Failed, method:ProductMethod) {
  const {error} = reply;
  if (error.kind!=='conflict') return false;
  // Native owns a separate receipt for model changes and clearing all data.
  // The worker not having claimed its own request does not prove those safe.
  if (method.startsWith('model.') || method.startsWith('data.')) return false;
  if (error.code != null) return error.code==='stale_revision'
    || (method==='memory.manage' && error.code==='memory_changed');
  // Completed deletion shipped with explicit pre-registration codes.
  if (method==='tasks.deleteCompleted') return false;
  // Older workers have exactly one pre-registration rejection with this text.
  return error.message==='状态已变化，请刷新后再确认。';
}

export function sameLogin(before: ClientSnapshot['connection'] | undefined, after: ClientSnapshot['connection']) {
  return !!before?.accountAlias && !!before.sessionId && before.accountAlias === after.accountAlias
    && before.sessionId === after.sessionId && before.identityState === after.identityState;
}

// Unread counters and poll usage can advance between rendering and clicking.
// A new message, policy, grant, pending plan or delivery mode needs a fresh decision.
function replyContext(s: ClientSnapshot, chatId: string, takenOver: boolean, threadId?:string) {
  const chat = s.chats.find(c => c.chatId === chatId);
  const policy = s.agent.policies.find(p => p.chatId === chatId);
  const grant = s.readGrants?.find(g => g.grantId === policy?.readGrantId);
  if (!chat?.selected || !chat.selectable || chat.paused || chat.decision !== 'allowed'
      || !policy || ownerHandles(policy,threadId) !== takenOver || !policy.enabled || policy.revoked || policy.readBlocked
      || grant?.decision !== 'allowed' || !grant.chatIds.includes(chatId) || !canRunAgent(s)) return null;
  const { activity, pinnedUntilMs, ...target } = chat;
  const { usage: _usage, chatIds, ...scope } = grant;
  const { usage: _calls, ...settings } = policy;
  const tasks = [...s.agent.tasks, ...(s.agent.extraDecisions ?? [])].filter(t => t.chatId === chatId)
    .map(t => [t.taskId, t.threadId, t.status, t.pauseSource, t.informationVersion, t.updatedAtMs, t.source?.messageIds, t.ownerReview]);
  return JSON.stringify([target, activity?.id, activity?.messageId, activity?.atMs, settings, scope, [...chatIds].sort(), tasks,
    s.agent.approvals.filter(a => a.chatId === chatId).map(a => [a.approvalId, a.status, a.digest]),
    s.connection.scopeGranted, s.connection.sendAvailable, s.model?.fingerprint, s.agent.enabled, s.agent.replySettings,
    s.runtime.paused, s.runtime.sleeping]);
}

const same = (left:unknown,right:unknown)=>JSON.stringify(left)===JSON.stringify(right);
function learningSettings(s:ClientSnapshot) {
  const cfg=s.agent.learning;
  return cfg && [s.model?.fingerprint,s.model?.ready,cfg.generation,cfg.enabled,cfg.includeImages,cfg.scheduled,cfg.modelFingerprint,
    cfg.hour,cfg.weekly,cfg.weeklyNeedsConfirmation,cfg.weekDay,cfg.weeklyHour,s.agent.enabled,s.runtime.paused,s.runtime.sleeping];
}

// A changed login, authorization, model or deleted source is never progress.
// Counts, usage, list order and the latest incoming message change frequently.
function access(s:ClientSnapshot) {
  const c=s.connection;
  return [
    c.profile,c.independentStorageAccepted,c.assetState,c.configState,c.oauthState,c.readReady,c.sendAvailable,
    c.scopeGranted,c.scopeMissing,c.dpopMode,c.dpopPinned,c.refresh?.tokenType,c.refresh?.dpopKeyStatus,
    s.runtime.paused,s.runtime.sleeping,s.runtime.externalProfile,s.model?.fingerprint,s.model?.ready,
    s.agent.enabled,s.agent.learning?.generation,s.agent.learning?.includeImages,s.agent.replySettings,
    s.chats.map(({activity,lastMessageAtMs,pinnedUntilMs,...chat})=>chat),
    s.readGrants?.map(({usage,chatIds,...grant})=>[grant,chatIds?.slice().sort()]),
    s.agent.policies.map(p=>[p.policyId,p.chatId,p.version,p.enabled,p.takenOver,p.readBlocked,p.revoked,p.expiresAtMs,p.readGrantId]),
  ];
}

function taskState(s:ClientSnapshot, id:string) {
  const t=s.agent.tasks.find(t=>t.taskId===id);
  return t && [t,s.agent.approvals.filter(a=>a.taskId===id)];
}

function memoryVisible(s:ClientSnapshot,id:string) {
  return s.agent.memories.find(m=>m.memoryId===id);
}

type Recovery = 'retry'|'complete'|{message:string}|undefined;
const retryIf = (ok:unknown):Recovery=>ok?'retry':undefined;

/**
 * Decide whether the ONE original click is still applicable. Called only for
 * a proved pre-registration refusal and a refreshed snapshot of the same login.
 * The caller verifies the page and revision again after asynchronous checks.
 */
export async function recoverMutation(request:Mutation,before:ClientSnapshot,latest:ClientSnapshot,
    checks:RevisionChecks,retried:boolean):Promise<Recovery> {
  const {method,params}=request;
  if (method==='tasks.deleteCompleted') {
    // Message retention can run independently of the task list. A partial
    // expiry reloads all work pages before the confirmation is checked again.
    if (retried || !before.data.workCount || before.data.workCount!==latest.data.workCount
        || params.workVersion!==before.agent.workVersion || params.workVersion!==latest.agent.workVersion
        || (before.data.bodyCount>0 && latest.data.bodyCount===0)) return;
    return retryIf(await checks.canRetryDelete?.());
  }
  if (latest.data.bodyCount < before.data.bodyCount) return;
  if (method==='tasks.inbox' && (params.action==='redraft' || params.action==='answer')) {
    const task = [...before.agent.tasks,...(before.agent.extraDecisions ?? [])]
      .find(t=>t.taskId===params.taskId && t.informationVersion===params.version);
    const context=task && replyContext(before,task.chatId,false,task.threadId);
    const unchanged=task && context && context===replyContext(latest,task.chatId,false,task.threadId);
    if (unchanged && !retried) return 'retry';
    return {message:unchanged?'会话仍在更新，请稍后再起草。':'来信或权限已变化，请核对后再起草。'};
  }
  if (method==='agent.takeover' && !params.takenOver) {
    const context=replyContext(before,params.chatId,true);
    const policy=latest.agent.policies.find(p=>p.chatId===params.chatId);
    if (context && policy?.takenOver===false && policy.policyId===before.agent.policies.find(p=>p.chatId===params.chatId)?.policyId) {
      return params.draft ? {message:'此会话已恢复代理回复，请核对这条消息后再起草。'} : 'complete';
    }
    const unchanged=context && context===replyContext(latest,params.chatId,true);
    if (unchanged && !retried) return 'retry';
    const previous=before.chats.find(c=>c.chatId===params.chatId)?.activity;
    const current=latest.chats.find(c=>c.chatId===params.chatId)?.activity;
    const newMessage=current?.kind==='message' && (current.id!==previous?.id || current.messageId!==previous?.messageId);
    const action=params.draft?'起草':'恢复代理回复';
    return {message:newMessage ? '会话有新消息，请查看后再'+action+'。'
      : unchanged ? '会话仍在更新，请稍后再'+action+'。' : '会话或权限已变化，请核对后再'+action+'。'};
  }
  if (retried) return;
  switch (method) {
    // Only a proved pre-registration refusal is eligible. The worker must
    // still compare the opened profile version or the exact evidence ID.
    case 'communication.save': case 'communication.resolve':
      return retryIf(checks.stillEditing?.() && before.communicationAvailable && latest.communicationAvailable
        && same(access(before),access(latest))
        && (method==='communication.save' || same(learningSettings(before),learningSettings(latest))));
    case 'memory.manage': {
      if (params.action==='dismiss') return retryIf(await checks.canRetryDismiss?.());
      if (params.action==='confirm') return retryIf(checks.canRetryConfirm?.() && sameReviewContext(before,latest));
      if (!before.data.memoryVersion || !latest.data.memoryVersion || before.connection.identityState!=='verified'
          || !Array.isArray(before.readGrants) || !Array.isArray(latest.readGrants)
          || !same(access(before),access(latest))) return;
      // Entries beyond the snapshot must be checked against the complete list.
      const old=memoryVisible(before,params.memoryId);
      const fresh=memoryVisible(latest,params.memoryId);
      if (old && fresh && !same(old,fresh)) return;
      if ((params.action==='enable' || params.action==='global') && old?.expiresAtMs!=null && old.expiresAtMs<=Date.now()) return;
      if (checks.canRetrySaved) return retryIf(await checks.canRetrySaved());
      return retryIf(old && fresh);
    }
    case 'memory.delete': return retryIf(await checks.canRetryDelete?.());
    case 'memory.save': return retryIf(checks.stillEditing?.() && before.data.memoryVersion
      && before.data.memoryVersion===latest.data.memoryVersion && same(access(before),access(latest)));
    case 'agent.learning': return retryIf(checks.stillEditing?.() && before.agent.learning
      && same(learningSettings(before),learningSettings(latest)) && same(access(before),access(latest)));
    case 'preferences.save': return retryIf(same(before.preferences,latest.preferences));
    case 'chats.markRead': return retryIf(checks.stillReading?.()
      && latest.chats.some(c=>c.chatId===params.chatId && c.activity?.id===params.activityId));
    case 'chats.pin': {
      const now=Date.now();
      const group=(s:ClientSnapshot)=>s.chats.find(c=>c.chatId===params.chatId && c.chatType==='group'
        && editableContact(c,now));
      const old=group(before), fresh=group(latest);
      return retryIf(old && fresh && old.pinnedUntilMs===fresh.pinnedUntilMs && old.permissionRevision===fresh.permissionRevision);
    }
    case 'chats.discover': return retryIf(same(before.connection.scopeGranted,latest.connection.scopeGranted));
    case 'tasks.local':
      // Existing rows have atomic per-record versions, undo has a worker-owned
      // receipt. An unrelated task must not invalidate either of them.
      return retryIf(same(access(before),access(latest)));
    case 'tasks.control':
    case 'tasks.update': {
      if (method==='tasks.control' && params.action==='resume') return;
      const old=taskState(before,params.taskId);
      return retryIf(old && same(old,taskState(latest,params.taskId)) && same(access(before),access(latest)));
    }
    case 'agent.focusAction': return retryIf(params.action!=='draft' && params.action!=='delete' && before.agent.focus?.version
      && before.agent.focus.version===latest.agent.focus?.version && same(access(before),access(latest)));
    default: return;
  }
}

// Domain conflicts may follow a claimed receipt. Preserve known local reasons
// without displaying diagnostics or treating them as permission to resubmit.
const captureConflicts = [
  '这条消息在旧任务中，请到任务页点「核对旧任务」。',
  '这条消息对应的待办已完成，可在「已完成」中重新打开。',
  '这条消息对应的待办已变化，请到任务页核对。',
];
const conflictReasons: Partial<Record<ProductMethod, readonly string[]>> = {
  'communication.save': ['沟通偏好或联系人已变化，请重新打开后再保存。'],
  'communication.resolve': ['称呼建议已变化，请重新核对。','这次操作已无法撤销。','沟通偏好或联系人已变化，请重新核对。'],
  'tasks.delegate': [
    '相关会话有变化，请重新核对后再发送。',
    '原消息已有待核对的回复，请先在会话中核对发送结果。',
    '原消息仍有待处理的回复，请先在会话中处理或选择「无需回复」。',
    '委托已更新，请查看最新内容。', '请先确认会话授权和模型设置。', '相关会话或消息已变化，请重新生成计划。',
    '委托或原会话已变化，请重新核对。', '请先确认原会话的读取授权、联系对象和模型设置。', '正在核对反馈，请稍后查看。',
    '当前步骤不支持此操作。', '委托参数无效。', '原会话、消息或待办已变化，请从最新内容重新发起。',
    '原话题内没有可引用的对方消息，请改选该话题内的一条有效回复。',
    '没有符合当前读取与模型授权的会话或话题，请先检查授权和原消息。',
    '委托计划与当前的候选、依据或阶段不一致，请重新生成。', '请核对会话、话题和文字发送权限。',
    '请核对消息正文。', '发送结果待核对，不能重复发送。',
  ],
  'tasks.create': ['相同的委托已取消。请调整标题或要求后再创建。', '已有同内容的委托记录，正文已清除。请先核对处理结果。'],
  'tasks.capture': captureConflicts,
  'approvals.decide': ['原来信已变化或无法核对，请查看最新消息后重新起草。'],
  'memory.manage': ['这条建议已处理。', '已有相同记忆。'],
  'memory.organize': ['正在整理记忆。', '记忆已更新，请重新核对。', '学习模型已变化，请重新核对。', '正在总结，请稍后再整理。'],
  'memory.resolve': ['这组记忆已变化，请重新核对。', '记忆已变化，无法撤销。'],
  'tasks.local': ['这条待办已变化，请重新核对。', '待办状态已变化。', '此次撤销已失效。', '待办已变化，无法撤销。'],
  'tasks.deleteCompleted': ['已完成任务已变化，请重新核对后再删除。'],
  'tasks.handled': ['已处理列表已更改。'],
  'tasks.inbox': [...captureConflicts, '来信已更新，请重新查看。', '这条消息已处理。', '没有可更新的草稿。'],
  'agent.takeover': ['来信已更新，请重新查看。'],
  'agent.focusAction': ['关注事项已变化，请重新核对。', '已有该事项的回复，请到待处理核对。'],
  'agent.learnNow': ['正在总结。', '请重新核对本次学习范围。', '会话授权或模型已变化，请重新选择消息。',
    '原消息已撤回、清除或不可用，请重新选择。', '原文已变化，请重新核对。'],
  'reading.inbox': ['收信授权已变化。', '原收信已变更，请重新开启。', '请先停止现有的全局读取。'],
  'reading.run': ['已有读取窗口进行中。'],
  'connection.archivePreparation': ['当前连接准备已变化，旧归档请求不能作用于新的准备。'],
};
export function conflictReason(method:ProductMethod, message:string) {
  if (message==='这项操作仍在进行，请等待当前结果。' || message==='正在清理本机数据或安装更新。') return message;
  return conflictReasons[method]?.find(reason=>reason===message);
}

// Only fixed local feedback reaches the renderer. A rejected write has no
// effects, so tell the owner what must be reviewed before another click.
export function revisionMessage(method:ProductMethod,params:MethodMap[ProductMethod],retried:boolean) {
  if (retried) return '仍有更新，本次操作未执行。请稍后重试。';
  if (method==='communication.save') return '会话或偏好已更新，请重新加载后核对。';
  if (method==='communication.resolve') return '称呼建议或依据已更新，请重新核对。';
  if (method==='memory.organize') return '本机状态已更新，本次未整理，请重试。';
  if (method==='memory.resolve') return '本机状态已更新，请重新核对这组记忆。';
  if (method==='memory.manage' && 'action' in params && ['confirm','dismiss'].includes(params.action))
    return '记忆建议或适用范围已更新，请重新核对。';
  if (method.startsWith('memory.')) return '记忆或适用范围已更新，请核对最新内容。';
  if (method==='agent.learning') return '学习设置或授权已更新，本次修改未保存。';
  if (method==='agent.learnNow') return '学习范围已更新，请重新核对要学习的内容。';
  if (method==='approvals.decide') return '待确认的操作已更新，请核对最新内容后再决定。';
  if (method==='tasks.delegate') return '委托或授权已更新，请核对最新内容后再操作。';
  if (method==='tasks.deleteCompleted') return '本次未删除任务，请核对最新列表后重试。';
  if (method==='tasks.inbox' || method==='tasks.handled' || method==='agent.takeover')
    return '会话已更新，请查看最新消息后再操作。';
  if (method.startsWith('tasks.')) return '任务已更新，请查看最新进展后再操作。';
  if (method==='preferences.save') return '设置已更新，本次修改未保存。';
  if (method.startsWith('agent.focus')) return '关注内容已更新，请核对后再操作。';
  if (method.startsWith('connection.')) return '连接状态已更新，请核对当前账号和授权步骤。';
  if (method.startsWith('agent.') || method.startsWith('reading.') || method==='chats.update')
    return '会话或授权已更新，请重新核对操作范围。';
  return '本次操作未执行，请核对最新内容后重试。';
}
