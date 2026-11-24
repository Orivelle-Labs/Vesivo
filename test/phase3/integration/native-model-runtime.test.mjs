import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';
import { NativeModel } from '../../../src/client/native-model.mjs';

const CHAT = 'oc_bridge_fixture';
const NOW = 1795400000000;
const ALLOWANCE = 20000;
const USAGE = { promptTokens: 120, completionTokens: 30, totalTokens: 150 };
const UNSENT = 'Synthetic cross-bridge plan that must remain unexecuted.';
const RAW_ERROR = 'Synthetic raw native diagnostic must not escape.';
const FORGED_DIAGNOSTIC = 'Untrusted native self-supplied diagnostic';
const waitMessage = () => ({ role: 'assistant', content: null, toolCalls: [{
  id: 'fixture_wait_call', name: 'tasks_wait',
  arguments: { reason: 'Awaiting a synthetic acknowledgement.', dueAtMs: NOW + 300000 },
}] });
const writeMessage = () => ({ role: 'assistant', content: null, toolCalls: [{
  id: 'fixture_write_call', name: 'messages_reply',
  arguments: { chatId: CHAT, text: UNSENT, parentMessageId: null, sourceDocumentIds: [] },
}] });
const success = (request, message, usage = USAGE) => ({
  callId: request.callId, ok: true, modelFingerprint: request.modelFingerprint,
  message, usage,
});

async function fixture(t, replyFor) {
  const db = new DatabaseSync(':memory:');
  const state = { requests: [], received: [], freezes: [], writes: [], reads: 0, bindings: 0 };
  const context = {
    accountKey: 'a'.repeat(64), verified: true, paused: false, sleeping: false, epoch: 0,
    binding: { platform: 'feishu', tenantId: 'fixture_tenant', appId: 'fixture_app',
      userOpenId: 'ou_fixture_owner', configInstance: 'fixture_instance' },
    chats: [{ chatId: CHAT, chatType: 'p2p', chatMode: 'p2p', selectable: true,
      selected: true, paused: false, marker: false, actions: { read_context: true },
      permissionRevision: 1, decision: 'allowed', expiresAtMs: NOW + 600000 }],
    scopeGranted: [],
    model: { fingerprint: 'f'.repeat(64), protocol: 'codex-app-server', ready: true,
      hardOutputTokenLimit: false, requiresReportedUsage: true },
  };
  const grant = {
    grantId: 'fixture_bridge_grant', chatIds: [CHAT], decision: 'allowed',
    expiresAtMs: NOW + 600000, earliestReadSec: NOW / 1000 - 300,
    maxWindowsPerChat: 1, minIntervalMs: 1000,
    usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: NOW }],
  };
  let agent;
  const bridge = new NativeModel(event => {
    if (event.event !== 'model') return;
    state.requests.push(structuredClone(event.request));
    state.freezes.push(agent.snapshot().policies[0].reservedTokens);
    // Exercise the actual reply envelope after a JSON wire round trip. No worker or SDK runs.
    const wire = JSON.stringify(replyFor(event.request));
    queueMicrotask(() => state.received.push(bridge.receive(JSON.parse(wire))));
  });
  agent = new AgentRuntime({ db, model: bridge, now: () => NOW, host: {
    context: () => context, listMessages: () => [], readGrants: () => [grant],
    readWindow: async () => { state.reads++; assert.fail('No synthetic read window is available'); },
    assertBinding: async () => { state.bindings++; },
    tools: { messages_reply: async (args, ctx) => {
      ctx.assertAuthorized(); state.writes.push(args);
      return { ok: true, status: 'verified', data: { platformMessageId: 'om_bridge_fixture' } };
    } },
  } });
  t.after(async () => { bridge.close(); await agent.close(); db.close(); });
  await agent.handle('agent.policy.save', {
    chatId: CHAT, enabled: true, expiresAtMs: NOW + 600000, readGrantId: grant.grantId,
    modelConsent: true, actions: ['reply', 'create_tasks', 'follow_up'],
    documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null,
    attendeeIds: [], budget: { ...DEFAULT_BUDGET, maxModelCalls: 9, maxToolCalls: 12,
      maxTokens: ALLOWANCE, maxWrites: 1, maxFollowUps: 1 },
  });
  await agent.settle();
  await agent.handle('tasks.create', {
    chatId: CHAT, title: 'Synthetic acknowledgement task',
    instruction: 'Wait for the synthetic acknowledgement before completing.',
    completionCriteria: 'Actual synthetic acknowledgement or owner confirmation.',
    dueAtMs: NOW + 300000,
  });
  await agent.settle();
  await agent.handle('agent.configure', { enabled: true });
  await agent.settle();
  const snapshot = agent.snapshot();
  return { agent, db, bridge, state, task: snapshot.tasks[0], policy: snapshot.policies[0] };
}

