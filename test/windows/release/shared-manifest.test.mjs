// Offline compatibility model. Requires the original release tags, not network
// access or signing material. Does not run an installer or authorize a release.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { endpoint, olderVersion, releaseVersion } from '../../../tools/github/release.mjs';

const root = new URL('../../../', import.meta.url);
const receipt = JSON.parse(readFileSync(new URL('tools/github/transition-receipt.json', root)));
const old = ['v1.1.0', ...Array.from({ length: 10 }, (_, i) => `v1.2.${i}`)];
const mac = 'darwin-aarch64';
const windows = 'windows-x86_64';
// Illustrative future versions only. No tag or release is created.
const bridge = 'v1.2.10';
const shared = 'v1.3.0';

function historical(tag, file) {
  return execFileSync('git', ['show', `refs/tags/${tag}:src-tauri/src/${file}.rs`], {
    cwd: root, encoding: 'utf8', env: { ...process.env, GIT_NO_LAZY_FETCH: '1' },
  });
}

test('v1.0.0 keeps receiving the frozen v1.1.0 Mac manifest via latest.json', () => {
  assert.ok(historical('v1.0.0', 'updates').includes(`"${endpoint}"`));
  const bytes = Buffer.from(receipt.latestBase64, 'base64');
  const asset = receipt.assets.find(a => a.name === 'latest.json');
  assert.equal(bytes.length, asset.bytes);
  assert.equal(createHash('sha256').update(bytes).digest('hex'), asset.sha256);
  const doc = JSON.parse(bytes);
  assert.equal(doc.version, '1.1.0');
  assert.deepEqual(Object.keys(doc.platforms), [mac]);
});

test('the historical parsers, discovery rules and sealed v5 Mac inventory agree', () => {
  for (const tag of old) {
    const code = historical(tag, 'updates');
    for (const rule of [
      'doc["platforms"].as_object().is_some_and(|p| p.len() == 1)',
      'if target >= [1, 2, 0] {\n        "release.json"',
      '[here[1], here[1] + 1].into_iter().find_map',
      '.rev()\n            .find(|&(&v, _)| v > here && v[0] == here[0] && v[1] == minor)',
    ]) assert.ok(code.includes(rule), `${tag} discovery or parse rule missing: ${rule}`);
    const verifier = historical(tag, 'worker/transition');
    for (const rule of [
      'manifest["schemaVersion"] == 5', 'manifest["cliVersion"] == "1.0.100"',
      'release["protocolVersion"] == 3', 'files == allowed && dirs == expected_dirs',
    ]) assert.ok(verifier.includes(rule), `${tag} v5 rule missing: ${rule}`);
  }
});

// Model only the version choice among visible stable tags and the old platform
// constraint. Signed payloads and rollback need the real archive upgrade tests.
function next(current, releases) {
  assert.ok(releases.has(current), 'missing installed version');
  const [major, minor] = releaseVersion(current).split('.').map(Number);
  const newer = [...releases.keys()].filter(tag => olderVersion(current, tag));
  for (const line of [minor, minor + 1]) {
    const eligible = newer.filter(tag => tag.startsWith(`v${major}.${line}.`));
    if (!eligible.length) continue;
    const tag = eligible.reduce((a, b) => olderVersion(a, b) ? b : a);
    if (old.includes(current)) assert.deepEqual(releases.get(tag), [mac], 'old Mac parser rejects this manifest');
    return tag;
  }
  assert.equal(newer.length, 0, 'missing intermediate minor');
  return null;
}

test('all historical discovery clients reach a Mac-only bridge before a shared minor', () => {
  const releases = new Map(old.map(tag => [tag, [mac]]));
  releases.set(bridge, [mac]).set(shared, [mac, windows]);
  for (const tag of old) assert.equal(next(tag, releases), bridge);
  assert.equal(next(bridge, releases), shared);
  assert.equal(next(shared, releases), null);
});

test('a missing bridge or a higher dual-platform patch bypasses the Mac-only bridge', () => {
  const releases = new Map(old.map(tag => [tag, [mac]]));
  releases.set(shared, [mac, windows]);
  assert.throws(() => next('v1.2.9', releases), /old Mac parser/);
  releases.set(bridge, [mac]).set('v1.2.11', [mac, windows]);
  for (const tag of old) assert.throws(() => next(tag, releases), /old Mac parser/);
  assert.throws(() => next(bridge, new Map([[bridge, [mac]], ['v1.4.0', [mac, windows]]])), /missing intermediate minor/);
});
