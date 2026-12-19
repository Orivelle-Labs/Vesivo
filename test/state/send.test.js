import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { fork } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { once } from 'node:events';
import { StateStore } from '../../src/state/store.js';
import { SendService } from '../../src/messages/send-service.js';
import { binding, grant, message, success } from './helpers.js';

const now = () => Date.parse('2026-11-21T00:00:00Z');
function setup(adapter = {}, options = {}) {
  const store = new StateStore({ dbPath: ':memory:', binding, now, ...options });
  store.selectChat({ chatId: 'chat-p2p', chatType: 'p2p' }, { historyStartSec: 100 });
  const service = new SendService({ adapter, store, now });
  return { store, service };
}
const prepare = (store, service, overrides = {}) => {
  const authorization = grant(store, overrides.authorization);
  return service.prepare({ operationId: 'op1', chatId: authorization.chatId, text: authorization.text,
    parentMessageId: authorization.parentMessageId, authorization, ...overrides });
};
const sentMessage = (text, extra = {}) => message('platform-1', now(), { text, sender: { id: binding.userOpenId, type: 'user' }, ...extra });

test('logical operation is immutable and platform uuid persists across prepare calls', () => {
  const { store, service } = setup();
  const first = prepare(store, service);
  const second = prepare(store, service);
  assert.equal(first.uuid, second.uuid);
  assert.equal(first.uuid.length, 36);
  assert.throws(() => prepare(store, service, { text: 'different', authorization: grant(store, { text: 'different' }) }), /immutable/);
  assert.throws(() => prepare(store, service, { operationId: 'op2' }), /UNIQUE/);
  store.close();
});

test('exact user authorization rejects chat-sourced, other identity, extra use, expired and mismatched data', () => {
  const { store, service } = setup();
  for (const fields of [{ source: 'chat_message' }, { approvedBy: 'other-participant' }, { identity: 'bot' }, { maxUses: 2 },
    { accountKey: 'other-account' }, { expiresAt: '2026-01-02T00:00:00Z' }, { approvedAt: '2027-01-01T00:00:00Z' }]) {
    assert.throws(() => prepare(store, service, { authorization: grant(store, fields) }), /authorization/);
  }
  const authorization = grant(store);
  assert.throws(() => service.prepare({ operationId: 'mismatch', chatId: 'chat-p2p', text: 'different', authorization }), /authorization/);
  assert.deepEqual(store.listOperations(), []);
  store.close();
});

test('accepted send is never automatically dispatched twice and readback verifies actual sender/target/text', async () => {
  const calls = [];
  const { store, service } = setup({ sendText: async params => { calls.push(params); return success({ message: sentMessage(params.text) }); },
    getMessage: async () => success({ message: sentMessage(grant(store).text) }) });
  prepare(store, service);
  assert.equal((await service.dispatch('op1')).data.status, 'accepted');
  assert.equal((await service.dispatch('op1')).ok, false);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].dryRun, false);
  assert.equal(calls[0].text, grant(store).text);
  assert.equal((await service.reconcile('op1')).data.status, 'verified');
  assert.equal(store.classifyMessage(sentMessage(grant(store).text)), 'agent_echo');
  assert.equal(store.classifyMessage(sentMessage(grant(store).text, { messageId: 'manual-or-other-tool' })), 'self_unattributed');
  assert.equal(store.classifyMessage(sentMessage('different-body')), 'self_unattributed');
  store.close();
});

test('dry-run previews the exact argv payload without changing send state', async () => {
  const calls = [];
  const { store, service } = setup({ sendText: async params => { calls.push(params); return success({ preview: true }); } });
  prepare(store, service);
  assert.equal((await service.dryRun('op1')).ok, true);
  assert.equal(store.getOperation('op1').status, 'prepared');
  assert.equal(store.getOperation('op1').platformMessageId, null);
  assert.equal(calls[0].dryRun, true);
  store.close();
});

test('network timeout and thrown process leave unknown, never retry, and require explicit candidate association', async () => {
  for (const throwing of [false, true]) {
    let writes = 0;
    let reads = 0;
    const { store, service } = setup({ sendText: async () => {
      writes++; if (throwing) throw new Error('simulated process interruption');
      return { ok: false, kind: 'network', message: 'simulated timeout' };
    }, getMessage: async () => { reads++; return success({ message: sentMessage(grant(store).text) }); } });
    prepare(store, service);
    assert.equal((await service.dispatch('op1')).resultUnknown, true);
    assert.equal(store.getOperation('op1').status, 'unknown');
    assert.equal((await service.dispatch('op1')).ok, false);
    assert.equal(writes, 1);
    assert.equal((await service.reconcile('op1')).kind, 'unknown');
    assert.equal(reads, 0);
    assert.equal((await service.reconcile('op1', { candidateMessageId: 'platform-1' })).kind, 'unknown');
    assert.equal(reads, 0);
    assert.equal((await service.reconcile('op1', { candidateMessageId: 'platform-1', candidateApprovedByUser: true })).data.status, 'verified');
    assert.equal(reads, 1);
    store.close();
  }
});

