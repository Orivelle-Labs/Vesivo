import { syntheticRuntimeEnvironment } from '../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const reviewRoot = process.env.VESIVO_REVIEW_ROOT || fileURLToPath(new URL('../..', import.meta.url));
const load = path => import(pathToFileURL(resolve(reviewRoot, path)));
const [{ FeishuCli }, { StateStore }, { MessagePoller }, { SendService }] = await Promise.all([
  load('src/cli/adapter.js'), load('src/state/store.js'), load('src/messages/poller.js'), load('src/messages/send-service.js'),
]);

/** A raw-envelope substitute, explicitly simulated, connecting both production layers. */
function scenario() {
  let time = 100_500, counter = 0, loseNextWriteResponse = false, failNextWriteWithServerError = false, partialNextWriteResponse = false;
  const binding = { platform: 'feishu', tenantId: 'fixture-tenant', appId: 'fixture-app', userOpenId: 'ou_fixtureSelf', configInstance: 'fixture-config' };
  const messages = [];
  const calls = [];
  const response = data => ({ stdout: JSON.stringify({ ok: true, identity: 'user', data }), stderr: '', exitCode: 0 });
  const raw = (messageId, text, sender = 'ou_fixturePeer', timeMs = time, parentId) => ({
    message_id: messageId, chat_id: 'oc_fixtureIntegration', sender: { id: sender, sender_type: 'user', id_type: 'open_id' },
    msg_type: 'text', create_time: String(timeMs), body: { content: JSON.stringify({ text }) },
    ...(parentId ? { parent_id: parentId, root_id: parentId } : {}),
  });
  const cli = new FeishuCli({ binaryPath: '/fixture/lark-cli', configDir: '/fixture/test-data/external/v1/feishu/config', environment: syntheticRuntimeEnvironment('/fixture/test-data', { prepare: false }), configInstance: binding.configInstance, runner: async request => {
    calls.push(request);
    const [, method, endpoint] = request.args;
    assert.equal(request.args[request.args.indexOf('--as') + 1], 'user');
    if (method === 'GET' && endpoint === '/open-apis/im/v1/messages') {
      const p = JSON.parse(request.args[request.args.indexOf('--params') + 1]);
      return response({ items: messages.filter(m => Number(m.create_time) > Number(p.start_time) * 1000 && Number(m.create_time) < Number(p.end_time) * 1000), has_more: false });
    }
    if (method === 'GET') {
      const m = messages.find(m => endpoint.endsWith(`/${m.message_id}`));
      return response({ items: m ? [m] : [] });
    }
    const body = JSON.parse(request.input);
    const parentId = endpoint.endsWith('/reply') ? endpoint.split('/').at(-2) : undefined;
    const m = raw(`om_fixtureWritten${++counter}`, JSON.parse(body.content).text, binding.userOpenId, time, parentId);
    messages.push(m);
    if (partialNextWriteResponse) {
      partialNextWriteResponse = false;
      return response({ message_id: m.message_id, chat_id: m.chat_id });
    }
    if (failNextWriteWithServerError) {
      failNextWriteWithServerError = false;
      return { stdout: '', stderr: JSON.stringify({ ok: false, identity: 'user', error: { type: 'api', subtype: 'server_error', code: 1, retryable: true, message: 'Simulated service failure after write' } }), exitCode: 5 };
    }
    if (loseNextWriteResponse) {
      loseNextWriteResponse = false;
      return { stdout: '', stderr: '', exitCode: null, timedOut: true };
    }
    return response(m);
  } });
  const store = new StateStore({ dbPath: ':memory:', binding, now: () => time });
  store.selectChat({ chatId: 'oc_fixtureIntegration', chatType: 'p2p' }, { historyStartSec: 90 });
  const poller = new MessagePoller({ adapter: cli, store, now: () => time });
  const sends = new SendService({ adapter: cli, store, now: () => time });
  const prepare = (id, text, parentMessageId = null) => sends.prepare({ operationId: id, chatId: 'oc_fixtureIntegration', text, parentMessageId, authorization: {
    approvalId: `fixture-approval-${id}`, approvedBy: 'user', source: 'user_config', approvedAt: new Date(time - 1).toISOString(),
    accountKey: store.accountKey, identity: 'user', chatId: 'oc_fixtureIntegration', text, parentMessageId, maxUses: 1,
  } });
  return { store, poller, sends, prepare, messages, calls, raw,
    advance(value) { time = value; }, loseWriteResponse() { loseNextWriteResponse = true; },
    failWriteWithServerError() { failNextWriteWithServerError = true; },
    returnPartialWriteResponse() { partialNextWriteResponse = true; } };
}

