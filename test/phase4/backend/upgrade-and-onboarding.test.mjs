import { LEGACY_BUDGET as DEFAULT_BUDGET } from './legacy-policy.mjs';
import { syntheticRuntimeEnvironment } from './owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { ClientService } from '../../../src/client/service.mjs';
import { StateStore } from '../../../src/state/store.js';
import { bindingKey } from '../../../src/contracts.js';
import { digest } from '../../../src/agent/schema.mjs';
import { fixtureAdapter, syntheticChats } from '../../phase2/fixtures.mjs';

const NOW = 1795500000000, CHAT = syntheticChats[0].chatId;
const BINDING = { platform: 'feishu', tenantId: 'fixture_tenant', appId: 'cli_fixture', userOpenId: 'ou_fixture_owner', configInstance: '00000000-0000-4000-8000-000000000001' };
const ACCOUNT = bindingKey(BINDING);
function directory(t, label) {
  mkdirSync('.local/phase4-test', { recursive: true, mode: 0o700 });
  const dir = mkdtempSync(resolve('.local/phase4-test', label + '-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}
function rows(db, name) { return db.prepare('SELECT * FROM ' + name + ' ORDER BY rowid').all(); }

test('representative stored business rows survive the message-schema upgrade and two restarts without new approvals, refunds or replay', async t => {
  const dataDir = directory(t, 'representative-upgrade'), fixture = fixtureAdapter({ now: () => NOW });
  let modelCalls = 0, credentialCalls = 0;
  const options = { dataDir, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic-managed/lark-cli', now: () => NOW, adapterFactory: fixture.factory,
    modelClient: { async complete() { modelCalls++; assert.fail('Upgrade must not infer'); } },
    credentialStore: { async get() { credentialCalls++; assert.fail('Upgrade must not read credentials'); } } };
  let service = new ClientService(options);
  t.after(() => service.shutdown());
  service.persistence.set('configInstance', BINDING.configInstance);
  service.db.prepare('INSERT INTO accounts VALUES (?,?)').run(ACCOUNT, JSON.stringify(BINDING));
  service.persistence.set('activeKey', ACCOUNT);
  service.persistence.set('paused', true);
  service.connection = { ...service.connection, configState: 'ready', oauthState: 'complete', identityState: 'verified', sharedStorageAccepted: true, scopeGranted: ['im:chat:read', 'im:message'], sessionId: 'fixture_session', attemptId: 'fixture_attempt', reason: null };
  service.persistence.set('connection', service.connection);
  const chat = { ...syntheticChats[0] }, permission = { selected: true, paused: true, marker: false, actions: { read_context: true, reply: false, search_documents: false, create_tasks: false }, decision: 'allowed', revision: 7, expiresAtMs: NOW + 3600000 };
  service.db.prepare('INSERT INTO discovered VALUES (?,?,?)').run(ACCOUNT, CHAT, JSON.stringify(chat));
  service.db.prepare('INSERT INTO permissions VALUES (?,?,?)').run(ACCOUNT, CHAT, JSON.stringify(permission));
  const grant = { grantId: 'fixture_grant', chatIds: [CHAT], expiresAtMs: NOW + 3600000, earliestReadSec: NOW / 1000 - 100, maxWindowsPerChat: 5, maxRequestsPerWindow: 3, maxMessagesPerWindow: 20, minIntervalMs: 1000 };
  service.db.prepare('INSERT INTO grants VALUES (?,?,?,?)').run(grant.grantId, ACCOUNT, JSON.stringify(grant), 'allowed');
  service.db.prepare('INSERT INTO usage VALUES (?,?,?,?,?)').run(grant.grantId, CHAT, 4, 9, NOW - 1000);
  const policy = { policyId: 'fixture_policy', accountKey: ACCOUNT, chatId: CHAT, version: 9, source: 'owner_gui', enabled: false, revoked: false, takenOver: true, expiresAtMs: NOW + 3600000, readGrantId: grant.grantId, modelConsent: true, modelFingerprint: 'f'.repeat(64), chatRevision: 7, actions: ['reply'], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [], budget: DEFAULT_BUDGET, usage: { modelCalls: 5, toolCalls: 3, tokens: 7080, writes: 2 }, reservedTokens: 6341, createdAtMs: NOW - 5000, activatedAtMs: NOW - 5000 };
  service.agent.storage.savePolicy(policy); service.agent.storage.set('enabled', false);
  const tasks = ['paused', 'cancelled', 'completed', 'unknown'].map((status, i) => ({ taskId: 'fixture_task_' + i, accountKey: ACCOUNT, chatId: CHAT, businessKey: 'fixture_business_' + i, status, title: 'Synthetic ' + status, instruction: 'Synthetic stored instruction', completionCriteria: 'Synthetic retained criterion', dueAtMs: NOW + 300000, source: { type: 'owner_gui', messageIds: ['om_fixture_peer'] }, informationVersion: 1, steps: [], usage: { modelCalls: 2, toolCalls: 1, tokens: 1000, writes: 1, unknownTokenReservations: 6341 }, createdAtMs: NOW, updatedAtMs: NOW }));
  for (const task of tasks) service.agent.storage.saveTask(task);
  service.db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run('fixture_frozen_call', tasks[3].taskId, policy.policyId, policy.version, 'failed', 6341, JSON.stringify({ known: false, protocol: 'codex-app-server', allowanceFrozen: true, reservedTokens: 6341 }), NOW);
  for (const [i, status] of ['accepted', 'verified', 'unknown'].entries()) {
    const op = { operationId: 'fixture_tool_' + i, taskId: tasks[3].taskId, accountKey: ACCOUNT, chatId: CHAT, businessKey: 'fixture_tool_business_' + i, toolName: 'messages_reply', status: 'executing', digest: 'a'.repeat(64), arguments: { chatId: CHAT, text: 'Synthetic outbound text', parentMessageId: null, sourceDocumentIds: [] }, policyId: policy.policyId, policyVersion: policy.version };
    service.agent.storage.saveOperation(op); service.agent.storage.finishOperation(op.operationId, status, { platformMessageId: 'om_fixture_write_' + i });
  }
  service.db.prepare('INSERT INTO agent_memories VALUES (?,?,?,?,?)').run('fixture_deleted_memory', ACCOUNT, CHAT, '{}', 1);
  service.db.prepare('INSERT INTO agent_memory_tombstones VALUES (?,?,?)').run(ACCOUNT, digest({ chatId: CHAT, text: 'Synthetic deleted memory' }), NOW);
  service.db.prepare('INSERT INTO agent_memory_source_tombstones VALUES (?,?,?)').run(ACCOUNT, CHAT, 'om_fixture_deleted_source');
  service.db.prepare('INSERT INTO requests VALUES (?,?,?,?,?,?)').run('fixture_request_tombstone', 'data.deleteBodies', 'b'.repeat(64), 'complete', null, NOW);
  writeFileSync(join(dataDir, 'external/v1/feishu/config/config.json'), JSON.stringify({ apps: [{ appId: BINDING.appId, name: 'vesivo', appSecret: { keychain: 'synthetic_reference_only' } }] }), { mode: 0o600 });
  const store = service.store(ACCOUNT); store.selectChat({ chatId: CHAT, chatType: 'p2p' }, { historyStartSec: NOW / 1000 - 100 });
  store.commitWindow({ chatId: CHAT, messages: [{ messageId: 'om_fixture_peer', chatId: CHAT, createTimeMs: NOW - 20000, msgType: 'text', sender: { id: 'ou_fixture_peer', type: 'user' }, text: 'Synthetic local message' }], endTimeSec: NOW / 1000 - 1, baseline: true, summary: { synthetic: true } });
  for (const [i, status] of ['accepted', 'verified', 'unknown'].entries()) {
    const op = store.prepareOperation({ operationId: 'fixture_message_' + i, chatId: CHAT, text: 'Synthetic outbound ' + i, parentMessageId: null, authorization: { approvalId: 'fixture_approval_' + i } });
    store.finishSend(op.operationId, { status, platformMessageId: status === 'unknown' ? null : 'om_fixture_sent_' + i });
  }
  // Explicitly emulate the published 0.3.0 message store protocol marker (zero).
  store.db.exec('PRAGMA user_version=0;');
  const clientTables = ['accounts', 'discovered', 'permissions', 'grants', 'usage', 'requests', 'agent_policies', 'agent_tasks', 'agent_calls', 'agent_operations', 'agent_memories', 'agent_memory_tombstones', 'agent_memory_source_tombstones'];
  const before = Object.fromEntries(clientTables.map(name => [name, rows(service.db, name)]));
  const messageBefore = Object.fromEntries(['bindings', 'chats', 'messages', 'operations', 'sync_runs'].map(name => [name, rows(store.db, name)]));
  const configBefore = readFileSync(join(dataDir, 'external/v1/feishu/config/config.json'));
  await service.shutdown();
  for (let restart = 0; restart < 2; restart++) {
    service = new ClientService(options);
    for (const name of clientTables) assert.deepEqual(rows(service.db, name), before[name], name);
    const snapshot = service.snapshot(), upgradedStore = service.store(ACCOUNT);
    for (const name of Object.keys(messageBefore)) assert.deepEqual(rows(upgradedStore.db, name), messageBefore[name], name);
    assert.equal(upgradedStore.db.prepare('PRAGMA user_version').get().user_version, 1);
    assert.equal(snapshot.connection.identityState, 'unverified'); assert.equal(snapshot.runtime.paused, true);
    assert.equal(snapshot.autonomousEnabled, false); assert.equal(snapshot.writesEnabled, false); assert.equal(snapshot.agent.enabled, false);
    assert.equal(snapshot.agent.policies[0].reservedTokens, 6341); assert.equal(snapshot.agent.policies[0].usage.tokens, 7080);
    assert.equal(snapshot.agent.tasks.find(task => task.status === 'cancelled').taskId, tasks[1].taskId);
    assert.equal(snapshot.agent.memories.length, 0);
    assert.deepEqual(readFileSync(join(dataDir, 'external/v1/feishu/config/config.json')), configBefore);
    assert.equal(service.persistence.get('configInstance'), BINDING.configInstance);
    await service.shutdown();
  }
  assert.equal(fixture.state.identifyCalls, 0); assert.equal(fixture.state.statusCalls, 0);
  assert.equal(fixture.state.reads.length, 0); assert.equal(fixture.state.discoveries.length, 0);
  assert.equal(fixture.state.writes, 0); assert.equal(modelCalls, 0); assert.equal(credentialCalls, 0);
});

test('the production first-connection path resumes its secure created attempt after restart without another registration or leaked secret', async t => {
  const dataDir = directory(t, 'first-connection'), fixture = fixtureAdapter({ now: () => NOW });
  const secure = new Map(), remote = [], saves = [], SECRET = 'SYNTHETIC_SECRET_STDIN_ONLY_PHASE4'; let secureReads = 0;
  const credentialStore = { async get(id) { secureReads++; return secure.get(id) ?? null; }, async set(id, value) { secure.set(id, value); }, async delete(id) { secure.delete(id); } };
  const registrationRequest = async form => {
    remote.push(form.action);
    return form.action === 'begin' ? { device_code: 'synthetic_registration_code', user_code: 'SYNTHETIC', expire_in: 600, interval: 1 } : { client_id: 'cli_fixture', client_secret: SECRET, user_info: { tenant_brand: 'feishu' } };
  };
  const runner = async ({ args, input }) => {
    if (args[0] === 'config' && args[1] === 'init') {
      saves.push({ args, input });
      if (saves.length === 1) return { exitCode: 5 };
      writeFileSync(join(dataDir, 'external/v1/feishu/config/config.json'), JSON.stringify({ apps: [{ appId: 'cli_fixture', name: 'vesivo', appSecret: { keychain: 'synthetic_reference_only' } }] }), { mode: 0o600 });
      return { exitCode: 0 };
    }
    if(args[0]==='config'&&args[1]==='set'){assert.deepEqual(args,['config','set','dpop','required']);const path=join(dataDir,'external/v1/feishu/config/config.json'),c=JSON.parse(readFileSync(path,'utf8'));c.apps[0].dpopMode='required';writeFileSync(path,JSON.stringify(c),{mode:0o600});return{exitCode:0};}
    assert.deepEqual(args.slice(0, 4), ['auth', 'login', '--no-wait', '--json']);
    return { exitCode: 0, stdout: JSON.stringify({ device_code: 'synthetic_oauth_code', verification_url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=SYNTHETIC', expires_in: 600 }) };
  };
  const options = { dataDir, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic-managed/lark-cli', now: () => NOW, adapterFactory: fixture.factory, credentialStore, registrationRequest, runner };
  let service = new ClientService(options);
  t.after(() => service.shutdown());
  const call = async (method, params) => { const reply = await service.handle({ requestId: randomUUID(), method, params, expectedRevision: service.revision }); assert.equal(reply.ok, true, JSON.stringify(reply)); return reply; };
  await call('connection.prepare', { acceptIndependentStorage: true }); await call('connection.start', { mode: 'create' }); await service.settle();
  assert.equal(service.snapshot().connection.configState, 'recovery_required');
  const attempt = service.snapshot().connection.attemptId;
  assert.equal(JSON.parse(secure.get(attempt)).stage, 'created'); assert.deepEqual(remote, ['begin', 'poll']);
  assert.doesNotMatch(JSON.stringify(service.snapshot()), new RegExp(SECRET));
  await service.shutdown(); const readsBeforeRestart = secureReads;
  service = new ClientService(options);
  assert.equal(secureReads, readsBeforeRestart); assert.deepEqual(remote, ['begin', 'poll']);
  assert.equal(service.snapshot().connection.attemptId, attempt); assert.equal(service.snapshot().connection.canOpenBrowser, false);
  await call('connection.start', { mode: 'restore' }); await service.settle();
  assert.equal(service.snapshot().connection.configState, 'ready'); assert.equal(service.snapshot().connection.oauthState, 'waiting_browser');
  assert.equal(service.snapshot().connection.attemptId, attempt); assert.deepEqual(remote, ['begin', 'poll']); assert.equal(secure.size, 0);
  assert.equal(saves.length, 2); for (const save of saves) { assert.equal(save.args.includes(SECRET), false); assert.equal(save.input, SECRET + '\n'); }
  assert.doesNotMatch(readFileSync(join(dataDir, 'external/v1/feishu/config/config.json'), 'utf8'), new RegExp(SECRET));
  await call('connection.cancel', {}); await service.shutdown();
  assert.equal(fixture.state.identifyCalls, 0); assert.equal(fixture.state.discoveries.length, 0); assert.equal(fixture.state.reads.length, 0); assert.equal(fixture.state.writes, 0);
  assert.equal(existsSync(join(dataDir, 'client.owner')), false);
});