test('incomplete accepted receipt preserves allowlisted platform ID while unknown and verifies by direct readback', async () => {
  let writes = 0;
  const reads = [];
  const knownId = 'om_known_receipt-01';
  const { store, service } = setup({ sendText: async () => {
    writes++;
    return { ok: false, kind: 'protocol', message: 'Simulated incomplete normalized receipt', resultUnknown: true, platformMessageId: knownId };
  }, getMessage: async ({ messageId }) => {
    reads.push(messageId);
    return success({ message: sentMessage(grant(store).text, { messageId }) });
  } });
  prepare(store, service);
  const result = await service.dispatch('op1');
  assert.equal(result.ok, false);
  assert.equal(result.resultUnknown, true);
  assert.equal(result.data.status, 'unknown');
  assert.equal(store.getOperation('op1').platformMessageId, knownId);
  assert.equal((await service.dispatch('op1')).ok, false);
  assert.equal(writes, 1);
  assert.deepEqual(reads, []);
  const reconciled = await service.reconcile('op1');
  assert.equal(reconciled.data.status, 'verified');
  assert.equal(reconciled.data.platformMessageId, knownId);
  assert.deepEqual(reads, [knownId]);
  store.close();
});

test('unknown write never persists a receipt ID outside the om_ allowlist', async () => {
  for (const receipt of ['platform-1', 'om_', ' om_receipt', 'om_bad\nvalue', 'om_$(unsafe)', { messageId: 'om_nested' }]) {
    let reads = 0;
    const { store, service } = setup({ sendText: async () => ({ ok: false, kind: 'protocol', message: 'simulated malformed receipt', resultUnknown: true, platformMessageId: receipt }),
      getMessage: async () => { reads++; } });
    prepare(store, service);
    const result = await service.dispatch('op1');
    assert.equal(result.data.status, 'unknown');
    assert.equal(store.getOperation('op1').platformMessageId, null);
    assert.equal((await service.reconcile('op1')).kind, 'unknown');
    assert.equal(reads, 0);
    store.close();
  }
});

test('business/permission/auth rejection is distinct from unknown and is not retried', async () => {
  for (const kind of ['business', 'permission', 'auth', 'rate_limit']) {
    const { store, service } = setup({ sendText: async () => ({ ok: false, kind, message: 'simulated platform rejection' }) });
    prepare(store, service);
    assert.equal((await service.dispatch('op1')).data.status, 'rejected');
    assert.equal((await service.dispatch('op1')).ok, false);
    store.close();
  }
});

test('wrong sender, chat, body, parent and bot readback cannot become verified', async () => {
  for (const mismatch of [ { sender: { id: 'different-user', type: 'user' } }, { chatId: 'different-chat' }, { text: 'different' }, { parentId: 'unexpected-parent' }, { sender: { id: binding.userOpenId, type: 'app' } } ]) {
    const { store, service } = setup({ sendText: async params => success({ message: sentMessage(params.text) }),
      getMessage: async () => success({ message: sentMessage(grant(store).text, mismatch) }) });
    prepare(store, service);
    await service.dispatch('op1');
    assert.equal((await service.reconcile('op1')).kind, 'protocol');
    assert.equal(store.getOperation('op1').status, 'accepted');
    store.close();
  }
});

test('ordinary reply first verifies parent chat and then verifies exact parent relation', async () => {
  const calls = [];
  let authorization;
  const { store, service } = setup({ getMessage: async ({ messageId }) => {
    calls.push(['get', messageId]);
    return success({ message: messageId === 'parent-original' ? message('parent-original', now()) : sentMessage(authorization.text, { parentId: 'parent-original' }) });
  }, replyText: async params => { calls.push(['reply', params]); return success({ message: sentMessage(params.text, { parentId: 'parent-original' }) }); } });
  authorization = grant(store, { parentMessageId: 'parent-original' });
  prepare(store, service, { authorization });
  assert.equal((await service.dispatch('op1')).data.status, 'accepted');
  assert.deepEqual(calls[0], ['get', 'parent-original']);
  assert.equal(calls[1][1].replyInThread, false);
  assert.equal((await service.reconcile('op1')).data.status, 'verified');
  store.close();
});

