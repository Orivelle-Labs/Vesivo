import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { ClientDatabase } from '../../../src/client/database.mjs';
import { ClientService } from '../../../src/client/service.mjs';
import { migrate } from '../../../src/agent/database.mjs';
import { StateStore } from '../../../src/state/store.js';

const binding = { platform: 'feishu', tenantId: 'fixture_tenant', appId: 'cli_fixture', userOpenId: 'ou_fixture_owner', configInstance: 'fixture_instance' };
const now = () => 1795500000000;
function directory(t, label) {
  mkdirSync('.local/phase4-test', { recursive: true, mode: 0o700 });
  const dir = mkdtempSync(resolve('.local/phase4-test', label + '-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}
const tables = db => db.prepare("SELECT type,name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name").all();
function badTask(db) {
  db.prepare('INSERT INTO agent_tasks VALUES (?,?,?,?,?,?)').run('fixture_bad_task', 'a'.repeat(64), 'oc_fixture_peer', 'fixture_business', 'running', '{');
  db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run('fixture_call', 'fixture_bad_task', 'fixture_policy', 1, 'running', 63418, null, now());
  db.prepare('INSERT INTO agent_operations VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)').run('fixture_operation', 'fixture_bad_task', 'a'.repeat(64), 'oc_fixture_peer', 'fixture_business', 'messages_reply', 'd'.repeat(64), '{}', 'executing', null, 'fixture_policy', 1, now(), now());
}

test('a future messages schema is refused before schema creation or crash recovery writes', t => {
  const filename = join(directory(t, 'future-messages'), 'messages.sqlite');
  let db = new DatabaseSync(filename);
  db.exec("CREATE TABLE future_data(value TEXT); INSERT INTO future_data VALUES('synthetic future sentinel'); PRAGMA user_version=99;");
  const before = tables(db); db.close();
  let opened;
  try { assert.throws(() => { opened = new StateStore({ dbPath: filename, binding, now }); }, /Newer.*schema/); }
  finally { opened?.close(); }
  db = new DatabaseSync(filename);
  assert.equal(db.prepare('PRAGMA user_version').get().user_version, 99);
  assert.deepEqual(tables(db), before);
  assert.equal(db.prepare('SELECT value FROM future_data').get().value, 'synthetic future sentinel');
  db.close(); assert.equal(existsSync(filename + '.lock'), false);
});

test('a client schema failure rolls back earlier DDL, recovery and version changes', t => {
  const dir = directory(t, 'failed-client'), filename = join(dir, 'client.sqlite');
  let db = new DatabaseSync(filename);
  db.exec("CREATE TABLE preserved(value TEXT); INSERT INTO preserved VALUES('synthetic old sentinel'); CREATE VIEW runs AS SELECT 'running' AS status; PRAGMA user_version=1;");
  const before = tables(db); db.close();
  assert.throws(() => new ClientDatabase(dir));
  db = new DatabaseSync(filename);
  assert.equal(db.prepare('PRAGMA user_version').get().user_version, 1);
  assert.deepEqual(tables(db), before);
  assert.equal(db.prepare('SELECT value FROM preserved').get().value, 'synthetic old sentinel');
  db.close(); assert.equal(existsSync(join(dir, 'client.owner')), false);
});

test('a legacy messages migration failure leaves no partial tables or version marker', t => {
  const filename = join(directory(t, 'failed-messages'), 'messages.sqlite');
  let db = new DatabaseSync(filename);
  db.exec("CREATE TABLE preserved(value TEXT); INSERT INTO preserved VALUES('synthetic message sentinel'); CREATE VIEW operations AS SELECT 'sending' AS status; PRAGMA user_version=0;");
  const before = tables(db); db.close();
  assert.throws(() => new StateStore({ dbPath: filename, binding, now }));
  db = new DatabaseSync(filename);
  assert.equal(db.prepare('PRAGMA user_version').get().user_version, 0);
  assert.deepEqual(tables(db), before);
  assert.equal(db.prepare('SELECT value FROM preserved').get().value, 'synthetic message sentinel');
  db.close(); assert.equal(existsSync(filename + '.lock'), false);
});

test('agent migration failure retains running/unknown allowance evidence and rolls back its DDL', t => {
  const db = new DatabaseSync(join(directory(t, 'failed-agent'), 'client.sqlite'));
  t.after(() => db.close()); migrate(db, now); badTask(db);
  db.exec('DROP TABLE agent_approvals'); const before = tables(db);
  assert.throws(() => migrate(db, now), SyntaxError);
  assert.deepEqual(tables(db), before);
  assert.equal(db.prepare('SELECT status,reserved_tokens FROM agent_calls').get().status, 'running');
  assert.equal(db.prepare('SELECT reserved_tokens FROM agent_calls').get().reserved_tokens, 63418);
  assert.equal(db.prepare('SELECT status FROM agent_operations').get().status, 'executing');
  assert.equal(db.prepare('SELECT task_json FROM agent_tasks').get().task_json, '{');
});

test('failed product startup rolls back the complete shared client/agent startup and releases ownership', async t => {
  const dir = directory(t, 'failed-product');
  const options = { dataDir: dir, cliPath: '/synthetic-managed/lark-cli', now };
  const original = new ClientService(options); await original.shutdown();
  let db = new DatabaseSync(join(dir, 'client.sqlite'));
  badTask(db);
  db.exec("INSERT INTO runs VALUES('fixture_run','fixture_grant','fixture_account','oc_fixture_peer','running',1,NULL,2,0,NULL); INSERT INTO requests VALUES('fixture_request','reading.run','fixture_digest','started',NULL,1); PRAGMA user_version=1;");
  const settings = db.prepare('SELECT * FROM settings ORDER BY key').all(); db.close();
  assert.throws(() => new ClientService(options), SyntaxError);
  assert.equal(existsSync(join(dir, 'client.owner')), false);
  db = new DatabaseSync(join(dir, 'client.sqlite'));
  assert.equal(db.prepare('PRAGMA user_version').get().user_version, 1);
  assert.deepEqual(db.prepare('SELECT * FROM settings ORDER BY key').all(), settings);
  assert.equal(db.prepare('SELECT status FROM runs').get().status, 'running');
  assert.equal(db.prepare('SELECT status FROM requests').get().status, 'started');
  assert.equal(db.prepare('SELECT status FROM agent_calls').get().status, 'running');
  assert.equal(db.prepare('SELECT status FROM agent_operations').get().status, 'executing');
  db.prepare('DELETE FROM agent_tasks').run(); db.close();
  const recovered = new ClientService(options);
  assert.equal(recovered.db.prepare('PRAGMA user_version').get().user_version, 2);
  assert.equal(recovered.db.prepare('SELECT status FROM requests').get().status, 'interrupted');
  assert.equal(recovered.db.prepare('SELECT status FROM agent_calls').get().status, 'interrupted');
  assert.equal(recovered.db.prepare('SELECT status FROM agent_operations').get().status, 'unknown');
  assert.equal(recovered.snapshot().runtime.paused, true);
  await recovered.shutdown();
});

test('a terminated startup rolls back its uncommitted upgrade and permits bounded stale-owner recovery', async t => {
  const dir = directory(t, 'terminated-startup');
  const original = new ClientDatabase(dir); original.set('fixture_preserved', 'synthetic committed value');
  original.db.exec('PRAGMA user_version=1;'); original.close();
  const child = spawn(process.execPath, [fileURLToPath(new URL('./startup-crash-worker.mjs', import.meta.url)), dir], { stdio: ['pipe', 'pipe', 'pipe'] });
  t.after(() => { if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL'); });
  const ready = once(child.stdout, 'data'), closed = once(child, 'close');
  const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
  try { const [data] = await Promise.race([ready, closed.then(() => { throw Error('Synthetic startup child stopped before readiness'); })]); assert.equal(String(data), 'fixture_startup_pending\n'); child.kill('SIGKILL'); await closed; }
  finally { clearTimeout(timer); }
  let db = new DatabaseSync(join(dir, 'client.sqlite'));
  assert.equal(db.prepare('PRAGMA user_version').get().user_version, 1);
  assert.equal(db.prepare("SELECT count(*) n FROM settings WHERE key='fixture_uncommitted'").get().n, 0);
  db.close();
  const recovered = new ClientDatabase(dir);
  assert.equal(recovered.get('fixture_preserved'), 'synthetic committed value');
  assert.equal(recovered.get('fixture_uncommitted'), null);
  assert.equal(recovered.db.prepare('PRAGMA user_version').get().user_version, 2);
  recovered.close(); assert.equal(existsSync(join(dir, 'client.owner')), false);
});
