import type { ClientSnapshot, ProductMethod } from '../shared/ipc';
import type { Mutation } from './revision';

// Keep identifiers only. In particular, never retain a draft, API key or
// message body alongside a pending operation.
type Area = 'global' | 'controls' | 'preferences' | 'model' | 'modelTest'
  | 'memory' | 'focus' | 'policies' | 'handled' | 'create' | 'taskList'
  | 'task' | 'turn' | 'chat';
export type OperationTarget = { taskId?: string; chatId?: string; approvalId?: string };
export type Operation = OperationTarget & { method: ProductMethod; area: Area };

export function operationFor(request: Mutation, snapshot: ClientSnapshot | null, pageChatId?: string): Operation {
  const {method, params} = request;
  switch (method) {
    case 'tasks.inbox': {
      const {taskId, action} = params;
      const agent = snapshot?.agent;
      const task = agent?.tasks.find(t => t.taskId === taskId)
        ?? agent?.extraDecisions?.find(t => t.taskId === taskId);
      const area = action === 'answer' || action === 'redraft' ? 'chat' : 'turn';
      return {method, area, taskId, chatId:task?.chatId};
    }
    case 'approvals.decide': {
      const {approvalId} = params;
      const approval = snapshot?.agent.approvals.find(a => a.approvalId === approvalId);
      return {method, area:'chat', approvalId, taskId:approval?.taskId, chatId:approval?.chatId};
    }
    case 'agent.takeover':
      return {method, area:'chat', chatId:params.chatId, taskId:params.draft?.taskId};
    case 'reading.run':
    case 'chats.pin':
    case 'tasks.capture':
      return {method, area:'chat', chatId:params.chatId};
    case 'tasks.deleteCompleted': return {method,area:'taskList'};
    case 'tasks.local':
      if (params.action === 'create') return {method, area:'create'};
      if (!('taskId' in params)) return {method, area:'taskList'};
      return {method, area:'task', taskId:params.taskId};
    case 'tasks.delegate': {
      if (params.action==='dismiss') return {method, area:'taskList'};
      const {taskId}=params;
      if (params.action==='plan') return {method, area:taskId?'task':'create', taskId,chatId:params.chatId};
      if (params.action==='confirm') {
        const chatId=snapshot?.agent.tasks.find(t=>t.taskId===taskId)?.chatId ?? pageChatId;
        return {method,area:'chat',taskId,chatId};
      }
      return {method,area:'task',taskId};
    }
    case 'tasks.control':
    case 'tasks.update':
      return {method, area:'task', taskId:params.taskId};
    case 'tasks.create': return {method, area:'create'};
    case 'tasks.handled': return {method, area:'handled'};
    case 'preferences.save': return {method, area:'preferences'};
    case 'model.test': return {method, area:'modelTest'};
    case 'model.save': case 'model.saveChatGPT': case 'model.delete':
      return {method, area:'model'};
    case 'reading.pause': case 'reading.inbox': case 'reading.mentions': case 'reading.revoke':
    case 'agent.configure': case 'agent.drafts': case 'agent.replies':
      return {method, area:'controls'};
    case 'chats.update': case 'agent.policy.save': case 'agent.policy.inherit': case 'communication.save':
      return {method, area:'policies', chatId:params.chatId};
    case 'agent.policy.revoke':
      return {method, area:'policies', chatId:snapshot?.agent.policies.find(p=>p.policyId===params.policyId)?.chatId};
    case 'reading.grant': return {method, area:'policies', chatId:params.chatIds[0]};
    case 'documents.resolveWiki': return {method, area:'policies'};
    // Focus items live in a paged feed. Only its caller knows the chat.
    case 'agent.focusAction':
      if (params.action === 'draft' && pageChatId) return {method, area:'chat', chatId:pageChatId};
      return {method, area:'focus'};
    case 'agent.focusManage': case 'agent.focusSave':
      return {method, area:'focus'};
    // The worker resolves a suggestion by ID. Its chat is kept only for a
    // local operation lock, never supplied as part of the review request.
    case 'communication.resolve': return {method,area:'memory',chatId:pageChatId};
    case 'agent.learnNow': case 'agent.learning': case 'memory.manage':
    case 'memory.save': case 'memory.resolve': case 'memory.delete': case 'memory.organize':
      return {method, area:'memory'};
    // Account changes, maintenance, runtime transitions and unclassified
    // foreground operations retain the conservative application-wide lock.
    default: return {method, area:'global'};
  }
}

export function blocks(active: Operation, area: Area, target?: OperationTarget) {
  if (active.area === 'global' || area === 'global') return true;
  if (active.taskId && active.taskId === target?.taskId) return true;
  if (active.approvalId && active.approvalId === target?.approvalId) return true;
  if (area === 'task') return active.area === 'taskList';
  if (area === 'taskList') return ['task','taskList','create'].includes(active.area);
  if (area === 'create' && active.area === 'taskList') return true;

  // A local decision reserves only its turn. Drafting or sending reserves
  // the chat, including other turns and changes to its reply policy.
  if (active.area !== 'turn' && active.chatId && active.chatId === target?.chatId) return true;
  if (area === 'turn') return false;
  if (area === 'chat') return active.area === 'controls' || active.area === 'model';
  if (area === 'model' || area === 'modelTest') {
    return active.area === 'model' || active.area === 'modelTest'
      || (active.area === 'chat' && active.method !== 'tasks.capture' && active.method !== 'reading.run' && active.method !== 'chats.pin')
      || active.method === 'agent.learnNow' || active.method === 'memory.organize';
  }
  if (active.area === 'model' && ['controls','policies','memory','focus'].includes(area)) return true;
  return area === active.area;
}