test('reply parent in a different chat is rejected before any send attempt', async () => {
  let sends = 0;
  const { store, service } = setup({ getMessage: async () => success({ message: message('parent-original', now(), { chatId: 'different-chat' }) }),
    replyText: async () => { sends++; } });
  prepare(store, service, { authorization: grant(store, { parentMessageId: 'parent-original' }) });
  assert.equal((await service.dispatch('op1')).kind, 'permission');
  assert.equal(sends, 0);
  assert.equal(store.getOperation('op1').status, 'prepared');
  store.close();
});

test('reply authorization expires during parent verification without consuming a send attempt', async () => {
  for (const lookupDurationMs of [1000, 1001]) {
    let currentTime = now();
    let reads = 0;
    let writes = 0;
    const store = new StateStore({ dbPath: ':memory:', binding, now: () => currentTime });
    store.selectChat({ chatId: 'chat-p2p', chatType: 'p2p' }, { historyStartSec: 100 });
    const service = new SendService({ store, now: () => currentTime, adapter: {
      getMessage: async () => {
        reads++;
        currentTime += lookupDurationMs;
        return success({ message: message('parent-original', currentTime) });
      },
      replyText: async params => {
        writes++;
        return success({ message: sentMessage(params.text, { parentId: 'parent-original' }) });
      },
    } });
    try {
      const authorization = grant(store, {
        parentMessageId: 'parent-original',
        expiresAt: new Date(currentTime + 1000).toISOString(),
      });
      const prepared = service.prepare({ operationId: 'expiring-reply', chatId: authorization.chatId,
        text: authorization.text, parentMessageId: authorization.parentMessageId, authorization });
      const result = await service.dispatch(prepared.operationId);
      assert.equal(result.kind, 'permission');
      assert.equal(result.ok, false);
      assert.equal(reads, 1);
      assert.equal(writes, 0);
      const saved = store.getOperation(prepared.operationId);
      assert.equal(saved.status, 'prepared');
      assert.equal(saved.uuid, prepared.uuid);
      assert.equal(saved.platformMessageId, null);
      assert.equal(saved.lastResult, null);
      assert.deepEqual(saved.authorization, prepared.authorization);
    } finally {
      store.close();
    }
  }
});

test('restart converts persisted in-flight operation to unknown and keeps all IDs', () => {
  mkdirSync(new URL('../../.local/', import.meta.url), { recursive: true });
  const directory = mkdtempSync(new URL('../../.local/send-test-', import.meta.url));
  try {
    const dbPath = `${directory}/state.sqlite`;
    let { store, service } = setup({}, { dbPath });
    const prepared = prepare(store, service);
    store.beginSend('op1');
    store.close();
    ({ store, service } = setup({}, { dbPath }));
    const recovered = store.getOperation('op1');
    assert.equal(recovered.status, 'unknown');
    assert.equal(recovered.uuid, prepared.uuid);
    assert.equal(recovered.operationId, 'op1');
    store.close();
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test('success without platform message ID or with bot identity remains unknown', async () => {
  for (const result of [success({}), { ...success({ message: sentMessage('text') }), identity: 'bot' }]) {
    const { store, service } = setup({ sendText: async () => result });
    prepare(store, service);
    assert.equal((await service.dispatch('op1')).resultUnknown, true);
    assert.equal(store.getOperation('op1').status, 'unknown');
    store.close();
  }
});

test('controlled subprocess crash preserves in-flight send and stale lock recovery never resends', { timeout: 10000 }, async () => {
  mkdirSync(new URL('../../.local/', import.meta.url), { recursive: true });
  const directory = mkdtempSync(new URL('../../.local/crash-test-', import.meta.url));
  const dbPath = `${directory}/state.sqlite`;
  const child = fork(fileURLToPath(new URL('./restart-worker.js', import.meta.url)), ['--fixture-worker', dbPath], { stdio: ['ignore', 'ignore', 'pipe', 'ipc'] });
  try {
    const [ready] = await once(child, 'message');
    assert.equal(ready.ready, true);
    const exited = once(child, 'exit');
    child.kill('SIGKILL');
    await exited;
    const store = new StateStore({ dbPath, binding, now });
    let sends = 0;
    const service = new SendService({ store, now, adapter: { sendText: async () => { sends++; } } });
    try {
      assert.equal(store.getOperation('crash-op').status, 'unknown');
      assert.equal(store.getOperation('crash-op').uuid, ready.uuid);
      assert.equal((await service.dispatch('crash-op')).resultUnknown, true);
      assert.equal(sends, 0);
    } finally { store.close(); }
  } finally {
    if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
    rmSync(directory, { recursive: true, force: true });
  }
});
