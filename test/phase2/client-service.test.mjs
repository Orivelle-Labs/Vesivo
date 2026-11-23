import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { deferred, failure, fixtureAdapter, isolatedDirectory, ok, syntheticChats, syntheticMessage } from './fixtures.mjs';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../', import.meta.url));
const { ClientService } = await import(pathToFileURL(resolve(productRoot, 'src/client/service.mjs')));
const CHAT = syntheticChats[0].chatId;
const ACTIONS = { read_context: true, search_documents: false, reply: false, create_tasks: false };

async function harness(t, options = {}) {
  const dataDir = isolatedDirectory(t, 'service');
  let clock = 1795400000000;
  const fixture = fixtureAdapter({ now: () => clock, ...options });
  const serviceOptions = { dataDir, cliPath: '/synthetic-managed/lark-cli', adapterFactory: fixture.factory, now: () => clock, ...(options.connectionDriver ? { connectionDriver: options.connectionDriver } : {}) };
  let service = new ClientService(serviceOptions);
  t.after(async () => { await service.shutdown(); });
  const call = (method, params = {}, extras = {}) => service.handle({ requestId: randomUUID(), method, params, ...(!['snapshot', 'data.messages'].includes(method) ? { expectedRevision: service.revision } : {}), ...extras });
  const pass = async (method, params, extras) => { const reply = await call(method, params, extras); assert.equal(reply.ok, true, JSON.stringify(reply)); return reply; };
  const connect = async () => {
    await pass('connection.prepare', { acceptSharedStorage: true });
    await pass('connection.start', { mode: 'restore' });
    if (service.snapshot().connection.identityState === 'awaiting_confirmation') await pass('connection.confirmIdentity');
    assert.equal(service.snapshot().connection.identityState, 'verified');
  };
  const discover = async chatType => {
    let pageToken;
    do { const reply = await pass('chats.discover', { chatType, ...(pageToken ? { pageToken } : {}) }); pageToken = reply.data.page.hasMore ? reply.data.page.nextPageToken : null; } while (pageToken);
  };
  const select = async (chatId = CHAT, overrides = {}) => pass('chats.update', { chatId, selected: true, paused: false, marker: false, actions: ACTIONS, decision: 'allowed', expiresAtMs: clock + 3600000, ...overrides });
  const grant = async (overrides = {}) => {
    await pass('reading.grant', { chatIds: [CHAT], earliestReadSec: Math.floor(clock / 1000) - 60, expiresAtMs: clock + 600000, maxWindowsPerChat: 2, maxMessagesPerWindow: 20, maxRequestsPerWindow: 4, minIntervalMs: 1000, ...overrides });
    return service.snapshot().readGrants[0];
  };
  const ready = async () => { await connect(); await discover('p2p'); await select(); await pass('runtime.pause', { paused: false }); };
  const reopen = async () => { await service.shutdown(); service = new ClientService(serviceOptions); };
  return { get service() { return service; }, dataDir, fixture, call, pass, connect, discover, select, grant, ready, reopen, advance: ms => { clock += ms; }, now: () => clock };
}
const waitFor = async predicate => { for (let i = 0; i < 30; i++) { if (predicate()) return; await new Promise(resolve => setImmediate(resolve)); } assert.fail('Synthetic pending operation did not enter expected state'); };

test('fresh product startup is empty and performs no auth/discovery/read; renderer bypass cannot invoke real writes or generic execution', async t => {
  const h = await harness(t);
  const snapshot = (await h.pass('snapshot')).data;
  assert.equal(snapshot.data.messageCount, 0); assert.equal(snapshot.data.taskCount, 0); assert.equal(snapshot.data.memoryCount, 0);
  assert.equal(snapshot.autonomousEnabled, false); assert.equal(snapshot.writesEnabled, false); assert.equal(snapshot.connection.sendAvailable, false);
  assert.equal(h.fixture.state.identifyCalls, 0); assert.equal(h.fixture.state.statusCalls, 0); assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.fixture.state.discoveries.length, 0);
  for (const method of ['sendText', 'replyText', 'messages.send', 'shell', 'api', 'runtime.sleep']) assert.equal((await h.call(method)).ok, false);
  assert.equal((await h.call('connection.prepare', { acceptSharedStorage: true, argv: ['auth', 'logout'] })).ok, false);
  assert.equal((await h.service.handle({ requestId: randomUUID(), method: 'runtime.pause', params: { paused: false } })).ok, false);
  assert.equal(h.fixture.state.writes, 0);
});