test('simulated raw CLI envelopes integrate baseline, incremental messages, verified replies and known self echoes', async () => {
  const s = scenario();
  try {
    s.messages.push(s.raw('om_fixtureOriginal', 'Baseline context', undefined, 95_000));
    assert.equal((await s.poller.syncChat('oc_fixtureIntegration')).ok, true);
    assert.equal(s.store.listMessages('oc_fixtureIntegration')[0].eligibleForReply, false);
    s.advance(103_500);
    s.messages.push(s.raw('om_fixtureNew', 'New message', undefined, 101_000));
    assert.equal((await s.poller.syncChat('oc_fixtureIntegration')).meta.insertedCount, 1);
    const text = 'Approved simulated text\n$(literal) `literal` 中文';
    s.prepare('fixture-send', text);
    assert.equal((await s.sends.dispatch('fixture-send')).data.status, 'accepted');
    assert.equal((await s.sends.reconcile('fixture-send')).data.status, 'verified');
    const sentId = s.store.getOperation('fixture-send').platformMessageId;
    assert.ok(sentId);
    s.prepare('fixture-reply', 'Approved simulated reply', sentId);
    assert.equal((await s.sends.dispatch('fixture-reply')).ok, true);
    assert.equal((await s.sends.reconcile('fixture-reply')).data.status, 'verified');
    s.advance(105_500);
    assert.equal((await s.poller.syncChat('oc_fixtureIntegration')).ok, true);
    const stored = s.store.listMessages('oc_fixtureIntegration');
    assert.equal(stored.find(m => m.messageId === sentId).source, 'agent_echo');
    assert.equal(stored.filter(m => m.source === 'agent_echo').length, 2);
    assert.equal(s.calls.filter(c => c.args[1] === 'POST').length, 2);
  } finally { s.store.close(); }
});

test('simulated accepted write with lost CLI response stays unknown until explicitly associated and read back', async () => {
  const s = scenario();
  try {
    s.prepare('fixture-unknown', 'Approved simulated unknown-result probe');
    s.loseWriteResponse();
    const sent = await s.sends.dispatch('fixture-unknown');
    assert.equal(sent.resultUnknown, true);
    assert.equal(s.store.getOperation('fixture-unknown').status, 'unknown');
    assert.equal((await s.sends.dispatch('fixture-unknown')).ok, false);
    const messageId = s.messages[0].message_id;
    assert.equal((await s.sends.reconcile('fixture-unknown', { candidateMessageId: messageId })).ok, false);
    assert.equal((await s.sends.reconcile('fixture-unknown', { candidateMessageId: messageId, candidateApprovedByUser: true })).data.status, 'verified');
    assert.equal(s.calls.filter(c => c.args[1] === 'POST').length, 1);
  } finally { s.store.close(); }
});

test('simulated platform internal error after persisting a write cannot be treated as confirmed rejection', async () => {
  const s = scenario();
  try {
    s.prepare('fixture-server-error', 'Approved simulated service-error probe');
    s.failWriteWithServerError();
    const result = await s.sends.dispatch('fixture-server-error');
    assert.equal(s.messages.length, 1);
    assert.equal(result.resultUnknown, true);
    assert.equal(s.store.getOperation('fixture-server-error').status, 'unknown');
    assert.equal((await s.sends.dispatch('fixture-server-error')).ok, false);
    assert.equal(s.calls.filter(c => c.args[1] === 'POST').length, 1);
  } finally { s.store.close(); }
});

