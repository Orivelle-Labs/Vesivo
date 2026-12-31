import type { ClientSnapshot, MethodMap, ProductMethod } from '../shared/ipc';
import { modelReady } from './model-state.ts';

export const externalProfileReady = (snapshot: ClientSnapshot | null | undefined) => snapshot?.runtime?.externalProfile?.profile === 'vesivo-owned-v1'
  && snapshot.runtime.externalProfile.state === 'ready';
export const ownedFeishuProfile = (snapshot: ClientSnapshot | null | undefined) => externalProfileReady(snapshot)
  && snapshot?.connection?.profile === 'vesivo-owned-v1' && snapshot.connection.independentStorageAccepted === true;
/** Local cleanup may stop an existing owned flow even after protection is lost. */
export const canCancelFeishuConnection = (snapshot: ClientSnapshot | null | undefined) => snapshot?.connection?.profile === 'vesivo-owned-v1'
  && snapshot.connection.independentStorageAccepted === true
  && [snapshot.connection.attemptId, snapshot.connection.sessionId].some(id => typeof id === 'string' && id.length > 0);
export const feishuReady = (snapshot: ClientSnapshot | null | undefined) => ownedFeishuProfile(snapshot)
  && snapshot?.connection?.identityState === 'verified' && snapshot.connection.readReady === true;
export const canListChats = (snapshot: ClientSnapshot | null | undefined) => ownedFeishuProfile(snapshot)
  && snapshot?.connection?.identityState === 'verified' && snapshot.connection.scopeGranted?.includes('im:chat:read') === true
  && snapshot.runtime.sleeping === false;
export const configuredModelReady = (snapshot: ClientSnapshot | null | undefined) => modelReady(snapshot?.model);
export const canRunAgent = (snapshot: ClientSnapshot | null | undefined) => feishuReady(snapshot) && configuredModelReady(snapshot);
// sendAvailable describes work already allowed to dispatch. An owner can
// approve the first message before any such work exists.
export function replyGrantIssue(snapshot: ClientSnapshot | null | undefined) {
  return snapshot?.connection.grantedCapabilities?.includes('reply') ? null : '请先在飞书连接中补充发送权限。';
}
export function delegationActionBlock(snapshot: ClientSnapshot | null, needsReply: boolean) {
  if (!canRunAgent(snapshot)) return '请先检查飞书和模型连接。';
  if (!snapshot?.agent.enabled || snapshot.runtime.paused || snapshot.runtime.sleeping) return '请先恢复青雀和后台活动。';
  return needsReply ? replyGrantIssue(snapshot) : null;
}
// This action sends only confirmed notes. It does not read conversations,
// require an active agent, or grant consent for future scheduled runs.
export function memoryOrganizationBlock(snapshot:ClientSnapshot | null | undefined) {
  if (!snapshot?.connection.accountAlias || snapshot.connection.identityState!=='verified') return '请先核对本人飞书账号。';
  if (snapshot.runtime.paused || snapshot.runtime.sleeping) return '全部活动已暂停。';
  if (!configuredModelReady(snapshot) || !snapshot.model?.fingerprint) return '请先配置定期学习模型。';
  if (!snapshot.data.memoryVersion) return '请刷新后核对已确认的记忆。';
  if (snapshot.agent.memoryOrganization?.running) return '正在整理记忆。';
  if (snapshot.agent.learning?.running) return '正在总结，请稍后再整理。';
  return null;
}
export const canResumeTask = (snapshot: ClientSnapshot | null | undefined, taskId: string) => feishuReady(snapshot)
  && (snapshot?.agent.tasks.find(task => task.taskId === taskId)?.status === 'unknown' || configuredModelReady(snapshot));

/** UI guard only. Native and worker independently enforce the same boundary. */
export function externalActionBlock<M extends ProductMethod>(snapshot: ClientSnapshot | null, method: M, params: MethodMap[M]): string | null {
  const p = params as Record<string, unknown>;
  const environment = '独立环境未就绪，旧共享连接不会恢复。任务和待核对记录已保留。';
  const connection = '请重新连接本人飞书，旧共享登录和配置不会迁入。';
  if (method === 'model.test' && !configuredModelReady(snapshot)) return '请先保存模型。';
  if (method.startsWith('communication.'))
    return snapshot?.communicationAvailable && feishuReady(snapshot) ? null : '请先核对本人飞书账号和会话授权。';
  if (method === 'memory.organize') {
    const blocked = memoryOrganizationBlock(snapshot);
    if (blocked) return blocked;
    if (p.modelFingerprint!==snapshot?.model?.fingerprint) return '学习模型已变化，请重新核对。';
    if (p.memoryVersion!==snapshot?.data.memoryVersion) return '记忆已更新，请重新核对。';
    return null;
  }
  if (method === 'connection.prepare') return externalProfileReady(snapshot) ? null : environment;
  if (method === 'connection.cancel') return canCancelFeishuConnection(snapshot) ? null : connection;
  if (['connection.start', 'connection.authorizeTools', 'connection.openBrowser', 'connection.complete', 'connection.confirmIdentity'].includes(method)) return ownedFeishuProfile(snapshot) ? null : connection;
  if (method === 'chats.discover') return canListChats(snapshot) ? null : connection;
  if (method === 'chats.pin') return ownedFeishuProfile(snapshot) && snapshot?.connection.identityState==='verified' ? null : connection;
  if (['reading.inbox', 'reading.pause', 'reading.mentions', 'reading.grant', 'reading.run', 'documents.resolveWiki', 'agent.policy.inherit', 'agent.replies'].includes(method)) return feishuReady(snapshot) ? null : connection;
  if (method === 'chats.update' && !(p.selected === false || p.paused === true || ['denied', 'revoked'].includes(String(p.decision)))) return feishuReady(snapshot) ? null : connection;
  if (method === 'runtime.pause' && p.paused === false) return feishuReady(snapshot) ? null : connection;
  const resumes = method === 'agent.focusSave' || method === 'agent.focusAction' && p.action === 'draft'
    || method === 'agent.focusManage' && p.action === 'retry' || method === 'agent.learnNow' || method === 'agent.configure' && p.enabled === true
    || method === 'agent.drafts' || method === 'agent.policy.save' && p.enabled === true || method === 'approvals.decide' && (p.decision === 'approve' || p.decision === 'recheck' || p.decision === 'rewrite')
    || method === 'agent.takeover' && p.takenOver === false;
  if (resumes) {
    if (!canRunAgent(snapshot)) return '请先检查飞书和模型连接。';
    if (method==='approvals.decide' && p.decision==='approve'
      && snapshot?.agent.approvals.some(a=>a.approvalId===p.approvalId && a.toolName==='messages_reply')) return replyGrantIssue(snapshot);
    return null;
  }
  if (method === 'tasks.control' && p.action === 'resume') return typeof p.taskId === 'string' && canResumeTask(snapshot, p.taskId) ? null : connection;
  if (method === 'tasks.delegate' && ['plan','confirm','answer','resume','recheck','refresh','reviewFeedback','continue'].includes(String(p.action))) {
    const needsReply = p.action==='confirm' && 'text' in p || p.action==='answer' && 'chatId' in p;
    return delegationActionBlock(snapshot, needsReply);
  }
  return null;
}