test('mutating requests require current revision and persistent request IDs cannot be repurposed or replay side effects', async t => {
  const h = await harness(t);
  const request = { requestId: randomUUID(), method: 'connection.prepare', params: { acceptSharedStorage: true }, expectedRevision: h.service.revision };
  assert.equal((await h.service.handle(request)).ok, true);
  const revision = h.service.revision;
  assert.equal((await h.service.handle(request)).ok, true); assert.equal(h.service.revision, revision);
  assert.equal((await h.service.handle({ ...request, params: { acceptSharedStorage: false } })).ok, false);
  assert.equal((await h.call('runtime.pause', { paused: false }, { expectedRevision: 0 })).ok, false);
  await h.reopen();
  assert.equal((await h.service.handle(request)).ok, true); assert.equal(h.service.revision, revision);
  assert.equal(h.fixture.state.identifyCalls, 0);
});

test('paginated discovery never reads messages and unsupported observed metadata cannot be overridden by UI fields', async t => {
  const h = await harness(t); await h.connect(); await h.discover('p2p'); await h.discover('group');
  assert.equal(h.fixture.state.reads.length, 0); assert.ok(h.fixture.state.discoveries.length >= 3);
  const chats = h.service.snapshot().chats;
  assert.equal(chats.find(x => x.chatId === CHAT).selectable, true);
  assert.equal(chats.find(x => x.chatId === syntheticChats[1].chatId).selectable, true);
  for (const fixture of syntheticChats.slice(2)) {
    assert.equal(chats.find(x => x.chatId === fixture.chatId).selectable, false);
    assert.equal((await h.call('chats.update', { chatId: fixture.chatId, selected: true, paused: false, marker: false, actions: ACTIONS, decision: 'allowed', expiresAtMs: h.now() + 60000 })).ok, false);
  }
  assert.equal((await h.call('chats.update', { chatId: syntheticChats[2].chatId, selected: true, paused: false, marker: false, actions: ACTIONS, decision: 'allowed', expiresAtMs: null, chatMode: 'p2p', p2pTargetType: 'user' })).ok, false);
  assert.equal((await h.call('reading.grant', { chatIds: [CHAT], earliestReadSec: 1, expiresAtMs: h.now() + 60000, maxWindowsPerChat: 1, maxMessagesPerWindow: 1, maxRequestsPerWindow: 1, minIntervalMs: 1000 })).ok, false);
  assert.equal(h.fixture.state.reads.length, 0);
});

test('baseline stays nonactionable and cumulative windows/minimum interval survive client restart', async t => {
  const h = await harness(t); h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
  await h.ready(); const g = await h.grant();
  await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  const messages = (await h.pass('data.messages', { chatId: CHAT })).data.messages;
  assert.equal(messages.length, 1); assert.equal(messages[0].baseline, true); assert.equal(messages[0].eligibleForReply, false);
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.service.snapshot().readGrants[0].usage[0].windowsUsed, 1);
  h.advance(1000); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  await h.reopen(); assert.equal(h.fixture.state.reads.length, 2);
  assert.equal(h.service.snapshot().connection.identityState, 'unverified');
  await h.connect(); h.advance(1000);
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  const usage = h.service.snapshot().readGrants[0].usage[0];
  assert.equal(usage.windowsUsed, 2); assert.equal(usage.requestsUsed, 2); assert.equal(h.fixture.state.reads.length, 2);
  assert.equal(h.fixture.state.writes, 0);
});

