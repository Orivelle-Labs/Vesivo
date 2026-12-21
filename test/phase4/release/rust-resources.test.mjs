import test from 'node:test';
import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import {
  ROOT, assertRustResources, expectedResourcePaths, hash, pinnedSelfSignedCertificate,
  readJSON, releaseConfig, validateManifest,
} from '../../../tools/phase4/integrity.mjs';
import { main as developerId } from '../../../tools/phase4/release.mjs';

const cli = 'cli/lark-cli';
const files = [cli, 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE'];

test('Tauri and the signing policy enumerate only the v5 CLI, its licenses and manifest', () => {
  const c = releaseConfig();
  assertRustResources(c);
  assert.deepEqual(expectedResourcePaths(), files);
  const tauri = readJSON(join(ROOT, 'src-tauri/tauri.conf.json'));
  assert.deepEqual(tauri.bundle.resources,
    Object.fromEntries([...files, 'manifest.json'].map(name => ['resources/' + name, 'resources/' + name])));
  for (const nestedCode of [
    [], [...c.nestedCode, { path: 'runtime/node' }],
    [{ ...c.nestedCode[0], entitlements: 'src-tauri/entitlements/node.plist' }],
    [{ ...c.nestedCode[0], identifier: 'other' }],
  ]) assert.throws(() => assertRustResources({ ...c, nestedCode }));
});

function fixture(t) {
  const parent = join(ROOT, '.local/phase4-test');
  mkdirSync(parent, { recursive: true });
  const root = mkdtempSync(join(parent, 'v5-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const name of ['client/licenses/lucide.LICENSE', 'config/cli-lock.json']) {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    copyFileSync(join(ROOT, name), join(root, name));
  }
  const c = { ...releaseConfig(), version: '1.2.0', buildNumber: '118' };
  writeFileSync(join(root, 'config/release.json'), JSON.stringify(c));
  const manifest = {
    schemaVersion: 5, phase: 4, cliVersion: '1.0.100',
    release: {
      protocolVersion: 3, bundleIdentifier: c.bundleIdentifier, version: c.version, buildNumber: c.buildNumber,
      sourceCommit: 'c'.repeat(40), signer: pinnedSelfSignedCertificate(),
      upstreamBinaries: { [cli]: readJSON(join(root, 'config/cli-lock.json')).binary.sha256 },
      workerSha256: hash('signed worker'),
    },
    files: [
      { path: cli, sha256: hash('signed CLI'), executable: true },
      { path: files[1], sha256: 'c969fc7e3af68e6bf40b0d8dd9c3dcc377eb685a2139535b203b39fdcad739ee' },
      { path: files[2], sha256: hash(readFileSync(join(root, 'client/licenses/lucide.LICENSE'))) },
    ],
  };
  assert.deepEqual(validateManifest(manifest, root), []);
  return { root, manifest };
}

test('v5 accepts subsequent stable releases and rejects older or malformed versions', t => {
  const { manifest, root } = fixture(t);
  const path = join(root, 'config/release.json');
  const config = readJSON(path);
  const valid = ['1.2.1', '1.2.2', '1.3.0', '2.0.0'];
  for (const version of [...valid, '1.1.99', '0.0.117', '1.2.01', '1.2.1-rc.1']) {
    manifest.release.version = version;
    writeFileSync(path, JSON.stringify({ ...config, version }));
    assert.deepEqual(validateManifest(manifest, root), valid.includes(version) ? [] : ['Invalid release identity']);
  }
});

test('v5 requires the signed Rust worker, immutable provenance and both reviewed license texts', t => {
  const { manifest, root } = fixture(t);
  for (const change of [
    m => delete m.release.workerSha256, m => m.release.workerSha256 = 'other',
    m => m.release.sourceCommit = 'short', m => m.release.protocolVersion = 2,
    m => m.release.version = '1.1.0', m => m.release.buildNumber = '117',
    m => m.release.signer.certificateSha256 = hash('other'), m => m.release.signer.kind = 'adhoc',
    m => m.release.upstreamBinaries[cli] = m.files[0].sha256,
    m => m.files[1].sha256 = hash('changed'), m => m.files[2].sha256 = hash('changed'),
    m => m.files[0].executable = false, m => m.files[1].executable = true,
    m => m.files.push(m.files[0]), m => m.files.pop(), m => m.files[1].path = '../escape',
  ]) {
    const altered = structuredClone(manifest);
    change(altered);
    assert.ok(validateManifest(altered, root).length, String(change));
  }
});

test('legacy metadata, runtime, JavaScript and launcher entries cannot ride along in v5', t => {
  const { manifest, root } = fixture(t);
  for (const change of [
    m => m.schemaVersion = 4, m => m.nodeVersion = 'v24.18.0',
    m => m.release.upstreamBinaries['runtime/node'] = hash('legacy'),
    ...['runtime/node', 'licenses/node-LICENSE', 'worker/src/client/worker.mjs', 'launcher'].map(path =>
      m => m.files.push({ path, sha256: hash('legacy') })),
  ]) {
    const altered = structuredClone(manifest);
    change(altered);
    assert.ok(validateManifest(altered, root).length, String(change));
  }
});

test('v5 stops legacy Developer ID commands before any signing, Apple submission or packaging', async () => {
  for (const command of ['preflight', 'build', 'submit-app', 'package', 'submit-dmg', 'seal'])
    await assert.rejects(developerId([command]), /disabled for the v5 self-signed release line/);
});
