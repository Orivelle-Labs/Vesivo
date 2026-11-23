import test from 'node:test';
import assert from 'node:assert/strict';
import { StateStore, validateMessage } from '../../src/state/store.js';
import { MessagePoller } from '../../src/messages/poller.js';
import { binding, message, page } from './helpers.js';

const groupId = 'chat-group';
const groupMessage = (id, timestamp, extra = {}) => message(id, timestamp, { chatId: groupId, ...extra });
const systemMessage = (id, timestamp, extra = {}) => groupMessage(id, timestamp, {
  msgType: 'system', sender: { id: null, type: 'system' }, text: undefined, ...extra,
});
const makeStore = () => {
  const store = new StateStore({ dbPath: ':memory:', binding, now: () => 300_000 });
  store.selectChat({ chatId: groupId, chatType: 'group' }, { historyStartSec: 100 });
  return store;
};

test('system messages without an attributable sender persist and deduplicate across baseline and increments without reply eligibility', async () => {
  const store = makeStore();
  let items = [systemMessage('system-baseline', 150_000), systemMessage('system-baseline', 150_000), groupMessage('peer-baseline', 160_000)];
  const poller = new MessagePoller({ store, now: () => 300_000, adapter: { listMessages: async () => page(items) } });
  try {
    const baseline = await poller.syncChat(groupId, { endTimeSec: 200 });
    assert.equal(baseline.ok, true);
    assert.equal(baseline.meta.insertedCount, 2);
    assert.equal(baseline.meta.duplicateCount, 1);
    let stored = store.listMessages(groupId);
    const baselineSystem = stored.find(item => item.messageId === 'system-baseline');
    assert.equal(baselineSystem.sender.id, null);
    assert.equal(baselineSystem.sender.type, 'system');
    assert.equal(baselineSystem.source, 'system');
    assert.equal(baselineSystem.baseline, true);
    assert.equal(baselineSystem.eligibleForReply, false);

    items = [systemMessage('system-baseline', 150_000), systemMessage('system-increment', 201_000),
      groupMessage('peer-increment', 201_100),
      systemMessage('system-reported-self', 201_200, { sender: { id: binding.userOpenId, type: 'user' } })];
    const increment = await poller.syncChat(groupId, { endTimeSec: 202 });
    assert.equal(increment.ok, true);
    assert.equal(increment.data.baseline, false);
    assert.equal(increment.meta.insertedCount, 3);
    stored = store.listMessages(groupId);
    for (const item of stored.filter(item => item.msgType === 'system')) {
      assert.equal(item.source, 'system');
      assert.equal(item.eligibleForReply, false);
    }
    assert.equal(stored.find(item => item.messageId === 'system-increment').baseline, false);
    assert.equal(stored.find(item => item.messageId === 'peer-increment').source, 'peer');
    assert.equal(stored.find(item => item.messageId === 'peer-increment').eligibleForReply, true);

    const repeat = await poller.syncChat(groupId, { endTimeSec: 204 });
    assert.equal(repeat.ok, true);
    assert.equal(repeat.meta.insertedCount, 0);
    assert.equal(store.listMessages(groupId).length, 5);
    assert.equal(store.getChat(groupId).checkpointSec, 204);
  } finally { store.close(); }
});

test('system null IDs are allowed only after adapter normalization, while reported sender type is retained', () => {
  const system = systemMessage('system-reported-app', 150_000, { sender: { id: null, type: 'app' } });
  assert.equal(validateMessage(system, groupId).sender.type, 'app');
  for (const sender of [{ id: undefined, type: 'system' }, { id: '', type: 'system' }, { id: null, type: '' }, { id: null }]) {
    assert.throws(() => validateMessage(systemMessage('bad-system', 150_000, { sender }), groupId), /sender\.(id|type) required/);
  }
});

test('non-system messages with missing sender ID/type still fail the whole window without committing system peers or cursor', async () => {
  for (const sender of [{ id: null, type: 'user' }, { id: '', type: 'user' }, { type: 'user' }, { id: 'peer', type: '' }, { id: 'peer' }]) {
    const store = makeStore();
    try {
      const result = await new MessagePoller({ store, now: () => 300_000, adapter: {
        listMessages: async () => page([systemMessage('valid-system', 150_000), groupMessage('invalid-non-system', 160_000, { sender })]),
      } }).syncChat(groupId, { endTimeSec: 200 });
      assert.equal(result.kind, 'protocol');
      assert.equal(result.ok, false);
      assert.deepEqual(store.listMessages(groupId), []);
      assert.equal(store.getChat(groupId).checkpointSec, null);
      assert.equal(store.getChat(groupId).baselineDone, false);
      assert.deepEqual(store.listSyncRuns(groupId), []);
    } finally { store.close(); }
  }
});
