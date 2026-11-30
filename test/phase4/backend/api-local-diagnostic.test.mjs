import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { NativeModel } from '../../../src/client/native-model.mjs';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const NOW = 1795600000000, CHAT = 'oc_synthetic_local_stage', HOLD = 11200;
const STAGES = ['credential_not_started', 'gate_wait', 'metadata_check', 'vault_call', 'result_fence', 'http_prepare', 'http_wait_entered', 'response_headers_received'];
const TERMINATIONS = ['stopped', 'deadline', 'returned_error'];
const CANARY = 'SYNTHETIC_PRIVATE_URL_TOKEN_ACCOUNT';
const DIAG = { stage: 'vault_call', termination: 'stopped' };
const request = callId => ({ callId, taskId: 'synthetic-task', accountKey: 'a'.repeat(64), chatId: CHAT,
  policyId: 'synthetic-policy', policyVersion: 1, modelFingerprint: 'f'.repeat(64), messages: [{ role: 'user', content: 'Synthetic task' }], tools: [], maxOutputTokens: 100, timeoutMs: 1000 });
const frame = (callId, diagnostic = DIAG) => ({ callId, apiLocalDiagnostic: diagnostic });

test('API local stage frames are diagnostic only, closed, once, bounded, and invalid after close', async t => {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout'], now: NOW });
  const events = [], seen = [], bridge = new NativeModel(event => events.push(event));
  t.after(() => bridge.close());
  const c = new AbortController(), req = request('synthetic-first');
  const done = bridge.complete(req, { signal: c.signal, onLocalDiagnostic: value => seen.push(value) });
  assert.equal(bridge.receive(frame(req.callId)), true);
  assert.equal(bridge.pending.size, 1, 'diagnostic_only_must_not_settle_model');
  assert.deepEqual(seen, [DIAG]);
  assert.equal(bridge.receive(frame(req.callId, { stage: 'http_prepare', termination: 'deadline' })), false);
  c.abort(); assert.equal((await done).ok, false); assert.equal(bridge.pending.size, 0);
  assert.equal(bridge.receive(frame('other-handle')), false);

  for (const [index, value] of [null, [], { ...DIAG, raw: CANARY }, { stage: CANARY, termination: 'stopped' },
    { stage: 'vault_call', termination: CANARY }, { stage: 'vault_call' }].entries()) {
    const id = 'synthetic-malformed-' + index, controller = new AbortController(), values = [];
    const result = bridge.complete(request(id), { signal: controller.signal, onLocalDiagnostic: d => values.push(d) });
    assert.equal(bridge.receive(frame(id, value)), false); assert.equal(bridge.pending.size, 1);
    assert.equal(bridge.receive({ ...frame(id), raw: CANARY }), false); assert.equal(bridge.pending.size, 1);
    controller.abort(); assert.equal((await result).ok, false);
    assert.equal(bridge.receive(frame(id)), true); assert.deepEqual(values, [DIAG]);
    assert.equal(bridge.receive(frame(id)), false);
  }
  for (const stage of STAGES) for (const termination of TERMINATIONS) {
    const id = 'synthetic-' + stage + '-' + termination, controller = new AbortController(), values = [];
    const done = bridge.complete(request(id), { signal: controller.signal, onLocalDiagnostic: d => values.push(d) });
    controller.abort(); await done; const value = { stage, termination };
    assert.equal(bridge.receive(frame(id, value)), true); assert.deepEqual(values, [value]);
    assert.deepEqual(Object.keys(values[0]).sort(), ['stage', 'termination']);
  }
  const wrong = bridge.complete(request('synthetic-wrong-fingerprint'), { onLocalDiagnostic: d => seen.push(d) });
  bridge.receive({ callId: 'synthetic-wrong-fingerprint', modelFingerprint: 'old', ok: false,
    error: { kind: 'network', message: CANARY }, apiLocalDiagnostic: DIAG });
  assert.equal((await wrong).ok, false); assert.deepEqual(seen, [DIAG]);

  const expired = new AbortController(), expiredResult = bridge.complete(request('synthetic-expired'), { signal: expired.signal, onLocalDiagnostic: d => seen.push(d) });
  expired.abort(); await expiredResult; t.mock.timers.tick(5001);
  assert.equal(bridge.receive(frame('synthetic-expired')), false);
  for (let i = 0; i < 65; i++) { const c = new AbortController(), p = bridge.complete(request('synthetic-cap-' + i), { signal: c.signal, onLocalDiagnostic: d => seen.push(d) }); c.abort(); await p; }
  assert.equal(bridge.receive(frame('synthetic-cap-0')), false); assert.equal(bridge.receive(frame('synthetic-cap-64')), true);
  const closed = new AbortController(), closedResult = bridge.complete(request('synthetic-closed'), { signal: closed.signal, onLocalDiagnostic: d => seen.push(d) });
  closed.abort(); await closedResult; const before = seen.length; bridge.close();
  assert.equal(bridge.receive(frame('synthetic-closed')), false); assert.equal(seen.length, before);
  assert.ok(!JSON.stringify(seen).includes(CANARY));
});

