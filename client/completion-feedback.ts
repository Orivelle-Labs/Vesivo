import { watch } from 'vue';
import type { AgentApproval, AgentSnapshot } from '../shared/agent';
import type { Mutation } from './revision';
import type { useClientStore } from './stores/client';

type Receipt = Pick<AgentApproval, 'taskId' | 'toolName' | 'callId' | 'expiresAtMs'>;

function verified(agent: AgentSnapshot, receipt: Receipt) {
  const task = agent.tasks.find(t => t.taskId === receipt.taskId);
  return task?.steps?.some(step => step.stepId === receipt.callId && step.name === receipt.toolName
    && step.status === 'completed' && (step.result as {status?: string} | undefined)?.status === 'verified');
}

// Observe the original clicks without changing the request path or polling.
// Only keep identifiers, never the approved text or the rest of the snapshot.
export function observeCompletions(client: ReturnType<typeof useClientStore>, done: () => void) {
  const waiting = new Map<string, Receipt>();
  let session = 0;
  function reset() {
    session++;
    waiting.clear();
  }
  const unwatch = watch(() => client.snapshot, (current, previous) => {
    const a = current?.connection, b = previous?.connection;
    if (!current || a?.accountAlias !== b?.accountAlias || a?.sessionId !== b?.sessionId
        || a?.identityState !== b?.identityState) return reset();
    for (const [id, receipt] of waiting) {
      if (receipt.expiresAtMs <= Date.now()) waiting.delete(id);
      else if (verified(current.agent, receipt)) {
        waiting.delete(id);
        done();
      }
    }
  }, {flush:'sync'});
  const unsubscribe = client.$onAction(({name, args, after}) => {
    if (name !== 'call') return;
    const {method, params} = {method:args[0], params:args[1]} as Mutation;
    const started = session;
    if ((method === 'tasks.local' || method === 'tasks.control') && params.action === 'complete') {
      const id = params.taskId;
      after(result => {
        if (!result || started !== session) return;
        if (method === 'tasks.local' && (result as {taskChange?: {taskId?:string}}).taskChange?.taskId !== id) return;
        done();
      });
      return;
    }
    if (method !== 'approvals.decide' || params.decision !== 'approve') return;
    const agent = client.snapshot?.agent;
    const approval = agent?.approvals.find(a => a.approvalId === params.approvalId);
    if (!agent || !approval?.callId || approval.status !== 'pending'
        || (approval.toolName !== 'messages_reply' && approval.toolName !== 'messages_react')) return;
    const {taskId, toolName, callId, expiresAtMs} = approval;
    const receipt = {taskId, toolName, callId, expiresAtMs};
    if (verified(agent, receipt)) return;
    after(result => {
      // Approval only queues the write. Its verified step can arrive before
      // the call returns, or in a later worker update, even after navigation.
      if (!result || started !== session || !client.snapshot || expiresAtMs <= Date.now()) return;
      if (verified(client.snapshot.agent, receipt)) done();
      else waiting.set(taskId, receipt);
    });
  });
  return () => { reset(); unwatch(); unsubscribe(); };
}
