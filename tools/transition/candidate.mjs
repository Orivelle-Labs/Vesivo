// Offline only. Copy the released bridge verbatim and build the new application
// through the normal v5 resource policy. No private keys, updater, tags or upload.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { resolveVersion, stageBuild, versionedMetadata } from '../version.mjs';
import { verifiedTransition, releaseNames } from '../github/release.mjs';
import { ROOT, hash, inventory, pinnedSelfSignedCertificate, readJSON, readPlist, verifySignature } from '../phase4/integrity.mjs';
import { assertSourceUnchanged, releaseBuildEnvironment } from '../phase4/release.mjs';
import { installWorker, prepareWorker, sealWorkerManifest, workerPath } from '../phase4/rust-worker.mjs';
import { writeNotices } from '../phase4/notices.mjs';
import { checkModelRuntime } from './model-runtime.mjs';

const run = process.argv[2];
assert.match(run, /^[a-z0-9-]{1,48}$/);
const out = join(ROOT, '.local', run);
const identity = resolveVersion(ROOT);
assert(!identity.tag && process.platform === 'darwin' && process.arch === 'arm64');
assertSourceUnchanged(identity.commit);
const env = { ...releaseBuildEnvironment(), TMPDIR: join(ROOT, '.local/tmp'), COPYFILE_DISABLE: '1',
  NPM_CONFIG_CACHE: join(ROOT, '.local/npm'), NPM_CONFIG_UPDATE_NOTIFIER: 'false', NPM_CONFIG_OFFLINE: 'true' };
for (const k of Object.keys(env)) if (/^(APPLE_|TAURI_SIGNING_|VESIVO_RELEASE_|VESIVO_WORKER_)/.test(k)) delete env[k];
const exec = (bin, args, cwd = ROOT) => execFileSync(bin, args, { env, cwd, stdio: 'inherit' });
const digest = file => hash(readFileSync(file));
const json = (file, data) => writeFileSync(file, JSON.stringify(data, null, 2) + '\n');
const signer = pinnedSelfSignedCertificate();
const key = process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY;
const bridge = await verifiedTransition(join(ROOT, '.local/previous-release'), key);
assert.equal(execFileSync('git', ['rev-parse', 'refs/tags/v1.1.0^{commit}'], { cwd: ROOT, encoding: 'utf8' }).trim(), bridge.commit);
mkdirSync(out, { mode: 0o700 });
const t = join(out, 'T'), dir = join(out, 'R');
mkdirSync(t, { mode: 0o700 });
mkdirSync(dir, { mode: 0o700 });
const previous = join(t, 'Vesivo.app.tar.gz');
copyFileSync(join(bridge.directory, releaseNames('1.1.0').update), previous);
assert.equal(digest(previous), bridge.receipt.assets.find(a => a.name === releaseNames('1.1.0').update).sha256);
exec('/usr/bin/tar', ['-xzf', previous, '-C', t]);
const original = join(t, 'Vesivo.app');
const oldHost = readFileSync(join(original, 'Contents/MacOS/vesivo'));
assert(oldHost.includes(key));
const oldResources = join(original, 'Contents/Resources/resources');
const old = readJSON(join(oldResources, 'manifest.json'));
assert.equal(old.schemaVersion, 4);
assert.equal(old.release.sourceCommit, bridge.commit);
assert.equal(old.release.version, '1.1.0');
assert.equal(old.release.buildNumber, '117');
assert.deepEqual(old.release.signer, signer);
const check = (path, identifier, policy) => {
  const proof = verifySignature(path, { ...signer, identifier, entitlements: readPlist(join(ROOT, 'src-tauri/entitlements', policy + '.plist')) });
  assert(proof.ok, proof.errors.join(', '));
};
check(original, 'app.vesivo.client', 'main');
check(join(original, workerPath), 'app.vesivo.client.worker', 'cli');
check(join(oldResources, 'cli/lark-cli'), 'app.vesivo.client.cli.lark-cli', 'cli');
check(join(oldResources, 'runtime/node'), 'app.vesivo.client.runtime.node', 'node');
const baseline = { version: old.release.version, build: old.release.buildNumber, commit: bridge.commit,
  distribution: 'published', resourceProtocol: 4, archiveSha256: digest(previous),
  workerSha256: digest(join(original, workerPath)), files: Object.fromEntries(inventory(original).files) };
