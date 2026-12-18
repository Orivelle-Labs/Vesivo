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
export const configuredModelReady = (snapshot: ClientSnapshot | null | undefined) => modelReady(snapshot?.model)
  && (snapshot?.model?.protocol === 'openai-chat-completions' || externalProfileReady(snapshot));
export const canRunAgent = (snapshot: ClientSnapshot | null | undefined) => feishuReady(snapshot) && configuredModelReady(snapshot);
export const canResumeTask = (snapshot: ClientSnapshot | null | undefined, taskId: string) => feishuReady(snapshot)
  && (snapshot?.agent.tasks.find(task => task.taskId === taskId)?.status === 'unknown' || configuredModelReady(snapshot));

/** UI guard only. Native and worker independently enforce the same boundary. */
export function externalActionBlock<M extends ProductMethod>(snapshot: ClientSnapshot | null, method: M, params: MethodMap[M]): string | null {
  const p = params as Record<string, unknown>;
  const environment = '独立环境未就绪，旧共享连接不会恢复。任务、预算和待核对记录已保留。';
  const connection = '请重新连接本人飞书，旧共享登录和配置不会迁入。';
  if (method === 'model.codex.detect' || method === 'model.codex.login.cancel') return null;
  if (method.startsWith('model.codex.') || method === 'model.saveCodex') return externalProfileReady(snapshot) ? null : environment;
  if (method === 'model.test' && snapshot?.model && snapshot.model.protocol !== 'openai-chat-completions') return configuredModelReady(snapshot) ? null : '请先核对并保存 Codex CLI 配置。';
  if (method === 'connection.prepare') return externalProfileReady(snapshot) ? null : environment;
  if (method === 'connection.cancel') return canCancelFeishuConnection(snapshot) ? null : connection;
  if (['connection.start', 'connection.authorizeTools', 'connection.openBrowser', 'connection.complete', 'connection.confirmIdentity'].includes(method)) return ownedFeishuProfile(snapshot) ? null : connection;
  if (method === 'chats.discover') return canListChats(snapshot) ? null : connection;
  if (['reading.inbox', 'reading.grant', 'reading.run', 'documents.resolveWiki', 'agent.policy.inherit'].includes(method)) return feishuReady(snapshot) ? null : connection;
  if (method === 'chats.update' && !(p.selected === false || p.paused === true || ['denied', 'revoked'].includes(String(p.decision)))) return feishuReady(snapshot) ? null : connection;
  if (method === 'runtime.pause' && p.paused === false) return feishuReady(snapshot) ? null : connection;
  const resumes = method === 'agent.learnNow' || method === 'agent.configure' && p.enabled === true
    || (method === 'agent.policy.save' || method === 'agent.policy.default') && p.enabled === true || method === 'approvals.decide' && p.decision === 'approve'
    || method === 'agent.takeover' && p.takenOver === false;
  if (resumes) return canRunAgent(snapshot) ? null : '请先检查飞书和模型连接。已用及冻结额度保留。';
  if (method === 'tasks.control' && p.action === 'resume') return typeof p.taskId === 'string' && canResumeTask(snapshot, p.taskId) ? null : connection;
  return null;
}