async function runtimeFixture(t, cancelSnapshot = 'late') {
  const db = new DatabaseSync(':memory:'), state = { requests: [], cancelFrames: [], reads: 0, identities: 0 };
  const context = { accountKey: 'a'.repeat(64), verified: true, paused: false, sleeping: false, epoch: 0,
    binding: { platform: 'feishu', appId: 'synthetic_app', tenantId: 'synthetic_tenant', userOpenId: 'ou_synthetic', configInstance: 'synthetic_instance' },
    chats: [{ chatId: CHAT, selected: true, selectable: true, paused: false, decision: 'allowed', permissionRevision: 1, expiresAtMs: NOW + 1800000 }],
    model: { fingerprint: 'f'.repeat(64), protocol: 'openai-chat-completions', ready: true } };
  const grant = { grantId: 'synthetic_spent', chatIds: [CHAT], decision: 'allowed', earliestReadSec: NOW / 1000 - 60, expiresAtMs: NOW + 1800000,
    maxWindowsPerChat: 1, minIntervalMs: 1000, usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: NOW }] };
  let started; const firstRequest = new Promise(resolve => { started = resolve; });
  const bridge = new NativeModel(event => {
    if (event.event === 'model') { state.requests.push(structuredClone(event.request)); started(event.request); }
    if (event.event === 'model_cancel') { const value = frame(event.callId); state.cancelFrames.push(value); if (cancelSnapshot === 'early') bridge.receive(value); }
  });
  const agent = new AgentRuntime({ db, model: bridge, now: () => NOW, host: { context: () => context, listMessages: () => [], readGrants: () => [grant], tools: {},
    readWindow: async () => { state.reads++; assert.fail('No read'); }, assertBinding: async () => { state.identities++; assert.fail('No identify'); } } });
  t.after(async () => { bridge.close(); await agent.close(); db.close(); });
  await agent.handle('agent.policy.save', { chatId: CHAT, enabled: true, expiresAtMs: NOW + 1200000, readGrantId: grant.grantId, modelConsent: true,
    actions: [], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [],
    budget: { ...DEFAULT_BUDGET, maxModelCalls: 3, maxTaskModelCalls: 2, maxToolCalls: 1, maxTokens: 32768, maxDurationMs: 120000, maxWrites: 0, maxFollowUps: 0 } });
  await agent.settle(); const policy = agent.storage.policy(context.accountKey, CHAT); policy.usage.modelCalls = 1; policy.reservedTokens = HOLD; agent.storage.savePolicy(policy);
  const oldTask = { taskId: 'synthetic_old_task', accountKey: context.accountKey, chatId: CHAT, businessKey: 'synthetic_old_business', status: 'cancelled',
    title: 'Retained synthetic task', instruction: 'Do not resume', completionCriteria: 'Closed', dueAtMs: null, source: { type: 'owner_gui', messageIds: [] },
    steps: [], pendingCalls: [], informationVersion: 0, usage: { modelCalls: 1, toolCalls: 0, tokens: 0, writes: 0, unknownTokenReservations: HOLD }, createdAtMs: NOW, updatedAtMs: NOW };
  agent.storage.saveTask(oldTask); db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run('synthetic_old_call', oldTask.taskId, policy.policyId, policy.version, 'interrupted', HOLD, JSON.stringify({ known: false, reservedTokens: HOLD }), NOW);
  const oldRow = db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get('synthetic_old_call');
  await agent.handle('tasks.create', { chatId: CHAT, title: 'Synthetic stage test', instruction: 'No external actions.', completionCriteria: 'Owner review', dueAtMs: null }); await agent.settle();
  const taskId = agent.snapshot().tasks.find(task => task.taskId !== oldTask.taskId).taskId;
  const h = { db, agent, bridge, state, context, taskId,
    async start() { await agent.handle('agent.configure', { enabled: true }); return firstRequest; },
    async cancel() { context.paused = true; await agent.handle('tasks.control', { taskId, action: 'cancel' }); await agent.settle(); },
    call() { return db.prepare('SELECT * FROM agent_calls WHERE task_id=?').get(taskId); },
    task() { return agent.storage.task(taskId); }, policy() { return agent.storage.policy('a'.repeat(64), CHAT); },
    unchanged() { assert.deepEqual(db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get('synthetic_old_call'), oldRow); assert.equal(state.requests.length, 1); assert.equal(state.reads, 0); assert.equal(state.identities, 0); assert.equal(h.task().usage.toolCalls, 0); assert.equal(h.task().usage.writes, 0); assert.equal(h.policy().reservedTokens, HOLD + h.call().reserved_tokens); } };
  return h;
}