json(join(t, 'published.json'), baseline);

const version = '1.2.0';
const stage = stageBuild(ROOT, dir, { ...identity, sourceCommit: identity.commit });
const meta = versionedMetadata(ROOT, { ...identity, version });
for (const [file, text] of Object.entries(meta)) writeFileSync(join(stage, file), text);
const config = JSON.parse(meta['config/release.json']);
assert.equal(config.resourceProtocolVersion, 5);
assert.equal(config.updateMode, 'manual');
assert(!Object.hasOwn(config, 'updaterPublicKey'));
json(join(stage, 'config/release.json'), { ...config, distribution: 'engineering-only' });
const helper = prepareWorker(stage, env, exec);
const cli = join(stage, 'src-tauri/resources/cli/lark-cli');
assert.equal(digest(cli), old.release.upstreamBinaries['cli/lark-cli']);
copyFileSync(join(oldResources, 'cli/lark-cli'), cli);
chmodSync(cli, 0o755);
const manifest = sealWorkerManifest(stage, helper, identity.commit);
exec(process.execPath, [join(ROOT, 'node_modules/@tauri-apps/cli/tauri.js'), 'build',
  '--config', join(ROOT, 'config/release-build.json'), '--bundles', 'app', '--no-sign', '--ci', '--', '--locked', '--offline'], stage);
const app = join(dir, 'Vesivo.app');
cpSync(join(env.CARGO_TARGET_DIR, 'release/bundle/macos/Vesivo.app'), app, { recursive: true, errorOnExist: true, force: false });
installWorker(app, helper, env);
writeNotices(join(app, 'Contents/Resources/THIRD-PARTY-NOTICES.txt'));
copyFileSync(join(ROOT, 'docs/phase4/user/guide.md'), join(app, 'Contents/Resources/Vesivo-Guide.md'));
exec('/usr/bin/codesign', ['--force', '-s', '-', '--timestamp=none', '--options', 'runtime', '--entitlements',
  join(ROOT, 'src-tauri/entitlements/main.plist'), app]);
exec('/usr/bin/codesign', ['--verify', '--strict', app]);
const plist = readPlist(join(app, 'Contents/Info.plist'));
assert.equal(plist.CFBundleShortVersionString, version);
assert.equal(plist.CFBundleVersion, identity.buildNumber);
const binary = readFileSync(join(app, 'Contents/MacOS/vesivo'));
const modelRuntime = checkModelRuntime(readFileSync(join(env.CARGO_TARGET_DIR, 'release/vesivo.d'), 'utf8'), stage, binary);
assert(binary.includes(manifest) && binary.includes(digest(helper)) && !binary.includes(key));
assert(!binary.includes(resolve(ROOT)) && !binary.includes('localhost:1428'));
const tree = inventory(app);
const executables = [...tree.files].filter(([, f]) => f.executable).map(([n]) => n).sort();
assert.deepEqual(executables, ['Contents/MacOS/vesivo', workerPath, 'Contents/Resources/resources/cli/lark-cli'].sort());
assert.equal(tree.files.size, 11);
const archive = join(dir, 'Vesivo.app.tar.gz');
exec('/usr/bin/tar', ['-czf', archive, '-C', dir, 'Vesivo.app']);
json(join(dir, 'engineering.json'), { kind: 'R', version, build: identity.buildNumber, commit: identity.commit,
  previousCommit: bridge.commit, resourceProtocol: 5, releaseReady: false, distribution: 'engineering-only',
  signing: 'adhoc host + worker', pinnedResources: ['cli/lark-cli'], modelRuntime, updater: 'manual',
  workerSha256: digest(join(app, workerPath)), archiveSha256: digest(archive), files: Object.fromEntries(tree.files) });
const bytes = path => [...inventory(path).files.keys()].reduce((n, file) => n + statSync(join(path, file)).size, 0);
json(join(out, 'comparison.json'), {
  published: { app: bytes(original), archive: statSync(previous).size, files: Object.keys(baseline.files).length },
  engineering: { app: bytes(app), archive: statSync(archive).size, files: tree.files.size, executables },
});
console.log('Engineering only', version, digest(archive));
assertSourceUnchanged(identity.commit);
