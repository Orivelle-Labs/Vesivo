import { setTimeout as wait } from 'node:timers/promises';
import { validateMessage } from '../state/store.js';

const failure = (kind, message, extra = {}) => ({ ok: false, kind, message, ...extra });
const stopped = () => failure('process', 'Polling stopped', { stopped: true });

/** Bounded user-identity polling. It does not treat initial context as work to reply to. */
export class MessagePoller {
  constructor({ adapter, store, overlapSec = 2, pageSize = 50, maxPages = 100, maxRetries = 3,
    baseBackoffMs = 500, maxBackoffMs = 30000, now = Date.now,
    sleep = (ms, signal) => wait(ms, undefined, { signal }) }) {
    if (!Number.isSafeInteger(overlapSec) || overlapSec < 1 || !Number.isSafeInteger(pageSize) || pageSize < 1 || pageSize > 50 ||
      !Number.isSafeInteger(maxPages) || maxPages < 1 || !Number.isSafeInteger(maxRetries) || maxRetries < 0 ||
      !(baseBackoffMs > 0) || maxBackoffMs < baseBackoffMs) throw new TypeError('Invalid bounded polling options');
    Object.assign(this, { adapter, store, overlapSec, pageSize, maxPages, maxRetries, baseBackoffMs, maxBackoffMs, now, sleep });
    this.activeChats = new Set();
  }

