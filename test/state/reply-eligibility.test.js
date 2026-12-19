import test from 'node:test';
import assert from 'node:assert/strict';
import { StateStore } from '../../src/state/store.js';
import { SendService } from '../../src/messages/send-service.js';
import { binding, grant, message, success } from './helpers.js';

const now = () => Date.parse('2026-11-23T00:00:00Z');
const selfMessage = (messageId, text) => message(messageId, 201_000, { text, sender: { id: binding.userOpenId, type: 'user' } });

function setup(adapter) {
  const store = new StateStore({ dbPath: ':memory:', binding, now });
  store.selectChat({ chatId: 'chat-p2p', chatType: 'p2p' }, { historyStartSec: 100 });
  store.commitWindow({ chatId: 'chat-p2p', messages: [message('baseline-peer', 150_000)], endTimeSec: 200, baseline: true, summary: {} });
  const service = new SendService({ store, adapter, now });
  const authorization = grant(store);
  service.prepare({ operationId: 'fixture-reply-eligibility-op', chatId: authorization.chatId, text: authorization.text, parentMessageId: null, authorization });
  return { store, service, authorization };
}

test('reply candidates exclude baseline, known agent echo, unattributed self and system, while a peer with identical text and another ID remains eligible', async () => {
  let sent;
  const { store, service, authorization } = setup({
    sendText: async ({ text }) => { sent = selfMessage('om_fixtureKnownEcho', text); return success({ message: sent }); },
    getMessage: async () => success({ message: sent }),
  });
  try {
    assert.equal((await service.dispatch('fixture-reply-eligibility-op')).data.status, 'accepted');
    const peer = message('peer-same-text-different-id', 201_100, { text: authorization.text });
    const own = selfMessage('unattributed-self-id', authorization.text);
    const system = message('system-event', 201_200, { msgType: 'system', text: undefined, sender: { id: null, type: 'system' } });
    store.commitWindow({ chatId: 'chat-p2p', messages: [sent, peer, own, system], endTimeSec: 202, baseline: false, summary: {} });

    let returned = new Map(store.listMessages('chat-p2p').map(item => [item.messageId, item]));
    assert.equal(returned.get('baseline-peer').source, 'peer');
    assert.equal(returned.get('baseline-peer').eligibleForReply, false);
    assert.equal(returned.get(sent.messageId).source, 'agent_echo');
    assert.equal(returned.get(sent.messageId).eligibleForReply, false);
    assert.equal(returned.get(own.messageId).source, 'self_unattributed');
    assert.equal(returned.get(own.messageId).eligibleForReply, false);
    assert.equal(returned.get(system.messageId).source, 'system');
    assert.equal(returned.get(system.messageId).eligibleForReply, false);
    assert.equal(returned.get(peer.messageId).source, 'peer');
    assert.equal(returned.get(peer.messageId).eligibleForReply, true);

    assert.equal((await service.reconcile('fixture-reply-eligibility-op')).data.status, 'verified');
    returned = new Map(store.listMessages('chat-p2p').map(item => [item.messageId, item]));
    assert.equal(returned.get(sent.messageId).eligibleForReply, false);
    assert.equal(returned.get(peer.messageId).eligibleForReply, true);
    // Existing databases need no migration: raw first-seen flags are preserved.
    assert.equal(store.db.prepare('SELECT eligible_for_reply FROM messages WHERE message_id=?').get(sent.messageId).eligible_for_reply, 1);
  } finally { store.close(); }
});

for (const hasPartialReceipt of [false, true]) {
  test(`late ${hasPartialReceipt ? 'known-receipt' : 'owner-associated'} reconciliation dynamically keeps a previously stored self message out of reply candidates`, async () => {
    const receiptId = 'om_fixtureLateReceipt';
    let sent;
    const { store, service, authorization } = setup({
      sendText: async ({ text }) => {
        sent = selfMessage(receiptId, text);
        return { ok: false, kind: hasPartialReceipt ? 'protocol' : 'network', message: 'Synthetic unknown outcome', resultUnknown: true,
          ...(hasPartialReceipt ? { platformMessageId: receiptId } : {}) };
      },
      getMessage: async () => success({ message: sent }),
    });
    try {
      assert.equal((await service.dispatch('fixture-reply-eligibility-op')).data.status, 'unknown');
      store.commitWindow({ chatId: 'chat-p2p', messages: [sent], endTimeSec: 202, baseline: false, summary: {} });
      const before = store.listMessages('chat-p2p').find(item => item.messageId === receiptId);
      assert.equal(before.source, 'self_unattributed');
      assert.equal(before.eligibleForReply, false);
      assert.equal(before.text, authorization.text);

      const options = hasPartialReceipt ? {} : { candidateMessageId: receiptId, candidateApprovedByUser: true };
      assert.equal((await service.reconcile('fixture-reply-eligibility-op', options)).data.status, 'verified');
      const after = store.listMessages('chat-p2p').find(item => item.messageId === receiptId);
      assert.equal(after.source, 'agent_echo');
      assert.equal(after.eligibleForReply, false);
      assert.equal(after.firstSeenMs, before.firstSeenMs);
      assert.equal(after.baseline, false);
      assert.equal(store.db.prepare('SELECT eligible_for_reply FROM messages WHERE message_id=?').get(receiptId).eligible_for_reply, 1);
      assert.equal(store.getChat('chat-p2p').checkpointSec, 202);
    } finally { store.close(); }
  });
}