function assertOneBridgedRequest(h) {
  assert.equal(h.state.requests.length, 1);
  assert.deepEqual(h.state.received, [true]);
  assert.deepEqual(h.state.freezes, [ALLOWANCE]);
  assert.equal(h.bridge.pending.size, 0);
  assert.equal(h.state.reads, 0);
  assert.equal(h.state.bindings, 0);
  assert.equal(h.state.writes.length, 0);
  assert.equal(h.task.usage.modelCalls, 1);
  assert.equal(h.policy.usage.modelCalls, 1);
}

test('native bridge delivers a normalized dynamic wait plan and settles its actual usage', async t => {
  const h = await fixture(t, request => success(request, waitMessage()));
  assertOneBridgedRequest(h);
  assert.equal(h.task.source.type, 'owner_gui');
  assert.deepEqual(h.task.source.messageIds, []);
  assert.equal(h.task.status, 'waiting_information');
  assert.equal(h.task.dueAtMs, NOW + 300000);
  assert.equal(h.task.usage.toolCalls, 1);
  assert.equal(h.policy.usage.toolCalls, 1);
  assert.equal(h.task.usage.writes, 0);
  assert.equal(h.task.usage.tokens, USAGE.totalTokens);
  assert.equal(h.policy.usage.tokens, USAGE.totalTokens);
  assert.equal(h.policy.reservedTokens, 0);
  assert.equal(h.task.usage.unreportedModelCalls, 0);
  assert.equal(h.policy.usage.unreportedModelCalls, 0);
  assert.deepEqual(h.task.pendingCalls, []);
  assert.equal(h.task.steps.find(step => step.name === 'model').status, 'completed');
  assert.equal(h.task.steps.find(step => step.name === 'tasks_wait').status, 'completed');
  assert.ok(h.agent.storage.context(h.task.taskId).some(message =>
    message.role === 'tool' && message.toolCallId === 'fixture_wait_call'));
});

