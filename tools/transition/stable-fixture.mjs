// Generate a second, pre-focus fixture with the actual tagged ClientService.
// Use only the development test process, never an interpreter from an app.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { ROOT, hash } from '../phase4/integrity.mjs';

export function stableFixture(root) {
  const version = '15aeb373d7bb4ab39020ae0725fcdb89425a4500';
  const fixture = join(root, 'v1-source');
  const path = 'src-tauri/src/takeover/tests';
  const dir = join(fixture, path);
  mkdirSync(fixture, { mode: 0o700 });
  const archive = execFileSync('git', ['archive', version, 'src', 'package.json', 'config',
    'test/phase2/fixtures.mjs', 'test/phase4/backend/owned-runtime-fixture.mjs'], { cwd: ROOT, maxBuffer: 16 * 1024 * 1024 });
  execFileSync('/usr/bin/tar', ['-xf', '-', '-C', fixture], { input: archive });
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  copyFileSync(join(ROOT, path, 'freeze.mjs'), join(dir, 'freeze.mjs'));
  execFileSync(process.execPath, [join(dir, 'freeze.mjs')], { cwd: fixture, stdio: 'inherit' });
  const db = new DatabaseSync(':memory:');
  db.exec(readFileSync(join(dir, 'legacy-client.sql'), 'utf8'));
  const binding = db.prepare('SELECT account_key, binding_json FROM accounts').get();
  const b = JSON.parse(binding.binding_json);
  const key = hash(JSON.stringify([b.platform, b.tenantId, b.appId, b.userOpenId, b.configInstance]));
  assert.equal(binding.account_key, key);
  const count = db.prepare("SELECT COUNT(*) AS n FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'").get().n;
  assert.equal(count, 23);
  assert.equal(db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE name LIKE 'focus_%'").get().n, 0);
  db.close();
  writeFileSync(join(dir, 'expected-key.txt'), key, { flag: 'wx' });
  console.log('Synthetic fixture from', version, 'with', count, 'client tables and no group focus tables');
}