test('failed read consumes its reserved window and never advances a failed cursor or refunds quota', async t => {
  const h = await harness(t, { onRead: async () => failure('auth') });
  await h.ready(); const g = await h.grant({ maxWindowsPerChat: 1 });
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.service.store().getChat(CHAT).checkpointSec, null);
  assert.equal(h.service.snapshot().data.messageCount, 0);
  assert.deepEqual(h.service.snapshot().readGrants[0].usage.map(x => [x.windowsUsed, x.requestsUsed]), [[1, 1]]);
  h.advance(1000); assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 1);
});

test('network retry cannot exceed the durable API request budget', async t => {
  const h = await harness(t, { onRead: async () => failure('network') });
  await h.ready(); const g = await h.grant({ maxWindowsPerChat: 1, maxRequestsPerWindow: 1 });
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 1);
  assert.equal(h.service.snapshot().readGrants[0].usage[0].requestsUsed, 1);
  assert.equal(h.service.store().getChat(CHAT).checkpointSec, null);
});

test('message limit stops an incomplete page window without reading a further page or saving partial context', async t => {
  const h = await harness(t);
  h.fixture.state.records.push(...[1, 2, 3].map(i => syntheticMessage({ id: `om_fixture_limit${i}`, atMs: h.now() - i * 1000 })));
  await h.ready(); const g = await h.grant({ maxMessagesPerWindow: 2 });
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 1); assert.equal(h.fixture.state.reads[0].pageSize, 2);
  assert.equal(h.service.snapshot().data.messageCount, 0); assert.equal(h.service.store().getChat(CHAT).checkpointSec, null);
});

test('revocation cancels an in-flight request and a late successful response cannot commit messages', async t => {
  const pending = deferred(); const h = await harness(t, { onRead: () => pending.promise });
  await h.ready(); const g = await h.grant();
  const reading = h.call('reading.run', { grantId: g.grantId, chatId: CHAT });
  await waitFor(() => h.fixture.state.reads.length === 1);
  await h.pass('reading.revoke', { grantId: g.grantId });
  assert.equal(h.fixture.state.reads[0].signal.aborted, true);
  pending.resolve(ok({ items: [syntheticMessage({ atMs: h.now() - 1000 })], hasMore: false, nextPageToken: null }));
  assert.equal((await reading).ok, false);
  assert.equal(h.service.snapshot().data.messageCount, 0); assert.equal(h.service.store().getChat(CHAT).checkpointSec, null);
  assert.equal(h.service.snapshot().readGrants[0].decision, 'revoked');
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 1);
});

test('expiry during the platform request prevents committing its late response', async t => {
  const pending = deferred(); const h = await harness(t, { onRead: () => pending.promise });
  await h.ready(); const g = await h.grant({ expiresAtMs: h.now() + 1000 });
  const reading = h.call('reading.run', { grantId: g.grantId, chatId: CHAT });
  await waitFor(() => h.fixture.state.reads.length === 1); h.advance(1000);
  pending.resolve(ok({ items: [syntheticMessage({ atMs: h.now() - 2000 })], hasMore: false, nextPageToken: null }));
  assert.equal((await reading).ok, false); assert.equal(h.service.snapshot().data.messageCount, 0);
  assert.equal(h.service.store().getChat(CHAT).checkpointSec, null); assert.equal(h.service.snapshot().readGrants[0].decision, 'expired');
});

