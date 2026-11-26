import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';
import { NativeModel, modelAuthDiagnostic } from '../../../src/client/native-model.mjs';
import { ClientService } from '../../../src/client/service.mjs';

const CHAT = 'oc_fixture_model_auth';
const MODEL_REASON = '模型凭据或访问权限需要核对，请检查模型设置。任务和已用额度已保留。';
const CONNECTION_REASON = '本人连接需要恢复，任务和已用额度已保留。';
const RAW = 'synthetic-private-auth-diagnostic-never-display';
const authError = () => Object.assign(new Error(RAW), { kind: 'auth', diagnosticCode: 'model_auth_http_401_403' });

function fixture(t, complete) {
  const db = new DatabaseSync(':memory:'), now = 1795580000000;
  const context = {
    accountKey: 'a'.repeat(64), binding: { platform: 'feishu', tenantId: 'fixture_tenant', appId: 'fixture_app', userOpenId: 'ou_fixture_owner', configInstance: 'fixture_instance' },
    verified: true, paused: false, sleeping: false, epoch: 0,
    chats: [{ chatId: CHAT, chatType: 'group', chatMode: 'group', selectable: true, selected: true, paused: false, marker: false, actions: { read_context: true }, permissionRevision: 1, decision: 'allowed', expiresAtMs: now + 3600000 }],
    model: { fingerprint: 'f'.repeat(64), protocol: 'openai-chat-completions', keyConfigured: true }, scopeGranted: [],
  };
  const originalBinding = structuredClone(context.binding), state = { attempts: [], platformTools: 0 };
  const grant = { grantId: 'fixture_grant', chatIds: [CHAT], decision: 'allowed', expiresAtMs: now + 3600000, earliestReadSec: Math.floor(now / 1000) - 300, maxWindowsPerChat: 1, minIntervalMs: 1000, usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: now }] };
  const host = {
    context: () => context, listMessages: () => [], readGrants: () => [grant],
    readWindow: async () => assert.fail('no new chat window is authorized by this fixture'),
    assertBinding: async () => {},
    tools: { documents_search: async () => { state.platformTools++; throw authError(); } },
  };
  const model = { complete: async (request, options) => { state.attempts.push(request); return complete(request, options); } };
  const agent = new AgentRuntime({ db, host, model, now: () => now });
  t.after(async () => { await agent.close(); db.close(); });
  const start = async () => {
    await agent.handle('agent.policy.save', {
      chatId: CHAT, enabled: true, expiresAtMs: now + 3500000, readGrantId: grant.grantId, modelConsent: true,
      actions: ['search_documents'], documentIds: ['fixture_doc'], documentSources: { fixture_doc: 'https://fixture.feishu.cn/docx/fixture_doc' }, disclosureDocumentIds: ['fixture_doc'], calendarId: 'fixture_calendar', attendeeIds: [],
      budget: { ...DEFAULT_BUDGET, maxTokens: 200000, maxWrites: 0, maxFollowUps: 0, activeHoursStart: 0, activeHoursEnd: 24 },
    });
    await agent.settle();
    await agent.handle('tasks.create', { chatId: CHAT, title: 'Synthetic model authentication check', instruction: 'Use only the approved fixture context.', completionCriteria: 'Owner confirms.', dueAtMs: null });
    await agent.settle();
    await agent.handle('agent.configure', { enabled: true });
    await agent.settle();
  };
  return { db, agent, context, originalBinding, state, start };
}

const taskUsage = (h, task) => ClientService.prototype.taskUsageView.call({ db: h.db }, task).usage;

function assertModelAuth(h, callStatus, { reason = MODEL_REASON, diagnosticCode = null } = {}) {
  const snapshot = h.agent.snapshot(), task = snapshot.tasks[0], policy = snapshot.policies[0];
  const calls = h.db.prepare('SELECT status,reserved_tokens,usage_json FROM agent_calls').all();
  assert.equal(h.context.verified, true);
  assert.deepEqual(h.context.binding, h.originalBinding);
  assert.equal(task.status, 'waiting_owner');
  assert.equal(task.reason, reason);
  assert.equal(task.steps.length, 1);
  assert.equal(task.steps[0].status, 'failed');
  assert.equal(task.steps[0].result.summary, reason);
  assert.equal(JSON.stringify(snapshot).includes(CONNECTION_REASON), false);
  assert.equal(JSON.stringify(snapshot).includes(RAW), false);
  assert.equal(h.state.attempts.length, 1);
  assert.equal(h.state.platformTools, 0);
  assert.equal(task.usage.modelCalls, 1);
  assert.equal(policy.usage.modelCalls, 1);
  assert.equal(task.usage.toolCalls, 0);
  assert.equal(policy.usage.toolCalls, 0);
  assert.equal(task.usage.tokens, 0);
  assert.equal(policy.usage.tokens, 0);
  assert.equal(task.usage.unreportedModelCalls, 1);
  assert.equal(policy.usage.unreportedModelCalls, 1);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].status, callStatus);
  assert.ok(calls[0].reserved_tokens > 2048);
  assert.equal(policy.reservedTokens, calls[0].reserved_tokens);
  assert.equal(taskUsage(h, task).unknownTokenReservations, calls[0].reserved_tokens);
  if (diagnosticCode) assert.deepEqual(JSON.parse(calls[0].usage_json), { known: false, reservedTokens: calls[0].reserved_tokens, diagnosticCode });
  else assert.equal(calls[0].usage_json, null);
  assert.equal(h.db.prepare('SELECT count(*) n FROM agent_operations').get().n, 0);
  return { taskId: task.taskId, freeze: policy.reservedTokens };
}

