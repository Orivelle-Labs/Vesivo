/** Windows x64 notices use the same npm review, Cargo.lock and retained
 * supplements as macOS. Only cargo's platform-filtered graph selects crates. */
import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, isAbsolute, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  ROOT, assembleNotices, cargoArchiveNotices, cargoGraph, npmGraph, packageKey,
  regularFile, sha256, writeNoticeFile,
} from '../phase4/notices.mjs';

const target = 'x86_64-pc-windows-msvc';
const registry = 'registry+https://github.com/rust-lang/crates.io-index';
const bytes = (root, path) => readFileSync(regularFile(root, path));
const json = (root, path) => JSON.parse(bytes(root, path));

function defaultCargoHome(root) {
  if (process.env.CARGO_HOME) return resolve(root, process.env.CARGO_HOME);
  if (process.platform === 'win32') return join(homedir(), '.cargo');
  const project = basename(dirname(root)) === '.worktrees' ? resolve(root, '../..') : root;
  return join(project, '.local/cargo-home');
}

function windowsMetadata(root, cargoHome) {
  const result = spawnSync('cargo', [
    'metadata', '--locked', '--offline', '--filter-platform', target,
    '--format-version', '1', '--manifest-path', 'src-tauri/Cargo.toml',
  ], {
    cwd: root, encoding: 'utf8', windowsHide: true, timeout: 60000, maxBuffer: 32 * 1024 * 1024,
    env: { ...process.env, CARGO_HOME: cargoHome, CARGO_NET_OFFLINE: 'true' },
  });
  if (result.status !== 0) throw Error('Locked offline Windows Cargo metadata unavailable; prepare the Windows x64 cache');
  return JSON.parse(result.stdout);
}

