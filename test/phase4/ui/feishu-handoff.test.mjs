import test from 'node:test';
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { registerHooks } from 'node:module';
import { setImmediate as tick } from 'node:timers/promises';
import { createPinia, setActivePinia } from 'pinia';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { ClientService } from '../../../src/client/service.mjs';
import { syntheticRuntimeEnvironment } from '../backend/owned-runtime-fixture.mjs';
import { deferred, fixtureAdapter, isolatedDirectory, syntheticScopes } from '../../phase2/fixtures.mjs';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (e) { if (e.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw e; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();

const setup = 'https://open.feishu.cn/page/cli?user_code=synthetic';
const login = 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=synthetic';
const success = { ok: true, type: 'complete', userOpenId: 'ou_fixture_owner', displayName: 'Fixture',
  granted: syntheticScopes, missing: [], refreshIssued: true };
async function until(ready) {
  for (let i = 0; i < 30; i++) { if (ready()) return; await tick(); }
  assert.fail('Expected connection transition did not occur');
}

// Real Pinia store, service, revision guards and identity checks. Only the
// window, CLI, account and their transport are synthetic.
async function fixture(t) {
  const dataDir = isolatedDirectory(t, 'handoff');
  const oldWindow = globalThis.window;
  globalThis.window = { crypto: globalThis.crypto };
  setActivePinia(createPinia());
  const client = useClientStore();
  const remote = deferred(), saved = deferred(), result = deferred();
  const windows = [], calls = [], port = { polls: 0, failOpen: false };
  const service = new ClientService({
    dataDir, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic-managed/lark-cli',
    adapterFactory: fixtureAdapter().factory, onState: snapshot => { client.snapshot = snapshot; },
    connectionDriver: {
      async createConfiguration({ onUrl, onRemoteCreated }) {
        onUrl(setup); await remote.promise; onRemoteCreated(); await saved.promise;
        writeFileSync(join(dataDir, 'external/v1/feishu/config/config.json'), '{}', { mode: 0o600 });
        return { exitCode: 0 };
      },
      async requireDpop() { return { ok: true }; },
      async beginLogin() { return { ok: true, type: 'pending', url: login, deviceCode: 'fixture-device-code', expiresIn: 600 }; },
      async completeLogin() { port.polls++; return result.promise; },
    },
  });
  mockIPC(async (_, { request }) => {
    calls.push(request.method);
    const reply = await service.handle(request);
    if (reply.ok && reply.data.effect) {
      windows.push(reply.data.effect.openOfficialUrl);
      if (port.hold) await port.hold.promise;
      if (port.failOpen) return { ...reply, ok: false, data: undefined, error: { kind: 'process' } };
      reply.data = reply.data.snapshot;
    }
    return reply;
  });
  t.after(async () => {
    remote.resolve(); saved.resolve(); result.resolve({ ok: false, kind: 'expired' }); port.hold?.resolve();
    client.dispose(); client.$dispose(); await service.shutdown(); clearMocks();
    if (oldWindow === undefined) delete globalThis.window; else globalThis.window = oldWindow;
  });
  client.nativeAvailable = true; client.connectionOpen = true; client.snapshot = service.snapshot();
  await client.call('connection.prepare', { acceptIndependentStorage: true });
  await client.call('connection.start', { mode: 'create' });
  await until(() => windows.length === 1 && !client.busy);
  return { client, service, remote, saved, result, port, windows, calls };
}

test('configuration hands off once, reopening while polling keeps the same check, and identity still requires confirmation', async t => {
  const f = await fixture(t);
  assert.deepEqual(f.windows, [setup]); assert.equal(f.port.polls, 0);
  f.remote.resolve(); await tick();
  assert.equal(f.client.snapshot.connection.canOpenBrowser, false);
  assert.equal(f.client.snapshot.connection.configState, 'remote_created_local_pending');
  f.saved.resolve(); await until(() => f.port.polls === 1 && !f.client.busy);
  assert.deepEqual(f.windows, [setup, login]);
  assert.equal(f.client.snapshot.connection.oauthState, 'polling');
  await f.client.refresh(); await tick();
  assert.deepEqual(f.windows, [setup, login]);
  await f.client.openFeishuWindow();
  assert.deepEqual(f.windows, [setup, login, login]); assert.equal(f.port.polls, 1);
  f.result.resolve(success); await f.service.settle();
  const c = f.client.snapshot.connection;
  assert.equal(c.oauthState, 'complete'); assert.equal(c.canOpenBrowser, false);
  assert.equal(c.identityState, 'awaiting_confirmation');
  assert.ok(!f.calls.includes('connection.confirmIdentity'));
  assert.doesNotMatch(JSON.stringify(c), /fixture-device-code|user_code/);
});

for (const [error, state] of [[{ kind: 'expired' }, 'expired'], [{ kind: 'permission', reason: 'owner_declined' }, 'declined_by_owner']]) {
  test(state + ' retires the page and leaves a reason without retrying', async t => {
    const f = await fixture(t);
    f.remote.resolve(); f.saved.resolve(); await until(() => f.port.polls === 1);
    f.result.resolve({ ok: false, ...error }); await f.service.settle(); await tick();
    const c = f.client.snapshot.connection;
    assert.equal(c.oauthState, state); assert.ok(c.reason); assert.equal(c.canOpenBrowser, false);
    await f.client.openFeishuWindow(); await f.client.refresh(); await tick();
    assert.deepEqual(f.windows, [setup, login]); assert.equal(f.port.polls, 1);
  });
}

test('failure to open the login window never starts polling and can be retried manually', async t => {
  const f = await fixture(t);
  f.port.failOpen = true; f.remote.resolve(); f.saved.resolve();
  await until(() => f.client.error && !f.client.busy);
  assert.equal(f.port.polls, 0); assert.deepEqual(f.windows, [setup, login]);
  f.port.failOpen = false; await f.client.openFeishuWindow();
  assert.equal(f.port.polls, 1); assert.deepEqual(f.windows, [setup, login, login]);
});

test('a late window reply cannot start a check after cancellation', async t => {
  const f = await fixture(t);
  f.port.hold = deferred(); f.remote.resolve(); f.saved.resolve();
  await until(() => f.windows.length === 2);
  await f.client.call('connection.cancel', {}); f.port.hold.resolve(); await tick();
  assert.equal(f.client.snapshot.connection.oauthState, 'cancelled');
  assert.equal(f.port.polls, 0); assert.ok(!f.calls.includes('connection.complete'));
});

test('saved configuration skips setup after a cancelled login, even when the attempt is unchanged', async t => {
  const f = await fixture(t);
  f.remote.resolve(); f.saved.resolve(); await until(() => f.port.polls === 1 && !f.client.busy);
  const before = f.client.snapshot.connection;
  await f.client.call('connection.cancel', {});
  f.result.resolve(success); await f.service.settle();
  f.client.connectionOpen = false; f.client.connectionOpen = true;
  await f.client.refresh(); await tick();
  assert.equal(f.client.snapshot.connection.oauthState, 'cancelled');
  assert.deepEqual(f.windows, [setup, login]);
  await f.client.call('connection.start', { mode: 'create' });
  await until(() => f.port.polls === 2 && !f.client.busy); await f.service.settle();
  const after = f.client.snapshot.connection;
  assert.equal(after.attemptId, before.attemptId); assert.notEqual(after.sessionId, before.sessionId);
  assert.deepEqual(f.windows, [setup, login, login]);
  assert.equal(after.identityState, 'awaiting_confirmation');
});

test('a completed configuration received while its window is opening never consumes the login step', async t => {
  const f = await fixture(t);
  f.port.hold = deferred();
  const reopen = f.client.openFeishuWindow(); await until(() => f.windows.length === 2);
  f.remote.resolve(); f.saved.resolve(); await f.service.settle();
  assert.equal(f.port.polls, 0);
  f.port.hold.resolve(); await reopen; await until(() => f.port.polls === 1);
  assert.deepEqual(f.windows, [setup, setup, login]);
  assert.equal(f.calls.filter(method => method === 'connection.complete').length, 1);
});
