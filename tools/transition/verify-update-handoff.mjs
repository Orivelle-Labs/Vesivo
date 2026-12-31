// node tools/transition/verify-update-handoff.mjs /absolute/path/to/vesivo-worker
// Run the real JSONL coordinator against an empty profile. No GUI or working CLI.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { createInterface } from 'node:readline';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as wait } from 'node:timers/promises';

const [worker] = process.argv.slice(2);
assert(process.platform === 'darwin' && worker && isAbsolute(worker), 'Pass an absolute macOS worker path');
process.umask(0o077);
const local = join(import.meta.dirname, '../../.local');
mkdirSync(local, { recursive: true });
assert.equal(realpathSync(local), local);

async function session(data, test) {
  const base = join(data, 'external/v1/worker');
  const paths = { HOME: 'home', TMPDIR: 'tmp', TMP: 'tmp', TEMP: 'tmp', XDG_CONFIG_HOME: 'config',
    XDG_CACHE_HOME: 'cache', XDG_DATA_HOME: 'data', XDG_STATE_HOME: 'state' };
  const env = { PATH: '/usr/bin:/bin', VESIVO_DATA_DIR: data,
    VESIVO_CLI_PATH: join(data, 'unused/cli/lark-cli'), VESIVO_EXTERNAL_PROFILE: 'owned-seatbelt-v1' };
  for (const [key, dir] of Object.entries(paths)) {
    env[key] = join(base, dir);
    mkdirSync(env[key], { recursive: true });
  }
  const cwd = join(base, 'cwd');
  mkdirSync(cwd, { recursive: true });
  const child = spawn(worker, [], { cwd, env, stdio: ['pipe', 'pipe', 'inherit'], timeout: 15000 });
  const closed = once(child, 'close');
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let revision = 0;
  async function call(method, params = {}) {
    const requestId = 'native-' + randomUUID();
    const expectedRevision = ['runtime.pause', 'preferences.save'].includes(method) ? revision : undefined;
    child.stdin.write(JSON.stringify({ requestId, method, params, expectedRevision }) + '\n');
    for (;;) {
      const { value, done } = await lines.next();
      assert(!done, 'Worker exited during ' + method);
      const reply = JSON.parse(value);
      if (reply.event === 'state') continue;
      assert.equal(reply.requestId, requestId, 'Unexpected worker callback or reply');
      revision = reply.revision;
      return reply;
    }
  }
  try {
    await test(call);
    child.stdin.end();
    assert.deepEqual(await closed, [0, null]);
    assert(!existsSync(join(data, 'client.owner')));
  } finally {
    if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
    await closed;
  }
}

for (const paused of [false, true]) {
  const data = mkdtempSync(join(local, 'update-handoff-'));
  const preferences = { appearance: 'dark', defaultMarker: true };
  try {
    await session(data, async call => {
      const initial = (await call('snapshot')).data;
      assert.equal(initial.runtime.engine, 'rust');
      assert.equal(initial.connection.oauthState, 'disconnected');
      assert.equal((await call('runtime.pause', { paused })).data.runtime.paused, paused);
      const db = new DatabaseSync(join(data, 'client.sqlite'));
      let preparing;
      try {
        assert.equal((await call('runtime.startup')).ok, true);
        // Hold the first maintenance tick (normally due within 250 ms). WAL
        // still permits reads, and there are no user operations in progress.
        db.exec('BEGIN IMMEDIATE');
        await wait(400);
        assert.equal(db.prepare("SELECT count(*) AS n FROM requests WHERE status='started'").get().n, 0);
        preparing = call('runtime.prepareUpdate');
        assert.equal(await Promise.race([preparing, wait(120)]), undefined, 'Update did not wait for the busy worker');
        db.exec('ROLLBACK');
      } finally { db.close(); }
      const prepared = await preparing;
      assert.equal(prepared.data?.ready, true);
      const prepareId = prepared.requestId;
      const blocked = async () => {
        const reply = await call('preferences.save', preferences);
        assert.equal(reply.error?.kind, 'conflict');
        assert.equal(reply.error.code, undefined, 'Unexpected revision conflict');
      };
      await blocked();
      const wrong = await call('runtime.cancelUpdate', { prepareId: 'native-' + randomUUID() });
      assert.notEqual(wrong.data?.released, true);
      await blocked();
      assert.equal((await call('runtime.cancelUpdate', { prepareId })).data?.released, true);
      assert.equal((await call('preferences.save', preferences)).data.runtime.paused, paused);
      assert.equal((await call('runtime.prepareUpdate')).data?.ready, true);
      await call('runtime.cancelUpdate', { prepareId }); // A late release from the previous attempt.
      await blocked();
    });
    await session(data, async call => {
      const snapshot = (await call('runtime.startup')).data;
      assert.equal(snapshot.runtime.paused, paused);
      assert.equal(snapshot.preferences.appearance, 'dark');
      assert.equal((await call('preferences.save', { ...preferences, appearance: 'light' })).ok, true);
    });
    console.log('Verified busy handoff, scoped cancellation and restart with paused =', paused);
  } finally { rmSync(data, { recursive: true, force: true }); }
}