test('changed stable account binding revokes the old scope before reading and new account inherits no selections/grants/cursor', async t => {
  const h = await harness(t); await h.ready(); const old = await h.grant(); const oldAlias = h.service.snapshot().connection.accountAlias;
  h.fixture.state.identity.tenantId = 'tenant_fixture_changed';
  assert.equal((await h.call('reading.run', { grantId: old.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.service.snapshot().connection.identityState, 'mismatch');
  assert.equal(h.service.snapshot().readGrants[0].decision, 'revoked');
  await h.connect(); const current = h.service.snapshot();
  assert.notEqual(current.connection.accountAlias, oldAlias); assert.deepEqual(current.chats, []); assert.deepEqual(current.readGrants, []); assert.equal(current.data.messageCount, 0);
});

test('fresh identity scope loss stops the window before message API and discovery does not rely on stale capability metadata', async t => {
  const h = await harness(t); await h.ready(); const g = await h.grant();
  h.fixture.state.scopes = h.fixture.state.scopes.filter(x => x !== 'im:message.p2p_msg:get_as_user');
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  assert.equal(h.fixture.state.reads.length, 0);
  assert.equal(h.service.snapshot().connection.scopeGranted.includes('im:message.p2p_msg:get_as_user'), false);
  h.fixture.state.scopes = h.fixture.state.scopes.filter(x => x !== 'im:chat:read');
  const discoveredBefore = h.fixture.state.discoveries.length;
  assert.equal((await h.call('chats.discover', { chatType: 'group' })).ok, false);
  assert.equal(h.fixture.state.discoveries.length, discoveredBefore);
});

test('a narrowed grant clamps the next range and does not relabel established baseline or reset original cursor', async t => {
  const h = await harness(t); h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
  await h.ready(); const first = await h.grant(); await h.pass('reading.run', { grantId: first.grantId, chatId: CHAT });
  const original = h.service.store().getChat(CHAT); h.advance(60000);
  const earliestReadSec = Math.floor(h.now() / 1000) - 5;
  const narrowed = await h.grant({ earliestReadSec }); await h.pass('reading.run', { grantId: narrowed.grantId, chatId: CHAT });
  assert.ok(h.fixture.state.reads.at(-1).startTimeSec >= earliestReadSec);
  assert.equal(h.service.store().getChat(CHAT).historyStartSec, original.historyStartSec);
  const messages = (await h.pass('data.messages', { chatId: CHAT })).data.messages;
  assert.equal(messages[0].baseline, true); assert.equal(messages[0].eligibleForReply, false);
});

test('body deletion scrubs text and raw receipts while retaining UUID/unknown IDs, dedup and cursor across restart', async t => {
  const body = 'BODY_FIXTURE_DELETE_ALL_COPIES_739204';
  const h = await harness(t); h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000, text: body }));
  await h.ready(); const g = await h.grant(); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  const s = h.service.store(); const beforeChat = s.getChat(CHAT);
  const operation = s.prepareOperation({ operationId: 'synthetic-unknown', chatId: CHAT, text: body, parentMessageId: null, authorization: { approvalId: 'synthetic-approval', text: body, accountKey: s.accountKey } });
  s.beginSend(operation.operationId); s.finishSend(operation.operationId, { status: 'unknown', platformMessageId: 'om_fixture_unknown_receipt', result: { data: { text: body } } });
  await h.pass('data.deleteBodies');
  const messages = (await h.pass('data.messages', { chatId: CHAT })).data.messages;
  assert.equal(messages.length, 1); assert.equal(messages[0].text, undefined); assert.equal(messages[0].bodyDeleted, true);
  const retained = s.getOperation(operation.operationId);
  assert.equal(retained.text, undefined); assert.equal(retained.authorization.text, undefined); assert.equal(retained.lastResult, null);
  assert.equal(retained.uuid, operation.uuid); assert.equal(retained.status, 'unknown'); assert.equal(retained.platformMessageId, 'om_fixture_unknown_receipt');
  assert.deepEqual(s.getChat(CHAT), beforeChat); assert.equal(h.service.snapshot().data.bodyCount, 0); assert.equal(h.service.snapshot().data.unknownCount, 1);
  const accountDir = join(h.dataDir, 'accounts', s.accountKey);
  for (const name of readdirSync(accountDir)) if (/sqlite(?:-wal|-shm)?$/.test(name)) assert.equal(readFileSync(join(accountDir, name)).includes(Buffer.from(body)), false);
  await h.reopen(); await h.connect(); h.advance(1000);
  await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  const after = (await h.pass('data.messages', { chatId: CHAT })).data.messages;
  assert.equal(after.length, 1); assert.equal(after[0].text, undefined); assert.equal(h.service.store().getOperation(operation.operationId).uuid, operation.uuid);
  assert.equal(h.fixture.state.writes, 0);
});

