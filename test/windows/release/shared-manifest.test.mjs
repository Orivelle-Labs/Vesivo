// Offline compatibility model. Requires the original release tags, not network
// access or signing material. Does not run an installer or authorize a release.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { assembleRelease, endpoint, olderVersion, releaseNames, releaseVersion, repository,
  verifyUpdaterSignature } from '../../../tools/github/release.mjs';
import { issue, nsis } from './rehearse.mjs';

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

test('one shared manifest signs distinct platform payloads without widening the publisher', async t => {
  const sample = JSON.parse(readFileSync(new URL('dual-wire.json', import.meta.url)));
  const fresh = issue(Buffer.from(sample.windows));
  assert.notEqual(fresh.publicKey, sample.publicKey);
  assert.equal(nsis(Buffer.from(sample.windows)), false);
  assert.equal(nsis(Buffer.from('MZ' + '0'.repeat(100))), false);
  const dir = mkdtempSync(join(fileURLToPath(new URL('.', import.meta.url)), '.wire-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  const version = releaseVersion(shared);
  const names = releaseNames(version);
  const setup = 'Vesivo-' + shared + '-windows-x86_64-setup.exe';
  const base = 'https://github.com/' + repository + '/releases/download/' + shared + '/';
  const macFile = join(dir,names.update), windowsFile = join(dir,setup);
  writeFileSync(macFile, sample.mac);
  writeFileSync(windowsFile, sample.windows);
  for (const wire of [sample, fresh]) {
    const {platforms, version:reported} = JSON.parse(wire.manifest);
    assert.equal(reported,version);
    assert.deepEqual(Object.keys(platforms), [mac,windows]);
    assert.equal(wire.releases[0].tag_name,'v1.2.99');
    assert.equal(wire.releases[1].tag_name,shared);
    const assets = wire.releases[1].assets;
    assert.deepEqual(assets.map(a=>a.name), ['release.json',names.update,setup]);
    for (const [artifact, raw] of [[assets[0],wire.manifest],[assets[1],sample.mac],[assets[2],sample.windows]]) {
      assert.equal(artifact.browser_download_url,base+artifact.name);
      assert.equal(artifact.size,Buffer.byteLength(raw));
      assert.equal(artifact.digest,'sha256:'+createHash('sha256').update(raw).digest('hex'));
    }
    for (const [platform, name, file, other] of [[mac,names.update,macFile,windowsFile],[windows,setup,windowsFile,macFile]]) {
      const {url,signature} = platforms[platform];
      assert.equal(url,base+name);
      const comment = Buffer.from(signature,'base64').toString('utf8').split('\n')[2];
      assert.deepEqual(comment.split('\t').slice(1),['file:'+name,'version:'+version]);
      await verifyUpdaterSignature(file,signature,version,wire.publicKey);
      await assert.rejects(verifyUpdaterSignature(other,signature,version,wire.publicKey), /invalid/);
      await assert.rejects(verifyUpdaterSignature(file,signature,'1.3.1',wire.publicKey), /version/);
    }
  }
  const doc = JSON.parse(fresh.manifest);
  await assert.rejects(verifyUpdaterSignature(windowsFile,doc.platforms[windows].signature,version,sample.publicKey));
  writeFileSync(join(dir,names.macos),'synthetic DMG');
  writeFileSync(join(dir,names.signature),doc.platforms[mac].signature);
  await assert.rejects(assembleRelease(dir,shared,fresh.publicKey), /unexpected release file/);
});