test('a platform message ID in an incomplete success receipt is retained for read-only reconciliation', async () => {
  const s = scenario();
  try {
    s.prepare('fixture-partial-receipt', 'Approved simulated partial-receipt probe');
    s.returnPartialWriteResponse();
    assert.equal((await s.sends.dispatch('fixture-partial-receipt')).resultUnknown, true);
    const operation = s.store.getOperation('fixture-partial-receipt');
    assert.equal(operation.status, 'unknown');
    assert.equal(operation.platformMessageId, s.messages[0].message_id);
    assert.equal((await s.sends.reconcile('fixture-partial-receipt')).data.status, 'verified');
    assert.equal(s.calls.filter(c => c.args[1] === 'POST').length, 1);
  } finally { s.store.close(); }
});

test('simulated system messages with no human sender survive baseline and incremental deduplication without reply eligibility', async () => {
  const s = scenario();
  const system = (id, timeMs) => ({
    ...s.raw(id, 'Synthetic system event', undefined, timeMs),
    msg_type: 'system', sender: { id: '', sender_type: '' },
    body: { content: JSON.stringify({ fixtureEvent: 'synthetic_member_change' }) },
  });
  try {
    s.messages.push(s.raw('om_fixturePeerContext', 'Synthetic baseline context', undefined, 94_000));
    s.messages.push(system('om_fixtureSystemBaseline', 95_000));
    assert.equal((await s.poller.syncChat('oc_fixtureIntegration')).ok, true);
    const baseline = s.store.listMessages('oc_fixtureIntegration').find(m => m.messageId === 'om_fixtureSystemBaseline');
    assert.equal(baseline.sender.id, null);
    assert.equal(baseline.sender.type, 'system');
    assert.equal(baseline.source, 'system');
    assert.equal(baseline.eligibleForReply, false);
    s.advance(103_500);
    const increment = system('om_fixtureSystemIncrement', 102_000);
    // Raw fields follow the observed string/absent contract; null is the normalized ID.
    delete increment.sender.id;
    s.messages.push(increment);
    const incremental = await s.poller.syncChat('oc_fixtureIntegration');
    assert.equal(incremental.ok, true);
    assert.equal(incremental.meta.insertedCount, 1);
    const repeated = await s.poller.syncChat('oc_fixtureIntegration');
    assert.equal(repeated.ok, true);
    assert.equal(repeated.meta.insertedCount, 0);
    assert.equal(repeated.meta.duplicateCount, 1);
    const systems = s.store.listMessages('oc_fixtureIntegration').filter(m => m.msgType === 'system');
    assert.equal(systems.length, 2);
    assert.ok(systems.every(m => m.source === 'system' && m.eligibleForReply === false));
    assert.equal(systems.find(m => m.messageId === 'om_fixtureSystemIncrement').baseline, false);
  } finally { s.store.close(); }
});

test('non-system messages cannot use absent sender identity or a system sender label to enter durable state', async () => {
  for (const sender of [{ id: '', sender_type: 'user' }, { id: null, sender_type: 'system' }, { id: 'ou_fixturePeer', sender_type: '' }]) {
    const s = scenario();
    try {
      s.messages.push({ ...s.raw('om_fixtureInvalidSender', 'Synthetic malformed ordinary message', undefined, 95_000), sender });
      assert.equal((await s.poller.syncChat('oc_fixtureIntegration')).ok, false);
      assert.deepEqual(s.store.listMessages('oc_fixtureIntegration'), []);
      assert.equal(s.store.getChat('oc_fixtureIntegration').checkpointSec, null);
      assert.equal(s.store.getChat('oc_fixtureIntegration').baselineDone, false);
    } finally { s.store.close(); }
  }
});
