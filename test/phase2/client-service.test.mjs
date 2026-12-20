import { legacyGrant } from './legacy-defaults.mjs';
import { syntheticRuntimeEnvironment } from '../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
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
  const serviceOptions = { dataDir, modelMetadata:options.modelMetadata,modelClient:options.modelClient, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic-managed/lark-cli', adapterFactory: fixture.factory, now: () => clock, connectionDriver: { async requireDpop(){return {ok:true};}, ...(options.connectionDriver??{}) } };
  let service = new ClientService(serviceOptions);
  t.after(async () => { await service.shutdown(); });
  const call = (method, params = {}, extras = {}) => service.handle({ requestId: randomUUID(), method, params, ...(!['snapshot', 'data.messages'].includes(method) ? { expectedRevision: service.revision } : {}), ...extras });
  const pass = async (method, params, extras) => { const reply = await call(method, params, extras); assert.equal(reply.ok, true, JSON.stringify(reply)); return reply; };
  const connect = async () => {
    await pass('connection.prepare', { acceptIndependentStorage: true });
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
  const startup = async () => {
    const result = await service.handle({ requestId: randomUUID(), method: 'runtime.startup', params: {} }, { internal: true });
    assert.equal(result.ok, true, JSON.stringify(result.error));
    return result.data;
  };
  const saveConfig = () => writeFileSync(join(service.configDir, 'config.json'),
    JSON.stringify({ apps: [{ name: 'vesivo', appId: 'cli_fixture', dpopMode: 'required' }] }), { mode: 0o600 });
  return { get service() { return service; }, dataDir, fixture, call, pass, connect, discover, select, grant, ready, reopen, startup, saveConfig, advance: ms => { clock += ms; }, now: () => clock };
}
const waitFor = async predicate => { for (let i = 0; i < 30; i++) { if (predicate()) return; await new Promise(resolve => setImmediate(resolve)); } assert.fail('Synthetic pending operation did not enter expected state'); };

test('fresh product startup is empty and performs no auth/discovery/read; renderer bypass cannot invoke real writes or generic execution', async t => {
  const h = await harness(t);
  assert.equal((await h.call('runtime.startup')).ok, false);
  await h.startup();
  const snapshot = (await h.pass('snapshot')).data;
  assert.equal(snapshot.data.messageCount, 0); assert.equal(snapshot.data.taskCount, 0); assert.equal(snapshot.data.memoryCount, 0);
  assert.equal(snapshot.autonomousEnabled, false); assert.equal(snapshot.writesEnabled, false); assert.equal(snapshot.connection.sendAvailable, false);
  assert.equal(h.fixture.state.identifyCalls, 0); assert.equal(h.fixture.state.statusCalls, 0); assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.fixture.state.discoveries.length, 0);
  for (const method of ['sendText', 'replyText', 'messages.send', 'shell', 'api', 'runtime.sleep']) assert.equal((await h.call(method)).ok, false);
  assert.equal((await h.call('connection.prepare', { acceptIndependentStorage: true, argv: ['auth', 'logout'] })).ok, false);
  assert.equal((await h.service.handle({ requestId: randomUUID(), method: 'runtime.pause', params: { paused: false } })).ok, false);
  assert.equal(h.fixture.state.writes, 0);
});

