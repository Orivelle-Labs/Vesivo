import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { sha256 } from '../../../tools/phase4/notices.mjs';
import { generateWindowsNotices, writeWindowsNotices, webviewLicense } from '../../../tools/windows/notices.mjs';

const tar = process.platform === 'win32' ? join(process.env.SystemRoot, 'System32/tar.exe') : '/usr/bin/tar';
const source = 'registry+https://github.com/rust-lang/crates.io-index';

function fixture(t) {
  const parent = resolve('.local/windows-notices-test');
  mkdirSync(parent, { recursive: true });
  const root = mkdtempSync(join(parent, 'workspace with spaces-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  function put(path, value) {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, typeof value === 'string' ? value : JSON.stringify(value));
    return file;
  }
  put('LICENSE', 'Project license');
  put('NOTICE', 'Project attribution');
  const npm = { path: 'node_modules/synthetic', name: 'synthetic', version: '1.2.3',
    source: 'https://registry.npmjs.org/synthetic/-/synthetic-1.2.3.tgz',
    integrity: 'sha512-' + Buffer.alloc(64, 3).toString('base64'), declaredLicense: 'MIT',
    files: [{ origin: 'package', path: 'LICENSE', sha256: sha256('shared npm license') }] };
  const own = { dependencies: { synthetic: npm.version } };
  put('package.json', own);
  put('package-lock.json', { lockfileVersion: 3, packages: { '': own, [npm.path]: {
    version: npm.version, license: npm.declaredLicense, integrity: npm.integrity, resolved: npm.source,
  } } });
  put(npm.path + '/package.json', { name: npm.name, version: npm.version, license: npm.declaredLicense });
  put(npm.path + '/LICENSE', 'shared npm license');
  const cli = { version: '2.3.4', tag: 'v2.3.4', sourceRepository: 'https://github.com/larksuite/cli',
    license: 'MIT', sourceRevision: '1'.repeat(40) };
  const shared = JSON.stringify(cli) + '\n';
  put('config/cli-lock.json', shared.replaceAll('\n', '\r\n'));
  put('config/windows-assets.json', { cliLockSha256: sha256(shared), archiveSha256: '2'.repeat(64),
    binarySha256: sha256('synthetic CLI'), licenseSha256: sha256('synthetic CLI license') });
  const files = Object.entries({ 'cli/lark-cli.exe': 'synthetic CLI', 'worker/vesivo-worker.exe': 'synthetic worker',
    'licenses/lark-cli-LICENSE': 'synthetic CLI license', 'licenses/lucide-LICENSE': 'synthetic Lucide license' })
    .map(([path, value]) => {
      put('src-tauri/resources/' + path, value);
      return { path, sha256: sha256(value), ...(path.endsWith('.exe') ? { executable: true } : {}) };
    });
  put('client/licenses/lucide.LICENSE', 'synthetic Lucide license');
  const manifest = { schemaVersion: 5, phase: 4, platform: 'windows-x86_64', cliVersion: cli.version, files };
  put('src-tauri/resources/manifest.json', manifest);
  const crate = 'fixture-1.0.0';
  const cargoHome = join(root, 'cargo-home');
  const directory = 'cargo-home/registry/src/fixture-index/' + crate;
  const revision = 'a'.repeat(40);
  const pkg = {
    id: 'third-party', source, name: 'fixture', version: '1.0.0', license: 'MIT', authors: ['Synthetic author'],
    repository: 'https://github.com/example/fixture',
    manifest_path: put(directory + '/Cargo.toml', '[package]\nname="fixture"\nversion="1.0.0"\nlicense="MIT"\nauthors=["Synthetic author"]\nrepository="https://github.com/example/fixture"\n'),
  };
  put(directory + '/.cargo_vcs_info.json', { git: { sha1: revision }, path_in_vcs: 'lib' });
  put(directory + '/LICENSE', 'synthetic crate license');
  put(directory + '/nested/NOTICE.md', 'nested synthetic notice');
  put(directory + '/copying.rs', 'not a notice');
  const archive = join(cargoHome, 'registry/cache/fixture-index/' + crate + '.crate');
  function pack() {
    mkdirSync(dirname(archive), { recursive: true });
    execFileSync(tar, ['-czf', archive, '-C', dirname(join(root, directory)), crate], { windowsHide: true });
    const checksum = sha256(readFileSync(archive));
    put('Cargo.lock', `version = 4\n\n[[package]]\nname = "fixture"\nversion = "1.0.0"\nsource = "${source}"\nchecksum = "${checksum}"\n`);
    return checksum;
  }
  const checksum = pack();
  const metadata = { packages: [
    { id: 'owned', source: null, manifest_path: put('src-tauri/Cargo.toml', '[package]\nname="owned"\nversion="0.0.0"\n') }, pkg,
    { id: 'unused', name: 'mac-only', source },
  ], workspace_members: ['owned'], resolve: { nodes: [{ id: 'owned', deps: [{ pkg: 'third-party' }] }, { id: 'third-party', deps: [] }] } };
  const lock = { schemaVersion: 1, target: 'aarch64-apple-darwin', npm: [npm], cargo: [{ name: 'mac-only', version: '1.0.0', source }] };
  put('config/third-party-license-lock.json', lock);
  return { root, options: { root, cargoHome, metadata }, manifest, lock, put, pack, checksum, archive, directory, revision,
    out: join(root, '.local/windows/trial/payload/THIRD-PARTY-NOTICES.txt') };
}

test('Windows retains only the reachable graph, verified nested notices and both bundled licenses', t => {
  const f = fixture(t);
  const result = writeWindowsNotices(f.out, f.options);
  assert.equal(result.sha256, sha256(readFileSync(f.out)));
  assert.equal(result.text, generateWindowsNotices(f.options).text);
  assert.deepEqual([result.npmPackages, result.cargoPackages, result.licenseFiles], [1, 1, 5]);
  for (const expected of ['Project license', 'Project attribution', 'Windows x64 Cargo', 'shared npm license',
    'synthetic crate license', 'nested synthetic notice', f.checksum, f.revision, 'Published authors: Synthetic author',
    'lark-cli-2.3.4-windows-amd64.zip', 'synthetic CLI license', 'synthetic Lucide license']) {
    assert.ok(result.text.includes(expected), expected);
  }
  assert.doesNotMatch(result.text, /mac-only|macOS|Contents\/Resources|Node\.js|not a notice|workspace with spaces/);
  assert.throws(() => writeWindowsNotices('THIRD-PARTY-NOTICES.txt', f.options), /absolute/);
  assert.throws(() => writeWindowsNotices(join(f.root, '../THIRD-PARTY-NOTICES.txt'), f.options), /project-owned/);
});

test('a modified Windows archive, manifest, VCS record or retained notice fails before replacement', t => {
  const f = fixture(t);
  const first = writeWindowsNotices(f.out, f.options);
  for (const [path, cause] of [['LICENSE', /Cargo notice differs/], ['Cargo.toml', /Cached Cargo manifest/],
    ['.cargo_vcs_info.json', /Cargo source revision/], ['nested/NOTICE.md', /ENOENT/]]) {
    const file = join(f.root, f.directory, path), original = readFileSync(file);
    if (path.startsWith('nested/')) rmSync(file);
    else writeFileSync(file, 'replaced');
    assert.throws(() => writeWindowsNotices(f.out, f.options), cause);
    writeFileSync(file, original);
  }
  writeFileSync(f.archive, 'untrusted');
  assert.throws(() => writeWindowsNotices(f.out, f.options), /archive checksum differs/);
  assert.equal(readFileSync(f.out, 'utf8'), first.text);
});

test('a locked crate with no license text cannot pass using its SPDX declaration alone', t => {
  const f = fixture(t);
  for (const path of ['LICENSE', 'nested/NOTICE.md']) rmSync(join(f.root, f.directory, path));
  f.pack();
  assert.throws(() => generateWindowsNotices(f.options), /Missing Windows crate license text: fixture@1.0.0/);
});

test('shared npm and Cargo entries still require the reviewed identity and metadata', t => {
  const f = fixture(t);
  f.lock.cargo.push({ name: 'fixture', version: '1.0.0', source, declaredLicense: 'MIT',
    checksum: f.checksum, authors: ['unreviewed change'] });
  f.put('config/third-party-license-lock.json', f.lock);
  assert.throws(() => generateWindowsNotices(f.options), /published metadata differs/);
  f.put('node_modules/synthetic/LICENSE', 'unreviewed');
  assert.throws(() => generateWindowsNotices(f.options), /License digest mismatch/);
});

test('the resource manifest cannot independently re-pin CLI and Lucide bytes or substitute another platform', t => {
  const f = fixture(t);
  for (const file of f.manifest.files.filter(file => !file.path.startsWith('worker/'))) {
    const path = 'src-tauri/resources/' + file.path;
    const original = readFileSync(join(f.root, path), 'utf8');
    f.put(path, 'substitute');
    file.sha256 = sha256('substitute');
    f.put('src-tauri/resources/manifest.json', f.manifest);
    assert.throws(() => generateWindowsNotices(f.options), /resource differs/);
    f.put(path, original);
    file.sha256 = sha256(original);
  }
  f.put('src-tauri/resources/manifest.json', { ...f.manifest, platform: 'darwin-arm64' });
  assert.throws(() => generateWindowsNotices(f.options), /Windows desktop resources/);
  f.put('config/cli-lock.json', { version: '1.0.0' });
  assert.throws(() => generateWindowsNotices(f.options), /CLI source lock/);
});

test('the WebView2 workspace supplement is bound to each archived source revision', () => {
  const lock = readFileSync('Cargo.lock','utf8').split('[[package]]');
  for (const [name, version, pathInVcs, revision] of [
    ['webview2-com','0.39.1','crates/webview2-com','edc2caf886175ccaebe86078c9cfe1ae2a187328'],
    ['webview2-com-macros','0.8.1','crates/callback-macros','dffa41a8a46d3f5565eefbff2de57d38d399f158'],
    ['webview2-com-sys','0.39.1','crates/bindings','edc2caf886175ccaebe86078c9cfe1ae2a187328'],
  ]) {
    const checksum = lock.find(p=>p.includes('name = "'+name+'"')).match(/checksum = "([a-f0-9]+)"/)[1];
    const pkg = {name, version, upstream:{pathInVcs,revision}, declaredLicense:'MIT', checksum,
      repository:'https://github.com/wravery/webview2-rs'};
    const file=webviewLicense(pkg);
    assert.equal(sha256(readFileSync(file.path)),file.sha256);
    assert.equal(file.sourceUrl, 'https://raw.githubusercontent.com/wravery/webview2-rs/'+revision+'/LICENSE');
    assert.throws(()=>webviewLicense({...pkg,upstream:null}),/provenance/);
    assert.throws(()=>webviewLicense({...pkg,checksum:'0'.repeat(64)}),/provenance/);
    assert.equal(webviewLicense({...pkg,version:'0.0.0'}),null);
  }
});
