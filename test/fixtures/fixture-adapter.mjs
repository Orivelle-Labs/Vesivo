/** Deterministic offline substitute. Its records are never real Feishu evidence. */
export const fixtureBinding = Object.freeze({
  platform: 'feishu', tenantId: 'fixture-tenant', appId: 'fixture-app',
  userOpenId: 'fixture-self', configInstance: 'fixture-config',
});

export function fixtureMessage(id, timeMs, overrides = {}) {
  return {
    messageId: id, chatId: 'fixture-chat-p2p',
    sender: { id: 'fixture-peer', type: 'user' }, createTimeMs: timeMs,
    msgType: 'text', text: `Fixture ${id}`, ...overrides,
  };
}

export function fixtureError(kind, options = {}) {
  return { ok: false, kind, message: `Simulated ${kind}`, ...options };
}

const success = data => ({ ok: true, kind: 'success', identity: 'user', data });

/**
 * Contract-compatible adapter; each method appends a structured call to `calls`.
 * `queue(method, resultOrFunction)` injects one result, thrown exception, or hook.
 * Hook receives (params, adapter) and returns a Result. `onListPage` may insert
 * messages while pagination is active; a snapshot keeps the page stable.
 * Range semantics are deliberately strict seconds (start < created < end),
 * exercising callers' overlap/boundary handling. No network or OS credential IO.
 */
export class FixtureAdapter {
  constructor({ binding = fixtureBinding, messages = [], chats, onListPage } = {}) {
    this.binding = { ...binding };
    this.messages = messages.map(m => structuredClone(m));
    this.chats = chats ?? [
      { chatId: 'fixture-chat-p2p', chatType: 'p2p', name: 'Fixture private chat' },
      { chatId: 'fixture-chat-group', chatType: 'group', name: 'Fixture group' },
    ];
    this.calls = [];
    this.queued = new Map();
    this.snapshots = new Map();
    this.nextSnapshot = 1;
    this.nextMessage = 1;
    this.uuidMessages = new Map();
    this.onListPage = onListPage;
  }

  queue(method, resultOrFunction) {
    const items = this.queued.get(method) ?? [];
    items.push(resultOrFunction);
    this.queued.set(method, items);
    return this;
  }

  async invoke(method, params, fallback) {
    this.calls.push({ method, params: structuredClone(params ?? {}) });
    const scripted = this.queued.get(method);
    if (scripted?.length) {
      const next = scripted.shift();
      if (next instanceof Error) throw next;
      return typeof next === 'function' ? await next(params, this) : structuredClone(next);
    }
    return fallback();
  }

  identify() { return this.invoke('identify', {}, () => success({ ...this.binding })); }
  authStatus() { return this.invoke('authStatus', {}, () => success({ authorized: true, hasRefreshToken: false })); }

  page(items, { pageSize = 50, pageToken }, namespace) {
    if (!Number.isInteger(pageSize) || pageSize < 1) return fixtureError('validation');
    let key; let offset;
    if (pageToken) {
      const match = /^(snapshot-\d+):(\d+)$/.exec(pageToken);
      if (!match || !this.snapshots.has(match[1])) return fixtureError('validation');
      [key, offset] = [match[1], Number(match[2])];
      if (this.snapshots.get(key).namespace !== namespace) return fixtureError('validation');
    } else {
      key = `snapshot-${this.nextSnapshot++}`;
      offset = 0;
      this.snapshots.set(key, { namespace, items: structuredClone(items) });
    }
    const snapshot = this.snapshots.get(key).items;
    const selected = snapshot.slice(offset, offset + pageSize);
    const hasMore = offset + pageSize < snapshot.length;
    return success({ items: structuredClone(selected), hasMore, nextPageToken: hasMore ? `${key}:${offset + pageSize}` : null });
  }

  listChats(params) {
    return this.invoke('listChats', params, () => {
      if (!['p2p', 'group'].includes(params.chatType)) return fixtureError('validation');
      return this.page(this.chats.filter(c => c.chatType === params.chatType), params, `chats:${params.chatType}`);
    });
  }

  listMessages(params) {
    return this.invoke('listMessages', params, () => {
      const { chatId, startTimeSec, endTimeSec } = params;
      if (!Number.isInteger(startTimeSec) || !Number.isInteger(endTimeSec) || startTimeSec >= endTimeSec) {
        return fixtureError('validation');
      }
      const filtered = this.messages.filter(m => m.chatId === chatId && m.createTimeMs > startTimeSec * 1000 && m.createTimeMs < endTimeSec * 1000)
        .sort((a, b) => a.createTimeMs - b.createTimeMs || a.messageId.localeCompare(b.messageId));
      const result = this.page(filtered, params, `messages:${chatId}:${startTimeSec}:${endTimeSec}`);
      this.onListPage?.(params, this, result);
      return result;
    });
  }

  getMessage(params) {
    return this.invoke('getMessage', params, () => {
      const message = this.messages.find(m => m.messageId === params.messageId);
      return message ? success({ message: structuredClone(message) }) : fixtureError('business', { code: 'FIXTURE_NOT_FOUND' });
    });
  }

  sendText(params) { return this.invoke('sendText', params, () => this.write(params)); }
  replyText(params) {
    return this.invoke('replyText', params, () => {
      const original = this.messages.find(m => m.messageId === params.messageId);
      if (!original) return fixtureError('business', { code: 'FIXTURE_NOT_FOUND' });
      return this.write({ ...params, chatId: original.chatId, parentId: original.messageId });
    });
  }

  write(params) {
    if (params.dryRun) return success({ dryRun: true, request: structuredClone(params) });
    if (!params.uuid || !params.chatId || typeof params.text !== 'string') return fixtureError('validation');
    if (this.uuidMessages.has(params.uuid)) return success({ message: structuredClone(this.uuidMessages.get(params.uuid)) });
    const message = fixtureMessage(`fixture-sent-${this.nextMessage++}`, Date.now(), {
      chatId: params.chatId, sender: { id: this.binding.userOpenId, type: 'user' }, text: params.text,
      ...(params.parentId ? { parentId: params.parentId, rootId: params.parentId } : {}),
    });
    this.messages.push(message);
    this.uuidMessages.set(params.uuid, message);
    return success({ message: structuredClone(message) });
  }
}