  async syncChat(chatId, { endTimeSec = Math.floor(this.now() / 1000), signal } = {}) {
    const chat = this.store.getChat(chatId);
    if (!chat) return failure('validation', 'Chat has not been explicitly selected');
    if (this.activeChats.has(chatId)) return failure('validation', 'A sync for this chat is already active');
    if (!Number.isSafeInteger(endTimeSec) || endTimeSec < (chat.checkpointSec ?? chat.historyStartSec) || endTimeSec > Math.floor(this.now() / 1000)) {
      return failure('validation', 'Invalid or future polling boundary');
    }
    this.activeChats.add(chatId);
    try { return await this.#sync(chat, endTimeSec, signal); }
    finally { this.activeChats.delete(chatId); }
  }

  async #sync(chat, endTimeSec, signal) {
    const baseline = !chat.baselineDone;
    // Never expand the user's approved earliest read boundary, even by one second.
    // Endpoint inclusion is unverified; strict boundaries are simulated. Later
    // windows overlap only inside the approved range to recover prior cutoffs.
    const startTimeSec = baseline ? chat.historyStartSec : Math.max(chat.historyStartSec, chat.checkpointSec - this.overlapSec);
    const summary = { baseline, startTimeSec, endTimeSec, requestCount: 0, pageCount: 0, retryCount: 0,
      duplicateCount: 0, insertedCount: 0, observedLatencyMs: [], startedAtMs: this.now(), completedAtMs: null };
    const seenTokens = new Set();
    const byId = new Map();
    let pageToken;
    try {
      for (let pageIndex = 0; pageIndex < this.maxPages; pageIndex++) {
        if (signal?.aborted) return { ...stopped(), meta: summary };
        let result;
        for (let attempt = 0; attempt <= this.maxRetries; attempt++) {
          if (signal?.aborted) return { ...stopped(), meta: summary };
          summary.requestCount++;
          try {
            result = await this.adapter.listMessages({ chatId: chat.chatId, startTimeSec, endTimeSec, pageSize: this.pageSize, pageToken, signal });
          } catch { result = failure('process', 'Read adapter threw an exception'); }
          if (signal?.aborted) return { ...stopped(), meta: summary };
          if (result.ok || !['rate_limit', 'network'].includes(result.kind) || attempt === this.maxRetries) break;
          const suggested = Number.isFinite(result.retryAfterMs) ? result.retryAfterMs : 0;
          // Never retry earlier than the platform's advertised Retry-After. A larger
          // delay than this bounded run permits stops the window for a later run.
          if (suggested > this.maxBackoffMs) break;
          const backoffMs = Math.min(this.maxBackoffMs, Math.max(suggested, this.baseBackoffMs * 2 ** attempt));
          summary.retryCount++;
          await this.sleep(backoffMs, signal);
        }
        if (!result?.ok) return { ...(result ?? failure('protocol', 'Read adapter returned no result')), meta: summary };
        if (result.identity !== 'user') return { ...failure('protocol', 'Read adapter did not confirm user identity'), meta: summary };
        const page = result.data;
        if (!Array.isArray(page?.items) || typeof page.hasMore !== 'boolean') return { ...failure('protocol', 'Invalid message page'), meta: summary };
        summary.pageCount++;
        for (const item of page.items) {
          validateMessage(item, chat.chatId);
          // Defend the fixed read window even if the platform returns a newly created item.
          if (item.createTimeMs < chat.historyStartSec * 1000 || item.createTimeMs > endTimeSec * 1000) continue;
          if (byId.has(item.messageId)) summary.duplicateCount++;
          else byId.set(item.messageId, item);
        }
        if (!page.hasMore) {
          if (signal?.aborted) return { ...stopped(), meta: summary };
          const before = new Set(this.store.listMessages(chat.chatId).map(message => message.messageId));
          const messages = [...byId.values()].sort((a, b) => a.createTimeMs - b.createTimeMs || a.messageId.localeCompare(b.messageId));
          summary.completedAtMs = this.now();
          for (const message of messages) {
            if (before.has(message.messageId)) summary.duplicateCount++;
            else if (!baseline) summary.observedLatencyMs.push(Math.max(0, summary.completedAtMs - message.createTimeMs));
          }
          summary.insertedCount = messages.filter(message => !before.has(message.messageId)).length;
          const insertedMessageIds = this.store.commitWindow({ chatId: chat.chatId, messages, endTimeSec, baseline, summary });
          return { ok: true, kind: 'success', identity: 'user', data: { chatId: chat.chatId, baseline, insertedMessageIds, checkpointSec: endTimeSec }, meta: summary };
        }
        if (typeof page.nextPageToken !== 'string' || !page.nextPageToken || seenTokens.has(page.nextPageToken)) {
          return { ...failure('protocol', 'Missing or repeating pagination token; progress not committed'), meta: summary };
        }
        seenTokens.add(page.nextPageToken);
        pageToken = page.nextPageToken;
      }
      return { ...failure('protocol', 'Pagination limit reached; progress not committed'), meta: summary };
    } catch (error) {
      if (signal?.aborted || error.name === 'AbortError') return { ...stopped(), meta: summary };
      return { ...failure('protocol', 'Invalid message data or failed atomic state commit'), meta: summary };
    }
  }

  async run({ chatIds, intervalMs = 5000, maxCycles = 1, signal }) {
    if (!Array.isArray(chatIds) || !chatIds.length || new Set(chatIds).size !== chatIds.length || !Number.isFinite(intervalMs) || intervalMs < 1000 ||
      !Number.isSafeInteger(maxCycles) || maxCycles < 1) throw new TypeError('Explicit chats, interval >=1000ms and finite cycle limit required');
    const results = [];
    for (let cycle = 0; cycle < maxCycles; cycle++) {
      if (signal?.aborted) break;
      const endTimeSec = Math.floor(this.now() / 1000);
      for (const chatId of chatIds) {
        const result = await this.syncChat(chatId, { endTimeSec, signal });
        results.push(result);
        if (!result.ok) return { ok: false, kind: result.kind, message: 'Polling stopped after an unsuccessful window', data: { results } };
      }
      if (cycle + 1 < maxCycles) {
        try { await this.sleep(intervalMs, signal); }
        catch (error) { if (error.name !== 'AbortError' && !signal?.aborted) throw error; break; }
      }
    }
    return { ok: true, kind: 'success', identity: 'user', data: { results, stopped: Boolean(signal?.aborted), intervalMs, chatCount: chatIds.length } };
  }
}