test('mutating requests require current revision and persistent request IDs cannot be repurposed or replay side effects', async t => {
  const h = await harness(t);
  const request = { requestId: randomUUID(), method: 'connection.prepare', params: { acceptIndependentStorage: true }, expectedRevision: h.service.revision };
  assert.equal((await h.service.handle(request)).ok, true);
  const revision = h.service.revision;
  assert.equal((await h.service.handle(request)).ok, true); assert.equal(h.service.revision, revision);
  assert.equal((await h.service.handle({ ...request, params: { acceptIndependentStorage: false } })).ok, false);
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

test('discovery includes people and ordinary groups by default, keeping explicit exclusions private to their account', async t => {
  const h = await harness(t);
  await h.connect(); await h.discover('p2p'); await h.discover('group');
  const included = () => h.service.chats().filter(c => c.selected).map(c => c.chatId).sort();
  const group = syntheticChats[1].chatId;
  assert.deepEqual(included(), [CHAT, group].sort());
  assert.equal(h.service.permission(CHAT), null);
  assert.equal(h.service.chats().some(chat => chat.actions.read_context), false);
  assert.equal(h.service.grants().length, 0);
  await h.select(CHAT, { selected: false, decision: 'denied', expiresAtMs: null });
  await h.discover('p2p'); assert.deepEqual(included(), [group]);
  assert.equal(h.service.permission(CHAT).actions.read_context, false);
  await h.reopen(); await h.connect(); assert.deepEqual(included(), [group]);
  h.fixture.state.identity.userOpenId = 'ou_fixture_second';
  await h.connect(); await h.discover('p2p');
  assert.deepEqual(included(), [CHAT]);
  h.fixture.state.identity.userOpenId = 'ou_fixture_owner';
  await h.connect(); assert.deepEqual(included(), [group]);
  assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.fixture.state.writes, 0);
});

test('an exclusion narrows a shared grant without revoking sibling access or resetting its usage', async t => {
  const h = await harness(t), group = syntheticChats[1].chatId;
  await h.ready(); await h.discover('group'); await h.select(group);
  const grant = await h.grant({ chatIds: [CHAT, group] });
  await h.pass('reading.run', { grantId: grant.grantId, chatId: group }); await h.service.settle();
  const before = h.service.grants()[0].usage;
  assert.equal(before.find(u => u.chatId === group).windowsUsed, 1);
  await h.select(CHAT, { selected: false, decision: 'denied' });
  const after = h.service.grants()[0];
  assert.equal(after.decision, 'allowed'); assert.deepEqual(after.chatIds, [group]);
  assert.deepEqual(after.usage, before);
  assert.doesNotThrow(() => h.service.grantFor(grant.grantId, group));
  await h.select(CHAT);
  assert.throws(() => h.service.grantFor(grant.grantId, CHAT));
});

test('concurrent discoveries all cancel and settle before lifecycle cleanup accepts late responses', async t => {
  for (const action of ['pause', 'sleep', 'deleteBodies', 'eraseAll']) await t.test(action, async t => {
    const h = await harness(t); await h.connect(); await h.pass('runtime.pause', { paused: false });
    const pending = [deferred(), deferred()]; const requests = []; const discoveries = [];
    h.service.adapter.listChats = async params => {
      const index = requests.length; requests.push(params); h.fixture.state.discoveries.push({ chatType: params.chatType });
      await pending[index].promise;
      return ok({ items: syntheticChats.filter(chat => chat.chatType === params.chatType), hasMore: false, nextPageToken: null });
    };
    let stopping, settling;
    try {
      discoveries.push(h.call('chats.discover', { chatType: 'p2p' }));
      await waitFor(() => requests.length === 1);
      discoveries.push(h.call('chats.discover', { chatType: 'group' }));
      await waitFor(() => requests.length === 2);
      const accountCalls = { identify: h.fixture.state.identifyCalls, status: h.fixture.state.statusCalls };
      stopping = action === 'pause' ? h.call('runtime.pause', { paused: true })
        : action === 'sleep' ? h.service.sleep()
          : action === 'deleteBodies' ? h.call('data.deleteBodies')
            : h.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' });
      let settled = false;
      settling = h.service.settle().then(() => { settled = true; });
      await new Promise(resolve => setImmediate(resolve));
      assert.deepEqual({ aborted: requests.map(request => request.signal.aborted), settled }, { aborted: [true, true], settled: false });
      pending[0].resolve();
      assert.equal((await discoveries[0]).ok, false);
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(settled, false, 'settle must also wait for the second cancelled discovery');
      pending[1].resolve();
      assert.equal((await discoveries[1]).ok, false);
      const stopped = await stopping; await settling;
      if (action !== 'sleep') assert.equal(stopped.ok, true, JSON.stringify(stopped));
      assert.equal(h.service.db.prepare('SELECT count(*) AS n FROM discovered').get().n, 0);
      assert.equal(h.service.tasks.size, 0); assert.equal(h.service.controllers.size, 0);
      assert.deepEqual({ identify: h.fixture.state.identifyCalls, status: h.fixture.state.statusCalls }, accountCalls);
      assert.equal(h.fixture.state.discoveries.length, 2); assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.fixture.state.writes, 0);
      assert.equal(h.service.snapshot().data.messageCount, 0);
    } finally {
      pending.forEach(item => item.resolve());
      await Promise.allSettled([...discoveries, stopping, settling].filter(Boolean));
    }
  });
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

test('same-account restore after restart clears the stale identity prompt without resetting data, selection, consumed quota or partial scopes', async t => {
  for (const automatic of [false, true]) for (const missingScope of [null, 'im:message.group_msg:get_as_user']) {
    const h = await harness(t);
    h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
    await h.ready(); const g = await h.grant(); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
    const before = structuredClone(h.service.snapshot());
    const binding = h.service.binding(), checkpoint = h.service.store().getChat(CHAT);
    const messages = (await h.pass('data.messages', { chatId: CHAT })).data.messages;
    const calls = { identities: h.fixture.state.identifyCalls, discoveries: h.fixture.state.discoveries.length, reads: h.fixture.state.reads.length };
    if (missingScope) h.fixture.state.scopes = h.fixture.state.scopes.filter(scope => scope !== missingScope);
    if (automatic) h.saveConfig();
    await h.reopen();
    assert.equal(h.service.snapshot().connection.identityState, 'unverified');
    assert.match(h.service.snapshot().connection.reason, /已有连接记录.*核对本人身份/);
    assert.equal(h.fixture.state.identifyCalls, calls.identities);
    // Do not call connection.prepare: it clears the reason independently and would hide this regression.
    if (automatic) {
      await h.startup(); await h.service.settle(); await h.startup();
    } else await h.pass('connection.start', { mode: 'restore' });
    const restored = h.service.snapshot();
    assert.equal(restored.connection.identityState, 'verified');
    assert.equal(restored.connection.reason, null);
    assert.equal(restored.connection.oauthState, missingScope ? 'partial' : 'complete');
    assert.deepEqual(restored.connection.scopeGranted, h.fixture.state.scopes);
    assert.deepEqual(restored.connection.scopeMissing, missingScope ? [missingScope] : []);
    assert.equal(restored.connection.readReady, true);
    assert.equal(restored.connection.accountAlias, before.connection.accountAlias);
    assert.deepEqual(h.service.binding(), binding); assert.deepEqual(h.service.store().getChat(CHAT), checkpoint);
    assert.deepEqual(restored.chats, before.chats); assert.deepEqual(restored.readGrants, before.readGrants);
    assert.deepEqual(restored.data, before.data); assert.equal(restored.runtime.paused, before.runtime.paused);
    assert.deepEqual((await h.pass('data.messages', { chatId: CHAT })).data.messages, messages);
    assert.equal(restored.readGrants[0].usage[0].windowsUsed, 1); assert.equal(restored.readGrants[0].usage[0].requestsUsed, 1);
    assert.equal(h.fixture.state.identifyCalls, calls.identities + 1);
    assert.equal(h.fixture.state.discoveries.length, calls.discoveries); assert.equal(h.fixture.state.reads.length, calls.reads); assert.equal(h.fixture.state.writes, 0);
  }
});

test('startup checks a confirmed login once, never opens OAuth and respects pause and explicit disconnection', async t => {
  const modes = [];
  const h = await harness(t, { connectionDriver: {
    async requireDpop(signal, { checkOnly }) { modes.push(checkOnly); return { ok: true }; },
  } });
  await h.connect(); h.saveConfig(); await h.reopen();
  const waiting = deferred(), started = deferred();
  const identify = h.service.adapter.identify;
  h.service.adapter.identify = async args => {
    const result = await identify(args);
    started.resolve(args.signal); await waiting.promise; return result;
  };
  t.after(() => waiting.resolve());
  const view = await h.startup();
  assert.equal(view.connection.identityState, 'restoring');
  assert.equal(view.connection.canOpenBrowser, false);
  assert.equal(view.connection.readReady, false);
  assert.equal(view.runtime.paused, true);
  const signal = await started.promise;
  await h.startup();
  assert.equal((await h.call('connection.start', { mode: 'create' })).error.kind, 'conflict');
  assert.equal((await h.call('chats.discover', { chatType: 'p2p' })).error.kind, 'auth');
  assert.equal(h.fixture.state.identifyCalls, 2);
  assert.deepEqual(modes, [false, true]);
  await h.pass('connection.disconnect');
  assert.equal(signal.aborted, true);
  waiting.resolve(); await h.service.settle();
  await h.reopen(); await h.startup(); await h.service.settle();
  assert.equal(h.service.snapshot().connection.oauthState, 'disconnected');
  assert.equal(h.service.snapshot().connection.identityState, 'unverified');
  assert.equal(h.fixture.state.identifyCalls, 2);
  assert.deepEqual(modes, [false, true]);
  assert.equal(h.fixture.state.discoveries.length + h.fixture.state.reads.length + h.fixture.state.writes, 0);
});

test('startup requires an existing configuration and never runs setup, resumes a cancelled flow or confirms a pending account', async t => {
  for (const state of ['missing', 'cancelled', 'pending', 'preparation']) {
    const attempted = [];
    const h = await harness(t, { connectionDriver: {
      async createConfiguration() { attempted.push('create'); return { exitCode: 1 }; },
      async beginLogin() { attempted.push('login'); return failure('auth'); },
    } });
    await h.pass('connection.prepare', { acceptIndependentStorage: true });
    await h.pass('connection.start', { mode: 'restore' });
    if (state !== 'pending') await h.pass('connection.confirmIdentity');
    if (state !== 'missing') h.saveConfig();
    if (state === 'cancelled') await h.pass('connection.cancel');
    if (state === 'preparation') {
      Object.assign(h.service.connection, {configState:'preparing', attemptId:randomUUID(), creationStarted:true});
      h.service.changed();
    }
    await h.reopen(); await h.startup(); await h.service.settle();
    const c = h.service.snapshot().connection;
    assert.equal(c.readReady, false);
    if (state === 'missing') assert.equal(c.oauthState, 'needs_authorization');
    if (state === 'cancelled') assert.equal(c.oauthState, 'cancelled');
    if (state === 'pending') assert.equal(c.identityState, 'awaiting_confirmation');
    if (state === 'preparation') assert.equal(c.configState, 'recovery_required');
    assert.equal(h.fixture.state.identifyCalls, 1);
    assert.deepEqual(attempted, []);
  }
});

test('startup failure distinguishes retryable network, revoked login, security challenge and key loss without prompting OAuth', async t => {
  for (const [result, state] of [
    [failure('network'), 'network_error'],
    [failure('auth', { subtype: 'token_expired' }), 'needs_authorization'],
    [failure('permission', { subtype: 'challenge_required' }), 'security_confirmation_required'],
    [failure('auth', { subtype: 'dpop_key_missing' }), 'needs_authorization'],
  ]) {
    const h = await harness(t);
    await h.connect(); h.saveConfig(); await h.reopen();
    h.fixture.state.identifyFailure = result;
    await h.startup(); await h.service.settle(); await h.startup();
    const c = h.service.snapshot().connection;
    assert.equal(c.oauthState, state);
    assert.equal(c.identityState, 'unverified'); assert.equal(c.canOpenBrowser, false);
    assert.equal(c.readReady, false); assert.equal(h.fixture.state.identifyCalls, 2);
    h.fixture.state.identifyFailure = null;
    await h.reopen(); await h.startup(); await h.service.settle();
    const retry = state === 'network_error';
    assert.equal(h.fixture.state.identifyCalls, retry ? 3 : 2);
    assert.equal(h.service.snapshot().connection.readReady, retry);
    assert.equal(h.service.snapshot().runtime.paused, true);
  }
});

test('startup never transfers the old account permissions when user, tenant or app changes', async t => {
  for (const field of ['userOpenId', 'tenantId', 'appId']) {
    const h = await harness(t, { identity: { displayName: '上次登录的账号' } });
    await h.ready(); h.saveConfig(); await h.grant();
    const owner = h.service.activeKey;
    delete h.fixture.state.identity.displayName;
    h.fixture.state.identity[field] += '_other';
    await h.reopen(); await h.startup(); await h.service.settle();
    const s = h.service.snapshot();
    assert.equal(s.connection.identityState, 'awaiting_confirmation');
    assert.equal(s.connection.displayName, null);
    assert.equal(s.connection.readReady, false);
    assert.equal(s.runtime.paused, true); assert.equal(h.service.activeKey, owner);
    assert.equal(s.readGrants[0].decision, 'revoked');
    const calls = h.fixture.state.identifyCalls;
    await h.reopen(); await h.startup(); await h.service.settle();
    assert.equal(h.fixture.state.identifyCalls, calls);
    assert.equal(h.service.snapshot().connection.identityState, 'awaiting_confirmation');
    assert.equal(h.fixture.state.reads.length + h.fixture.state.writes, 0);
  }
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
  assert.match(h.service.snapshot().connection.reason, /账号绑定已改变.*旧范围已停止/);
  assert.equal(h.service.snapshot().readGrants[0].decision, 'revoked');
  await h.pass('connection.start', { mode: 'restore' });
  assert.equal(h.service.snapshot().connection.identityState, 'awaiting_confirmation');
  assert.match(h.service.snapshot().connection.reason, /检测到不同账号.*旧选择和许可已停止/);
  await h.pass('connection.confirmIdentity'); const current = h.service.snapshot();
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

test('DPoP unavailability stops reads with an actionable reason while preserving data and original grants', async t => {
  const h = await harness(t); await h.ready(); const g = await h.grant();
  h.fixture.state.identifyFailure = failure('auth', { subtype: 'dpop_key_missing' });
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false);
  const snapshot = h.service.snapshot();
  assert.equal(snapshot.connection.identityState, 'unverified'); assert.match(snapshot.connection.reason, /DPoP/);
  assert.equal(snapshot.chats.find(x => x.chatId === CHAT).selected, true); assert.equal(snapshot.readGrants[0].decision, 'allowed');
  assert.equal(snapshot.readGrants[0].usage[0].windowsUsed, 1); assert.equal(h.fixture.state.reads.length, 0); assert.equal(h.fixture.state.writes, 0);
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
  // Phase three holds global pause after body deletion; resuming never grants new quota.
  assert.equal(h.service.snapshot().runtime.paused, true);
  await h.pass('runtime.pause', { paused: false });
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
  await h.pass('connection.prepare', { acceptIndependentStorage: true });
  writeFileSync(join(h.dataDir, 'external/v1/feishu/config/config.json'), '{}\n', { mode: 0o600 });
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
  await h.pass('connection.prepare', { acceptIndependentStorage: true });
  await h.pass('connection.start', { mode: 'create' }); await h.service.settle();
  assert.equal(h.service.snapshot().connection.configState, 'recovery_required');
  const persistedAttempt = h.service.snapshot().connection.attemptId;
  await h.reopen();
  assert.equal(h.service.snapshot().connection.canOpenBrowser, false); assert.equal(creations, 1);
  const rejectedCreate = await h.call('connection.start', { mode: 'create' });
  assert.equal(rejectedCreate.ok, false); assert.equal(rejectedCreate.error.kind, 'permission');
  await h.service.settle(); assert.equal(creations, 1);
  assert.equal(h.service.snapshot().connection.attemptId, persistedAttempt);
  assert.deepEqual(attempts, [{ recoverOnly: false, attemptId: persistedAttempt }]);
  await h.pass('connection.start', { mode: 'restore' }); await h.service.settle(); assert.equal(creations, 1);
  assert.deepEqual(attempts, [{ recoverOnly: false, attemptId: persistedAttempt }, { recoverOnly: true, attemptId: persistedAttempt }]);
  assert.equal(h.service.snapshot().connection.configState, 'recovery_required');
  assert.equal(h.fixture.state.identifyCalls, 0); assert.equal(h.fixture.state.reads.length, 0);
});

test('cancel during configuration preparation leaves a recoverable same-attempt state after its late result is reaped', async t => {
  const pending = deferred(); let started = false;
  const h = await harness(t, { connectionDriver: { async createConfiguration() { started = true; return pending.promise; } } });
  await h.pass('connection.prepare', { acceptIndependentStorage: true });
  await h.pass('connection.start', { mode: 'create' }); await waitFor(() => started);
  const attempt = h.service.snapshot().connection.attemptId;
  await h.pass('connection.cancel'); pending.resolve({ exitCode: 5 }); await h.service.settle();
  assert.equal(h.service.snapshot().connection.oauthState, 'cancelled');
  assert.equal(h.service.snapshot().connection.configState, 'recovery_required');
  assert.equal(h.service.snapshot().connection.attemptId, attempt); assert.equal(h.service.snapshot().connection.canOpenBrowser, false);
});

test('owner denial, generic permission, scope loss and security challenge remain distinct persistent states without automatic retries', async t => {
  for (const [error, state] of [
    [{ kind: 'permission', reason: 'owner_declined' }, 'declined_by_owner'],
    [{ kind: 'permission' }, 'capability_limited'],
    [{ kind: 'permission', subtype: 'missing_scope' }, 'capability_limited'],
    [{ kind: 'permission', subtype: 'challenge_required' }, 'security_confirmation_required'],
  ]) {
    let attempts = 0;
    const h = await harness(t, { connectionDriver: { async createConfiguration() { attempts++; throw Object.assign(new Error('Synthetic permission rejection'), error); } } });
    await h.pass('connection.prepare', { acceptIndependentStorage: true });
    await h.pass('connection.start', { mode: 'create' }); await h.service.settle();
    assert.equal(h.service.snapshot().connection.oauthState, state); assert.equal(attempts, 1);
    await h.reopen(); assert.equal(h.service.snapshot().connection.oauthState, state); assert.equal(attempts, 1);
  }
});

test('login failure classification preserves existing account data and does not claim organization policy from scope, MFA or DPoP errors', async t => {
  const cases = [
    [{ ok: false, kind: 'permission' }, 'capability_limited', /能力|权限|策略/],
    [{ ok: false, kind: 'permission', subtype: 'challenge_required' }, 'security_confirmation_required', /安全|验证|确认/],
    [{ ok: false, kind: 'permission', subtype: 'missing_scope', missingScopes: ['im:message.p2p_msg:get_as_user'] }, 'capability_limited', /权限|能力|授权/],
    [{ ok: false, kind: 'auth', subtype: 'dpop_key_missing' }, 'needs_authorization', /DPoP/],
    [{ ok: false, kind: 'permission', reason: 'owner_declined' }, 'declined_by_owner', /本人|未批准/],
  ];
  for (const [error, expectedState, reason] of cases) {
    let logins = 0;
    const h = await harness(t, { connectionDriver: {
      async beginLogin() { logins++; return error; },
      async createConfiguration() { assert.fail('Reauthorization must reuse the existing synthetic config'); },
    } });
    h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
    await h.ready(); const g = await h.grant(); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
    const key = h.service.activeKey, binding = h.service.binding();
    const usage = structuredClone(h.service.snapshot().readGrants[0].usage);
    writeFileSync(join(h.dataDir, 'external/v1/feishu/config/config.json'), JSON.stringify({ apps: [{ appId: 'cli_fixture', name: 'vesivo' }] }), { mode: 0o600 });
    await h.pass('connection.start', { mode: 'create' }); await h.service.settle();
    const snapshot = h.service.snapshot();
    assert.equal(snapshot.connection.oauthState, expectedState);
    assert.notEqual(snapshot.connection.oauthState, 'organization_blocked');
    assert.match(snapshot.connection.reason, reason);
    assert.doesNotMatch(snapshot.connection.reason, /需要.*组织允许|组织已阻止/);
    assert.equal(h.service.activeKey, key); assert.deepEqual(h.service.binding(), binding);
    assert.equal(snapshot.data.messageCount, 1); assert.equal(snapshot.chats.find(x => x.chatId === CHAT).selected, true);
    assert.equal(snapshot.readGrants[0].decision, 'allowed'); assert.deepEqual(snapshot.readGrants[0].usage, usage);
    assert.equal(logins, 1); assert.equal(h.fixture.state.reads.length, 1); assert.equal(h.fixture.state.writes, 0);
  }
});

test('clearing local configuration revokes grants and selection while retaining message/unknown ledgers and clearing only the owned CLI login', async t => {
  const h = await harness(t); h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
  await h.ready(); const g = await h.grant(); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  const s = h.service.store(); const op = s.prepareOperation({ operationId: 'synthetic-retained-unknown', chatId: CHAT, text: 'synthetic retained body', parentMessageId: null, authorization: { approvalId: 'synthetic-retained-approval' } });
  s.beginSend(op.operationId); s.finishSend(op.operationId, { status: 'unknown' });
  const configPath = join(h.dataDir, 'external/v1/feishu/config/config.json');
  writeFileSync(configPath, JSON.stringify({ apps: [{ appId: 'cli_fixture', name: 'vesivo' }] }), { mode: 0o600 });
  await h.pass('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' });
  assert.equal(h.service.snapshot().runtime.paused, true); assert.equal(h.service.snapshot().connection.sharedStorageAccepted, false);
  assert.equal(existsSync(configPath), false); assert.deepEqual(h.service.snapshot().chats, []);
  await h.connect();
  assert.equal(h.service.snapshot().data.messageCount, 1); assert.equal(h.service.snapshot().data.unknownCount, 1);
  assert.equal(h.service.store().getOperation(op.operationId).uuid, op.uuid);
  assert.equal(h.service.snapshot().readGrants[0].decision, 'revoked'); assert.deepEqual(h.service.snapshot().chats, []);
  assert.equal((await h.call('reading.run', { grantId: g.grantId, chatId: CHAT })).ok, false); assert.equal(h.fixture.state.reads.length, 1);
  assert.equal(h.fixture.state.writes, 0);
});

test('thorough erase removes owned CLI files, messages, dedup/cursors and ledger while retaining anti-replay receipt and no platform logout', async t => {
  const h = await harness(t); h.fixture.state.records.push(syntheticMessage({ atMs: h.now() - 10000 }));
  await h.ready(); const g = await h.grant(); await h.pass('reading.run', { grantId: g.grantId, chatId: CHAT });
  const key = h.service.activeKey; const oldMessageFile = join(h.dataDir, 'accounts', key, 'messages.sqlite');
  writeFileSync(join(h.dataDir, 'external/v1/feishu/config/config.json'), JSON.stringify({ apps: [{ appId: 'cli_fixture', name: 'vesivo' }] }), { mode: 0o600 });
  writeFileSync(join(h.dataDir, 'external/v1/feishu/config/auth.log'), 'SYNTHETIC_OWNED_CLI_RUNTIME_FILE', { mode: 0o600 });
  const request = { requestId: randomUUID(), method: 'data.eraseAll', params: { confirm: 'ERASE_ALL_LOCAL_DATA' }, expectedRevision: h.service.revision };
  assert.equal((await h.service.handle(request)).ok, true);
  const snapshot = h.service.snapshot();
  assert.equal(snapshot.runtime.paused, true); assert.equal(snapshot.data.messageCount, 0); assert.equal(snapshot.data.operationCount, 0);
  assert.deepEqual(snapshot.chats, []); assert.deepEqual(snapshot.readGrants, []); assert.equal(snapshot.connection.configState, 'missing');
  assert.equal(existsSync(oldMessageFile), false); assert.deepEqual(readdirSync(join(h.dataDir, 'external/v1/feishu/config')), []);
  await h.pass('preferences.save', { appearance: 'dark', defaultMarker: false });
  assert.equal((await h.service.handle(request)).ok, true); assert.equal(h.service.snapshot().preferences.appearance, 'dark');
  assert.equal(h.fixture.state.writes, 0); assert.equal(h.fixture.state.reads.length, 1);
  await h.pass('connection.prepare', { acceptIndependentStorage: true });
});

const globalRead = h => ({scope:'global',chatIds:[],earliestReadSec:Math.floor(h.now()/1000)-60,
  expiresAtMs:h.now()+600000,maxWindowsPerChat:2,maxMessagesPerWindow:20,maxRequestsPerWindow:4,minIntervalMs:1000});

test('one global grant follows discovery and exclusions, without implicit reads or quota refunds', async t => {
  const h=await harness(t),group=syntheticChats[1].chatId;
  await h.connect();await h.discover('p2p');
  const input=globalRead(h);
  for(const invalid of [{scope:undefined},{scope:'chat'},{scope:'unknown'},{chatIds:[CHAT]},{maxWindowsPerChat:0}]){
    assert.equal((await h.call('reading.grant',{...input,...invalid})).ok,false);
  }
  assert.equal((await h.call('reading.grant',input)).ok,false,'new arbitrary global reads are no longer accepted');
  legacyGrant(h.service,input);
  assert.deepEqual(h.service.grants()[0].chatIds,[CHAT]);
  await h.discover('group');
  const grantId=h.service.grants()[0].grantId;
  assert.deepEqual(new Set(h.service.grants()[0].chatIds),new Set([CHAT,group]));
  assert.equal(h.fixture.state.reads.length,0);
  assert.equal(h.service.permission(CHAT),null);
  const read=chatId=>h.call('reading.run',{grantId,chatId});
  assert.equal((await read(CHAT)).ok,false);
  await h.pass('runtime.pause',{paused:false});
  assert.equal((await read(CHAT)).ok,true);
  const update=patch=>h.select(CHAT,{expiresAtMs:null,actions:{},readMode:'inherit',...patch});
  await update({marker:true,paused:true});
  assert.equal((await read(CHAT)).ok,false);
  await update({selected:false,decision:'denied'});
  assert.deepEqual(h.service.grants()[0].chatIds,[group]);
  assert.equal((await read(CHAT)).ok,false);
  assert.equal((await read(group)).ok,true);
  await h.reopen();await h.connect();await h.discover('p2p');
  assert.equal((await read(CHAT)).ok,false);
  await update({});
  assert.equal(h.service.grants()[0].usage.find(u=>u.chatId===CHAT).windowsUsed,1);
  assert.equal((await read(CHAT)).ok,false,'cooldown must survive re-inclusion and restart');
  h.advance(2000);assert.equal((await read(CHAT)).ok,true);
  legacyGrant(h.service,{...input,expiresAtMs:h.now()+900000});
  const replacement=h.service.grants()[0];
  assert.notEqual(replacement.grantId,grantId);
  assert.equal(replacement.usage.find(u=>u.chatId===CHAT).windowsUsed,2);
  assert.equal((await read(group)).ok,false);
  h.advance(2000);
  assert.equal((await h.call('reading.run',{chatId:CHAT,grantId:replacement.grantId})).ok,false);
  await h.pass('reading.revoke',{grantId:replacement.grantId});
  assert.equal(h.service.chats().find(x=>x.chatId===group).actions.read_context,false);
  assert.equal((await h.call('reading.run',{chatId:group,grantId:replacement.grantId})).ok,false);
});

test('global reads never override local refusal, expired custom scope or another account',async t=>{
  const h=await harness(t),group=syntheticChats[1].chatId;
  await h.ready();await h.discover('group');const legacy=await h.grant();
  legacyGrant(h.service,globalRead(h));
  const global=h.service.grants()[0];
  assert.deepEqual(global.chatIds,[group]);
  const read=(grantId,chatId)=>h.call('reading.run',{grantId,chatId});
  assert.equal((await read(global.grantId,CHAT)).ok,false);
  assert.equal((await read(legacy.grantId,CHAT)).ok,true);
  await h.pass('reading.grant',{...globalRead(h),scope:'chat',chatIds:[group],expiresAtMs:h.now()+3000});
  const local=h.service.grants()[0];
  assert.equal((await read(global.grantId,group)).ok,false);
  assert.equal((await read(local.grantId,group)).ok,true);
  h.advance(4000);
  assert.equal((await read(local.grantId,group)).ok,false);
  assert.equal((await read(global.grantId,group)).ok,false);
  await h.select(group,{readMode:'off',actions:{},expiresAtMs:null});
  await h.reopen();await h.connect();
  assert.equal((await read(global.grantId,group)).ok,false);
  await h.select(group,{readMode:'inherit',actions:{},expiresAtMs:null});
  assert.equal((await read(global.grantId,group)).ok,true);
  h.fixture.state.identity.userOpenId='ou_another_account';await h.connect();await h.discover('group');
  assert.equal(h.service.grants().length,0);
  assert.equal(h.service.chats().some(c=>c.actions.read_context),false);
});

test('global grant covers more than 50 chats and validates every later page against revocation',async t=>{
  const started=deferred(),finish=deferred();
  const h=await harness(t,{onRead:async()=>{started.resolve();await finish.promise;return ok({items:[],hasMore:true,nextPageToken:'next'});}});
  await h.connect();
  h.service.adapter.listChats=async()=>ok({items:Array.from({length:700},(_,i)=>({...syntheticChats[1],chatId:'oc_group_'+i})),hasMore:false});
  await h.discover('group');await h.pass('runtime.pause',{paused:false});legacyGrant(h.service,globalRead(h));
  const g=h.service.grants()[0];assert.equal(g.chatIds.length,700);
  const run=h.call('reading.run',{grantId:g.grantId,chatId:'oc_group_699'});
  await started.promise;await h.pass('reading.revoke',{grantId:g.grantId});finish.resolve();
  assert.equal((await run).ok,false);assert.equal(h.fixture.state.reads.length,1);
  assert.equal(h.service.snapshot().data.messageCount,0);
});

test('activity order comes from the recent page even when the whole directory is already cached',async t=>{
 const h=await harness(t);await h.connect();
 const peers=['a','c','b','d'].map(key=>({...syntheticChats[0],chatId:'oc_'+key,name:'合成联系人 '+key}));
 let items=peers;
 h.service.adapter.listChats=async()=>ok({items,hasMore:false});
 await h.discover('p2p');
 const recent=async()=>{
  const {data}=await h.pass('chats.discover',{chatType:'p2p',recent:true});
  assert.equal(data.snapshot.chats.length,4);
  assert.ok(data.snapshot.chats.every(c=>!c.activity));
  return data.page.items.map(c=>c.chatId);
 };
 items=[peers[1],peers[0],peers[2]];
 assert.deepEqual(await recent(),['oc_c','oc_a','oc_b']);
 items=[peers[2],peers[0],peers[2]];
 assert.deepEqual(await recent(),['oc_b','oc_a']);
 assert.deepEqual(h.service.snapshot().readGrants,[]);
 assert.equal(h.fixture.state.reads.length,0);assert.equal(h.fixture.state.writes,0);
});

test('recent discovery establishes a quiet baseline, preserves activity across restarts and has no manual acknowledgement',async t=>{
 const h=await harness(t);await h.connect();const service=h.service;
 const peer={...syntheticChats[0],chatId:'oc_recent',name:'新会话'};
 let items=[syntheticChats[0]];
 service.adapter.listChats=async({recent,pageSize})=>{assert.equal(recent,true);assert.equal(pageSize,30);return ok({items,hasMore:true,nextPageToken:'older'});};
 const sync=()=>h.pass('chats.discover',{chatType:'p2p',recent:true});
 await sync();assert.equal(service.chats().filter(c=>c.activity).length,0);
 items=[peer,syntheticChats[0]];await sync();
 const seen=()=>service.chats().find(c=>c.chatId===peer.chatId)?.activity;
 const first=seen();assert.equal(first.kind,'discovered');
 await sync();assert.equal(seen().id,first.id);
 assert.equal((await h.call('chats.seen',{chatId:peer.chatId,activityId:first.id})).ok,false);
 await sync();assert.equal(seen().id,first.id);
 await h.reopen();await h.connect();assert.equal(h.service.chats().find(c=>c.chatId===peer.chatId).activity.id,first.id);
});
test('only newly committed peer messages resurface old chats, not history, overlap or self replies',async t=>{
 const h=await harness(t);await h.ready();
 const g=await h.grant({maxWindowsPerChat:5});
 const run=()=>h.pass('reading.run',{grantId:g.grantId,chatId:CHAT});
 const add=(id,senderId)=>{h.advance(2000);h.fixture.state.records.push(syntheticMessage({id,senderId,atMs:h.now()-1100}));};
 const activity=()=>h.service.chats().find(c=>c.chatId===CHAT).activity;
 add('om_history');await run();assert.equal(activity(),undefined);
 add('om_incoming');await run();const previous=activity();assert.equal(previous.kind,'message');
 add('om_second');await run();assert.notEqual(activity().id,previous.id);
 const latest=activity();
 add('om_own',h.service.store().binding.userOpenId);await run();assert.deepEqual(activity(),latest);
 const chat=()=>h.service.snapshot().chats.find(c=>c.chatId===CHAT);
 assert.equal(chat().lastMessageAtMs,h.now()-1100);assert.equal(chat().activity.senderName,'我');
 await h.discover('p2p');assert.equal(chat().lastMessageAtMs,h.now()-1100);
 h.fixture.state.records.push(syntheticMessage({id:'om_late',atMs:latest.atMs-100}));
 h.fixture.state.records.push(syntheticMessage({id:'om_system',atMs:h.now()-900,msgType:'system'}));
 h.advance(2000);await run();assert.deepEqual(activity(),latest);
 assert.equal(chat().lastMessageAtMs,h.now()-3100);
});

const inboxRead={confirm:true,drafts:false,modelFingerprint:null};
const groupId=syntheticChats[1].chatId;
async function startListening(h,params=inboxRead){
 await h.connect(); await h.discover('p2p');await h.discover('group');
 await h.pass('reading.inbox',params);
 await h.pass('runtime.pause',{paused:false});await h.service.settle();
}
async function advanceInbox(h,ms=3000){
 h.advance(ms);await h.service.inbox.run();await h.service.settle();
}
test('automatic inbox reads new messages in old chats without a model or active WebView, including the first window',async t=>{
 const h=await harness(t);h.advance(350);await startListening(h);
 const {service,fixture}=h;
 assert.equal(service.globalRead().expiresAtMs,null);
 assert.equal(service.globalRead().maxWindowsPerChat,null);
 assert.ok(service.inbox.timer);
 fixture.state.records.push(syntheticMessage({atMs:h.now()-1,id:'om_before'}),syntheticMessage({atMs:h.now()+1,id:'om_after'}),syntheticMessage({chatId:groupId,atMs:h.now()+30,id:'om_group'}));
 await advanceInbox(h);await advanceInbox(h);
 assert.equal(fixture.state.reads.length,2);
 assert.deepEqual(service.store().listMessages(CHAT).map(m=>m.messageId),['om_after']);
 const first=service.chats().find(c=>c.chatId===CHAT).activity;
 assert.equal(first.kind,'message');
 assert.equal(service.chats().find(c=>c.chatId===groupId).activity.kind,'message');
 assert.equal(service.snapshot().agent.enabled,false);assert.equal(fixture.state.writes,0);
 await advanceInbox(h,31000);await advanceInbox(h);
 assert.equal(service.chats().find(c=>c.chatId===CHAT).activity.id,first.id);
 service.db.prepare('UPDATE usage SET windows_used=2880 WHERE grant_id=?').run(service.globalRead().grantId);
 await advanceInbox(h,86400000);await advanceInbox(h);
 assert.equal(fixture.state.reads.length,6);
 assert.ok(service.inbox.timer);
 const read=()=>h.call('reading.run',{grantId:service.globalRead().grantId,chatId:CHAT});
 assert.equal((await read()).error.kind,'permission','the per-chat minimum interval still applies');
 assert.equal(service.snapshot().readGrants[0].usage.find(u=>u.chatId===CHAT).windowsUsed,2881);
 assert.equal((await h.call('reading.inbox',inboxRead)).error.kind,'conflict');
});
async function legacyInbox(h) {
 await startListening(h);await advanceInbox(h);await advanceInbox(h);
 const grant={...h.service.globalRead(),expiresAtMs:h.now()+86400000,maxWindowsPerChat:2880};
 h.service.db.prepare('UPDATE grants SET grant_json=? WHERE grant_id=?').run(JSON.stringify(grant),grant.grantId);
 return grant;
}
test('finite inbox remains finite on upgrade and an expired grant cannot be extended',async t=>{
 const h=await harness(t),g=await legacyInbox(h);
 await h.reopen();await h.connect();
 assert.deepEqual(h.service.globalRead(),g);
 await advanceInbox(h,86400000);
 assert.equal(h.fixture.state.reads.length,2);
 assert.equal(h.service.inbox.timer,null);
 assert.equal(h.service.snapshot().readGrants[0].decision,'expired');
 assert.equal((await h.call('reading.inbox',{...inboxRead,extendGrantId:g.grantId})).ok,false);
});
test('explicit continuation retains baseline, usage, exclusions and processing state across restart',async t=>{
 const h=await harness(t),g=await legacyInbox(h);
 await h.select(groupId,{selected:false,decision:'denied',expiresAtMs:null});
 const usage=h.service.snapshot().readGrants[0].usage;
 const extend={...inboxRead,extendGrantId:g.grantId};
 assert.equal((await h.call('reading.inbox',{...extend,extendGrantId:'different'})).ok,false);
 await h.pass('reading.inbox',extend);
 assert.equal((await h.call('reading.inbox',extend)).ok,false);
 const continued=h.service.globalRead();
 assert.deepEqual(continued,{...g,revision:continued.revision,expiresAtMs:null,maxWindowsPerChat:null});
 assert.deepEqual(h.service.snapshot().readGrants[0].usage,usage);
 await h.reopen();await h.connect();
 assert.deepEqual(h.service.globalRead(),continued);
 await advanceInbox(h,86400001);
 assert.equal(h.fixture.state.reads.length,3);
 assert.equal(h.fixture.state.reads.at(-1).chatId,CHAT);
 assert.equal(h.service.snapshot().agent.enabled,false);
 assert.equal(h.service.snapshot().agent.defaultPolicy,null);
 assert.equal(h.fixture.state.writes,0);
});
test('automatic inbox excludes blocked chats, pauses, stops and never resumes revoked reads',async t=>{
 const h=await harness(t);await startListening(h);
 await h.select(CHAT,{selected:false,decision:'denied',expiresAtMs:null});
 await advanceInbox(h);await advanceInbox(h);
 assert.deepEqual(h.fixture.state.reads.map(r=>r.chatId),[groupId]);
 await h.pass('runtime.pause',{paused:true});await advanceInbox(h,31000);
 assert.equal(h.fixture.state.reads.length,1);
 await h.pass('runtime.pause',{paused:false});
 await h.pass('reading.revoke',{grantId:h.service.globalRead().grantId});
 await advanceInbox(h);assert.equal(h.fixture.state.reads.length,1);
 assert.equal(h.service.inbox.current(),null);
});
test('inbox model consent binds the model, proposes one draft for a new text and invalidates it on newer input',async t=>{
 const requests=[];
 const model={fingerprint:'b'.repeat(64),ready:true,protocol:'codex-app-server'};
 const h=await harness(t,{modelMetadata:model,modelClient:{complete:async r=>{
  requests.push(r);
  return {ok:true,callId:r.callId,modelFingerprint:r.modelFingerprint,message:{role:'assistant',content:'拟好的简短回复'},usage:{totalTokens:100}};
 }}});
 await h.connect();await h.discover('p2p');await h.discover('group');
 for(const params of [{...inboxRead,confirm:false},{...inboxRead,drafts:true},{...inboxRead,drafts:true,modelFingerprint:'a'.repeat(64)},{...inboxRead,earliestReadSec:1}]){
  assert.equal((await h.call('reading.inbox',params)).ok,false);
 }
 assert.equal(h.service.globalRead(),null);
 await h.pass('reading.inbox',{confirm:true,drafts:true,modelFingerprint:model.fingerprint});
 await h.pass('runtime.pause',{paused:false});
 const {service,fixture}=h;
 const peer=()=>service.snapshot().agent.approvals.filter(a=>a.status==='pending');
 const message=(id,text)=>fixture.state.records.push(syntheticMessage({id,text,atMs:h.now()+50}));
 message('om_one','确认下明天几点？');await advanceInbox(h);await advanceInbox(h);
 assert.equal(requests.length,1,JSON.stringify(service.snapshot().agent.tasks));
 assert.deepEqual(requests[0].tools.map(t=>t.name),['messages_reply']);
 assert.match(requests[0].messages[1].content,/明天几点/);
 assert.equal(peer().length,1);const first=peer()[0];
 assert.equal(first.arguments.parentMessageId,'om_one');assert.equal(fixture.state.writes,0);
 assert.equal(service.snapshot().agent.defaultPolicy.expiresAtMs,null);
 assert.ok(first.expiresAtMs>h.now()&&first.expiresAtMs<=h.now()+600000);
 message('om_two','时间能改下午吗？');await advanceInbox(h,31000);await advanceInbox(h);
 assert.equal(requests.length,2);assert.equal(peer().length,1);
 assert.equal(peer()[0].arguments.parentMessageId,'om_two');
 assert.equal((await h.call('approvals.decide',{approvalId:first.approvalId,decision:'approve'})).ok,false);
 assert.equal(fixture.state.writes,0);
 await h.pass('reading.revoke',{grantId:service.globalRead().grantId});await service.settle();
 assert.equal(peer().length,0);assert.equal(service.snapshot().agent.defaultPolicy,null);
});

test('large cached directory rotates old conversations and a newly active one inherits the start boundary',async t=>{
 const model={fingerprint:'a'.repeat(64),ready:true,protocol:'codex-app-server'};
 const h=await harness(t,{modelMetadata:model,modelClient:{complete:async r=>({ok:true,callId:r.callId,
  modelFingerprint:r.modelFingerprint,message:{role:'assistant',content:'收到。'},usage:{totalTokens:100}})}});
 await h.connect();
 const s=h.service;
 const items=Array.from({length:704},(_,i)=>({...syntheticChats[i<247?0:1],chatId:'oc_cached'+i}));
 s.persistence.transaction(()=>{
  const save=s.db.prepare('INSERT INTO discovered VALUES (?,?,?)');
  for(const c of items)save.run(s.activeKey,c.chatId,JSON.stringify(c));
 });
 s.adapter.listChats=async({chatType,pageSize})=>ok({items:items.filter(x=>chatType==='all'||x.chatType===chatType).slice(0,pageSize),hasMore:true,nextPageToken:'old'});
 await h.pass('reading.inbox',{confirm:true,drafts:true,modelFingerprint:model.fingerprint});
 assert.equal(s.snapshot().agent.policies.length,704);
 assert.ok(Buffer.byteLength(JSON.stringify(s.snapshot()))<8*1024*1024);
 await h.pass('runtime.pause',{paused:false});
 for(let i=0;i<3;i++)await advanceInbox(h);
 assert.equal(h.fixture.state.reads.length,3);
 assert.equal(new Set(h.fixture.state.reads.map(r=>r.chatId)).size,3);
 const chatId='oc_newActive';
 items.unshift({...syntheticChats[1],chatId});
 h.fixture.state.records.push({...syntheticMessage({chatId,id:'om_active_in_new_group',atMs:h.now()+1000}),mentionOpenIds:['ou_fixture_owner']});
 await advanceInbox(h,31000);
 assert.equal(s.chats().find(c=>c.chatId===chatId).activity.kind,'message');
 assert.equal(s.snapshot().agent.approvals.find(a=>a.status==='pending').chatId,chatId);
 assert.equal(h.fixture.state.writes,0);
});

async function activeInbox(t,answer=()=>({role:'assistant',content:'这是草稿'}),pageSize){
 const requests=[],model={fingerprint:'d'.repeat(64),ready:true,protocol:'codex-app-server'};
 const h=await harness(t,{pageSize,modelMetadata:model,modelClient:{complete:async r=>{
  requests.push(r);return {ok:true,callId:r.callId,modelFingerprint:r.modelFingerprint,message:answer(r,requests.length),usage:{totalTokens:20}};
 }}});
 await startListening(h,{confirm:true,drafts:true,modelFingerprint:model.fingerprint});
 const put=(id,text,extra={})=>h.fixture.state.records.push({...syntheticMessage({id,text,atMs:h.now()+h.fixture.state.records.length+1}),...extra});
 const poll=async(ms=31000)=>{await advanceInbox(h,ms);await advanceInbox(h,2100);};
 const pending=()=>h.service.snapshot().agent.approvals.filter(a=>a.status==='pending');
 return Object.assign(h,{requests,put,poll,pending,model});
}
test('muted groups keep collecting and only direct mentions can generate pending drafts',async t=>{
 const h=await activeInbox(t),g={chatId:groupId};
 const group=()=>h.service.snapshot().chats.find(c=>c.chatId===groupId);
 const grant=h.service.globalRead(),rev=group().permissionRevision;
 let status=ok(new Map([[groupId,true]]));
 h.service.adapter.groupMuteStatus=async({chatIds})=>{assert.deepEqual(chatIds,[groupId]);return status;};
 h.put('om_ordinary','普通群消息',g);h.put('om_everyone','@所有人',g);
 await h.poll();
 assert.equal(group().muted,true);assert.equal(group().activity.preview,undefined);
 assert.equal(group().selected,true);assert.equal(group().actions.read_context,true);
 assert.equal(h.service.store().listMessages(groupId).length,2);
 assert.equal(h.requests.length,0);assert.equal(h.pending().length,0);
 status=failure('network');
 h.put('om_mentioned','能在明早确认吗？',{...g,mentionOpenIds:['ou_fixture_owner']});
 await h.poll();
 assert.equal(group().muted,true);assert.equal(h.requests.length,1);
 assert.equal(h.pending().length,1);assert.equal(h.pending()[0].arguments.parentMessageId,'om_mentioned');
 const refresh=()=>h.pass('chats.discover',{chatType:'all',recent:true});
 status=ok(new Map());await refresh();assert.equal(group().muted,true);
 status=ok(new Map([[groupId,false]]));await refresh();
 assert.equal(group().muted,false);assert.equal(group().activity.mentionedMe,true);
 assert.equal(group().permissionRevision,rev);assert.deepEqual(h.service.globalRead(),grant);
 assert.equal(h.pending().length,1);assert.equal(h.fixture.state.writes,0);
 await h.select(groupId,{selected:false,decision:'denied',expiresAtMs:null});
 status=ok(new Map([[groupId,true]]));await refresh();
 const reads=h.fixture.state.reads.filter(r=>r.chatId===groupId).length;
 h.put('om_excluded','排除后不读取',{...g,mentionOpenIds:['ou_fixture_owner']});await h.poll();
 assert.equal(group().selected,false);assert.equal(group().lastMessageAtMs,undefined);
 assert.equal(h.fixture.state.reads.filter(r=>r.chatId===groupId).length,reads);
 assert.equal(h.requests.length,1);assert.equal(h.pending().length,0);assert.equal(h.fixture.state.writes,0);
});
test('cached groups outside the mixed page refresh their mute status in bounded batches',async t=>{
 const h=await harness(t);await h.connect();await h.discover('group');
 const s=h.service,ids=Array.from({length:104},(_,i)=>'oc_cached'+i);
 const save=s.db.prepare('INSERT INTO discovered VALUES(?,?,?)');
 for(const chatId of ids)save.run(s.activeKey,chatId,JSON.stringify({...syntheticChats[1],chatId}));
 s.adapter.listChats=async()=>ok({items:[syntheticChats[0]],hasMore:false});
 const batches=[];
 s.adapter.groupMuteStatus=async({chatIds})=>{
  batches.push(chatIds);return ok(new Map(chatIds.map(id=>[id,true])));
 };
 for(let i=0;i<2;i++)await h.pass('chats.discover',{chatType:'all',recent:true});
 assert.deepEqual(batches.map(b=>b.length),[100,100]);
 assert.equal(s.chats().filter(c=>c.muted).length,105);
 assert.equal(h.fixture.state.reads.length,0);
});
test('a continuous inbox can still draft next day without extending a pending send approval',async t=>{
 const h=await activeInbox(t);
 h.put('om_yesterday','请问明天可以确认吗？');await h.poll();
 const pending=h.pending()[0];assert.ok(pending);
 h.advance(86400001);
 assert.equal(h.pending().length,0);
 assert.equal((await h.call('approvals.decide',{approvalId:pending.approvalId,decision:'approve'})).ok,false);
 h.put('om_today','今天什么时间方便？');await h.poll();
 assert.equal(h.requests.length,2);
 assert.equal(h.pending().length,1);
 assert.equal(h.pending()[0].arguments.parentMessageId,'om_today');
 assert.equal(h.fixture.state.writes,0);
});
test('only an explicit Open ID mention opens a group turn, personal replies are merged, pauses keep collecting',async t=>{
 const h=await activeInbox(t),g={chatId:groupId};
 const {normalizeMessage}=await import(pathToFileURL(resolve(productRoot,'src/cli/adapter.js')));
 const raw={message_id:'om_mention',chat_id:groupId,sender:{id:'ou_peer',sender_type:'user'},create_time:h.now()+10,msg_type:'text',body:{content:'{"text":"请审阅"}'}};
 for(const [i,mentions] of [[],[{id:'all',id_type:'open_id'}],[{id:'ou_fixture_owner',id_type:'user_id'}],[{id:'ou_other',id_type:'open_id'}]].entries()){
  h.fixture.state.records.push(normalizeMessage({...raw,message_id:'om_other_'+i,mentions,body:{content:'{"text":"@我 @所有人"}'}}));
 }
 h.put('om_ack','收到！',g);await h.poll();assert.equal(h.requests.length,0);
 await h.pass('agent.configure',{enabled:false});
 h.fixture.state.records.push(normalizeMessage({...raw,create_time:h.now()+10,mentions:[{id:'ou_fixture_owner',id_type:'open_id'}]}));
 h.put('om_first','关于明天');h.put('om_second','什么时候开始？');await h.poll();
 assert.equal(h.service.store().listMessages(groupId).length,6);
 assert.equal(h.requests.length,0);assert.equal(h.service.snapshot().agent.tasks.length,0);
 await h.pass('agent.configure',{enabled:true});await h.service.settle();
 assert.equal(h.requests.length,2);assert.equal(h.pending().length,2);
 assert.ok(h.pending().some(a=>a.arguments.parentMessageId==='om_second'));
 assert.ok(h.pending().some(a=>a.arguments.parentMessageId==='om_mention'));
 assert.equal(h.fixture.state.writes,0);
});
test('automatic handoff lasts until a new peer turn after 30 minutes of silence, explicit handoff persists',async t=>{
 const h=await activeInbox(t);
 h.put('om_start','哪里开会？');await h.poll();
 const draft=h.pending()[0];assert.ok(draft);
 h.put('om_self','三层',{sender:{type:'user',id:'ou_fixture_owner'}});await h.poll();
 assert.equal(h.pending().length,0);
 assert.equal((await h.call('approvals.decide',{approvalId:draft.approvalId,decision:'approve'})).ok,false);
 h.put('om_soon','几点？');await h.poll();assert.equal(h.requests.length,1);
 h.advance(1800001);h.put('om_later','新问题');await h.poll();assert.equal(h.requests.length,2);
 await h.pass('agent.takeover',{chatId:CHAT,takenOver:true});h.advance(1800001);h.put('om_again','下个问题');await h.poll();
 assert.equal(h.requests.length,2);assert.equal(h.pending().length,0);assert.equal(h.fixture.state.writes,0);
});

test('inbox decisions and results stay outside work until explicitly saved, answer cannot send',async t=>{
 const h=await activeInbox(t,(_,n)=>({role:'assistant',content:n===1?'{"decision":"你希望怎么安排？"}':'建议明天。'}));
 h.put('om_question','什么时候见面？');await h.poll();const task=h.service.snapshot().agent.tasks[0];
 const data={taskId:task.taskId,version:task.informationVersion};
 assert.equal(task.question,'你希望怎么安排？');assert.equal(h.pending().length,0);
 assert.equal((await h.pass('tasks.work',{})).data.total,0);
 await h.pass('tasks.inbox',{...data,action:'answer',note:'明天'});await h.service.settle();
 assert.equal(h.pending().length,1);assert.match(h.requests[1].messages[1].content,/明天/);
 assert.equal((await h.call('tasks.inbox',{...data,action:'dismiss',note:''})).ok,false);
 const save={...data,version:data.version+1,action:'save',note:''};
 await h.pass('tasks.inbox',save);await h.pass('tasks.inbox',save);
 assert.equal((await h.pass('tasks.work',{})).data.total,1);
 assert.equal(h.requests.length,2);assert.equal(h.fixture.state.writes,0);
});
test('local commitments and progress come from the owner, never from an unaccepted request',async t=>{
 const h=await activeInbox(t),self={sender:{type:'user',id:'ou_fixture_owner'}};
 h.put('om_request','请你周五把报告给我！');h.put('om_doubt','我看看',self);await h.poll();
 const work=async()=> (await h.pass('tasks.work',{})).data.tasks;
 assert.equal((await work()).length,0);
 h.put('om_commit','我明天把报告给你',self);await h.poll();
 let items=await work();assert.equal(items.length,1);assert.ok(items[0].dueDay);assert.equal(items[0].owner,'我');
 h.put('om_progress','报告还需要补一份附件');h.put('om_confirm','我明天把报告给你',self);await h.poll();
 items=await work();assert.equal(items.length,1);assert.equal(items[0].source.messageIds.length,3);
 h.put('om_other','你先整理，我明天验收。',self);await h.poll();assert.equal((await work()).length,2);
 assert.equal(h.requests.length,0);assert.equal(h.fixture.state.writes,0);
 await h.pass('tasks.control',{taskId:items[0].taskId,action:'complete'});
 assert.equal((await work()).find(x=>x.taskId===items[0].taskId).status,'completed');
});

const proposals=async h=>(await h.pass('memory.list',{section:'proposals'})).data.memories;
const scheduleFor=h=>({hour:(new Date(h.now()).getHours()+1)%24,weekDay:0,modelFingerprint:h.model.fingerprint,enabled:true});
const learningReply=(indices=[0])=>({role:'assistant',content:JSON.stringify({notes:[
 {category:'style',text:'先给结论。',indices,conflict:false},
 {category:'knowledge',text:'项目需要复核。',indices,conflict:false},
 {category:'habit',text:'先确认期限。',indices,conflict:true}
]})});
test('manual learning takes one approved batch before the schedule without a daily ceiling',async t=>{
 const h=await activeInbox(t,()=>learningReply()),self={sender:{type:'user',id:'ou_fixture_owner'}};
 const now={modelFingerprint:h.model.fingerprint},cfg=scheduleFor(h);
 assert.equal((await h.call('agent.learnNow',now)).ok,false);
 await h.pass('agent.learning',cfg);
 await h.pass('agent.configure',{enabled:false});
 h.put('om_1','能答复吗？');h.put('om_s1','可以，先确认下期限。',self);
 await h.poll();await h.service.settle();
 assert.equal(h.service.snapshot().agent.learning.manualCount,1);
 assert.equal(h.requests.length,0);
 await h.pass('agent.configure',{enabled:true});await h.service.settle();
 assert.equal(h.requests.length,0);
 assert.equal((await h.call('agent.learnNow',{modelFingerprint:'0'.repeat(64)})).ok,false);
 await h.pass('agent.learnNow',now);await h.service.settle();
 const a=h.service.snapshot().agent;
 assert.equal(h.requests.length,1);assert.deepEqual(h.requests[0].tools.map(x=>x.name),['memory_search']);
 assert.equal(a.learning.running,false);assert.ok(!('used' in a.learning)&&!('limit' in a.learning));assert.equal(a.learning.hour,cfg.hour);
 assert.equal(a.learning.ready,0);assert.equal(a.memories.length,0);assert.equal((await proposals(h)).length,3);
 assert.equal(a.policies.find(p=>p.chatId===CHAT).takenOver,true);
 assert.equal(a.tasks.find(t=>t.learning).learning.manual,true);
 for(let i=2;i<=7;i++){
  h.put('om_'+i,'今天可以吗？');h.put('om_s'+i,'行。先对齐时间。'+i,self);
  await h.poll();await h.service.settle();
  assert.equal(h.service.snapshot().agent.learning.messages,1);
  await h.pass('agent.learnNow',now);await h.service.settle();
  assert.equal(h.requests.length,i);
 }
 assert.equal(h.service.snapshot().agent.memories.length,0);
 assert.equal((await proposals(h)).length,3);
});
test('reconfirming a new learning model collects only new local samples while processing is paused and the old default is expired', async t=>{
 const h=await activeInbox(t,()=>learningReply());
 await h.pass('agent.configure',{enabled:false});
 await h.pass('agent.learning',scheduleFor(h));
 const s=h.service,account=s.activeKey,policy=s.agent.storage.policy(account,CHAT);
 const current={...h.model,fingerprint:'e'.repeat(64)};
 s.modelMetadata=current;
 s.agent.storage.savePolicy({...policy,expiresAtMs:h.now()-1});
 assert.equal((await h.call('agent.learning',scheduleFor(h))).ok,false);
 const cfg={...scheduleFor(h),modelFingerprint:current.fingerprint};
 await h.pass('agent.learning',cfg);
 h.put('om_q','进度如何？');h.put('om_a','可以，先确认下期限。',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();
 const a=s.snapshot().agent;
 assert.equal(a.learning.ready,1);assert.equal(a.learning.modelFingerprint,current.fingerprint);
 assert.equal(a.enabled,false);assert.equal(h.requests.length,0);assert.equal(h.fixture.state.writes,0);
 assert.ok(s.agent.storage.policy(account,CHAT).expiresAtMs<h.now());
 await h.pass('agent.drafts',{confirm:true,grantId:s.globalRead().grantId,modelFingerprint:current.fingerprint});
 await s.settle();assert.equal(h.requests.length,0);
 h.advance(3600000);s.agent.kick();await s.settle();
 assert.equal(h.requests.length,1);assert.equal(h.requests[0].modelFingerprint,current.fingerprint);
 assert.equal(s.snapshot().agent.learning.ready,0);assert.equal(h.fixture.state.writes,0);
});

test('scheduled summaries collect original replies without drafts, survive processing pause and never release a handoff',async t=>{
 const h=await activeInbox(t,()=>learningReply([0,1])),self={sender:{type:'user',id:'ou_fixture_owner'}};
 await h.pass('agent.configure',{enabled:false});await h.pass('agent.learning',scheduleFor(h));
 h.put('om_1','能答复吗？');h.put('om_s1','可以，先确认下期限。',self);
 h.put('om_2','今天可以吗？');h.put('om_s2','行。先对齐时间。',self);
 await h.poll();h.advance(3600000);await h.service.agent.kick();await h.service.settle();
 assert.equal(h.service.store().listMessages(CHAT).length,4);assert.equal(h.requests.length,0);
 assert.equal(h.service.snapshot().agent.learning.ready,2);
 assert.equal(h.service.snapshot().agent.learning.messages,2);
 assert.equal(h.service.snapshot().agent.learning.outcomes,0);
 const samplePage=(await h.pass('memory.list',{section:'samples',offset:0,limit:1})).data;
 assert.equal(samplePage.total,2);assert.equal(samplePage.samples[0].text,'可以，先确认下期限。');
 await h.pass('agent.configure',{enabled:true});await h.service.settle();
 const a=h.service.snapshot().agent;
 assert.equal(h.requests.length,1);assert.deepEqual(h.requests[0].tools.map(t=>t.name),['memory_search']);
 assert.equal(JSON.parse(h.requests[0].messages[1].content).length,2);
 assert.equal(a.policies.find(p=>p.chatId===CHAT).takenOver,true);
 assert.equal(a.memories.length,0);assert.equal((await proposals(h)).length,3);assert.ok(!('used' in a.learning)&&!('limit' in a.learning));assert.equal(a.learning.ready,0);
 const queued=await proposals(h);
 assert.ok(queued.every(m=>m.pending));
 const style=queued.find(m=>m.category==='style');assert.equal(style.observations,2);
 assert.deepEqual(style.allowedChatIds,[CHAT]);
 assert.equal(h.service.snapshot().data.memoryCount,0);
 assert.equal(h.service.snapshot().data.proposalCount,3);
 assert.equal((await h.call('memory.manage',{memoryId:style.memoryId,action:'global'})).ok,false);
 await h.pass('memory.manage',{memoryId:style.memoryId,action:'confirm'});
 assert.equal((await h.call('memory.manage',{memoryId:style.memoryId,action:'confirm'})).ok,false);
 assert.equal(h.service.snapshot().data.memoryCount,1);
 await h.pass('memory.manage',{memoryId:style.memoryId,action:'global'});
 assert.equal((await h.call('memory.manage',{memoryId:queued.find(m=>m.category==='knowledge').memoryId,action:'global'})).ok,false);
 await h.pass('memory.manage',{memoryId:style.memoryId,action:'disable'});
 assert.equal(h.service.snapshot().agent.memories.find(m=>m.memoryId===style.memoryId).disabled,true);
 assert.equal((await h.pass('tasks.work',{})).data.total,0);
 assert.equal(h.pending().length,0);assert.equal(h.fixture.state.writes,0);
 await h.pass('runtime.pause',{paused:true});await h.pass('data.deleteBodies',{});
 assert.equal(h.service.db.prepare('select count(*) n from agent_samples').get().n,0);
 assert.equal(h.service.snapshot().agent.memories.length,0);
});
test('standalone owner messages enter scheduled learning directly and model output cannot cause an action',async t=>{
 const h=await activeInbox(t,()=>({role:'assistant',content:null,toolCalls:[{id:'x',name:'messages_reply',arguments:{text:'x'}}]}));
 const settings=scheduleFor(h);await h.pass('agent.learning',settings);
 h.put('om_solo','主动发起的新话题。',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();
 const learning=h.service.snapshot().agent.learning;
 assert.equal(learning.ready,1);assert.ok(!('candidates' in learning));assert.equal(h.requests.length,0);
 const [sample]=(await h.pass('memory.list',{section:'samples'})).data.samples;
 assert.equal(sample.text,'主动发起的新话题。');
 assert.equal((await h.call('memory.samples',{sampleIds:[sample.sampleId],confirm:true})).ok,false);
 assert.equal((await h.call('tasks.review',{taskId:'retired',confirm:true})).ok,false);
 h.advance(3600000);h.service.agent.kick();await h.service.settle();
 assert.equal(h.requests.length,1);assert.equal(h.pending().length,0);assert.equal(h.service.snapshot().agent.memories.length,0);
 assert.deepEqual(JSON.parse(h.requests[0].messages[1].content),[{actual:sample.text,styleOnly:true}]);
 assert.equal((await proposals(h)).length,0);
 assert.equal(h.fixture.state.writes,0);
 await h.pass('agent.learning',{...settings,enabled:false,modelFingerprint:null});
 await h.pass('agent.learning',settings);await h.service.settle();
 assert.ok(!('used' in h.service.snapshot().agent.learning));assert.equal(h.requests.length,1);
});
test('unquoted late replies only support style and an explicit older parent still supplies context',async t=>{
 const h=await activeInbox(t,()=>learningReply()),self={sender:{type:'user',id:'ou_fixture_owner'}};
 await h.pass('agent.configure',{enabled:false});
 await h.pass('agent.learning',{...scheduleFor(h),scheduled:false});
 h.put('om_old','上午的会几点？');await h.poll();h.advance(1800001);
 h.put('om_topic','下午有个新议题。',self);
 h.put('om_quote','十点开始。',{...self,parentId:'om_old'});await h.poll();
 assert.equal(h.service.snapshot().agent.learning.ready,2);
 await h.pass('agent.learnNow',{modelFingerprint:h.model.fingerprint});await h.service.settle();
 assert.equal(h.requests.length,1);
 assert.deepEqual(JSON.parse(h.requests[0].messages[1].content),[
  {actual:'下午有个新议题。',styleOnly:true},{actual:'十点开始。',incoming:'上午的会几点？'}
 ]);
 const pending=await proposals(h);
 assert.deepEqual(pending.map(x=>x.category),['style']);assert.equal(pending[0].pending,true);
 assert.equal(h.service.snapshot().data.memoryCount,0);
 await h.pass('memory.manage',{memoryId:pending[0].memoryId,action:'confirm'});
 assert.equal(h.service.snapshot().data.memoryCount,1);assert.equal(h.fixture.state.writes,0);
});
test('unmodified proposals are not training examples, revoked or expired reads cannot power summaries',async t=>{
 const h=await activeInbox(t),self={sender:{id:'ou_fixture_owner',type:'user'}};
 await h.pass('agent.learning',scheduleFor(h));h.put('om_d','几点？');await h.poll();
 const reply=h.pending()[0];assert.ok(reply);
 h.put('om_echo',reply.arguments.text,self);await h.poll();
 assert.equal(h.service.snapshot().agent.learning.ready,0);
 h.put('om_s','这是我手动给出的答案。',self);await h.poll();
 assert.equal(h.service.snapshot().agent.learning.ready,1);
 await h.pass('reading.revoke',{grantId:h.service.globalRead().grantId});h.advance(3600000);
 h.service.agent.kick();await h.service.settle();
 assert.equal(h.requests.length,1);assert.equal(h.fixture.state.writes,0);
});

test('the same short text in a later turn is not suppressed by an old model draft',async t=>{
 const h=await activeInbox(t,()=>({role:'assistant',content:'收到。'})),self={sender:{id:'ou_fixture_owner',type:'user'}};
 await h.pass('agent.learning',{...scheduleFor(h),scheduled:false});
 h.put('om_first','请看第一版。');await h.poll();
 assert.equal(h.pending()[0].arguments.text,'收到。');
 h.put('om_match','收到。',self);await h.poll();
 assert.equal(h.service.snapshot().agent.learning.ready,0);
 h.put('om_second','再看下第二版。');h.put('om_me','收到。',self);await h.poll();
 assert.equal(h.service.snapshot().agent.learning.ready,1);
 assert.equal(h.requests.length,1);assert.equal(h.fixture.state.writes,0);
});

test('legacy unmentioned group proposals retire while processing is paused, capture stays local and deduplicated',async t=>{
 const h=await activeInbox(t);
 h.put('om_legacy','关于明天的安排',{chatId:groupId,mentionOpenIds:['ou_fixture_owner']});await h.poll();
 assert.equal(h.pending().length,1);
 await h.pass('agent.configure',{enabled:false});
 h.service.store().db.prepare("update messages set message_json=json_remove(message_json,'$.mentionOpenIds') where message_id=?").run('om_legacy');
 h.service.agent.recheckInbox();
 assert.equal(h.pending().length,0);assert.equal(h.requests.length,1);
 assert.equal(h.service.snapshot().agent.tasks[0].status,'cancelled');
 const message={chatId:groupId,messageId:'om_legacy'};
 assert.equal((await h.call('tasks.capture',{...message,text:'forged'})).ok,false);
 await h.pass('tasks.capture',message);await h.pass('tasks.capture',message);
 const rows=(await h.pass('tasks.work',{})).data.tasks;
 assert.equal(rows.length,1);assert.equal(rows[0].title,'关于明天的安排');
 assert.equal(h.requests.length,1);assert.equal(h.fixture.state.writes,0);
});
test('weekly upkeep merges suggestions, retires stale notes and preserves confirmed memories',async t=>{
 const h=await activeInbox(t,()=>learningReply());
 const cfg=scheduleFor(h);await h.pass('agent.learning',cfg);
 for(const chatId of [groupId,CHAT]){
  h.put('om_in_'+chatId,'确认范围？',{chatId});
  h.put('om_me_'+chatId,'先看一下清单。',{chatId,sender:{type:'user',id:'ou_fixture_owner'}});
 }
 await h.poll();h.advance(3600000);h.service.agent.kick();await h.service.settle();
 const a=h.service.snapshot().agent;
 await h.service.agent.kick();await h.service.settle();
 assert.equal(h.requests.length,2);assert.equal(h.service.snapshot().agent.learning.ready,0);
 const style=(await proposals(h)).find(m=>m.category==='style');
 const journal=h.service.agent.journal,account=h.service.activeKey,storage=h.service.agent.storage;
 await h.pass('memory.manage',{memoryId:style.memoryId,action:'confirm'});
 const dup=(await proposals(h))[0];
 storage.saveProposal({...dup,memoryId:randomUUID(),source:{...dup.source,messageIds:['om_dup']}});
 assert.equal((await proposals(h)).length,6);
 h.advance(8*86400000);journal.maintenance(account);
 assert.equal((await proposals(h)).length,5);
 assert.ok((await proposals(h)).find(m=>m.memoryId===dup.memoryId).source.messageIds.includes('om_dup'));
 assert.deepEqual(Object.keys(storage.get('maintenance:'+account)),['weekly']);
 h.advance(130*86400000);journal.maintenance(account);
 assert.ok(h.service.snapshot().agent.memories.find(m=>m.memoryId===style.memoryId&&!m.disabled));
 assert.equal((await proposals(h)).length,0);
 assert.ok(storage.proposals(account).every(m=>m.disabled));
 assert.equal(h.fixture.state.writes,0);
});

test('overview collection pause keeps its authorization and independent agent through a restart', async t=>{
 const h=await activeInbox(t);
 const original=h.service.globalRead(), grantId=original.grantId;
 const command=paused=>h.pass('reading.pause',{grantId,paused});
 const policy=h.service.snapshot().agent.defaultPolicy;
 assert.equal((await h.call('reading.pause',{grantId:'other',paused:true})).ok,false);
 assert.equal((await h.call('reading.pause',{grantId,paused:'yes'})).ok,false);
 await command(true);
 assert.equal(h.service.snapshot().agent.enabled,true);
 assert.equal(h.service.inbox.current(),null);
 assert.equal((await h.call('reading.run',{chatId:CHAT,grantId})).ok,false);
 h.put('om_wait','等恢复后再看。');
 await h.poll();
 assert.equal(h.fixture.state.reads.length,0);
 await h.reopen();await h.connect();
 assert.equal(h.service.globalRead().collectionPaused,true);
 assert.deepEqual(h.service.snapshot().agent.defaultPolicy,policy);
 await h.pass('runtime.pause',{paused:true});
 assert.equal((await h.call('reading.pause',{grantId,paused:false})).ok,false);
 await h.pass('runtime.pause',{paused:false});
 assert.equal(h.service.inbox.current(),null);
 await h.pass('agent.configure',{enabled:false});
 await command(false);
 assert.deepEqual(h.service.globalRead(),{...original,collectionPaused:false});
 await h.poll();
 assert.equal(h.service.store().listMessages(CHAT).filter(m=>m.messageId==='om_wait').length,1);
 assert.equal(h.service.snapshot().agent.enabled,false);
 assert.equal(h.requests.length,0);
 assert.equal(h.fixture.state.writes,0);
 await h.pass('reading.revoke',{grantId});
 assert.equal((await h.call('reading.pause',{grantId,paused:false})).ok,false);
});

test('overview aggregates unique peer deliveries, excludes baselines and owners, rolls over and drops deleted bodies',async t=>{
 const h=await harness(t);await startListening(h);
 const {service,fixture}=h,owner=service.store().binding.userOpenId;
 const traffic=()=>service.snapshot().data.traffic;
 const at=h.now()+200;
 const row=(id,fields={})=>({...syntheticMessage({id,atMs:at,text:'PRIVATE_BODY'}),...fields});
 fixture.state.records.push(row('om_direct'),row('om_own',{sender:{id:owner,type:'user'}}),
   row('om_mention',{chatId:groupId,mentionOpenIds:[owner,owner]}),row('om_other',{chatId:groupId,mentionOpenIds:['ou_someone']}),
   row('om_system',{msgType:'system',sender:{id:null,type:'system'}}),row('om_withdrawn',{deleted:true}));
 await advanceInbox(h);await advanceInbox(h);
 const data=traffic();
 assert.equal(data.activeToday,2);assert.equal(data.activeWeek,2);
 assert.deepEqual(data.hours[new Date(at).getHours()],{p2p:1,group:2,mentions:1});
 assert.equal(data.days.at(-1).group,2);
 assert.doesNotMatch(JSON.stringify(data),/PRIVATE_BODY|ou_|oc_|om_/);
 await advanceInbox(h,86400000);
 assert.equal(traffic().activeToday,0);assert.equal(traffic().activeWeek,2);
 assert.equal(traffic().days.at(-2).p2p,1);
 await h.pass('data.deleteBodies');
 assert.equal(traffic().activeWeek,0);
});

test('overview includes real open commitments beyond the 100-row activity window and never counts inbox or internal tasks',async t=>{
 const h=await activeInbox(t);
 h.put('om_request','周三能确认吗？');await h.poll();
 const db=h.service.agent.storage,account=h.service.activeKey;
 const task=db.tasks(account)[0];
 assert.ok(task.businessKey.startsWith('inbox:'));
 const save=(key,dueAtMs,extra={})=>db.saveTask({...task,businessKey:key,taskId:randomUUID(),title:key,dueAtMs,...extra});
 save('work:due',h.now()+12000);
 save('work:later',h.now()+48000);
 save('work:done',h.now()+1000,{status:'completed'});
 save('work:cancelled',h.now()+800,{status:'cancelled'});
 save('work:gone',h.now()+1000,{bodyDeleted:true});
 for(let i=0;i<102;i++)save('learning:'+i,null);
 save('review:test',null);
 const report=h.service.snapshot().agent.overview;
 assert.equal(report.openCount,2);assert.equal(report.dueToday,2);
 assert.deepEqual(report.upcoming.map(t=>t.title),['work:due','work:later']);
 assert.equal(h.fixture.state.writes,0);
});

test('one manual batch runs while processing and scheduled summaries are off, with no automated work or changed policy',async t=>{
 const h=await activeInbox(t,()=>learningReply()),s=h.service;
 await h.pass('agent.configure',{enabled:false});
 await h.pass('agent.learning',{...scheduleFor(h),scheduled:false});
 h.put('om_1','时间？');h.put('om_2','明天上午。',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();await s.settle();
 const before=s.snapshot().agent;
 assert.equal(before.learning.manualCount,1);assert.equal(before.learning.confirmation,undefined);
 assert.equal(before.learning.scheduled,false);
 await h.pass('runtime.pause',{paused:true});
 assert.equal((await h.call('agent.learnNow',{modelFingerprint:h.model.fingerprint})).ok,false);
 await h.pass('runtime.pause',{paused:false});
 await h.pass('agent.learnNow',{modelFingerprint:h.model.fingerprint});await s.settle();
 const a=s.snapshot().agent;
 assert.equal(a.enabled,false);assert.equal(a.learning.ready,0);assert.ok(!('used' in a.learning)&&!('limit' in a.learning));
 assert.deepEqual(a.policies,before.policies);
 assert.equal(a.memories.length,0);assert.equal((await proposals(h)).length,3);assert.equal(h.requests.length,1);assert.equal(h.fixture.state.writes,0);
 h.put('om_3','怎么办？');h.put('om_4','开会再说。',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();h.advance(3600000);await h.pass('agent.configure',{enabled:true});await s.settle();
 assert.equal(h.requests.length,1);assert.equal(s.snapshot().agent.learning.ready,1);
});
test('expired inherited processing needs a single scoped confirmation and cannot resume any conversation',async t=>{
 const h=await activeInbox(t,()=>learningReply()),s=h.service,account=s.activeKey;
 await h.pass('agent.configure',{enabled:false});
 const p=s.agent.storage.policy(account,CHAT);
 const old={...p,expiresAtMs:h.now()-1};s.agent.storage.savePolicy(old);
 const current={...h.model,fingerprint:'b'.repeat(64)};s.modelMetadata=current;
 const now={modelFingerprint:current.fingerprint};
 await h.pass('agent.learning',{...scheduleFor(h),...now});
 h.put('om_1','讨论时间？');h.put('om_2','明天上午。',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();await s.settle();
 const first=s.snapshot().agent.learning;
 assert.match(first.confirmation,/^[0-9a-f]{64}$/);
 assert.equal((await h.call('agent.learnNow',now)).ok,false);
 h.put('om_3','在哪？');h.put('om_4','线上。',{sender:{type:'user',id:'ou_fixture_owner'}});await h.poll();
 assert.equal((await h.call('agent.learnNow',{...now,confirmation:first.confirmation})).ok,false);
 const confirmation=s.snapshot().agent.learning.confirmation;
 assert.notEqual(confirmation,first.confirmation);
 assert.equal(h.requests.length,0);
 await h.pass('agent.learnNow',{...now,confirmation});await s.settle();
 assert.equal(h.requests.length,1);assert.equal(h.requests[0].modelFingerprint,current.fingerprint);
 assert.equal(s.snapshot().agent.learning.ready,0);assert.equal(s.snapshot().agent.enabled,false);
 assert.deepEqual(s.agent.storage.policy(account,CHAT),old);
 assert.equal((await h.call('agent.learnNow',{...now,confirmation})).ok,false);
 assert.equal(h.fixture.state.writes,0);
});

test('one scheduled slot drains multiple batches for a chat and does not replay their messages', async t=>{
 const h=await activeInbox(t,()=>learningReply(),50),self={sender:{type:'user',id:'ou_fixture_owner'}};
 await h.pass('agent.configure',{enabled:false});
 await h.pass('agent.learning',scheduleFor(h));
 for(let i=0;i<12;i++){
  h.put('om_ask'+i,'可以吗？');
  h.put('om_me'+i,'答复 '+i,self);
 }
 await h.poll();
 const summary=h.service.snapshot().agent.learning;
 assert.equal(summary.messages,12);assert.equal(summary.manualCount,10);
 const page=(await h.pass('memory.list',{section:'samples',offset:10,limit:10})).data;
 assert.equal(page.total,12);
 assert.deepEqual(page.samples.map(m=>m.text),['答复 10','答复 11']);
 h.advance(3600000);await h.pass('agent.configure',{enabled:true});await h.service.settle();
 await h.service.agent.kick();await h.service.settle();
 assert.deepEqual(h.requests.map(r=>JSON.parse(r.messages[1].content).length),[10,2]);
 assert.equal(h.service.snapshot().agent.learning.ready,0);
 assert.equal(h.service.snapshot().data.memoryCount,0);
 assert.equal(h.service.snapshot().data.proposalCount,3);
});
test('pending counts and the learning preview exclude unavailable sources and separate completed work',async t=>{
 const h=await activeInbox(t,()=>learningReply());
 await h.pass('agent.configure',{enabled:false});
 await h.pass('agent.learning',scheduleFor(h));
 h.put('om_scope','周五提交报告可以吗？');
 h.put('om_promise','我明天把报告给你',{sender:{type:'user',id:'ou_fixture_owner'}});
 await h.poll();
 await h.pass('tasks.capture',{chatId:CHAT,messageId:'om_scope'});
 const task=(await h.pass('tasks.work',{})).data.tasks[0];
 await h.pass('tasks.control',{taskId:task.taskId,action:'complete'});
 const counts=()=>{const c=h.service.snapshot().agent.learning;return [c.messages,c.outcomes,c.ready];};
 assert.deepEqual(counts(),[1,1,2]);
 h.service.store().db.prepare("UPDATE messages SET message_json=json_set(message_json,'$.bodyDeleted',1) WHERE message_id='om_promise'").run();
 assert.deepEqual(counts(),[0,1,1]);
 const page=(await h.pass('memory.list',{section:'samples'})).data;
 assert.equal(page.total,1);assert.equal(page.samples[0].source,'outcome');
 assert.equal(h.requests.length,0);
});

test('contextual replies let the model skip, ask or draft even for identical acknowledgements',async t=>{
 const results=['{"skip":true}','{"decision":"方便安排在哪一天？"}','周五可以。'];
 const h=await activeInbox(t,(_,n)=>({role:'assistant',content:results[n-1]}));
 h.put('om_thanks','谢谢');await h.poll();
 assert.equal(h.requests.length,1);
 const first=h.service.snapshot().agent.tasks[0];
 assert.equal(first.status,'completed');assert.equal(first.reason,'无需回复');assert.equal(h.pending().length,0);
 h.put('om_invite','能把你方便的时间发给我吗？');h.put('om_thanks_again','谢谢');await h.poll();
 assert.equal(h.requests.length,2);
 const turn=JSON.parse(h.requests[1].messages[1].content);
 assert.deepEqual(turn.messages.map(m=>[m.text,m.current]),[['谢谢',false],['能把你方便的时间发给我吗？',true],['谢谢',true]]);
 assert.equal(turn.latestMessageId,'om_thanks_again');
 const question=h.service.snapshot().agent.tasks.find(task=>task.status==='waiting_owner');
 assert.equal(question.question,'方便安排在哪一天？');assert.equal(h.pending().length,0);
 await h.pass('tasks.inbox',{action:'answer',taskId:question.taskId,version:question.informationVersion,note:'周五'});
 await h.service.settle();
 assert.equal(JSON.parse(h.requests[2].messages[1].content).ownerNote,'周五');
 assert.equal(h.pending()[0].arguments.parentMessageId,'om_thanks_again');
 assert.equal((await h.pass('tasks.work',{})).data.total,0);assert.equal(h.fixture.state.writes,0);
});

test('contextual replies keep the prior speaker and invalidate a stale proposal when a short follow-up closes the turn',async t=>{
 const h=await activeInbox(t,(_,n)=>({role:'assistant',content:n===1?'这是你要的会议号。':'{"skip":true}'}));
 h.put('om_me','确认参加后我给你会议号。',{sender:{id:'ou_fixture_owner',type:'user'}});await h.poll();
 h.advance(1800001);
 h.put('om_accepted','好的');await h.poll();
 assert.equal(h.requests.length,1);
 const input=JSON.parse(h.requests[0].messages[1].content);
 assert.deepEqual(input.messages.map(m=>[m.speaker,m.current]),[['me',false],['peer1',true]]);
 assert.doesNotMatch(h.requests[0].messages[1].content,/ou_fixture_/);
 const old=h.pending()[0];assert.equal(old.arguments.parentMessageId,'om_accepted');
 h.put('om_found','我找到邀请了');h.put('om_ack_close','收到！');await h.poll();
 assert.equal(h.requests.length,2);assert.equal(h.pending().length,0);
 const task=h.service.snapshot().agent.tasks.find(task=>task.taskId===old.taskId);
 assert.equal(task.status,'completed');assert.equal(task.reason,'无需回复');
 assert.equal((await h.call('approvals.decide',{approvalId:old.approvalId,decision:'approve'})).ok,false);
 assert.equal(h.fixture.state.writes,0);
});

test('contextual replies retain the opening question and final conclusion within one bounded inference',async t=>{
 const h=await activeInbox(t,()=>({role:'assistant',content:'{"skip":true}'}));
 h.put('om_start_long','需要你确认一下接口吗？');
 for(let n=0;n<6;n++)h.put('om_progress_'+n,'更新进度 '+n+'。'+'已检查。'.repeat(210));
 h.put('om_conclusion','最终结果：'+'检查通过。'.repeat(340)+'已经解决，你不用再确认了。');
 await h.poll();
 assert.equal(h.requests.length,1);
 const {messages,tools}=h.requests[0],turn=JSON.parse(messages[1].content);
 assert.equal(turn.messages.length,8);assert.ok(turn.messages.every(m=>m.current));
 assert.equal(turn.messages[0].text,'需要你确认一下接口吗？');
 assert.match(turn.messages.at(-1).text,/^最终结果：.*….*已经解决，你不用再确认了。$/);
 assert.ok(turn.messages.reduce((n,m)=>n+m.text.length,0)<=4800);
 assert.ok(Buffer.byteLength(JSON.stringify({messages,tools}))<=24000);
 assert.equal(h.service.snapshot().agent.tasks[0].reason,'无需回复');
 assert.equal(h.pending().length,0);assert.equal(h.fixture.state.writes,0);
});

test('contextual replies consider a short group mention and distinguish the other speakers as background',async t=>{
 const h=await activeInbox(t),g={chatId:groupId};
 h.put('om_group_background','会议资料在群文件里。',{...g,sender:{type:'user',id:'ou_another'}});
 h.put('om_group_short','收到',{...g,mentionOpenIds:['ou_fixture_owner']});await h.poll();
 assert.equal(h.requests.length,1);
 const turn=JSON.parse(h.requests[0].messages[1].content);
 assert.equal(turn.chatType,'group');
 assert.deepEqual(turn.messages.map(m=>[m.speaker,m.current]),[['peer1',false],['peer2',true]]);
 assert.equal(h.pending()[0].arguments.parentMessageId,'om_group_short');assert.equal(h.fixture.state.writes,0);
});

test('contextual replies bound a burst without losing its first and last messages or splitting emoji',async t=>{
 // Four five-message pages fit the production read window.
 const h=await activeInbox(t,()=>({role:'assistant',content:'{"skip":true}'}),5);
 for(let n=0;n<19;n++)h.put('om_burst_'+n,'开头'+'🌧️"\\'.repeat(190)+'结尾');
 await h.poll();
 assert.equal(h.requests.length,1);
 const {messages,tools}=h.requests[0],turn=JSON.parse(messages[1].content);
 assert.equal(turn.messages.length,16);
 assert.equal(turn.messages[0].messageId,'om_burst_0');
 assert.equal(turn.messages.at(-1).messageId,'om_burst_18');
 assert.ok(turn.messages.every(m=>m.text.isWellFormed()&&m.text.startsWith('开头')&&m.text.endsWith('结尾')));
 assert.ok(Buffer.byteLength(JSON.stringify({messages,tools}))<=24000);
 assert.equal(h.fixture.state.writes,0);
});
