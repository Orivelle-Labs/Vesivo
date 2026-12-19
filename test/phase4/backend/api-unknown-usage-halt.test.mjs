import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const CHAT = 'oc_synthetic_usage_halt';
const OLD_TASK = 'synthetic_old_cancelled_task';
const OLD_CALL = 'synthetic_old_unknown_call';
const HOLD = 11200;
const VALUE = 'synthetic-memory-result-74';
const PLAN = 'synthetic_unsent_lookup';
const KNOWN = { promptTokens: 12, completionTokens: 3, totalTokens: 15 };
const UNKNOWN_REASON = '模型服务未报告完整用量，本轮计划已停止，预算预留保持冻结。请先核对已用量，不会自动重试。';

async function fixture(t, firstUsage) {
  const db = new DatabaseSync(':memory:'), now = 1795580000000;
  const context = {
    accountKey: 'a'.repeat(64), verified: true, paused: false, sleeping: false, epoch: 0,
    binding: { platform: 'feishu', appId: 'synthetic_app', tenantId: 'synthetic_tenant', userOpenId: 'ou_synthetic_owner', configInstance: 'synthetic_instance' },
    chats: [{ chatId: CHAT, selected: true, selectable: true, paused: false, decision: 'allowed', permissionRevision: 1, expiresAtMs: now + 1800000 }],
    model: { fingerprint: 'f'.repeat(64), protocol: 'openai-chat-completions', ready: true },
  };
  const state = { requests: [], reads: 0, identities: 0 };
  const grant = { grantId: 'synthetic_spent_grant', chatIds: [CHAT], decision: 'allowed', earliestReadSec: now / 1000 - 60, expiresAtMs: now + 1800000,
    maxWindowsPerChat: 1, minIntervalMs: 1000, usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: now }] };
  const host = {
    context: () => context, listMessages: () => [], readGrants: () => [grant], tools: {},
    readWindow: async () => { state.reads++; assert.fail('The synthetic grant is exhausted'); },
    assertBinding: async () => { state.identities++; assert.fail('A local memory lookup must not identify'); },
  };
  const model = { complete: async request => {
    state.requests.push(structuredClone(request));
    const first = state.requests.length === 1;
    assert.ok(state.requests.length <= 2, 'Only the two synthetic model responses exist');
    return { callId: request.callId, ok: true, modelFingerprint: request.modelFingerprint,
      message: first
        ? { role: 'assistant', content: null, toolCalls: [{ id: PLAN, name: 'memory_search', arguments: { query: 'synthetic fixture' } }] }
        : { role: 'assistant', content: VALUE },
      ...(first && firstUsage === undefined ? {} : { usage: first ? firstUsage : KNOWN }) };
  } };
  const agent = new AgentRuntime({ db, host, model, now: () => now });
  t.after(async () => { await agent.close(); db.close(); });
  await agent.handle('agent.policy.save', {
    chatId: CHAT, enabled: true, expiresAtMs: now + 1200000, readGrantId: grant.grantId, modelConsent: true,
    actions: [], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [],
    budget: { ...DEFAULT_BUDGET, maxModelCalls: 3, maxTaskModelCalls: 2, maxToolCalls: 1, maxTokens: 32768, maxDurationMs: 120000, maxWrites: 0, maxFollowUps: 0 },
  });
  await agent.settle();
  const policy = agent.storage.policy(context.accountKey, CHAT);
  policy.usage = { modelCalls: 1, toolCalls: 0, tokens: 0, writes: 0, reportedPromptTokens: 80, reportedCompletionTokens: 20, unreportedModelCalls: 1 };
  policy.reservedTokens = HOLD;
  agent.storage.savePolicy(policy);
  agent.storage.saveTask({ taskId: OLD_TASK, accountKey: context.accountKey, chatId: CHAT, businessKey: 'synthetic_old_business', status: 'cancelled',
    title: 'Retained synthetic history', instruction: 'Never resume this fixture history.', completionCriteria: 'Already cancelled.', dueAtMs: null,
    source: { type: 'owner_gui', messageIds: [] }, steps: [], result: null, pendingCalls: [], informationVersion: 0,
    usage: { modelCalls: 1, toolCalls: 0, tokens: 0, writes: 0, unknownTokenReservations: HOLD }, createdAtMs: now - 1000, updatedAtMs: now - 1000 });
  db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(OLD_CALL, OLD_TASK, policy.policyId, policy.version, 'failed', HOLD,
    JSON.stringify({ promptTokens: 80, completionTokens: 20, known: false, reservedTokens: HOLD }), now - 1000);
  agent.storage.saveMemory({ memoryId: 'synthetic_memory', accountKey: context.accountKey, chatId: CHAT, text: `synthetic fixture ${VALUE}`,
    kind: 'owner_preference', trust: 'owner', source: { type: 'owner_gui', messageIds: [] }, allowedChatIds: [CHAT], expiresAtMs: null, createdAtMs: now, updatedAtMs: now });
  const history = {
    call: db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL),
    task: db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK),
  };
  await agent.handle('tasks.create', { chatId: CHAT, title: 'Synthetic API round trip', instruction: 'Search the synthetic fixture memory, then report the actual tool result.', completionCriteria: VALUE, dueAtMs: null });
  await agent.settle();
  const task = agent.snapshot().tasks.find(task => task.taskId !== OLD_TASK);
  const start = async () => { await agent.handle('agent.configure', { enabled: true }); await agent.settle(); };
  const assertHistory = () => {
    assert.deepEqual(db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(OLD_CALL), history.call);
    assert.deepEqual(db.prepare('SELECT * FROM agent_tasks WHERE task_id=?').get(OLD_TASK), history.task);
    assert.equal(state.reads, 0); assert.equal(state.identities, 0);
    assert.equal(db.prepare('SELECT count(*) n FROM agent_operations').get().n, 0);
  };
  return { db, agent, state, context, taskId: task.taskId, start, assertHistory,
    task: () => agent.storage.task(task.taskId), policy: () => agent.storage.policy(context.accountKey, CHAT) };
}

