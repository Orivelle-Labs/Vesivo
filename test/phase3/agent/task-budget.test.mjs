import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { budget, DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const CHAT = 'oc_fixture_task_budget';
const final = () => ({ role: 'assistant', content: 'Synthetic task still requires evidence.' });
const tool = (name, args) => ({ role: 'assistant', content: null, toolCalls: [{ id: randomUUID(), name, arguments: args }] });

function fixture(t, { limits = {}, respond = final } = {}) {
  let clock = Date.parse('2026-11-24T10:00:00Z');
  const db = new DatabaseSync(':memory:');
  const context = {
    accountKey: 'a'.repeat(64),
    binding: { platform: 'feishu', tenantId: 'tenant_fixture', appId: 'app_fixture', userOpenId: 'ou_fixture_owner', configInstance: 'config_fixture' },
    verified: true, paused: false, sleeping: false, epoch: 0,
    chats: [{ chatId: CHAT, chatType: 'group', chatMode: 'group', selectable: true, selected: true, paused: false,
      marker: false, permissionRevision: 1, decision: 'allowed', expiresAtMs: clock + 3600000 }],
    scopeGranted: [],
    model: { fingerprint: 'f'.repeat(64), protocol: 'codex-app-server', ready: true, hardOutputTokenLimit: false, requiresReportedUsage: true },
  };
  const grant = { grantId: 'grant_fixture', chatIds: [CHAT], decision: 'allowed', expiresAtMs: clock + 3600000,
    earliestReadSec: clock / 1000 - 300, maxWindowsPerChat: 1, minIntervalMs: 1000,
    usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: clock }] };
  const state = { calls: [], reads: 0, identity: 0, external: 0, messages: [] };
  const host = {
    context: () => context, listMessages: () => structuredClone(state.messages), readGrants: () => [grant],
    readWindow: async () => { state.reads++; assert.fail('This isolated budget test has no remaining platform-read window'); },
    assertBinding: async () => { state.identity++; assert.fail('Only local synthetic tools are permitted in this fixture'); },
    tools: Object.fromEntries(['documents_search', 'documents_read', 'messages_reply', 'messages_reconcile', 'calendar_free_busy', 'calendar_create', 'calendar_reconcile']
      .map(name => [name, async () => { state.external++; assert.fail(`Unexpected synthetic external tool: ${name}`); }])),
  };
  const model = { complete: async request => {
    state.calls.push(structuredClone(request));
    const message = await respond(request, state.calls.length);
    if (message?.ok === false) return { ...message, callId: request.callId };
    return { callId: request.callId, ok: true, modelFingerprint: request.modelFingerprint, message,
      usage: { promptTokens: 10, completionTokens: 5, totalTokens: 15 } };
  } };
  let agent = new AgentRuntime({ db, host, model, now: () => clock });
  const baseLimits = { ...DEFAULT_BUDGET, maxModelCalls: 200, maxToolCalls: 400, maxTokens: 2000000,
    maxWrites: 0, activeHoursStart: 0, activeHoursEnd: 24, ...limits };
  const policy = changes => ({ chatId: CHAT, enabled: true, expiresAtMs: clock + 3500000,
    readGrantId: grant.grantId, modelConsent: true, actions: ['create_tasks', 'follow_up'],
    documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [],
    budget: { ...baseLimits, ...changes } });
  const task = () => agent.snapshot().tasks[0];
  const savedPolicy = () => agent.snapshot().policies[0];
  const save = async changes => { await agent.handle('agent.policy.save', policy(changes)); await agent.settle(); };
  const start = async () => {
    await save(); await agent.handle('agent.configure', { enabled: true }); await agent.settle();
    await agent.handle('tasks.create', { chatId: CHAT, title: 'Synthetic bounded task', instruction: 'Wait for actual evidence.',
      dueAtMs: null, completionCriteria: 'Actual delivery evidence or owner confirmation.' });
    await agent.settle(); return task().taskId;
  };
  const resume = async () => { await agent.handle('tasks.control', { taskId: task().taskId, action: 'resume' }); await agent.settle(); };
  t.after(async () => {
    await agent.close(); db.close();
    assert.equal(state.reads, 0); assert.equal(state.identity, 0); assert.equal(state.external, 0);
  });
  return { db, context, state, task, savedPolicy, save, start, resume,
    get agent() { return agent; },
    restart: async () => { await agent.close(); agent = new AgentRuntime({ db, host, model, now: () => clock }); },
    addPeer: async () => {
      clock += 1000;
      state.messages.push({ mentionOpenIds:['ou_fixture_owner'], messageId: `om_fixture_peer_${state.messages.length}`, chatId: CHAT, createTimeMs: clock, firstSeenMs: clock,
        msgType: 'text', text: 'Synthetic new information, without permission to change a budget.', source: 'peer',
        eligibleForReply: true, baseline: false, sender: { id: 'ou_fixture_peer', type: 'user' } });
      agent.kick(); await agent.settle();
    },
  };
}

