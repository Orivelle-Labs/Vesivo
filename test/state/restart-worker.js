import { StateStore } from '../../src/state/store.js';
import { SendService } from '../../src/messages/send-service.js';
import { binding, grant } from './helpers.js';

// Only the explicit controlled crash fixture path executes; automatic test discovery is inert.
if (process.argv[2] === '--fixture-worker') {
  const now = () => Date.parse('2026-11-21T00:00:00Z');
  const store = new StateStore({ dbPath: process.argv[3], binding, now });
  store.selectChat({ chatId: 'chat-p2p', chatType: 'p2p' }, { historyStartSec: 100 });
  const authorization = grant(store);
  const service = new SendService({ adapter: {}, store, now });
  const operation = service.prepare({ operationId: 'crash-op', chatId: authorization.chatId, text: authorization.text,
    parentMessageId: null, authorization });
  store.beginSend(operation.operationId);
  process.send({ ready: true, uuid: operation.uuid });
  setInterval(() => {}, 1000);
}
