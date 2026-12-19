import { LEGACY_BUDGET as DEFAULT_BUDGET } from './legacy-policy.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { ClientService } from '../../../src/client/service.mjs';

import { fixtureAdapter, syntheticChats } from '../../phase2/fixtures.mjs';
import { syntheticRuntimeEnvironment } from './owned-runtime-fixture.mjs';

const NOW = 1795600000000;
const CHAT = syntheticChats[0].chatId;
const ACTIONS = { read_context: true, search_documents: false, reply: false, create_tasks: false };

async function fixture(t) {
  mkdirSync('.local/phase4-test', { recursive: true, mode: 0o700 });
  const dataDir = mkdtempSync(resolve('.local/phase4-test/expired-permission-'));
  let now = NOW, forbiddenCalls = 0;
  const platform = fixtureAdapter({ now: () => now });
  const service = new ClientService({ dataDir, environment: syntheticRuntimeEnvironment(dataDir), now: () => now,
    cliPath: '/synthetic-managed/not-executable', adapterFactory: platform.factory,
    connectionDriver: { async requireDpop() { return { ok: true }; } },
    runner: async () => { forbiddenCalls++; assert.fail('No real CLI in permission fixture'); },
    credentialStore: { async get() { forbiddenCalls++; assert.fail('No credential read'); } },
    modelClient: { cancelAll() {}, async complete() { forbiddenCalls++; assert.fail('No model call'); } },
    modelMetadata: { protocol: 'openai-chat-completions', fingerprint: 'f'.repeat(64), ready: true } });
  t.after(async () => { await service.shutdown(); assert.equal(forbiddenCalls, 0); rmSync(dataDir, { recursive: true, force: true }); });
  const call = (method, params, expectedRevision = service.revision) => service.handle({ requestId: randomUUID(), method, params, expectedRevision });
  for (const [method, params] of [['connection.prepare', { acceptIndependentStorage: true }], ['connection.start', { mode: 'restore' }], ['connection.confirmIdentity', {}], ['chats.discover', { chatType: 'p2p' }]]) {
    assert.equal((await call(method, params)).ok, true, 'synthetic_setup_failed');
  }
  const expiresAtMs = NOW + 60000;
  assert.equal((await call('chats.update', { chatId: CHAT, selected: true, paused: false, marker: false, decision: 'allowed', expiresAtMs, actions: { ...ACTIONS } })).ok, true);
  assert.equal((await call('reading.grant', { chatIds: [CHAT], earliestReadSec: NOW / 1000 - 1, expiresAtMs,
    maxWindowsPerChat: 1, maxMessagesPerWindow: 1, maxRequestsPerWindow: 1, minIntervalMs: 60000 })).ok, true);
  const grantId = service.grants()[0].grantId;
  service.db.prepare('UPDATE usage SET windows_used=1,requests_used=1,last_started_ms=? WHERE grant_id=?').run(NOW, grantId);
  const policyId = randomUUID(), taskId = randomUUID(), accountKey = service.activeKey;
  service.agent.storage.savePolicy({ policyId, accountKey, chatId: CHAT, version: 1, source: 'owner_gui', enabled: false,
    revoked: true, takenOver: false, expiresAtMs, readGrantId: grantId, modelConsent: true, modelFingerprint: 'f'.repeat(64),
    chatRevision: 1, actions: [], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null,
    attendeeIds: [], budget: { ...DEFAULT_BUDGET, maxWrites: 0 }, usage: { modelCalls: 1, toolCalls: 0, tokens: 0, writes: 0, unreportedModelCalls: 1 },
    reservedTokens: 11200, createdAtMs: NOW, activatedAtMs: NOW });
  service.agent.storage.saveTask({ taskId, accountKey, chatId: CHAT, businessKey: 'synthetic-expired-permission-history', status: 'cancelled', title: 'Synthetic retained task',
    instruction: 'Never dispatch this fixture task.', completionCriteria: 'Synthetic', dueAtMs: null,
    source: { type: 'owner_gui', messageIds: [] }, informationVersion: 1, messageGeneration: 0, followUpGeneration: 0,
    pendingCalls: [], documentEvidence: {}, contextMessageIds: [], followUps: 0, lastFollowUpAtMs: null, steps: [],
    usage: { modelCalls: 1, toolCalls: 0, tokens: 0, writes: 0, unknownTokenReservations: 11200 }, createdAtMs: NOW, updatedAtMs: NOW });
  service.db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(randomUUID(), taskId, policyId, 1, 'failed', 11200,
    JSON.stringify({ known: false, reservedTokens: 11200 }), NOW);
  const preserved = () => Object.fromEntries(['usage', 'agent_policies', 'agent_calls', 'agent_tasks'].map(name => [name, service.db.prepare(`SELECT * FROM ${name} ORDER BY rowid`).all().map(row => ({ ...row }))]));
  const guiPayload = (overrides = {}) => {
    const chat = service.chats().find(row => row.chatId === CHAT);
    const decision = overrides.decision ?? (chat.decision === 'expired' ? 'revoked' : chat.decision);
    return { chatId: chat.chatId, selected: chat.selected, paused: chat.paused, marker: chat.marker,
      actions: { ...chat.actions }, expiresAtMs: chat.expiresAtMs, ...overrides, decision };
  };
  return { service, platform, call, expiresAtMs, preserved, guiPayload, expire() { now = expiresAtMs + 1; }, now: () => now };
}