test('task model budget is optional with strict explicit 1..24 values and all legacy required fields', async t => {
  assert.deepEqual(budget(DEFAULT_BUDGET), DEFAULT_BUDGET);
  for (const value of [1, 8, 14, 24]) assert.equal(budget({ ...DEFAULT_BUDGET, maxTaskModelCalls: value }).maxTaskModelCalls, value);
  for (const value of [undefined, null, 0, -1, 25, 1.5, Infinity, NaN, '14', true]) {
    await t.test(`reject explicit ${String(value)}`, () => {
      assert.throws(() => budget({ ...DEFAULT_BUDGET, maxTaskModelCalls: value }), error => error.kind === 'validation');
    });
  }
  for (const key of Object.keys(DEFAULT_BUDGET)) {
    const missing = { ...DEFAULT_BUDGET, maxTaskModelCalls: 24 }; delete missing[key];
    assert.throws(() => budget(missing), error => error.kind === 'validation', `legacy ${key} remains required`);
  }
  assert.throws(() => budget({ ...DEFAULT_BUDGET, maxTaskModelCalls: 14, arbitrary: 1 }), error => error.kind === 'validation');
});

test('an old persisted policy without a task cap stops before the ninth model call', async t => {
  const f = fixture(t);
  const taskId = await f.start();
  for (let n = 1; n < 8; n++) await f.resume();
  assert.equal(f.task().usage.modelCalls, 8);
  assert.equal(Object.hasOwn(f.savedPolicy().budget, 'maxTaskModelCalls'), false);
  // Settings change the default for future policy editing, not this saved delegation.
  await f.agent.handle('agent.budget.save', { budget: { ...f.savedPolicy().budget, maxTaskModelCalls: 24 } });
  await f.agent.settle(); await f.restart(); await f.resume();
  assert.equal(f.state.calls.length, 8);
  assert.equal(f.task().taskId, taskId);
  assert.equal(f.task().status, 'waiting_owner');
  assert.equal(f.task().usage.modelCalls, 8);
  assert.equal(f.savedPolicy().usage.modelCalls, 8);
});

test('raising the same task from five used rounds to fourteen retains prior usage and stops at the new cap', async t => {
  const f = fixture(t);
  const taskId = await f.start();
  for (let n = 1; n < 5; n++) await f.resume();
  const taskUsage = structuredClone(f.task().usage), policyUsage = structuredClone(f.savedPolicy().usage);
  const version = f.savedPolicy().version;
  f.context.paused = true; await f.save({ maxTaskModelCalls: 14 });
  assert.equal(f.savedPolicy().version, version + 1);
  assert.deepEqual(f.task().usage, taskUsage);
  assert.deepEqual(f.savedPolicy().usage, policyUsage);
  f.context.paused = false;
  for (let n = 5; n < 14; n++) await f.resume();
  await f.resume();
  assert.equal(f.state.calls.length, 14);
  assert.equal(f.task().taskId, taskId);
  assert.equal(f.task().usage.modelCalls, 14);
  assert.equal(f.savedPolicy().usage.modelCalls, 14);
  assert.equal(f.task().status, 'waiting_owner');
  assert.equal(f.db.prepare('SELECT count(*) AS n FROM agent_calls').get().n, 14);
});

test('the hard maximum allows twenty-four lifetime calls but no twenty-fifth reservation', async t => {
  const f = fixture(t, { limits: { maxTaskModelCalls: 24 } });
  await f.start();
  for (let n = 1; n < 24; n++) await f.resume();
  const before = { task: structuredClone(f.task().usage), policy: structuredClone(f.savedPolicy().usage), reserved: f.savedPolicy().reservedTokens };
  await f.resume();
  assert.equal(f.state.calls.length, 24);
  assert.deepEqual(f.task().usage, before.task);
  assert.deepEqual(f.savedPolicy().usage, before.policy);
  assert.equal(f.savedPolicy().reservedTokens, before.reserved);
  assert.equal(f.task().usage.modelCalls, 24);
});