test('API local stages survive cancel and error settlement races without changing calls or holds', async t => {
  for (const timing of ['early', 'late', 'returned-error']) {
    const h = await runtimeFixture(t, timing); const req = await h.start();
    if (timing === 'returned-error') {
      h.bridge.receive({ callId: req.callId, ok: false, error: { kind: 'auth', message: '模型凭据读取未完成（vault_call/timeout），模型请求未发送。' }, apiLocalDiagnostic: { stage: 'vault_call', termination: 'deadline' } });
      await h.agent.settle(); assert.equal(h.task().status, 'waiting_owner');
      assert.equal(JSON.parse(h.call().usage_json).diagnosticCode, 'model_auth_credential_vault_call_timeout');
    } else {
      await h.cancel(); assert.equal(h.task().status, 'cancelled');
      if (timing === 'late') {
        const task = h.task(), policy = h.policy(), call = h.call();
        policy.version++; policy.revoked = true; h.agent.storage.savePolicy(policy);
        assert.equal(h.bridge.receive(frame(req.callId)), true);
        assert.deepEqual(h.task(), task); assert.deepEqual(h.policy(), policy);
        assert.deepEqual({ ...h.call(), usage_json: null }, { ...call, usage_json: null });
      }
    }
    assert.deepEqual(JSON.parse(h.call().usage_json).apiLocalDiagnostic, { stage: 'vault_call', termination: timing === 'returned-error' ? 'deadline' : 'stopped' });
    assert.equal(h.bridge.receive(frame(req.callId, { stage: 'http_wait_entered', termination: 'stopped' })), false);
    h.unchanged();
  }
});

test('API local stages never revive deleted or foreign rows, known usage, or a closed runtime', async t => {
  for (const mode of ['account', 'row-account', 'call-policy', 'call-deleted', 'task-deleted', 'body-deleted', 'closed', 'known']) {
    const h = await runtimeFixture(t), req = await h.start();
    if (mode === 'known') {
      assert.equal(h.bridge.receive(frame(req.callId, { stage: 'http_wait_entered', termination: 'stopped' })), true);
      const usage = { promptTokens: 12, completionTokens: 3, totalTokens: 15 };
      h.bridge.receive({ callId: req.callId, modelFingerprint: req.modelFingerprint, ok: true, message: { role: 'assistant', content: 'Synthetic complete' }, usage }); await h.agent.settle();
      const call = h.call(); assert.deepEqual(JSON.parse(call.usage_json), usage); assert.equal(h.policy().reservedTokens, HOLD);
      assert.equal(h.bridge.receive(frame(req.callId)), false); assert.deepEqual(h.call(), call); continue;
    }
    await h.cancel();
    if (mode === 'account') h.context.accountKey = 'b'.repeat(64);
    if (mode === 'row-account') h.db.prepare('UPDATE agent_tasks SET account_key=? WHERE task_id=?').run('b'.repeat(64), h.taskId);
    if (mode === 'call-policy') h.db.prepare('UPDATE agent_calls SET policy_version=policy_version+1 WHERE call_id=?').run(req.callId);
    if (mode === 'call-deleted') h.db.prepare('DELETE FROM agent_calls WHERE call_id=?').run(req.callId);
    if (mode === 'task-deleted') h.db.prepare('DELETE FROM agent_tasks WHERE task_id=?').run(h.taskId);
    if (mode === 'body-deleted') h.agent.deleteBodies();
    if (mode === 'closed') await h.agent.close();
    const rows = h.db.prepare('SELECT * FROM agent_calls ORDER BY rowid').all(), tasks = h.db.prepare('SELECT * FROM agent_tasks ORDER BY rowid').all();
    h.bridge.receive(frame(req.callId));
    assert.deepEqual(h.db.prepare('SELECT * FROM agent_calls ORDER BY rowid').all(), rows);
    assert.deepEqual(h.db.prepare('SELECT * FROM agent_tasks ORDER BY rowid').all(), tasks);
    assert.ok(!JSON.stringify(rows).includes(CANARY)); assert.equal(h.state.requests.length, 1);
  }
});
