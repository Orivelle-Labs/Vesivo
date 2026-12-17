import assert from 'node:assert/strict';
export async function confirmReply(agent, params={}) {
 const pending=agent.snapshot().approvals.filter(a=>a.toolName==='messages_reply'&&a.status==='pending');
 assert.equal(pending.length,1,'exactly one pending reply');
 assert.equal(agent.snapshot().tasks.find(t=>t.taskId===pending[0].taskId).status,'waiting_owner');
 await agent.handle('approvals.decide',{approvalId:pending[0].approvalId,decision:'approve',...params});
 await agent.settle();
}
