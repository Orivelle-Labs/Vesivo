import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { existsSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isolatedDirectory } from './fixtures.mjs';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../', import.meta.url));
const { ClientDatabase } = await import(pathToFileURL(resolve(productRoot, 'src/client/database.mjs')));

test('client database uses a private versioned SQLite and retains nonsecret settings across a clean restart', t => {
  const dir = isolatedDirectory(t, 'persistence');
  let db = new ClientDatabase(dir);
  db.set('preferences', { appearance: 'dark', defaultMarker: false });
  // Phase three migrates this same store to schema2; retain all original boundaries.
  assert.equal(db.db.prepare('PRAGMA user_version').get().user_version, 2);
  assert.equal(statSync(join(dir, 'client.sqlite')).mode & 0o777, 0o600);
  assert.equal(statSync(dir).mode & 0o777, 0o700);
  db.close(); db = new ClientDatabase(dir);
  assert.deepEqual(db.get('preferences'), { appearance: 'dark', defaultMarker: false });
  db.close(); assert.equal(existsSync(join(dir, 'client.owner')), false);
});

test('a second live owner cannot open the same client database or replace its ownership token', t => {
  const dir = isolatedDirectory(t, 'ownership');
  const first = new ClientDatabase(dir);
  const tokenBefore = readFileSync(join(dir, 'client.owner'), 'utf8');
  try {
    assert.throws(() => new ClientDatabase(dir), /already owned/);
    assert.equal(readFileSync(join(dir, 'client.owner'), 'utf8'), tokenBefore);
  } finally { first.close(); }
  const reopened = new ClientDatabase(dir); reopened.close();
});

test('corrupt ownership and a future schema fail closed without dropping user data', t => {
  const corruptDir = isolatedDirectory(t, 'corrupt-owner');
  writeFileSync(join(corruptDir, 'client.owner'), '{', { mode: 0o600 });
  assert.throws(() => new ClientDatabase(corruptDir));
  assert.equal(readFileSync(join(corruptDir, 'client.owner'), 'utf8'), '{');
  const futureDir = isolatedDirectory(t, 'future-schema');
  const filename = join(futureDir, 'client.sqlite');
  let future = new DatabaseSync(filename);
  future.exec("CREATE TABLE future_data(value TEXT); INSERT INTO future_data VALUES('synthetic sentinel'); PRAGMA user_version=99;"); future.close();
  assert.throws(() => new ClientDatabase(futureDir), /Newer database schema/);
  future = new DatabaseSync(filename);
  assert.equal(future.prepare('PRAGMA user_version').get().user_version, 99);
  assert.equal(future.prepare('SELECT value FROM future_data').get().value, 'synthetic sentinel');
  future.close(); assert.equal(existsSync(join(futureDir, 'client.owner')), false);
});

test('restart marks interrupted run/request outcomes without refunding already reserved cumulative usage', t => {
  const dir = isolatedDirectory(t, 'interrupted-run');
  let db = new ClientDatabase(dir);
  db.db.exec("INSERT INTO usage VALUES('synthetic-grant','synthetic-chat',2,3,1795400000000); INSERT INTO runs VALUES('synthetic-run','synthetic-grant','synthetic-account','synthetic-chat','running',1795400000000,NULL,3,0,NULL); INSERT INTO requests VALUES('synthetic-request','reading.run','synthetic-digest','started',NULL,1795400000000);");
  db.close(); db = new ClientDatabase(dir);
  assert.equal(db.db.prepare('SELECT status FROM runs').get().status, 'interrupted');
  assert.equal(db.db.prepare('SELECT status FROM requests').get().status, 'interrupted');
  const usage = db.db.prepare('SELECT windows_used,requests_used FROM usage').get();
  assert.equal(usage.windows_used, 2); assert.equal(usage.requests_used, 3);
  db.close();
});
