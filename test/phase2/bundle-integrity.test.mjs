import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { chmodSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { hasDeveloperDependencies, inspectResources, isArm64MachO } from '../../tools/phase2/acceptance-bundle.mjs';
import { isolatedDirectory } from './fixtures.mjs';

const hash = b => createHash('sha256').update(b).digest('hex');
const machO = () => { const b = Buffer.alloc(32); b.writeUInt32LE(0xfeedfacf); b.writeUInt32LE(0x0100000c, 4); return b; };
test('otool executable heading under a developer path is allowed while an actual Homebrew dylib dependency is denied', () => {
  const heading = '/Users/synthetic/Project With Spaces/Vesivo.app/Contents/MacOS/vesivo:\n';
  const system = '\t/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit (compatibility version 45.0.0, current version 2778.0.0)\n\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1351.0.0)\n';
  assert.equal(hasDeveloperDependencies(heading + system), false);
  assert.equal(hasDeveloperDependencies(heading + system + '\t/opt/homebrew/opt/example/lib/libexample.dylib (compatibility version 1.0.0, current version 1.0.0)\n'), true);
  assert.equal(hasDeveloperDependencies(heading + '\t/Users/synthetic/local/lib.dylib (compatibility version 1.0.0, current version 1.0.0)\n'), true);
});
function resourcesFixture(t) {
  const dir = isolatedDirectory(t, 'bundle');
  const paths = ['runtime/node', 'cli/lark-cli', 'worker/package.json', 'worker/src/client/worker.mjs', 'worker/src/client/service.mjs', 'worker/src/cli/adapter.js', 'worker/src/state/store.js', 'worker/src/messages/poller.js', 'worker/config/cli-lock.json', 'worker/config/runtime-lock.json', 'licenses/node-LICENSE', 'licenses/lark-cli-LICENSE'];
  const files = paths.map(path => {
    const absolute = join(dir, path); mkdirSync(dirname(absolute), { recursive: true });
    const executable = ['runtime/node', 'cli/lark-cli'].includes(path);
    writeFileSync(absolute, executable ? machO() : '{}\n');
    if (executable) chmodSync(absolute, 0o755);
    return { path, sha256: hash(readFileSync(absolute)), ...(executable ? { executable: true } : {}) };
  });
  const manifest = { schemaVersion: 1, nodeVersion: 'v24.18.0', cliVersion: '1.0.100', files };
  const save = () => writeFileSync(join(dir, 'manifest.json'), JSON.stringify(manifest)); save();
  return { dir, manifest, save };
}

test('static bundle inspection never reports launch success and detects a modified runtime despite a matching filename', t => {
  const f = resourcesFixture(t);
  assert.equal(inspectResources(f.dir).ok, true);
  assert.equal(inspectResources(f.dir).launched, false);
  writeFileSync(join(f.dir, 'runtime/node'), 'corrupted');
  const result = inspectResources(f.dir);
  assert.equal(result.ok, false);
  assert.match(result.errors.join('\n'), /digest mismatch.*runtime\/node/);
});

test('manifest replacement, traversal, symlinks, omitted assets and unreviewed resources fail closed', t => {
  const f = resourcesFixture(t);
  const trusted = hash(readFileSync(join(f.dir, 'manifest.json')));
  f.manifest.files.push({ path: '../outside', sha256: 'a'.repeat(64) });
  f.manifest.files = f.manifest.files.filter(x => x.path !== 'worker/src/state/store.js');
  symlinkSync(join(f.dir, 'runtime/node'), join(f.dir, 'linked-node'));
  f.save();
  const result = inspectResources(f.dir, { expectedManifestDigest: trusted });
  assert.equal(result.ok, false);
  for (const pattern of [/manifest differs/, /Unsafe.*entry/, /Required runtime.*store.js/, /symlink/, /Unreviewed.*store.js/]) assert.match(result.errors.join('\n'), pattern);
});

test('pin mismatch and architecture mismatch are rejected independently of manifest hashes', t => {
  const f = resourcesFixture(t);
  const wrongCpu = machO(); wrongCpu.writeUInt32LE(0x01000007, 4);
  writeFileSync(join(f.dir, 'runtime/node'), wrongCpu);
  f.manifest.files.find(x => x.path === 'runtime/node').sha256 = hash(wrongCpu); f.save();
  const result = inspectResources(f.dir, { nodeDigest: 'b'.repeat(64) });
  assert.equal(result.ok, false);
  assert.match(result.errors.join('\n'), /pinned binary/);
  assert.match(result.errors.join('\n'), /not arm64 Mach-O/);
  assert.equal(isArm64MachO(Buffer.alloc(0)), false);
});

test('phase-two package rejects SendService, fixture payloads and developer source paths', t => {
  const f = resourcesFixture(t);
  writeFileSync(join(f.dir, 'worker/src/messages/send-service.js'), 'export {};');
  writeFileSync(join(f.dir, 'worker/src/client/service.mjs'), 'const sample = "oc_fixture_person"; const source = "/Users/example/source";');
  const result = inspectResources(f.dir);
  assert.equal(result.ok, false);
  assert.match(result.errors.join('\n'), /includes SendService/);
  assert.match(result.errors.join('\n'), /Development path, fixture/);
});
