import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { StateStore } from '../../src/state/store.js';
import { MessagePoller } from '../../src/messages/poller.js';
import { binding, message, page } from './helpers.js';

const makeStore = (options = {}) => new StateStore({ dbPath: ':memory:', binding, now: () => 300_000, ...options });
const select = store => store.selectChat({ chatId: 'chat-p2p', chatType: 'p2p' }, { historyStartSec: 100 });

test('unselected conversation is rejected before reading', async () => {
  const store = makeStore();
  let calls = 0;
  const poller = new MessagePoller({ store, adapter: { listMessages: () => { calls++; } }, now: () => 300_000 });
  assert.equal((await poller.syncChat('unselected')).kind, 'validation');
  assert.equal(calls, 0);
  store.close();
});

test('baseline fully pages identical timestamps, deduplicates and guards fixed upper boundary', async () => {
  const store = makeStore(); select(store);
  const calls = [];
  const adapter = { listMessages: async params => {
    calls.push(params);
    return params.pageToken ? page([message('m2', 100_000), message('m3', 199_999), message('future', 201_000)]) : page([message('m1', 100_000), message('m2', 100_000)], 'next');
  } };
  const result = await new MessagePoller({ store, adapter, now: () => 300_000 }).syncChat('chat-p2p', { endTimeSec: 200 });
  assert.equal(result.ok, true);
  assert.equal(result.meta.pageCount, 2);
  assert.equal(result.meta.duplicateCount, 1);
  assert.deepEqual(result.data.insertedMessageIds, ['m1', 'm2', 'm3']);
  assert.equal(calls[0].startTimeSec, 100);
  assert.ok(calls.every(call => call.endTimeSec === 200));
  assert.ok(store.listMessages('chat-p2p').every(item => item.baseline && !item.eligibleForReply));
  assert.equal(store.getChat('chat-p2p').checkpointSec, 200);
  store.close();
});

test('initial and overlap API windows never read before the approved earliest history boundary', async () => {
  const store = makeStore(); select(store);
  const calls = [];
  const poller = new MessagePoller({ store, now: () => 300_000, overlapSec: 10, adapter: {
    listMessages: async params => { calls.push(params); return page([]); }
  } });
  await poller.syncChat('chat-p2p', { endTimeSec: 101 });
  await poller.syncChat('chat-p2p', { endTimeSec: 102 });
  assert.deepEqual(calls.map(call => call.startTimeSec), [100, 100]);
  store.close();
});

test('strict platform time bounds exclude initial lower endpoint and recover upper-bound same-time messages by overlap', async () => {
  const store = makeStore(); select(store);
  const platformMessages = [message('exclusive-lower', 100_000), message('inside', 100_001),
    message('end-a', 200_000), message('end-b', 200_000), message('after-end', 200_001)];
  const calls = [];
  const poller = new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async params => {
    calls.push(params);
    return page(platformMessages.filter(item => item.createTimeMs > params.startTimeSec * 1000 && item.createTimeMs < params.endTimeSec * 1000));
  } } });
  await poller.syncChat('chat-p2p', { endTimeSec: 200 });
  assert.deepEqual(store.listMessages('chat-p2p').map(item => item.messageId), ['inside']);
  await poller.syncChat('chat-p2p', { endTimeSec: 202 });
  assert.deepEqual(store.listMessages('chat-p2p').map(item => item.messageId).sort(), ['after-end', 'end-a', 'end-b', 'inside']);
  assert.deepEqual(calls.map(call => call.startTimeSec), [100, 198]);
  assert.equal(store.listMessages('chat-p2p').find(item => item.messageId === 'end-a').eligibleForReply, true);
  store.close();
});

test('overlap rereads are deduplicated while boundary and mid-page new messages arrive later', async () => {
  const store = makeStore(); select(store);
  let current = [message('baseline', 199_000)];
  let captured;
  const poller = new MessagePoller({ store, adapter: { listMessages: async params => { captured = params; return page(current); } }, now: () => 300_000 });
  await poller.syncChat('chat-p2p', { endTimeSec: 200 });
  current = [...current, message('at-boundary', 200_000), message('in-next-window', 200_999)];
  const result = await poller.syncChat('chat-p2p', { endTimeSec: 202 });
  assert.equal(captured.startTimeSec, 198);
  assert.equal(result.meta.duplicateCount, 1);
  assert.equal(result.meta.insertedCount, 2);
  assert.deepEqual(result.meta.observedLatencyMs, [100_000, 99_001]);
  const messages = store.listMessages('chat-p2p');
  assert.equal(messages.find(m => m.messageId === 'baseline').eligibleForReply, false);
  assert.equal(messages.find(m => m.messageId === 'at-boundary').eligibleForReply, true);
  store.close();
});

