import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { generateNotices, sha256, writeNotices } from '../../../tools/phase4/notices.mjs';

function fixture(t) {
  const parent = resolve('.local/phase4-test'); mkdirSync(parent, { recursive: true, mode: 0o700 });
  const root = mkdtempSync(join(parent, 'notices-')); t.after(() => rmSync(root, { recursive: true, force: true }));
  function put(path, content) { const full = join(root, path); mkdirSync(dirname(full), { recursive: true }); writeFileSync(full, content); return full; }
  for (const name of ['NOTICE', 'LICENSE']) put(name, readFileSync(name));
  const npmPath = 'node_modules/fixture-package', source = 'registry+https://github.com/rust-lang/crates.io-index';
  const npmLicense = 'Synthetic fixture license text; never a production notice.\n';
  const cargoLicense = 'Synthetic crate license text; never a production notice.\n';
  const npm = { path: npmPath, name: 'fixture-package', version: '1.0.0', source: 'https://registry.npmjs.org/fixture-package/-/fixture-package-1.0.0.tgz', integrity: 'sha512-' + Buffer.alloc(64, 1).toString('base64'), declaredLicense: 'MIT', files: [{ origin: 'package', path: 'LICENSE', sha256: sha256(npmLicense) }] };
  put('package.json', JSON.stringify({ dependencies: { 'fixture-package': '1.0.0' } }));
  put('package-lock.json', JSON.stringify({ lockfileVersion: 3, packages: { '': { dependencies: { 'fixture-package': '1.0.0' } }, [npmPath]: { version: npm.version, resolved: npm.source, integrity: npm.integrity, license: 'MIT' } } }));
  put(`${npmPath}/package.json`, JSON.stringify({ name: npm.name, version: npm.version, license: 'MIT' }));
  put(`${npmPath}/LICENSE`, npmLicense);
  const crateName = 'fixture-crate-1.0.0', registry = '.local/cargo-home/registry';
  const directory = join(root, registry, 'src/fixture-index', crateName);
  put(`${registry}/src/fixture-index/${crateName}/Cargo.toml`, '[package]\nname="fixture-crate"\nversion="1.0.0"\nlicense="MIT"\n');
  put(`${registry}/src/fixture-index/${crateName}/LICENSE`, cargoLicense);
  const archive = join(root, registry, 'cache/fixture-index', crateName + '.crate'); mkdirSync(dirname(archive), { recursive: true });
  const tar = spawnSync('/usr/bin/tar', ['-czf', archive, '-C', dirname(directory), crateName]); assert.equal(tar.status, 0);
  const checksum = sha256(readFileSync(archive));
  put('src-tauri/Cargo.toml', '[package]\nname="fixture-client"\nversion="1.0.0"\n');
  put('Cargo.lock', `version = 4\n\n[[package]]\nname = "fixture-crate"\nversion = "1.0.0"\nsource = "${source}"\nchecksum = "${checksum}"\n`);
  const ownId = 'fixture-owned-root', crateId = source + '#fixture-crate@1.0.0';
  const metadata = { packages: [{ id: ownId, manifest_path: join(root, 'src-tauri/Cargo.toml'), source: null }, { id: crateId, name: 'fixture-crate', version: '1.0.0', source, license: 'MIT', authors: [], repository: null, manifest_path: join(directory, 'Cargo.toml') }], workspace_members: [ownId], resolve: { nodes: [{ id: ownId, deps: [{ pkg: crateId }] }, { id: crateId, deps: [] }] } };
  const cargo = { name: 'fixture-crate', version: '1.0.0', source, checksum, declaredLicense: 'MIT', authors: [], repository: null, upstream: null, files: [{ origin: 'package', path: 'LICENSE', sha256: sha256(cargoLicense) }] };
  const licenseLock = { schemaVersion: 1, target: 'aarch64-apple-darwin', npm: [npm], cargo: [cargo] };
  return { root, metadata, licenseLock, put, directory, options: { root, metadata, licenseLock } };
}

test('notices are deterministic, retain source/checksum references, and write only a project-owned destination', t => {
  const f = fixture(t), first = generateNotices(f.options), second = generateNotices(f.options);
  assert.equal(first.text, second.text); assert.equal(first.sha256, second.sha256);
  assert.doesNotMatch(first.text, /Node\.js/);
  assert.equal(first.npmPackages, 1); assert.equal(first.cargoPackages, 1); assert.equal(first.licenseFiles, 2);
  assert.ok(first.text.includes(f.licenseLock.npm[0].source)); assert.ok(first.text.includes(f.licenseLock.cargo[0].checksum));
  assert.ok(!first.text.includes(f.root)); assert.ok(!/\/Users\/|file:\/\/|PRIVATE KEY/.test(first.text));
  const receipt = writeNotices('.local/THIRD-PARTY-NOTICES.txt', f.options);
  assert.equal(sha256(readFileSync(join(f.root, receipt.out))), first.sha256);
  assert.throws(() => writeNotices('../notices-outside-project.txt', f.options), /project-owned/);
});