test('sleep and wake make no new requests and preserve grant balances and owner pause state', async t => {
  const h = await harness(t); await h.ready(); const g = await h.grant();
  const calls = h.fixture.state.identifyCalls; const before = structuredClone(h.service.snapshot().readGrants[0].usage);
  await h.service.sleep(); assert.equal(h.service.snapshot().runtime.sleeping, true);
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  h.advance(1000); await h.service.wake();
  assert.equal(h.service.snapshot().runtime.sleeping, false); assert.equal(h.service.snapshot().runtime.paused, false);
  assert.deepEqual(h.service.snapshot().readGrants[0].usage, before); assert.equal(h.fixture.state.identifyCalls, calls); assert.equal(h.fixture.state.reads.length, 0);
});

test('cancelled login ignores late completion and repeated completion clicks do not start another poller', async t => {
  const completion = deferred(); let polls = 0;
  const connectionDriver = {
    async beginLogin() { return { ok: true, type: 'pending', deviceCode: 'synthetic-device-code', url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=SYNTHETIC', expiresIn: 600 }; },
    async completeLogin() { polls++; return completion.promise; },
    async createConfiguration() { assert.fail('Synthetic existing config should be reused'); },
  };
  const h = await harness(t, { connectionDriver });
  await h.pass('connection.prepare', { acceptSharedStorage: true });
  writeFileSync(join(h.dataDir, 'lark-config/config.json'), '{}\n', { mode: 0o600 });
  await h.pass('connection.start', { mode: 'create' }); await h.service.settle();
  assert.equal(h.service.snapshot().connection.oauthState, 'waiting_browser');
  const request = { requestId: randomUUID(), method: 'connection.complete', params: {}, expectedRevision: h.service.revision };
  assert.equal((await h.service.handle(request)).ok, true);
  assert.equal((await h.service.handle(request)).ok, true); assert.equal(polls, 1);
  await h.pass('connection.cancel');
  completion.resolve({ ok: true, type: 'complete', userOpenId: 'ou_fixture_owner', displayName: '不应应用的迟到结果', granted: [], missing: [], refreshIssued: true });
  await h.service.settle();
  const state = h.service.snapshot().connection;
  assert.equal(state.oauthState, 'cancelled'); assert.equal(state.identityState, 'unverified'); assert.equal(state.displayName, null); assert.equal(state.canOpenBrowser, false);
  assert.equal(h.fixture.state.identifyCalls, 0);
});

test('restart clears ephemeral device confirmation and retries only the same persisted creation attempt', async t => {
  let creations = 0; const attempts = [];
  const connectionDriver = {
    async createConfiguration({ onRemoteCreated, recoverOnly, attemptId }) { attempts.push({ recoverOnly, attemptId }); if (!recoverOnly) creations++; onRemoteCreated(); return { exitCode: 5, stdout: '', stderr: 'synthetic storage failure' }; },
    async beginLogin() { assert.fail('Failed local save must not proceed to OAuth'); },
  };
  const h = await harness(t, { connectionDriver });
  await h.pass('connection.prepare', { acceptSharedStorage: true });
  await h.pass('connection.start', { mode: 'create' }); await h.service.settle();
  assert.equal(h.service.snapshot().connection.configState, 'recovery_required');
  const persistedAttempt = h.service.snapshot().connection.attemptId;
  await h.reopen();
  assert.equal(h.service.snapshot().connection.canOpenBrowser, false); assert.equal(creations, 1);
  await h.pass('connection.start', { mode: 'create' }); await h.service.settle(); assert.equal(creations, 1);
  assert.deepEqual(attempts, [{ recoverOnly: false, attemptId: persistedAttempt }, { recoverOnly: true, attemptId: persistedAttempt }]);
  assert.equal(h.service.snapshot().connection.configState, 'recovery_required');
  assert.equal(h.fixture.state.identifyCalls, 0); assert.equal(h.fixture.state.reads.length, 0);
});