test('failed later page and exhausted network retries never commit partial messages or cursor', async () => {
  const store = makeStore(); select(store);
  let calls = 0;
  const poller = new MessagePoller({ store, now: () => 300_000, maxRetries: 1, sleep: async () => {}, adapter: {
    listMessages: async ({ pageToken }) => { calls++; return pageToken ? { ok: false, kind: 'network', message: 'fixture offline' } : page([message('partial', 150_000)], 'p2'); }
  } });
  assert.equal((await poller.syncChat('chat-p2p', { endTimeSec: 200 })).ok, false);
  assert.equal(calls, 3);
  assert.deepEqual(store.listMessages('chat-p2p'), []);
  assert.equal(store.getChat('chat-p2p').checkpointSec, null);
  assert.equal(store.getChat('chat-p2p').baselineDone, false);
  store.close();
});

test('message insert and cursor update rollback together on database failure', async () => {
  const store = makeStore(); select(store);
  store.db.exec("CREATE TRIGGER fixture_cursor_failure BEFORE UPDATE ON chats BEGIN SELECT RAISE(ABORT,'fixture cursor failure'); END;");
  const result = await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async () => page([message('not-committed', 150_000)]) } }).syncChat('chat-p2p', { endTimeSec: 200 });
  assert.equal(result.kind, 'protocol');
  assert.deepEqual(store.listMessages('chat-p2p'), []);
  assert.equal(store.getChat('chat-p2p').checkpointSec, null);
  assert.deepEqual(store.listSyncRuns('chat-p2p'), []);
  store.close();
});

test('missing/repeating page token and page ceiling mark incomplete and do not advance', async () => {
  for (const options of [{ maxPages: 5 }, { maxPages: 1 }]) {
    const store = makeStore(); select(store);
    const result = await new MessagePoller({ store, now: () => 300_000, ...options,
      adapter: { listMessages: async () => page([message('duplicate', 150_000)], 'repeat') }
    }).syncChat('chat-p2p', { endTimeSec: 200 });
    assert.equal(result.kind, 'protocol');
    assert.equal(store.getChat('chat-p2p').checkpointSec, null);
    assert.deepEqual(store.listMessages('chat-p2p'), []);
    store.close();
  }
});

test('permission and expired authorization are not retried', async () => {
  for (const kind of ['permission', 'auth']) {
    const store = makeStore(); select(store);
    let calls = 0;
    const result = await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async () => {
      calls++; return { ok: false, kind, message: 'simulated permission/auth failure' };
    } } }).syncChat('chat-p2p', { endTimeSec: 200 });
    assert.equal(result.kind, kind);
    assert.equal(calls, 1);
    assert.equal(store.getChat('chat-p2p').checkpointSec, null);
    store.close();
  }
});

test('rate-limit backoff is bounded and successful recovery records request volume', async () => {
  const store = makeStore(); select(store);
  let calls = 0;
  const delays = [];
  const result = await new MessagePoller({ store, now: () => 300_000, baseBackoffMs: 100, maxBackoffMs: 2000,
    sleep: async ms => delays.push(ms), adapter: { listMessages: async () => ++calls <= 2
      ? { ok: false, kind: 'rate_limit', message: 'simulated 429', retryAfterMs: calls === 1 ? 750 : 1250 }
      : page([]) }
  }).syncChat('chat-p2p', { endTimeSec: 200 });
  assert.equal(result.ok, true);
  assert.deepEqual(delays, [750, 1250]);
  assert.equal(result.meta.requestCount, 3);
  assert.equal(result.meta.retryCount, 2);
  store.close();
});

