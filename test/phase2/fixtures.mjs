/** Synthetic offline fixtures. Never import this module from the production client/worker. */
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

export const syntheticScopes = Object.freeze(['im:chat:read', 'im:message', 'im:message.p2p_msg:get_as_user', 'im:message.group_msg:get_as_user', 'offline_access']);
export const syntheticChats = Object.freeze([
  { chatId: 'oc_fixture_person', chatType: 'p2p', chatMode: 'p2p', name: '合成联系人', p2pTargetType: 'user', p2pTargetId: 'ou_fixture_peer' },
  { chatId: 'oc_fixture_group', chatType: 'group', chatMode: 'group', name: '合成普通群' },
  { chatId: 'oc_fixture_bot', chatType: 'p2p', chatMode: 'p2p', name: '合成机器人', p2pTargetType: 'app', p2pTargetId: 'cli_fixture_bot' },
  { chatId: 'oc_fixture_topic', chatType: 'group', chatMode: 'topic', name: '合成话题群' },
  { chatId: 'oc_fixture_unknown', chatType: 'p2p', chatMode: 'p2p', name: '合成未知目标' },
]);
export const ok = data => ({ ok: true, kind: 'success', identity: 'user', data });
export const failure = (kind, extra = {}) => ({ ok: false, kind, message: `Synthetic ${kind} failure`, ...extra });
export function syntheticMessage({ id = 'om_fixture_baseline', chatId = syntheticChats[0].chatId, atMs, text = '仅供隔离离线验收的合成正文', senderId = 'ou_fixture_peer', msgType = 'text' } = {}) {
  return { messageId: id, chatId, createTimeMs: atMs, msgType, sender: { id: senderId, type: 'user' }, text };
}
export function deferred() {
  let resolvePromise, rejectPromise;
  const promise = new Promise((resolve, reject) => { resolvePromise = resolve; rejectPromise = reject; });
  return { promise, resolve: resolvePromise, reject: rejectPromise };
}
export function isolatedDirectory(t, label = 'client') {
  const parent = resolve('.local', 'phase2-test');
  mkdirSync(parent, { recursive: true, mode: 0o700 });
  const path = mkdtempSync(resolve(parent, `${label}-`));
  t.after(() => rmSync(path, { recursive: true, force: true }));
  return path;
}

export function fixtureAdapter({ now = Date.now, records = [], scopes = [...syntheticScopes], identity = {}, onRead, pageSize = 2 } = {}) {
  const state = {
    identity: { tokenType:'DPoP', dpopKeyStatus:'available', dpopKeyProvider:'software-file', dpopKeySecurityLevel:'L3', platform: 'feishu', tenantId: 'tenant_fixture', appId: 'cli_fixture', userOpenId: 'ou_fixture_owner', ...identity },
    scopes: [...scopes], records: [...records], reads: [], discoveries: [], statusCalls: 0, identifyCalls: 0, writes: 0, identifyFailure: null,
  };
  const factory = ({ configInstance }) => ({
    async authStatus({ signal } = {}) {
      state.statusCalls++;
      if (signal?.aborted) return failure('process', { stopped: true });
      return ok({ ...state.identity, brand: 'feishu', status: 'ready', scopes: state.scopes, configInstance, expiresAt: new Date(now() + 3600000).toISOString(), refreshExpiresAt: new Date(now() + 86400000).toISOString(), refreshTokenPresent: true });
    },
    async identify({ signal } = {}) {
      state.identifyCalls++;
      if (signal?.aborted) return failure('process', { stopped: true });
      if (state.identifyFailure) return state.identifyFailure;
      return ok({ ...state.identity, brand: 'feishu', scopes: state.scopes, configInstance, refreshTokenPresent: true, refreshExpiresAt: new Date(now() + 86400000).toISOString() });
    },
    async listChats({ chatType, pageToken, pageSize: requested = pageSize, signal } = {}) {
      state.discoveries.push({ chatType, pageToken });
      if (signal?.aborted) return failure('process', { stopped: true });
      const chats = syntheticChats.filter(x => chatType === 'all' || x.chatType === chatType);
      const start = pageToken ? Number(pageToken.slice('fixture-'.length)) : 0;
      const size = Math.min(pageSize, requested);
      const next = start + size;
      return ok({ items: structuredClone(chats.slice(start, next)), hasMore: next < chats.length, nextPageToken: next < chats.length ? `fixture-${next}` : null });
    },
    async listMessages(params = {}) {
      state.reads.push({ ...params });
      if (params.signal?.aborted) return failure('process', { stopped: true });
      if (onRead) return onRead(params, state);
      const records = state.records.filter(x => x.chatId === params.chatId && x.createTimeMs >= params.startTimeSec * 1000 && x.createTimeMs <= params.endTimeSec * 1000);
      const start = params.pageToken ? Number(params.pageToken.slice('fixture-'.length)) : 0;
      const size = Math.min(pageSize, params.pageSize ?? pageSize);
      const next = start + size;
      return ok({ items: structuredClone(records.slice(start, next)), hasMore: next < records.length, nextPageToken: next < records.length ? `fixture-${next}` : null });
    },
    async sendText() { state.writes++; throw new Error('Real writes are forbidden in phase-two fixture'); },
    async replyText() { state.writes++; throw new Error('Real writes are forbidden in phase-two fixture'); },
  });
  return { state, factory };
}
