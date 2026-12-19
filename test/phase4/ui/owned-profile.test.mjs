import test from 'node:test';
import assert from 'node:assert/strict';
import { createCodexLoginFlow, isCodexLoginAttempt } from '../../../client/codex-login.ts';
import { canSaveCodex, hasVesivoCodexRules, modelReady, modelStatusLabel } from '../../../client/model-state.ts';
import { externalActionBlock, externalProfileReady, feishuReady, canRunAgent, canResumeTask } from '../../../client/external-state.ts';

const now = 1_800_000_000_000;
const rules = [{ path: 'builtin:vesivo-codex-instructions:v1', sha256: 'a'.repeat(64) }];
const codex = { protocol: 'codex-app-server', profile: 'vesivo-isolated-local-auth-v1', authenticationSource: { kind: 'local-codex-auth', readOnly: true }, instructionSources: rules, ready: true, model: 'fixture-model' };
const inspection = { ...codex, installationId: 'fixture-installation', authState: 'chatgpt', compatible: true, inspectionId: 'fixture-proof', expiresAtMs: now + 30000, models: [{ id: 'fixture-model' }] };
const snapshot = () => ({ runtime: { externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } }, connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, identityState: 'verified', readReady: true }, model: { protocol: 'openai-chat-completions', ready: true }, agent: { tasks: [{ taskId: 'fixture-task', status: 'unknown' }] }, localHistory: { used: 7080, frozen: 6341 } });
const waiting = (attemptId = 'fixture-attempt') => ({ attemptId, status: 'waiting', expiresAtMs: now + 30000, canOpen: true, reason: null });
const finished = (status, attemptId = 'fixture-attempt') => ({ ...waiting(attemptId), status, canOpen: false });

function loginFixture(t, overrides = {}) {
  const calls = [], timers = new Map(); let clock = now, ready = true, sequence = 0;
  const port = Object.fromEntries(['start', 'status', 'open', 'cancel'].map(method => [method, async id => {
    calls.push({ method, id });
    return overrides[method] ? overrides[method](id) : method === 'cancel' ? finished('canceled', id) : method === 'start' ? waiting() : waiting(id);
  }]));
  const flow = createCodexLoginFlow(port, { now: () => clock, ready: () => ready, later: callback => { const id = ++sequence; timers.set(id, callback); return id; }, clear: id => timers.delete(id) });
  t.after(() => flow.dispose());
  return { flow, calls, timers, advance: value => { clock = value; }, ready: value => { ready = value; } };
}

