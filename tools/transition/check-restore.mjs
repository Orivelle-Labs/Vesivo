// Start the unchanged engineering helper behind its OS sandbox with an offline,
// allowlisted stand-in CLI. This deliberately tests below the host signature gate.
import { strict as assert } from 'node:assert';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync, realpathSync, renameSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { once } from 'node:events';
import { setTimeout as wait } from 'node:timers/promises';
import { DatabaseSync } from 'node:sqlite';
import { ROOT, hash, readJSON } from '../phase4/integrity.mjs';

process.umask(0o077);
const run = process.argv[2];
assert.match(run, /^[a-z0-9-]{1,48}$/);
const root = join(ROOT, '.local', run);
assert.equal(realpathSync(root), root);
const dir = join(root, 'silent-restore');
const resources = join(dir, 'resources');
const cli = join(resources, 'cli/lark-cli');
const planTool = join(process.env.CARGO_TARGET_DIR || join(ROOT, 'target'), 'debug/examples/owned_runtime_plan');
mkdirSync(dir, { mode: 0o700 });
mkdirSync(dirname(cli), { recursive: true });
execFileSync('rustc', ['--edition=2024', join(ROOT, 'tools/transition/fixture-cli.rs'), '-o', cli], { stdio: 'inherit' });
const read = path => readFileSync(path, 'utf8');
const write = (path, data) => {
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  writeFileSync(path, data, { mode: 0o600 });
};
function openFixture(path, file) {
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  const db = new DatabaseSync(path);
  db.exec(read(join(ROOT, 'src-tauri/src/takeover/tests', file)));
  return db;
}
for (const kind of ['T', 'R']) {
  const proof = readJSON(join(root, kind, kind === 'T' ? 'published.json' : 'engineering.json'));
  if (kind === 'T') {
    assert.equal(proof.distribution, 'published');
    assert.equal(proof.commit, readJSON(join(ROOT, 'tools/github/transition-receipt.json')).sourceCommit);
  } else {
    assert.equal(proof.releaseReady, false);
    assert.equal(proof.distribution, 'engineering-only');
  }
  const worker = join(root, kind, 'Vesivo.app/Contents/Helpers/vesivo-worker');
  assert.equal(hash(readFileSync(worker)), proof.workerSha256);
  const base = join(dir, kind);
  const data = join(base, 'fixture-data');
  mkdirSync(base, { mode: 0o700 });
  const plan = JSON.parse(execFileSync(planTool, [resources, data, worker]));
  assert(plan.sandbox.includes('(deny network*)'));
  const db = openFixture(join(data, 'client.sqlite'), 'legacy-client.sql');
  const key = db.prepare('SELECT account_key FROM accounts').get().account_key;
  db.close();
  assert.match(key, /^[0-9a-f]{64}$/);
  openFixture(join(data, 'accounts', key, 'messages.sqlite'), 'legacy-messages.sql').close();
  const feishu = join(data, 'external/v1/feishu');
  const log = join(feishu, 'logs/operations');
  const canaries = ['native.sqlite', 'external/v1/codex/auth.json', 'external/v1/node/private', 'updates/private', 'lark-config/private', '../host-canary'];
  for (const p of canaries) write(join(data, p), 'private-fixture');
  for (const scenario of ['owner', 'owner-restart', 'missing-dpop', 'changed']) {
    // Each negative case starts with the same previously verified owner state.
    if (scenario === 'owner-restart') execFileSync('/bin/cp', ['-pR', data, join(base, 'confirmed')]);
    if (scenario === 'changed') {
      renameSync(data, join(base, 'missing-dpop'));
      execFileSync('/bin/cp', ['-pR', join(base, 'confirmed'), data]);
    }
    write(log, '');
    const config = { apps: [{ name: 'vesivo', appId: 'cli_fixture', brand: 'feishu', users: [],
      appSecret: { source: 'keychain', id: 'appsecret:cli_fixture' }, dpopMode: scenario === 'missing-dpop' ? 'preferred' : 'required' }] };
    write(join(feishu, 'config/config.json'), JSON.stringify(config));
    write(join(feishu, 'config/synthetic-owner'), scenario === 'changed' ? 'ou_changed' : 'ou_fixture_owner');
    const child = spawn('/usr/bin/sandbox-exec', ['-p', plan.sandbox, worker], {
      cwd: plan.worker.cwd, env: plan.worker.environment, stdio: ['pipe', 'pipe', 'inherit'], timeout: 15000 });
    const closed = once(child, 'close');
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    let seq = 0, revision = 0;
    async function request(method) {
      const requestId = 'native-' + (++seq);
      child.stdin.write(JSON.stringify({ method, requestId, expectedRevision: revision, params: {} }) + '\n');
      for (;;) {
        const { value, done } = await lines.next();
        assert.equal(done, false, 'worker exited before reply');
        assert(!value.includes('MUST_STAY_PRIVATE'));
        const v = JSON.parse(value);
        if (v.event === 'state') {
          assert.equal(v.snapshot.connection.canOpenBrowser, false);
          assert.equal(v.snapshot.writesEnabled, false);
          continue;
        }
        assert.equal(v.requestId, requestId, 'unexpected credential, model or other event');
        assert.equal(v.ok, true, JSON.stringify(v.error));
        revision = v.revision;
        return v.data;
      }
    }
    try {
      const first = await request('snapshot');
      assert.equal(first.runtime.engine, 'rust');
      assert.equal(first.connection.identityState, 'unverified');
      assert.equal(first.data.messageCount, 2);
      assert.equal(read(log), '');
      await request('runtime.startup');
      await request('runtime.startup');
      await wait(850);
      const current = await request('snapshot');
      assert.equal(current.connection.canOpenBrowser, false);
      assert.equal(current.writesEnabled, false);
      const expected = scenario === 'changed' ? 'awaiting_confirmation' : scenario === 'missing-dpop' ? 'unverified' : 'verified';
      assert.equal(current.connection.identityState, expected, JSON.stringify(current.connection));
      if (expected === 'verified') {
        assert.equal(current.connection.readReady, true);
        assert.equal(current.connection.accountAlias, 'account-' + key.slice(0, 12));
      } else if (scenario === 'changed') {
        assert.equal(current.runtime.paused, true);
        assert(!current.readGrants.some(g => g.decision === 'allowed'));
      } else {
        assert.equal(current.connection.oauthState, 'needs_authorization');
      }
      await request('runtime.shutdown');
      child.stdin.end();
      assert.deepEqual(await closed, [0, null]);
      assert.equal(existsSync(join(data, 'client.owner')), false);
      assert.equal(read(log), scenario === 'missing-dpop' ? '' : 'status\nidentity\n');
      for (const p of canaries) assert.equal(read(join(data, p)), 'private-fixture');
      console.log(kind, scenario, expected, 'CLI calls', read(log).split('\n').filter(Boolean).length);
    } finally {
      if (child.exitCode === null) child.kill('SIGKILL');
      await closed;
    }
  }
}