test('application notices describe only the runtimes in the bundled resources', t => {
  const f = fixture(t), base = '.local/Vesivo.app/Contents/Resources';
  const out = base + '/THIRD-PARTY-NOTICES.txt';
  const resource = (name, value = 'fixture') => f.put(base + '/resources/' + name, value);
  for (const id of ['lark-cli', 'lucide']) resource('licenses/' + id + '-LICENSE');
  resource('manifest.json', JSON.stringify({ schemaVersion: 5 }));
  const v5 = writeNotices(out, f.options);
  const notice = readFileSync('NOTICE', 'utf8'), license = readFileSync('LICENSE', 'utf8');
  const { bundle } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  assert.equal(bundle.copyright, 'Copyright 2026 Powerbyte');
  assert.ok(notice.startsWith(`Vesivo\n${bundle.copyright}\n`));
  assert.ok(v5.text.startsWith(notice + '\n' + license));
  assert.ok(v5.text.indexOf('Vesivo — Third-party licenses and notices') > notice.length + license.length);
  assert.match(v5.text, /The Lark CLI and Lucide notices/);
  assert.doesNotMatch(v5.text, /Node\.js/);
  resource('worker/src/client/worker.mjs', 'unexpected legacy worker');
  assert.throws(() => writeNotices(out, f.options), /legacy runtime/);
  rmSync(join(f.root, base, 'resources/worker'), { recursive: true });
  resource('runtime/node');
  assert.throws(() => writeNotices(out, f.options), /Unexpected Node/);
  resource('manifest.json', JSON.stringify({ schemaVersion: 4 }));
  assert.throws(() => writeNotices(out, f.options), /node-LICENSE/);
  assert.equal(readFileSync(join(f.root, out), 'utf8'), v5.text);
  resource('licenses/node-LICENSE');
  const v4 = writeNotices(out, f.options);
  assert.ok(v4.text.startsWith('Vesivo — Third-party licenses and notices'));
  assert.ok(!v4.text.includes(notice));
  assert.match(v4.text, /Node\.js, the Lark CLI, and Lucide/);
  assert.equal(v4.licenseFiles, v5.licenseFiles);
});

test('missing or empty project notices cannot replace a validated output', t => {
  const f = fixture(t), out = '.local/THIRD-PARTY-NOTICES.txt';
  f.put(out, 'previous validated output');
  f.put('LICENSE', '  \n');
  assert.throws(() => writeNotices(out, f.options), /Empty or nontext project notice: LICENSE/);
  rmSync(join(f.root, 'NOTICE'));
  assert.throws(() => writeNotices(out, f.options), /ENOENT.*NOTICE/);
  assert.equal(readFileSync(join(f.root, out), 'utf8'), 'previous validated output');
});

test('a missing required license fails before replacing an existing output', t => {
  const f = fixture(t), output = '.local/THIRD-PARTY-NOTICES.txt';
  f.put(output, 'previous validated output'); rmSync(join(f.root, 'node_modules/fixture-package/LICENSE'));
  assert.throws(() => writeNotices(output, f.options), /license inventory differs/);
  assert.equal(readFileSync(join(f.root, output), 'utf8'), 'previous validated output');
});

test('license lock digest tampering is refused instead of silently regenerating trust', t => {
  const f = fixture(t); f.licenseLock.npm[0].files[0].sha256 = '0'.repeat(64);
  assert.throws(() => generateNotices(f.options), /License digest mismatch/);
});

test('Cargo.lock binds the original archive even if a cached notice and its notice lock are both replaced', t => {
  const f = fixture(t), changed = 'Changed synthetic fixture notice, outside the original crate.\n';
  writeFileSync(join(f.directory, 'LICENSE'), changed);
  f.licenseLock.cargo[0].files[0].sha256 = sha256(changed);
  assert.throws(() => generateNotices(f.options), /Cargo notice differs from the locked package archive/);
});

test('cached Cargo author/repository changes are refused even while the original archive still matches Cargo.lock', t => {
  const f = fixture(t);
  writeFileSync(join(f.directory, 'Cargo.toml'), '[package]\nname="fixture-crate"\nversion="1.0.0"\nlicense="MIT"\nauthors=["Synthetic replacement author"]\nrepository="https://example.invalid/replaced-repository"\n');
  f.metadata.packages[1].authors = ['Synthetic replacement author']; f.metadata.packages[1].repository = 'https://example.invalid/replaced-repository';
  assert.throws(() => generateNotices(f.options), /Cached Cargo manifest differs from the locked package archive/);
});

test('published Cargo author and repository claims must match explicit reviewed empty/null values', t => {
  for (const changes of [{ authors: ['Synthetic replacement author'] }, { repository: 'https://example.invalid/replaced-repository' }]) {
    const f = fixture(t); Object.assign(f.metadata.packages[1], changes);
    assert.throws(() => generateNotices(f.options), /Cargo published metadata differs from reviewed lock/);
  }
});