for (const [name, usage] of [['missing total tokens', undefined], ['component-only usage', { promptTokens: 12, completionTokens: 3 }]]) {
  test(`API ${name} halts before tools or another inference and retains historical freeze`, async t => {
    const h = await fixture(t, usage); await h.start();
    assert.equal(h.task().usage.toolCalls, 0, 'Unknown usage must halt before the first local tool');
    assert.equal(h.state.requests.length, 1, 'Unknown usage must stop before another model request');
    const task = h.task(), policy = h.policy();
    const call = h.db.prepare('SELECT * FROM agent_calls WHERE call_id<>?').get(OLD_CALL);
    const savedUsage = JSON.parse(call.usage_json);
    assert.equal(task.status, 'waiting_owner'); assert.equal(task.reason, UNKNOWN_REASON);
    assert.equal(task.steps.length, 1); assert.equal(task.steps[0].status, 'failed');
    assert.match(task.steps[0].result.summary, /未报告完整用量/);
    assert.deepEqual(task.pendingCalls, []); assert.equal(task.result, null);
    assert.ok(!JSON.stringify(h.agent.storage.context(task.taskId)).includes(PLAN));
    assert.ok(!h.agent.storage.context(task.taskId).some(message => message.role === 'tool'));
    assert.equal(policy.usage.modelCalls, 2); assert.equal(task.usage.modelCalls, 1);
    assert.equal(policy.usage.toolCalls, 0); assert.equal(task.usage.toolCalls, 0);
    assert.equal(policy.usage.tokens, 0); assert.equal(task.usage.tokens, 0);
    assert.ok(call.reserved_tokens > 2048); assert.equal(policy.reservedTokens, HOLD + call.reserved_tokens);
    assert.equal(task.usage.unknownTokenReservations, call.reserved_tokens);
    assert.deepEqual(savedUsage, { ...(usage ?? {}), known: false, reservedTokens: call.reserved_tokens });
    // Existing policy metadata stays intact; new components belong to this task and call.
    assert.equal(policy.usage.reportedPromptTokens, 80);
    assert.equal(policy.usage.reportedCompletionTokens, 20);
    assert.equal(task.usage.reportedPromptTokens ?? 0, usage?.promptTokens ?? 0);
    assert.equal(task.usage.reportedCompletionTokens ?? 0, usage?.completionTokens ?? 0);
    const snapshot = h.agent.snapshot();
    assert.equal(snapshot.policies[0].usage.unreportedModelCalls, 2);
    assert.equal(snapshot.tasks.find(t => t.taskId === h.taskId).usage.unreportedModelCalls, 1);
    h.assertHistory();
    h.agent.kick(); await h.agent.settle(); assert.equal(h.state.requests.length, 1, 'No automatic retry');
    await h.agent.handle('tasks.control', { taskId: h.taskId, action: 'cancel' }); await h.agent.settle();
    assert.equal(h.task().status, 'cancelled'); assert.equal(h.policy().reservedTokens, HOLD + call.reserved_tokens);
    assert.equal(h.policy().usage.modelCalls, 2); assert.equal(h.task().usage.unknownTokenReservations, call.reserved_tokens);
    assert.equal(h.state.requests.length, 1); h.assertHistory();
  });
}

test('known API totals still return the real local memory result to a second inference without releasing historical freeze', async t => {
  const h = await fixture(t, KNOWN); await h.start();
  assert.equal(h.state.requests.length, 2);
  const tools = h.state.requests[1].messages.filter(message => message.role === 'tool');
  assert.equal(tools.length, 1); assert.equal(tools[0].toolCallId, PLAN);
  const result = JSON.parse(tools[0].content); assert.equal(result.ok, true);
  assert.equal(result.data.memories.length, 1); assert.ok(result.data.memories[0].text.includes(VALUE));
  // A correct model/tool round trip is not evidence that an owner commitment was delivered.
  assert.equal(h.task().status, 'waiting_information'); assert.equal(h.task().result.summary, VALUE);
  assert.equal(h.task().usage.modelCalls, 2); assert.equal(h.task().usage.toolCalls, 1);
  assert.equal(h.policy().usage.modelCalls, 3); assert.equal(h.policy().usage.toolCalls, 1);
  assert.equal(h.policy().usage.tokens, 30); assert.equal(h.task().usage.tokens, 30); assert.equal(h.policy().reservedTokens, HOLD);
  assert.equal(h.policy().usage.reportedPromptTokens, 80); assert.equal(h.policy().usage.reportedCompletionTokens, 20);
  assert.equal(h.task().usage.reportedPromptTokens, 24); assert.equal(h.task().usage.reportedCompletionTokens, 6);
  assert.equal(h.task().usage.unknownTokenReservations ?? 0, 0);
  h.assertHistory();
});