async function assertNoRetryOrRefund(h, before) {
  h.agent.kick(); await h.agent.settle();
  assert.equal(h.state.attempts.length, 1);
  await h.agent.handle('tasks.control', { taskId: before.taskId, action: 'cancel' });
  await h.agent.settle();
  const snapshot = h.agent.snapshot();
  assert.equal(snapshot.tasks[0].status, 'cancelled');
  assert.equal(snapshot.policies[0].reservedTokens, before.freeze);
  assert.equal(taskUsage(h, snapshot.tasks[0]).unknownTokenReservations, before.freeze);
  assert.equal(snapshot.tasks[0].usage.unreportedModelCalls, 1);
  assert.equal(h.state.attempts.length, 1);
  assert.equal(h.state.platformTools, 0);
}

test('native auth reply keeps verified Feishu identity and reports model settings while preserving the unknown hold', async t => {
  let native;
  native = new NativeModel(frame => {
    if (frame.event === 'model') native.receive({ callId: frame.request.callId, ok: false, error: { kind: 'auth', message: RAW, diagnosticCode: 'untrusted-cause' } });
  });
  t.after(() => native.close());
  const h = fixture(t, (request, options) => native.complete(request, options));
  await h.start();
  const before = assertModelAuth(h, 'failed');
  assert.equal(native.pending.size, 0);
  await assertNoRetryOrRefund(h, before);
});

test('rejected model auth is sanitized in both task and step without retrying or refunding its unknown hold', async t => {
  const h = fixture(t, async () => { throw authError(); });
  await h.start();
  await assertNoRetryOrRefund(h, assertModelAuth(h, 'interrupted'));
});

const nativeAuthCases = [
  { message: '暂时无法访问已保存的模型密钥。请检查钥匙串授权，或在设置中重新保存密钥。', diagnosticCode: 'model_auth_keychain_read', reason: '模型凭据读取未完成，请核对系统钥匙串授权和模型设置。任务和已用额度已保留。' },
  { message: '模型密钥不可用，请重新保存。', diagnosticCode: 'model_auth_key_encoding', reason: '模型凭据格式不可用，请在模型设置中重新保存。任务和已用额度已保留。' },
  { message: '模型服务未接受当前凭据或权限。', diagnosticCode: 'model_auth_http_401_403', reason: '模型服务返回了认证或权限拒绝，请核对模型设置中的凭据与访问权限。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（gate_wait/timeout），模型请求未发送。', diagnosticCode: 'model_auth_credential_gate_wait_timeout', reason: '等待模型凭据超时，请核对钥匙串授权。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（not_started/job_failure），模型请求未发送。', diagnosticCode: 'model_auth_credential_not_started_job_failure', reason: '模型凭据暂时无法读取。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（vault_call/returned_item_not_found），模型请求未发送。', diagnosticCode: 'model_auth_credential_vault_call_returned_item_not_found', reason: '未找到已保存的模型密钥，请在模型设置中重新保存。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（vault_call/returned_user_cancelled），模型请求未发送。', diagnosticCode: 'model_auth_credential_vault_call_returned_user_cancelled', reason: '模型凭据访问已取消。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（vault_call/returned_interaction_not_allowed），模型请求未发送。', diagnosticCode: 'model_auth_credential_vault_call_returned_interaction_not_allowed', reason: '系统未允许读取模型凭据，请核对钥匙串授权。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（vault_call/returned_auth_failed），模型请求未发送。', diagnosticCode: 'model_auth_credential_vault_call_returned_auth_failed', reason: '模型凭据的系统授权未通过，请核对钥匙串授权。任务和已用额度已保留。' },
  { message: '模型凭据读取未完成（vault_call/returned_other），模型请求未发送。', diagnosticCode: 'model_auth_credential_vault_call_returned_other', reason: '模型凭据读取失败，请核对系统钥匙串授权和模型设置。任务和已用额度已保留。' },
];
for (const expected of nativeAuthCases) test('native fixed auth vocabulary retains only ' + expected.diagnosticCode + ' and keeps the unknown hold', async t => {
  let native;
  native = new NativeModel(frame => {
    if (frame.event === 'model') native.receive({ callId: frame.request.callId, ok: false, error: { kind: 'auth', message: expected.message, diagnosticCode: RAW } });
  });
  t.after(() => native.close());
  const h = fixture(t, (request, options) => native.complete(request, options));
  await h.start();
  await assertNoRetryOrRefund(h, assertModelAuth(h, 'failed', expected));
});