test('a smaller policy cumulative limit still stops a task configured for twenty-four', async t => {
  const f = fixture(t, { limits: { maxTaskModelCalls: 24, maxModelCalls: 3 } });
  await f.start(); await f.resume(); await f.resume(); await f.resume();
  assert.equal(f.state.calls.length, 3);
  assert.equal(f.task().usage.modelCalls, 3);
  assert.equal(f.savedPolicy().usage.modelCalls, 3);
  assert.equal(f.task().status, 'waiting_owner');
});

test('persistent wait, restart and peer input preserve the original task and accumulated calls', async t => {
  const f = fixture(t, { limits: { maxTaskModelCalls: 14 }, respond: () => tool('tasks_wait', { reason: 'Waiting for synthetic delivery.', dueAtMs: null }) });
  const taskId = await f.start(); await f.resume();
  assert.equal(f.task().status, 'waiting_information');
  const policyBefore = f.db.prepare('SELECT policy_json FROM agent_policies').get().policy_json;
  const usageBefore = structuredClone(f.task().usage);
  await f.restart();
  assert.equal(f.state.calls.length, 2);
  assert.deepEqual(f.task().usage, usageBefore);
  assert.equal(f.db.prepare('SELECT policy_json FROM agent_policies').get().policy_json, policyBefore);
  await f.addPeer();
  assert.equal(f.task().taskId, taskId);
  assert.equal(f.agent.snapshot().tasks.length, 1);
  assert.equal(f.task().usage.modelCalls, 3);
  assert.equal(f.savedPolicy().usage.modelCalls, 3);
  assert.equal(f.task().usage.toolCalls, 3);
});

test('lowering the latest saved task limit below already-used rounds stops without resetting history', async t => {
  const f = fixture(t, { limits: { maxTaskModelCalls: 14 } });
  await f.start(); await f.resume(); await f.resume();
  f.context.paused = true; await f.save({ maxTaskModelCalls: 2 }); f.context.paused = false;
  await f.resume();
  assert.equal(f.state.calls.length, 3);
  assert.equal(f.task().usage.modelCalls, 3);
  assert.equal(f.savedPolicy().usage.modelCalls, 3);
  assert.equal(f.task().status, 'waiting_owner');
});

test('raising task and default limits does not release an unknown Codex token freeze', async t => {
  const f = fixture(t, { limits: { maxTokens: 20000 }, respond: () => ({ ok: false, error: { kind: 'protocol', message: 'Untrusted fixture detail' } }) });
  await f.start();
  assert.equal(f.state.calls.length, 1);
  assert.equal(f.savedPolicy().reservedTokens, 20000);
  const taskUsage = structuredClone(f.task().usage), policyUsage = structuredClone(f.savedPolicy().usage);
  const callBefore = f.db.prepare('SELECT * FROM agent_calls').get();
  f.context.paused = true;
  await f.save({ maxTaskModelCalls: 24 });
  await f.agent.handle('agent.budget.save', { budget: { ...f.savedPolicy().budget, maxTaskModelCalls: 24 } });
  await f.agent.settle();
  assert.deepEqual(f.task().usage, taskUsage);
  assert.deepEqual(f.savedPolicy().usage, policyUsage);
  assert.equal(f.savedPolicy().reservedTokens, 20000);
  f.context.paused = false; await f.resume(); await f.restart(); await f.resume();
  assert.equal(f.state.calls.length, 1);
  assert.deepEqual(f.task().usage, taskUsage);
  assert.equal(f.savedPolicy().reservedTokens, 20000);
  assert.deepEqual(f.db.prepare('SELECT * FROM agent_calls').get(), callBefore);
});

test('an increased lifetime task cap does not extend the existing eight-round activation', async t => {
  const f = fixture(t, { limits: { maxTaskModelCalls: 24 }, respond: () => tool('memory_search', { query: 'Synthetic local lookup' }) });
  await f.start();
  assert.equal(f.state.calls.length, 8);
  assert.equal(f.task().usage.modelCalls, 8);
  assert.equal(f.task().usage.toolCalls, 7);
  assert.equal(f.task().status, 'waiting_owner');
  assert.equal(f.savedPolicy().budget.maxTaskModelCalls, 24);
});