function bundledLicenses(root) {
  const pins = json(root, 'config/windows-assets.json');
  const source = bytes(root, 'config/cli-lock.json').toString('utf8').replaceAll('\r\n', '\n');
  const cli = JSON.parse(source);
  if (sha256(source) !== pins.cliLockSha256 || cli.sourceRepository !== 'https://github.com/larksuite/cli' ||
      !/^\d+\.\d+\.\d+$/.test(cli.version) || cli.tag !== 'v' + cli.version || cli.license !== 'MIT' ||
      !/^[0-9a-f]{40}$/.test(cli.sourceRevision) || !/^[0-9a-f]{64}$/.test(pins.archiveSha256)) {
    throw Error('Unrecognized Windows CLI source lock');
  }
  const manifest = json(root, 'src-tauri/resources/manifest.json');
  const expected = ['cli/lark-cli.exe', 'worker/vesivo-worker.exe', 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE'];
  if (manifest.schemaVersion !== 5 || manifest.phase !== 4 || manifest.platform !== 'windows-x86_64' ||
      manifest.cliVersion !== cli.version || !Array.isArray(manifest.files) || manifest.files.length !== expected.length) {
    throw Error('Expected prepared Windows desktop resources');
  }
  const files = new Map(manifest.files.map(file => [file.path, file]));
  const retained = [];
  for (const path of expected) {
    const file = files.get(path);
    const data = bytes(root, 'src-tauri/resources/' + path);
    if (!data.length || file?.sha256 !== sha256(data) || (file.executable === true) !== path.endsWith('.exe') ||
        (path === 'cli/lark-cli.exe' && file.sha256 !== pins.binarySha256) ||
        (path === 'licenses/lark-cli-LICENSE' && file.sha256 !== pins.licenseSha256) ||
        (path === 'licenses/lucide-LICENSE' && !data.equals(bytes(root, 'client/licenses/lucide.LICENSE')))) {
      throw Error(`Windows resource differs from prepared manifest or source: ${path}`);
    }
    if (!path.startsWith('licenses/')) continue;
    const text = new TextDecoder('utf-8', { fatal: true }).decode(data);
    if (!text.trim() || text.includes('\0')) throw Error('Empty or nontext bundled notice');
    const details = path === 'licenses/lark-cli-LICENSE' ? [
      `Lark CLI ${cli.version} (Windows x64)`, `Declared license: ${cli.license}`,
      `Source: ${cli.sourceRepository}/releases/download/${cli.tag}/lark-cli-${cli.version}-windows-amd64.zip`,
      `Upstream revision: ${cli.sourceRevision}`, `Archive SHA-256: ${pins.archiveSha256}`,
      `Executable SHA-256: ${pins.binarySha256}`,
    ] : ['Lucide Icons', 'Source: https://github.com/lucide-icons/lucide'];
    retained.push({ details: [...details, 'Bundled notice: resources/' + path], sha256: file.sha256, text });
  }
  return retained;
}

// These three crates omit the workspace license. Both exact source commits
// carry identical text. Recheck the Cargo.lock digest and archived VCS record
// before associating the single retained upstream copy with any of them.
const webview = new Map([
  ['webview2-com@0.39.1', ['edc2caf886175ccaebe86078c9cfe1ae2a187328', 'crates/webview2-com',
    '3f89fca7a704cee10dcb3654c1dbb8941d1783132f1917358af75bec37a7d7e6']],
  ['webview2-com-macros@0.8.1', ['dffa41a8a46d3f5565eefbff2de57d38d399f158', 'crates/callback-macros',
    '67a921c1b6914c367b2b823cd4cde6f96beec77d30a939c8199bb377cf9b9b54']],
  ['webview2-com-sys@0.39.1', ['edc2caf886175ccaebe86078c9cfe1ae2a187328', 'crates/bindings',
    'b3a07132775117d6065853d9d1178157b8c90e228de47129d6bce2c7edebedfb']],
]);

export function webviewLicense(item) {
  const source = webview.get(item.name+'@'+item.version);
  if (!source) return null;
  const [revision, path, checksum] = source;
  if (item.repository !== 'https://github.com/wravery/webview2-rs' || item.declaredLicense !== 'MIT' ||
      item.checksum !== checksum || item.upstream?.revision !== revision || item.upstream.pathInVcs !== path) {
    throw Error('Unexpected WebView2 dependency provenance');
  }
  return {origin:'supplement', role:'upstream-license', path:'config/licenses/webview2-rs-0.39.1-LICENSE.txt',
    sha256:'0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73',
    sourceUrl:'https://raw.githubusercontent.com/wravery/webview2-rs/'+revision+'/LICENSE'};
}

function windowsCargoLocks(cargo, reviewed) {
  const shared = new Map(reviewed.map(item => [packageKey(item), item]));
  if (shared.size !== reviewed.length) throw Error('Duplicate reviewed Cargo license entry');
  const missing = [];
  const selected = cargo.map(item => {
    if (item.source !== registry) throw Error('Unsupported Windows crate registry');
    const locked = shared.get(packageKey(item));
    if (locked) return locked;
    const files = cargoArchiveNotices(item);
    const license = webviewLicense(item);
    if (!files.length && license) files.push(license);
    // lopdf uses the older alloc-stdlib via brotli-decompressor. Its package
    // omits the repository license. Reuse the reviewed Dropbox license only
    // when its exact bytes also ship in that version's sibling dependency.
    if (!files.length && item.name === 'alloc-stdlib' && item.version === '0.2.4') {
      const sibling = cargo.find(other => other.name === 'alloc-no-stdlib' && other.version === '2.0.4');
      const reviewedLicense = reviewed.find(other => other.name === item.name && other.version === '0.3.0');
      const original = reviewedLicense?.files.find(file => file.role === 'upstream-license');
      if (original && sibling && item.repository === reviewedLicense.repository && item.repository === sibling.repository &&
          item.declaredLicense === 'BSD-3-Clause' && sibling.declaredLicense === item.declaredLicense &&
          cargoArchiveNotices(sibling).some(file => file.path === 'LICENSE' && file.sha256 === original.sha256)) {
        files.push(original);
      }
    }
    if (!files.length) missing.push(`${item.name}@${item.version}`);
    return { ...item, files };
  });
  if (missing.length) throw Error('Missing Windows crate license text: ' + missing.join(', '));
  return selected;
}

/** Metadata can be supplied only by offline tests. The CLI never reads a
 * caller-supplied dependency inventory or a macOS Cargo target. */
export function generateWindowsNotices({
  root = ROOT, cargoHome = defaultCargoHome(root),
  metadata = windowsMetadata(root, cargoHome),
} = {}) {
  const lock = json(root, 'config/third-party-license-lock.json');
  if (lock.schemaVersion !== 1 || lock.target !== 'aarch64-apple-darwin' ||
      !Array.isArray(lock.npm) || !Array.isArray(lock.cargo)) throw Error('Unsupported shared license lock');
  const bundled = bundledLicenses(root);
  const npm = npmGraph(root), cargo = cargoGraph(root, metadata, cargoHome);
  if (!cargo.length) throw Error('Empty Windows Cargo dependency graph');
  const licenseLock = { npm: lock.npm, cargo: windowsCargoLocks(cargo, lock.cargo) };
  return assembleNotices({ root, npm, cargo, licenseLock, bundled, platform: 'Windows x64', resources: 'resources' });
}

export function writeWindowsNotices(out, options = {}) {
  if (!isAbsolute(out) || basename(out) !== 'THIRD-PARTY-NOTICES.txt') throw Error('Expected absolute THIRD-PARTY-NOTICES.txt output path');
  const root = realpathSync(options.root ?? ROOT);
  return writeNoticeFile(root, out, () => generateWindowsNotices({ ...options, root }));
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try {
    if (process.argv.length !== 4 || process.argv[2] !== '--out') throw Error('Usage: node tools/windows/notices.mjs --out <absolute-path>');
    const { text, ...receipt } = writeWindowsNotices(process.argv[3]);
    process.stdout.write(JSON.stringify({ ok: true, target, ...receipt }) + '\n');
  } catch (error) {
    const safe = error instanceof Error && !error.code && !/(?:[a-zA-Z]:[\\/]|\/(?:Users|home|private|tmp)\/|file:\/\/)/.test(error.message);
    process.stderr.write(JSON.stringify({ ok: false, error: safe ? error.message : 'Windows notices unavailable; no output written' }) + '\n');
    process.exitCode = 1;
  }
}