function assertFrozenFailure(h, scenario = {}) {
  assertOneBridgedRequest(h);
  assert.equal(h.task.status, 'waiting_owner');
  const summary = h.task.steps.find(step => step.name === 'model').result.summary;
  if (scenario.diagnostic) {
    assert.equal(h.task.reason, scenario.diagnostic.message);
    assert.equal(summary, scenario.diagnostic.message);
  } else {
    assert.match(h.task.reason, scenario.reason ?? /不兼容/);
    assert.match(summary, scenario.reason ?? /不兼容/);
  }
  assert.equal(h.task.usage.toolCalls, 0);
  assert.equal(h.policy.usage.toolCalls, 0);
  assert.equal(h.task.usage.writes, 0);
  assert.equal(h.policy.usage.writes, 0);
  assert.equal(h.task.usage.tokens, 0);
  assert.equal(h.policy.usage.tokens, 0);
  assert.equal(h.policy.reservedTokens, ALLOWANCE);
  assert.equal(h.task.usage.unreportedModelCalls, 1);
  assert.equal(h.policy.usage.unreportedModelCalls, 1);
  assert.equal(h.task.steps.find(step => step.name === 'model').status, 'failed');
  assert.deepEqual(h.task.pendingCalls, []);
  assert.equal(h.db.prepare('SELECT count(*) n FROM agent_operations').get().n, 0);
  const call = h.db.prepare('SELECT status,usage_json FROM agent_calls').get();
  const usage = JSON.parse(call.usage_json);
  assert.equal(call.status, 'failed');
  assert.equal(usage.known, false);
  assert.equal(usage.allowanceFrozen, true);
  assert.equal(usage.reservedTokens, ALLOWANCE);
  if (scenario.diagnostic) assert.equal(usage.diagnosticCode, scenario.diagnostic.code);
  else assert.equal(Object.hasOwn(usage, 'diagnosticCode'), false);
  // Only the third case passes the bridge and reaches the runtime's usage validator.
  assert.equal(h.task.usage.reportedPromptTokens ?? 0, scenario.reported ? USAGE.promptTokens : 0);
  assert.equal(h.task.usage.reportedCompletionTokens ?? 0, scenario.reported ? USAGE.completionTokens : 0);
  assert.ok(!JSON.stringify(h.agent.storage.context(h.task.taskId)).includes(UNSENT));
  assert.ok(!JSON.stringify(h.agent.snapshot()).includes(RAW_ERROR));
  assert.ok(!JSON.stringify(h.agent.snapshot()).includes(FORGED_DIAGNOSTIC));
  assert.ok(!JSON.stringify(usage).includes(FORGED_DIAGNOSTIC));
}

const diagnostics = [
  { code: 'model_codex_protocol_precontext_shape',
    message: '本机 Codex 在准备上下文阶段收到不符合约定的请求或事件，计划未执行。' },
  { code: 'model_codex_protocol_stream_dynamic_second_call',
    message: '本机 Codex 在等待事件阶段收到第二个动态工具调用，计划未执行。' },
  { code: 'model_codex_protocol_final_check_usage',
    message: '本机 Codex 在结束核对阶段未收到完整且相容的用量，计划未执行。' },
];
for (const diagnostic of diagnostics) test(`native bridge persists only the fixed ${diagnostic.code} diagnosis`, async t => {
  const h = await fixture(t, request => ({ callId: request.callId, ok: false,
    error: { kind: 'protocol', message: diagnostic.message,
      code: FORGED_DIAGNOSTIC, diagnosticCode: FORGED_DIAGNOSTIC,
      diagnostic: { message: FORGED_DIAGNOSTIC } } }));
  assertFrozenFailure(h, { diagnostic });
});

const failures = [
  { name: 'native protocol failure with forged diagnostic fields', reply: request => ({ callId: request.callId,
    ok: false, error: { kind: 'protocol', message: RAW_ERROR,
      code: diagnostics[1].code, diagnosticCode: diagnostics[1].code,
      diagnostic: diagnostics[1] } }) },
  { name: 'invalid success reply envelope', reply: request => ({
    ...success(request, writeMessage(), []),
    error: { kind: 'protocol', message: diagnostics[1].message },
  }) },
  { name: 'contradictory usage after the reply crosses the bridge', reported: true,
    reply: request => success(request, writeMessage(), { ...USAGE, totalTokens: 0 }) },
  { name: 'near-matching protocol text', reply: request => ({ callId: request.callId,
    ok: false, error: { kind: 'protocol', message: diagnostics[1].message + '\n',
      code: diagnostics[1].code } }) },
  { name: 'non-protocol error containing allowlisted text', reason: /网络请求未完成/,
    reply: request => ({ callId: request.callId, ok: false,
      error: { kind: 'network', message: diagnostics[1].message, code: diagnostics[1].code } }) },
];
for (const scenario of failures) test(`native bridge ${scenario.name} retains the freeze before any tool`, async t => {
  const h = await fixture(t, scenario.reply);
  assertFrozenFailure(h, scenario);
});