test('expired GUI pause then withdrawal revokes grants without refunding usage or unknown history', async t => {
  const h = await fixture(t), s = h.service, before = h.preserved(), identifies = h.platform.state.identifyCalls;
  h.expire();
  assert.equal(s.chats().find(row => row.chatId === CHAT).decision, 'expired');
  const pause = await h.call('chats.update', h.guiPayload({ paused: true }));
  assert.equal(pause.ok, true, 'expired_gui_pause_should_be_a_local_withdrawal');
  assert.equal(s.permission(CHAT).decision, 'revoked');
  assert.equal(s.permission(CHAT).paused, true); assert.equal(s.permission(CHAT).selected, true);
  assert.equal(s.permission(CHAT).expiresAtMs, h.expiresAtMs);
  assert.ok(s.db.prepare('SELECT decision FROM grants').all().every(row => row.decision === 'revoked'));
  assert.deepEqual(h.preserved(), before);
  const withdraw = await h.call('chats.update', h.guiPayload({ selected: false }));
  assert.equal(withdraw.ok, true, 'expired_gui_withdrawal_should_complete');
  assert.equal(s.permission(CHAT).decision, 'revoked'); assert.equal(s.permission(CHAT).selected, false);
  assert.equal(s.permission(CHAT).paused, true); assert.equal(s.permission(CHAT).expiresAtMs, h.expiresAtMs);
  assert.deepEqual(h.preserved(), before);
  // Existing projection reports the elapsed deadline even after the raw permission was revoked.
  assert.equal(s.chats().find(row => row.chatId === CHAT).decision, 'expired');
  assert.throws(() => s.validPermission(CHAT));
  assert.equal(h.platform.state.identifyCalls, identifies); assert.equal(h.platform.state.reads.length, 0); assert.equal(h.platform.state.writes, 0);
});

test('expired withdrawal cannot change the stored deadline, expand scope, or bypass identity and CAS', async t => {
  const h = await fixture(t), s = h.service; h.expire();
  for (const overrides of [{ decision: 'allowed' }, { decision: 'allowed', paused: true }, { expiresAtMs: h.expiresAtMs - 1 },
    { expiresAtMs: 0 }, { expiresAtMs: String(h.expiresAtMs) }, { expiresAtMs: Number.MAX_SAFE_INTEGER + 1 },
    { actions: { ...ACTIONS, reply: true } }]) {
    const before = s.permission(CHAT), history = h.preserved();
    const reply = await h.call('chats.update', h.guiPayload({ paused: true, ...overrides }));
    assert.equal(reply.ok, false, 'expired_scope_expansion_must_fail'); assert.equal(reply.error.kind, 'validation');
    assert.deepEqual(s.permission(CHAT), before); assert.deepEqual(h.preserved(), history);
  }
  const initial = s.permission(CHAT), store = value => s.db.prepare('UPDATE permissions SET permission_json=? WHERE account_key=? AND chat_id=?').run(JSON.stringify(value), s.activeKey, CHAT);
  const withdrawal = h.guiPayload({ paused: true });
  s.db.prepare('DELETE FROM permissions WHERE account_key=? AND chat_id=?').run(s.activeKey, CHAT);
  assert.equal((await h.call('chats.update', withdrawal)).ok, false, 'missing_stored_permission_must_fail');
  s.db.prepare('INSERT INTO permissions VALUES (?,?,?)').run(s.activeKey, CHAT, JSON.stringify(initial));
  store({ ...initial, selected: false });
  assert.equal((await h.call('chats.update', h.guiPayload({ selected: true, paused: true }))).ok, false);
  store({ ...initial, paused: true });
  assert.equal((await h.call('chats.update', h.guiPayload({ paused: false }))).ok, false);
  store(initial);
  const stale = await h.call('chats.update', h.guiPayload({ paused: true }), s.revision - 1);
  assert.equal(stale.ok, false); assert.equal(stale.error.kind, 'conflict');
  s.connection.identityState = 'unverified';
  const unverified = await h.call('chats.update', h.guiPayload({ paused: true }));
  assert.equal(unverified.ok, false); assert.equal(unverified.error.kind, 'auth');
  assert.deepEqual(s.permission(CHAT), initial);
});

test('active pause and resume keep their grants while an expired active permission needs a future deadline', async t => {
  const h = await fixture(t), s = h.service, before = h.preserved(), grants = s.db.prepare('SELECT * FROM grants').all();
  assert.equal((await h.call('chats.update', h.guiPayload({ paused: true }))).ok, true);
  assert.equal(s.permission(CHAT).decision, 'allowed');
  assert.ok(s.db.prepare('SELECT decision FROM grants').all().every(row => row.decision === 'allowed'));
  assert.equal((await h.call('chats.update', h.guiPayload({ paused: false }))).ok, true);
  assert.deepEqual(h.preserved(), before);
  h.expire();
  assert.equal((await h.call('chats.update', h.guiPayload({ decision: 'allowed', paused: false }))).ok, false);
  assert.equal((await h.call('chats.update', h.guiPayload({ decision: 'allowed', paused: false, expiresAtMs: h.now() + 60000 }))).ok, true);
  assert.equal(s.validPermission(CHAT).decision, 'allowed');
  assert.deepEqual(h.preserved(), before); assert.deepEqual(s.db.prepare('SELECT * FROM grants').all(), grants);
  assert.equal(h.platform.state.reads.length, 0); assert.equal(h.platform.state.writes, 0);
});
