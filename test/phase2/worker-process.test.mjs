import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { existsSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isolatedDirectory } from './fixtures.mjs';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../', import.meta.url));
function launch(t, dataDir) {
  const child = spawn(process.execPath, ['--no-warnings', resolve(productRoot, 'src/client/worker.mjs')], { shell: false, cwd: productRoot, env: { PATH: '/usr/bin:/bin', HOME: process.env.HOME, ...(process.env.TMPDIR ? { TMPDIR: process.env.TMPDIR } : {}), VESIVO_DATA_DIR: dataDir, VESIVO_CLI_PATH: '/nonexecuted-synthetic/managed-cli' }, stdio: ['pipe', 'pipe', 'pipe'] });
  const pending = new Map(), lines = [], events = [];
  let stderr = '', revision = 0;
  child.stderr.setEncoding('utf8'); child.stderr.on('data', value => { stderr += value; });
  const reader = createInterface({ input: child.stdout });
  reader.on('line', line => {
    lines.push(line);
    let parsed; try { parsed = JSON.parse(line); } catch { return; }
    revision = Math.max(revision, parsed.revision ?? parsed.snapshot?.revision ?? 0);
    if (parsed.event) events.push(parsed);
    else if (pending.has(parsed.requestId)) { pending.get(parsed.requestId).resolve(parsed); pending.delete(parsed.requestId); }
  });
  const closed = new Promise(resolveClose => child.on('close', (code, signal) => { for (const waiter of pending.values()) waiter.reject(new Error('Synthetic worker closed while a request was pending')); pending.clear(); resolveClose({ code, signal }); }));
  t.after(async () => { if (child.exitCode === null && child.signalCode === null) child.kill('SIGTERM'); await closed; });
  const raw = (line, requestId) => new Promise((resolveResponse, reject) => { pending.set(requestId, { resolve: resolveResponse, reject }); child.stdin.write(line + '\n'); });
  const call = (method, params = {}, extras = {}) => {
    const requestId = randomUUID();
    return raw(JSON.stringify({ requestId, method, params, ...(!['snapshot', 'data.messages'].includes(method) ? { expectedRevision: revision } : {}), ...extras }), requestId);
  };
  return { child, call, raw, lines, events, closed, get stderr() { return stderr; }, async close() { child.stdin.end(); return closed; } };
}

test('the actual worker JSONL path starts under a system-only PATH, stays offline, and cleanly releases its ownership on EOF', { timeout: 5000 }, async t => {
  const dataDir = isolatedDirectory(t, 'worker'); const worker = launch(t, dataDir);
  const boot = await worker.call('runtime.startup');
  assert.equal(boot.ok, true); assert.equal(boot.data.connection.oauthState, 'disconnected');
  assert.equal(worker.events.length, 0);
  const snapshot = await worker.call('snapshot');
  assert.equal(snapshot.ok, true); assert.equal(snapshot.data.data.messageCount, 0); assert.equal(snapshot.data.connection.identityState, 'unverified');
  assert.equal(snapshot.data.writesEnabled, false); assert.equal(snapshot.data.autonomousEnabled, false);
  assert.equal((await worker.call('preferences.save', { appearance: 'dark', defaultMarker: true })).ok, true);
  assert.ok(worker.events.some(x => x.event === 'state' && x.snapshot.preferences.appearance === 'dark'));
  assert.deepEqual(await worker.close(), { code: 0, signal: null });
  assert.equal(existsSync(join(dataDir, 'client.owner')), false); assert.equal(worker.stderr, '');
  const second = launch(t, dataDir); const restored = await second.call('snapshot');
  assert.equal(restored.data.preferences.appearance, 'dark'); assert.equal(restored.data.preferences.defaultMarker, true);
  assert.equal(restored.data.connection.identityState, 'unverified'); assert.equal(restored.data.data.messageCount, 0);
  assert.deepEqual(await second.close(), { code: 0, signal: null });
});

test('the actual worker rejects malformed/oversized input and write/generic methods without echoing untrusted payloads', { timeout: 5000 }, async t => {
  const worker = launch(t, isolatedDirectory(t, 'worker-input'));
  assert.equal((await worker.raw('SYNTHETIC_DO_NOT_LOG', 'invalid')).ok, false);
  for (const input of ['null', 'true', '1', '[]']) assert.equal((await worker.raw(input, 'invalid')).ok, false);
  assert.equal((await worker.raw('x'.repeat(65537), 'invalid')).ok, false);
  for (const method of ['messages.send', 'replyText', 'shell', 'api']) assert.equal((await worker.call(method, { text: 'SYNTHETIC_DO_NOT_LOG', argv: ['logout'] })).ok, false);
  assert.equal((await worker.call('snapshot')).data.writesEnabled, false);
  assert.deepEqual(await worker.close(), { code: 0, signal: null });
  assert.doesNotMatch(worker.lines.join('\n') + worker.stderr, /SYNTHETIC_DO_NOT_LOG/);
});

test('worker startup failures redact corrupt local metadata rather than exposing its raw contents through Node diagnostics', { timeout: 5000 }, async t => {
  const dataDir = isolatedDirectory(t, 'worker-failure');
  writeFileSync(join(dataDir, 'client.owner'), 'PRIVATE_SYNTHETIC_SHOULD_NOT_LOG', { mode: 0o600 });
  const worker = launch(t, dataDir); const result = await worker.closed;
  assert.notEqual(result.code, 0);
  assert.doesNotMatch(worker.lines.join('\n') + worker.stderr, /PRIVATE_SYNTHETIC_SHOULD_NOT_LOG/);
  assert.doesNotMatch(worker.stderr, /SyntaxError|at new ClientDatabase|at new ClientService/);
});