test('missing or old shared capability cannot become ready or issue external work while local history stays available', () => {
  const s = snapshot(); s.connection.profile = 'reconnect-required'; s.connection.independentStorageAccepted = false; s.connection.sharedStorageAccepted = true; s.model = { ...codex, profile: 'reconnect-required' };
  const before = JSON.stringify(s);
  assert.equal(feishuReady(s), false); assert.equal(canRunAgent(s), false); assert.equal(modelReady(s.model), false); assert.match(modelStatusLabel(s.model), /本机鉴权/);
  for (const [method, params] of [['connection.start', { mode: 'restore' }], ['connection.openBrowser', {}], ['chats.discover', {}], ['reading.run', {}], ['agent.configure', { enabled: true }], ['runtime.pause', { paused: false }], ['tasks.control', { taskId: 'fixture-task', action: 'resume' }], ['approvals.decide', { decision: 'approve' }]]) assert.ok(externalActionBlock(s, method, params), method);
  for (const [method, params] of [['snapshot', {}], ['data.messages', {}], ['runtime.pause', { paused: true }], ['tasks.control', { action: 'cancel' }], ['approvals.decide', { decision: 'reject' }], ['data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }]]) assert.equal(externalActionBlock(s, method, params), null, method);
  assert.equal(JSON.stringify(s), before);
  delete s.runtime.externalProfile; assert.equal(externalProfileReady(s), false); assert.ok(externalActionBlock(s, 'connection.prepare', { acceptIndependentStorage: true }));
});

test('native protection readiness is distinct from login and each model keeps its own readiness boundary', () => {
  const s = snapshot(); assert.equal(feishuReady(s), true); assert.equal(canRunAgent(s), true);
  s.model.ready = false; assert.equal(canRunAgent(s), false); assert.equal(canResumeTask(s, 'fixture-task'), true);
  s.connection.identityState = 'unverified'; assert.equal(canResumeTask(s, 'fixture-task'), false);
  s.runtime.externalProfile.state = 'blocked'; s.model = codex;
  assert.ok(externalActionBlock(s, 'model.codex.login.start', {})); assert.ok(externalActionBlock(s, 'model.test', {}));
  assert.equal(externalActionBlock(s, 'model.codex.detect', {}), null);
  assert.equal(externalActionBlock(s, 'model.codex.login.cancel', { attemptId: 'fixture-attempt' }), null, 'owned cleanup remains available when protection becomes blocked');
});

test('local cancellation requires an accepted owned attempt but survives missing or blocked protection', () => {
  for (const protection of [undefined, { profile: 'vesivo-owned-v1', state: 'blocked' }]) {
    for (const record of [{ attemptId: 'fixture-attempt' }, { sessionId: 'fixture-session' }]) {
      const s = snapshot(); s.runtime.externalProfile = protection; Object.assign(s.connection, record);
      const before = JSON.stringify(s);
      assert.equal(externalActionBlock(s, 'connection.cancel', {}), null);
      for (const method of ['connection.prepare', 'connection.start', 'connection.openBrowser', 'connection.complete', 'connection.authorizeTools']) assert.ok(externalActionBlock(s, method, {}), method);
      assert.equal(JSON.stringify(s), before, 'cleanup eligibility never changes history or authorization');
      for (const patch of [{ profile: 'reconnect-required' }, { independentStorageAccepted: false }, { attemptId: null, sessionId: null }, { attemptId: '', sessionId: '' }]) {
        assert.ok(externalActionBlock({ ...s, connection: { ...s.connection, ...patch } }, 'connection.cancel', {}));
      }
    }
  }
});

test('only the owned profile with a singleton builtin source and explicit fresh consent can be saved', () => {
  assert.equal(canSaveCodex(inspection, 'fixture-installation', 'fixture-model', now, true), true);
  assert.equal(canSaveCodex(inspection, 'fixture-installation', 'fixture-model', now, false), false);
  for (const sources of [[], [{ path: '/controlled/AGENTS.md', sha256: 'a'.repeat(64) }], [...rules, ...rules], [{ ...rules[0], sha256: 'A'.repeat(64) }], [{ ...rules[0], content: 'a second instruction copy' }]]) {
    assert.equal(hasVesivoCodexRules(sources), false); assert.equal(modelReady({ ...codex, instructionSources: sources }), false);
    assert.equal(canSaveCodex({ ...inspection, instructionSources: sources }, 'fixture-installation', 'fixture-model', now, true), false);
  }
  for (const profile of [undefined, 'reconnect-required']) assert.equal(canSaveCodex({ ...inspection, profile }, 'fixture-installation', 'fixture-model', now, true), false);
});

test('construction makes no call and login completion never inspects, saves or implies model readiness', async t => {
  const h = loginFixture(t, { status: id => finished('complete', id) }); assert.deepEqual(h.calls, []);
  await h.flow.start('fixture-installation'); assert.equal(h.flow.attempt.value.status, 'waiting');
  await h.flow.open(); assert.deepEqual(h.calls.at(-1), { method: 'open', id: 'fixture-attempt' });
  await h.flow.refresh(); assert.equal(h.flow.attempt.value.status, 'complete'); assert.equal(h.timers.size, 0);
  assert.deepEqual(h.calls.map(x => x.method), ['start', 'open', 'status']); assert.equal(modelReady({ ...codex, ready: false }), false);
});

test('a late login start after mode/profile invalidation is canceled without adopting it or launching another attempt', async t => {
  let resolve; const reply = new Promise(done => { resolve = done; });
  const h = loginFixture(t, { start: () => reply }); const starting = h.flow.start('fixture-installation');
  await h.flow.reset(); await h.flow.start('second-installation'); assert.equal(h.calls.length, 1);
  resolve(waiting()); await starting;
  assert.equal(h.flow.attempt.value, null); assert.deepEqual(h.calls.map(x => x.method), ['start', 'cancel']);
});

test('cancellation invalidates an in-flight status result and preserves the exact same attempt', async t => {
  let resolve; const reply = new Promise(done => { resolve = done; });
  const h = loginFixture(t, { status: () => reply }); await h.flow.start('fixture-installation');
  const checking = h.flow.refresh(); await h.flow.cancel(); resolve(finished('complete')); await checking;
  assert.equal(h.flow.attempt.value.status, 'canceled'); assert.ok(h.calls.filter(x => x.method !== 'start').every(x => x.id === 'fixture-attempt'));
});

test('expiry stops the owned attempt, protection loss allows only cleanup, and no new login is automatic', async t => {
  const h = loginFixture(t); await h.flow.start('fixture-installation'); h.advance(now + 30001);
  await h.flow.refresh(); assert.equal(h.flow.attempt.value.status, 'expired'); assert.deepEqual(h.calls.map(x => x.method), ['start', 'cancel']);
  h.ready(false); await h.flow.start('fixture-installation'); assert.equal(h.calls.length, 2);
});

test('an unconfirmed owned cancellation fails closed and a completed cancellation response is not misreported as canceled', async t => {
  const h = loginFixture(t, { cancel: () => undefined }); await h.flow.start('fixture-installation'); await h.flow.cancel();
  assert.equal(h.flow.blocked.value, true); assert.match(h.flow.error.value, /停止尚未确认/); await h.flow.start('fixture-installation'); assert.equal(h.calls.filter(x => x.method === 'start').length, 1);
  const complete = loginFixture(t, { cancel: id => finished('complete', id) }); await complete.flow.start('fixture-installation'); await complete.flow.cancel(); assert.equal(complete.flow.attempt.value.status, 'complete');
});

test('login public values cannot carry URLs, tokens, profile paths or a different attempt into the UI', async t => {
  for (const patch of [{ attemptId: undefined }, { url: 'https://fixture.invalid/auth' }, { token: 'synthetic-token' }, { profilePath: '/controlled/profile' }, { status: 'complete', canOpen: true }]) assert.equal(isCodexLoginAttempt({ ...waiting(), ...patch }), false);
  const h = loginFixture(t, { status: () => waiting('another-attempt') }); await h.flow.start('fixture-installation'); await h.flow.refresh();
  assert.equal(h.flow.attempt.value.attemptId, 'fixture-attempt'); assert.match(h.flow.error.value, /未能确认/);
});