test('fixed auth vocabulary is also scoped and recorded safely when model.complete rejects', async t => {
  const expected = nativeAuthCases[0];
  const h = fixture(t, async () => { throw Object.assign(new Error(expected.message), { kind: 'auth', diagnosticCode: RAW }); });
  await h.start();
  await assertNoRetryOrRefund(h, assertModelAuth(h, 'interrupted', expected));
});

test('private, prefixed or misclassified messages and self-reported diagnostic codes are not recognized', () => {
  for (const error of [
    { kind: 'auth', message: RAW, diagnosticCode: 'model_auth_keychain_read' },
    { kind: 'auth', message: nativeAuthCases[0].message + RAW },
    { kind: 'network', message: nativeAuthCases[2].message },
    { kind: 'auth', diagnosticCode: 'model_auth_http_401_403' },
    { kind: 'auth', message: '模型凭据读取未完成（gate_wait/returned_other），模型请求未发送。' },
    { kind: 'auth', message: '模型凭据读取未完成（vault_call/returned_unknown_status），模型请求未发送。' },
    { kind: 'auth', message: '模型凭据读取未完成（vault_call/timeout），模型请求未发送。\n' },
    { kind: 'auth', message: '模型凭据读取未完成（vault_call/timeout），模型请求未发送。'+RAW },
    { kind: 'network', message: '模型凭据读取未完成（vault_call/timeout），模型请求未发送。' },
  ]) assert.equal(modelAuthDiagnostic(error), undefined);
});

test('Feishu tool auth retains its connection recovery prompt outside the model failure path', async t => {
  const h = fixture(t, async request => ({ callId: request.callId, ok: true, modelFingerprint: request.modelFingerprint, message: { role: 'assistant', content: null, toolCalls: [{ id: 'fixture_search', name: 'documents_search', arguments: { query: 'approved fixture', documentIds: ['fixture_doc'] } }] }, usage: { totalTokens: 150 } }));
  await h.start();
  const task = h.agent.snapshot().tasks[0];
  assert.equal(task.status, 'waiting_owner');
  assert.equal(task.reason, CONNECTION_REASON);
  assert.equal(task.steps.find(step => step.name === 'documents_search').result.summary, CONNECTION_REASON);
  assert.equal(JSON.stringify(h.agent.snapshot()).includes(RAW), false);
  assert.equal(h.state.attempts.length, 1);
  assert.equal(h.state.platformTools, 1);
  assert.equal(task.usage.tokens, 150);
  assert.equal(h.agent.snapshot().policies[0].reservedTokens, 0);
});

test('owner cancellation during inference is not overwritten by a late auth rejection and keeps the unknown hold', async t => {
  let reject, entered;
  const called = new Promise(resolve => { entered = resolve; });
  const pending = new Promise((_, fail) => { reject = fail; });
  const h = fixture(t, () => { entered(); return pending; });
  const starting = h.start();
  await called;
  const taskId = h.agent.snapshot().tasks[0].taskId, freeze = h.agent.snapshot().policies[0].reservedTokens;
  await h.agent.handle('tasks.control', { taskId, action: 'cancel' });
  reject(authError());
  await starting;
  const snapshot = h.agent.snapshot(), task = snapshot.tasks[0];
  assert.equal(task.status, 'cancelled');
  assert.notEqual(task.reason, MODEL_REASON);
  assert.equal(task.steps[0].status, 'cancelled');
  assert.equal(JSON.stringify(snapshot).includes(RAW), false);
  assert.equal(snapshot.policies[0].reservedTokens, freeze);
  assert.equal(taskUsage(h, task).unknownTokenReservations, freeze);
  assert.equal(task.usage.unreportedModelCalls, 1);
  assert.equal(h.state.attempts.length, 1);
  assert.equal(h.state.platformTools, 0);
});
