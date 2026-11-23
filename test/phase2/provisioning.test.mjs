import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { deferred, isolatedDirectory } from './fixtures.mjs';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../', import.meta.url));
const { Provisioner } = await import(pathToFileURL(resolve(productRoot, 'src/client/provisioning.mjs')));
const ATTEMPT = '00000000-0000-4000-8000-000000000001';
const APP = 'cli_fixtureprovisioned';
const SECRET = 'SYNTHETIC_SECRET_STDIN_ONLY_703249';
const credentials = { client_id: APP, client_secret: SECRET, user_info: { tenant_brand: 'feishu' } };
const begin = { device_code: 'synthetic-remote-device', user_code: 'SYNTHETIC-CODE', expire_in: 600, interval: 1 };
function setup(t, options = {}) {
  const configDir = join(isolatedDirectory(t, 'provisioning'), 'config'); mkdirSync(configDir);
  const secure = new Map(), events = [], calls = [], invocations = [];
  let clock = 1795400000000;
  const credentialStore = {
    async get(id) { events.push('get'); return secure.get(id) ?? null; },
    async set(id, value) { const stage = JSON.parse(value).stage; events.push(`secure:${stage}`); if (options.failStage === stage) throw Object.assign(new Error('Synthetic secure storage unavailable'), { kind: 'storage' }); secure.set(id, value); },
    async delete(id) { events.push('secure:delete'); secure.delete(id); },
  };
  const request = async (form, signal) => { calls.push({ ...form }); events.push(`remote:${form.action}`); return options.request ? options.request(form, signal) : form.action === 'begin' ? { ...begin } : { ...credentials }; };
  const invoke = async (args, signal, timeoutMs, input) => { invocations.push({ args, signal, timeoutMs, input }); events.push('cli:save'); return options.invoke ? options.invoke({ args, signal, timeoutMs, input, configDir, invocations }) : { exitCode: 5 }; };
  const create = () => new Provisioner({ configDir, credentialStore, request, invoke, now: () => clock, sleep: async (ms, _, { signal } = {}) => { clock += ms; if (signal?.aborted) throw Object.assign(new Error('Synthetic aborted wait'), { name: 'AbortError' }); } });
  return { configDir, secure, events, calls, invocations, credentialStore, create, advance: ms => { clock += ms; } };
}

test('remote creation result is securely saved before CLI and a failed local save recovers the same credentials without another begin or poll', async t => {
  const h = setup(t, { invoke: async ({ configDir, invocations }) => {
    if (invocations.length === 1) return { exitCode: 5 };
    writeFileSync(join(configDir, 'config.json'), JSON.stringify({ apps: [{ appId: APP, name: 'vesivo', appSecret: { keychain: 'synthetic-reference' } }] }));
    return { exitCode: 0 };
  } });
  const first = await h.create().configure({ attemptId: ATTEMPT });
  assert.equal(first.exitCode, 5); assert.equal(first.recoverable, true);
  assert.equal(JSON.parse(h.secure.get(ATTEMPT)).stage, 'created');
  assert.ok(h.events.indexOf('secure:begin_started') < h.events.indexOf('remote:begin'));
  assert.ok(h.events.indexOf('secure:created') < h.events.indexOf('cli:save'));
  const remoteCalls = h.calls.length;
  const recovered = await h.create().configure({ attemptId: ATTEMPT, recoverOnly: true });
  assert.equal(recovered.exitCode, 0); assert.equal(h.calls.length, remoteCalls); assert.equal(h.secure.has(ATTEMPT), false);
  assert.equal(h.calls.filter(x => x.action === 'begin').length, 1); assert.equal(h.calls.filter(x => x.action === 'poll').length, 1);
  for (const call of h.invocations) {
    assert.deepEqual(call.args, ['config', 'init', '--app-id', APP, '--app-secret-stdin', '--brand', 'feishu', '--name', 'vesivo']);
    assert.equal(call.args.includes(SECRET), false); assert.equal(call.input, SECRET + '\n');
  }
  assert.doesNotMatch(JSON.stringify(recovered), new RegExp(SECRET));
});

test('secure storage failure before begin performs no remote registration and unknown begin outcome cannot be retried as a new creation', async t => {
  const blocked = setup(t, { failStage: 'begin_started' });
  await assert.rejects(blocked.create().configure({ attemptId: ATTEMPT }), e => e.kind === 'storage');
  assert.equal(blocked.calls.length, 0); assert.equal(blocked.invocations.length, 0);
  const unknown = setup(t, { request: async () => { throw Object.assign(new Error('Synthetic lost begin response'), { kind: 'network' }); } });
  await assert.rejects(unknown.create().configure({ attemptId: ATTEMPT }), e => e.kind === 'network');
  assert.equal(JSON.parse(unknown.secure.get(ATTEMPT)).stage, 'begin_started');
  await assert.rejects(unknown.create().configure({ attemptId: ATTEMPT, recoverOnly: true }), e => e.kind === 'unknown');
  assert.equal(unknown.calls.length, 1); assert.equal(unknown.invocations.length, 0);
});

test('cancel during registration preserves the pending attempt and never invokes CLI with a late result', async t => {
  const result = deferred(); const controller = new AbortController();
  const h = setup(t, { request: async form => form.action === 'begin' ? { ...begin } : result.promise });
  const active = h.create().configure({ attemptId: ATTEMPT, signal: controller.signal });
  while (!h.calls.some(x => x.action === 'poll')) await new Promise(resolve => setImmediate(resolve));
  controller.abort(); result.resolve({ ...credentials });
  await assert.rejects(active, e => e.kind === 'process');
  assert.equal(h.invocations.length, 0); assert.equal(h.calls.filter(x => x.action === 'begin').length, 1);
  assert.ok(h.secure.has(ATTEMPT));
});

test('denial, expiry and cross-brand results stay distinct and never fall back to another platform or save incomplete credentials', async t => {
  for (const [output, kind] of [[{ error: 'access_denied' }, 'permission'], [{ error: 'expired_token' }, 'expired'], [{ ...credentials, user_info: { tenant_brand: 'lark' } }, 'unsupported'], [{ ...credentials, client_secret: 'invalid\nsecret' }, 'protocol']]) {
    const h = setup(t, { request: async form => form.action === 'begin' ? { ...begin } : output });
    await assert.rejects(h.create().configure({ attemptId: ATTEMPT }), e => e.kind === kind);
    assert.equal(h.invocations.length, 0); assert.equal(h.calls.filter(x => x.action === 'begin').length, 1);
  }
});

test('a matching preexisting config file does not consume the recovery secret when the current CLI save failed', async t => {
  const h = setup(t);
  h.secure.set(ATTEMPT, JSON.stringify({ stage: 'created', appId: APP, appSecret: SECRET, createdAtMs: 1795400000000 }));
  writeFileSync(join(h.configDir, 'config.json'), JSON.stringify({ apps: [{ appId: APP, name: 'vesivo', appSecret: { keychain: 'stale-synthetic-reference' } }] }));
  const result = await h.create().configure({ attemptId: ATTEMPT, recoverOnly: true });
  assert.notEqual(result.exitCode, 0);
  assert.equal(result.recoverable, true); assert.equal(h.secure.has(ATTEMPT), true);
  assert.equal(h.calls.length, 0);
});