test('Retry-After above run budget stops instead of retrying earlier than platform permits', async () => {
  const store = makeStore(); select(store);
  let calls = 0;
  let waits = 0;
  const result = await new MessagePoller({ store, now: () => 300_000, maxBackoffMs: 30000,
    sleep: async () => waits++, adapter: { listMessages: async () => {
      calls++; return { ok: false, kind: 'rate_limit', message: 'simulated 429', retryAfterMs: 60000 };
    } }
  }).syncChat('chat-p2p', { endTimeSec: 200 });
  assert.equal(result.kind, 'rate_limit');
  assert.equal(result.retryAfterMs, 60000);
  assert.equal(calls, 1);
  assert.equal(waits, 0);
  assert.equal(store.getChat('chat-p2p').checkpointSec, null);
  store.close();
});

test('abort signal is forwarded to the in-flight read adapter', async () => {
  const store = makeStore(); select(store);
  const controller = new AbortController();
  const result = await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async ({ signal }) => {
    assert.equal(signal, controller.signal);
    controller.abort();
    return page([message('interrupted', 150_000)]);
  } } }).syncChat('chat-p2p', { endTimeSec: 200, signal: controller.signal });
  assert.equal(result.stopped, true);
  assert.equal(store.getChat('chat-p2p').checkpointSec, null);
  store.close();
});

test('abort during retry stops without cursor movement', async () => {
  const store = makeStore(); select(store);
  const controller = new AbortController();
  let calls = 0;
  const result = await new MessagePoller({ store, now: () => 300_000, sleep: async () => controller.abort(), adapter: { listMessages: async () => {
    calls++; return { ok: false, kind: 'network', message: 'simulated offline' };
  } } }).syncChat('chat-p2p', { endTimeSec: 200, signal: controller.signal });
  assert.equal(result.stopped, true);
  assert.equal(calls, 1);
  assert.equal(store.getChat('chat-p2p').checkpointSec, null);
  store.close();
});

test('restart resumes durable cursor; account and tenant/config switches have independent state', async () => {
  mkdirSync(new URL('../../.local/', import.meta.url), { recursive: true });
  const directory = mkdtempSync(new URL('../../.local/state-test-', import.meta.url));
  const dbPath = `${directory}/state.sqlite`;
  try {
    let store = makeStore({ dbPath }); select(store);
    await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async () => page([message('persisted', 199_000)]) } }).syncChat('chat-p2p', { endTimeSec: 200 });
    assert.throws(() => makeStore({ dbPath }), /already open/);
    store.close();
    store = makeStore({ dbPath });
    assert.equal(store.getChat('chat-p2p').checkpointSec, 200);
    let requested;
    await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async params => { requested = params; return page([message('persisted', 199_000), message('new', 201_000)]); } } }).syncChat('chat-p2p', { endTimeSec: 202 });
    assert.equal(requested.startTimeSec, 198);
    assert.equal(store.listMessages('chat-p2p').length, 2);
    store.close();
    for (const change of [{ tenantId: 'different-tenant' }, { userOpenId: 'different-user' }, { appId: 'different-app' }, { configInstance: 'different-config' }]) {
      store = makeStore({ dbPath, binding: { ...binding, ...change } });
      assert.equal(store.getChat('chat-p2p'), null);
      assert.deepEqual(store.listMessages('chat-p2p'), []);
      assert.deepEqual(store.listOperations(), []);
      store.close();
    }
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test('run is finite, serial, cancellable and reports configured interval/scale', async () => {
  const store = makeStore(); select(store);
  const controller = new AbortController();
  const result = await new MessagePoller({ store, now: () => 300_000,
    sleep: async () => controller.abort(), adapter: { listMessages: async () => page([]) }
  }).run({ chatIds: ['chat-p2p'], intervalMs: 5000, maxCycles: 3, signal: controller.signal });
  assert.equal(result.data.results.length, 1);
  assert.equal(result.data.stopped, true);
  assert.equal(result.data.intervalMs, 5000);
  assert.equal(result.data.chatCount, 1);
  store.close();
});

test('bot identity and cross-chat message data fail closed', async () => {
  for (const response of [ { ...page([]), identity: 'bot' }, page([message('wrong-chat', 150_000, { chatId: 'other-chat' })]) ]) {
    const store = makeStore(); select(store);
    const result = await new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async () => response } }).syncChat('chat-p2p', { endTimeSec: 200 });
    assert.equal(result.kind, 'protocol');
    assert.equal(store.getChat('chat-p2p').checkpointSec, null);
    store.close();
  }
});
