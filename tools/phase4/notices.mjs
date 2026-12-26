/** Deterministic project and dependency notices. No network or signing. */
import { createHash, randomUUID } from 'node:crypto';
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

export const ROOT = fileURLToPath(new URL('../../', import.meta.url));
export const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const sameSet = (a, b) => a.size === b.size && [...a].every(value => b.has(value));
const safePath = value => typeof value === 'string' && value.length > 0 && !isAbsolute(value) && !/[\\\u0000-\u001f\u007f]/.test(value) && !value.split('/').some(part => ['', '.', '..'].includes(part));
const safeText = value => typeof value === 'string' && value.length > 0 && !/[\r\n\u0000]/.test(value);
const secureURL = value => { try { const url = new URL(value); return url.protocol === 'https:' && !url.username && !url.password && !url.hash; } catch { return false; } };
const immutableURL = value => secureURL(value) && /^https:\/\/raw\.githubusercontent\.com\/[^/]+\/[^/]+\/[a-f0-9]{40}\//.test(value);
export const packageKey = item => `${item.name}@${item.version}|${item.source}`;

export function regularFile(base, path) {
  if (!safePath(path)) throw Error('Unsafe license file path');
  let full = base;
  if (!lstatSync(base).isDirectory() || lstatSync(base).isSymbolicLink()) throw Error('License package directory must be real');
  const parts = path.split('/');
  for (let i = 0; i < parts.length; i++) {
    full = join(full, parts[i]); const stat = lstatSync(full);
    if (stat.isSymbolicLink() || (i < parts.length - 1 ? !stat.isDirectory() : !stat.isFile() || stat.nlink !== 1)) throw Error('Nonregular or aliased license input');
  }
  return full;
}

/** Include nested third-party notices, but never mistake copying.rs for a license. */
const isNotice = name => /^(?:licen[sc]e|copying|notice|copyright)(?:$|[._-])/i.test(name) && !/\.(?:rs|c|cc|cpp|h|hpp|js|mjs|ts|py|sh|json)$/i.test(name);
export function scanLicenseFiles(base) {
  const found = [];
  function walk(dir, prefix = '') {
    for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => order(a.name, b.name))) {
      if (entry.name.startsWith('.') || ['node_modules', 'target'].includes(entry.name)) continue;
      const path = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(join(dir, entry.name), path);
      else if (isNotice(entry.name)) { regularFile(base, path); found.push(path); }
    }
  }
  walk(base); return found.sort(order);
}

/** npm lockfile v3 supplies the production graph; optional development peers stay out. */
export function npmGraph(root = ROOT) {
  const lock = json(join(root, 'package-lock.json')), own = json(join(root, 'package.json'));
  if (lock.lockfileVersion !== 3 || !lock.packages?.[''] || JSON.stringify(Object.entries(own.dependencies ?? {}).sort()) !== JSON.stringify(Object.entries(lock.packages[''].dependencies ?? {}).sort())) throw Error('Production npm roots differ from package-lock');
  const packages = lock.packages, production = new Set(Object.keys(packages).filter(path => path && packages[path].dev !== true && packages[path].devOptional !== true));
  const reached = new Set();
  function locate(from, name) {
    if (!/^(@[a-z0-9_.-]+\/)?[a-z0-9_.-]+$/i.test(name)) throw Error('Invalid locked npm dependency name');
    let base = from;
    for (;;) {
      const candidate = (base ? base + '/' : '') + 'node_modules/' + name;
      if (Object.hasOwn(packages, candidate)) return candidate;
      if (!base) return null;
      const index = base.lastIndexOf('/node_modules/'); base = index < 0 ? '' : base.slice(0, index);
    }
  }
  function visit(path) {
    if (reached.has(path)) return;
    if (!production.has(path)) throw Error('Required runtime npm dependency marked development-only');
    reached.add(path); const item = packages[path];
    for (const name of Object.keys({ ...item.dependencies, ...item.optionalDependencies, ...item.peerDependencies }).sort(order)) {
      const target = locate(path, name), optional = Object.hasOwn(item.optionalDependencies ?? {}, name) || item.peerDependenciesMeta?.[name]?.optional === true;
      if (!target || !production.has(target)) { if (optional) continue; throw Error('Missing locked production npm dependency'); }
      visit(target);
    }
  }
  for (const name of Object.keys(own.dependencies ?? {}).sort(order)) { const path = locate('', name); if (!path) throw Error('Missing npm root dependency'); visit(path); }
  if (!sameSet(production, reached)) throw Error('Production npm graph contains unreachable entries');
  return [...reached].sort(order).map(path => {
    if (!safePath(path)) throw Error('Unsafe npm package location');
    const pkg = json(regularFile(root, `${path}/package.json`)), locked = packages[path];
    const derivedName = path.slice(path.lastIndexOf('node_modules/') + 'node_modules/'.length);
    if (pkg.name !== derivedName || pkg.version !== locked.version || typeof pkg.license !== 'string' || pkg.license !== locked.license || !secureURL(locked.resolved) || !/^sha(?:256|384|512)-[A-Za-z0-9+/=]+$/.test(locked.integrity ?? '')) throw Error('Installed npm identity or license differs from lock');
    return { path, name: pkg.name, version: pkg.version, source: locked.resolved, integrity: locked.integrity, declaredLicense: pkg.license, directory: join(root, path) };
  });
}

function cargoChecksums(root) {
  const entries = new Map();
  for (const block of readFileSync(join(root, 'Cargo.lock'), 'utf8').split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const field = key => { const values = [...block.matchAll(new RegExp(`^${key} = "([^"\\\\]+)"\\s*$`, 'gm'))]; if (values.length > 1) throw Error('Duplicate Cargo.lock identity field'); return values[0]?.[1]; };
    const source = field('source'); if (!source) continue;
    const name = field('name'), version = field('version'), checksum = field('checksum');
    const key = packageKey({ name, version, source });
    if (!name || !version || !/^[a-f0-9]{64}$/.test(checksum ?? '') || entries.has(key)) throw Error('Unsupported Cargo.lock package or checksum');
    entries.set(key, checksum);
  }
  return entries;
}

export function cargoMetadata(root = ROOT) {
  const local = join(root, '.local/phase4-notices');
  for (const part of ['tmp', 'clang-cache']) mkdirSync(join(local, part), { recursive: true, mode: 0o700 });
  const result = spawnSync('cargo', ['metadata', '--offline', '--locked', '--filter-platform', 'aarch64-apple-darwin', '--format-version', '1', '--manifest-path', 'src-tauri/Cargo.toml'], {
    cwd: root, encoding: 'utf8', timeout: 60000, maxBuffer: 32 * 1024 * 1024,
    env: { ...process.env, DEVELOPER_DIR: process.env.DEVELOPER_DIR || '/Library/Developer/CommandLineTools', CARGO_HOME: join(root, '.local/cargo-home'), CARGO_TARGET_DIR: join(root, '.local/target'), CARGO_NET_OFFLINE: 'true', TMPDIR: join(local, 'tmp'), CLANG_MODULE_CACHE_PATH: join(local, 'clang-cache') },
  });
  if (result.status !== 0 || result.error) throw Error('Locked offline macOS Cargo metadata unavailable; prepare the project cache');
  try { return JSON.parse(result.stdout); } catch { throw Error('Invalid Cargo metadata output'); }
}

// Both supported hosts ship bsdtar. Read members on stdout only; never extract
// third-party paths into the checkout.
const tar = process.platform === 'win32' ? join(process.env.SystemRoot, 'System32/tar.exe') : '/usr/bin/tar';
function archiveMatches(archive, path, bytes, maxBuffer = 4 * 1024 * 1024) {
  const result = spawnSync(tar, ['-xOf', archive, path], { timeout: 10000, maxBuffer, windowsHide: true });
  return result.status === 0 && result.stdout.equals(bytes);
}

/** For crates without a reviewed file list, derive it from the locked archive,
 * never from the installed tree alone. validatedFiles verifies both directions. */
export function cargoArchiveNotices(item) {
  const prefix = `${item.name}-${item.version}/`;
  const result = spawnSync(tar, ['-tf', item.archive], { timeout: 10000, maxBuffer: 16 * 1024 * 1024, windowsHide: true });
  if (result.status !== 0) throw Error(`Cannot inspect locked archive: ${item.name}@${item.version}`);
  const entries = new TextDecoder('utf-8', { fatal: true }).decode(result.stdout).split(/\r?\n/).filter(path => path && !path.endsWith('/'));
  const paths = entries.map(path => {
    if (!path.startsWith(prefix) || !safePath(path.slice(prefix.length))) throw Error('Invalid crate member path');
    return path.slice(prefix.length);
  });
  if (new Set(paths).size !== paths.length || paths.includes('.cargo_vcs_info.json') !== existsSync(join(item.directory, '.cargo_vcs_info.json'))) throw Error('Cargo archive inventory differs from installed package');
  return paths.filter(path => isNotice(basename(path))).sort(order).map(path => ({
    origin: 'package', path, sha256: sha256(readFileSync(regularFile(item.directory, path))),
  }));
}

export function cargoGraph(root, metadata, cargoHome = join(root, '.local/cargo-home')) {
  if (!Array.isArray(metadata?.packages) || !Array.isArray(metadata?.resolve?.nodes) || !Array.isArray(metadata?.workspace_members)) throw Error('Cargo resolve graph unavailable');
  const packages = new Map(metadata.packages.map(item => [item.id, item])), nodes = new Map(metadata.resolve.nodes.map(item => [item.id, item]));
  const reached = new Set(), checksums = cargoChecksums(root);
  function visit(id) { if (reached.has(id)) return; if (!packages.has(id) || !nodes.has(id)) throw Error('Incomplete Cargo graph'); reached.add(id); for (const dependency of nodes.get(id).deps ?? []) visit(dependency.pkg); }
  if (!metadata.workspace_members.some(id => packages.get(id)?.manifest_path === join(root, 'src-tauri/Cargo.toml'))) throw Error('Cargo metadata does not own this project');
  for (const id of metadata.workspace_members) visit(id);
  return [...reached].map(id => packages.get(id)).filter(item => item.source).map(item => {
    const directory = dirname(item.manifest_path), key = packageKey(item), checksum = checksums.get(key);
    const cacheRelative = relative(join(cargoHome, 'registry/src'), directory).split(sep).join('/');
    if (!item.source.startsWith('registry+') || !safePath(cacheRelative) || cacheRelative.split('/').length !== 2 || basename(directory) !== `${item.name}-${item.version}` || !/^[a-zA-Z0-9_-]+$/.test(item.name) || !safeText(item.version) || !safeText(item.license)) throw Error(`Unsupported Cargo dependency identity or license: ${item.name}@${item.version}`);
    const archive = regularFile(join(cargoHome, 'registry/cache'), `${cacheRelative}.crate`);
    if (!checksum || sha256(readFileSync(archive)) !== checksum) throw Error('Cargo package archive checksum differs from Cargo.lock');
    const manifest = readFileSync(regularFile(directory, 'Cargo.toml'));
    if (!archiveMatches(archive, `${item.name}-${item.version}/Cargo.toml`, manifest, 1024 * 1024)) throw Error(`Cached Cargo manifest differs from the locked package archive: ${item.name}@${item.version}`);
    let upstream = null;
    if (existsSync(join(directory, '.cargo_vcs_info.json'))) {
      const bytes = readFileSync(regularFile(directory, '.cargo_vcs_info.json'));
      if (!archiveMatches(archive, `${item.name}-${item.version}/.cargo_vcs_info.json`, bytes, 1024 * 1024)) throw Error('Cargo source revision differs from the locked archive');
      const vcs = JSON.parse(bytes);
      if (/^[a-f0-9]{40}$/.test(vcs.git?.sha1 ?? '') && (vcs.path_in_vcs === '' || safePath(vcs.path_in_vcs))) upstream = { revision: vcs.git.sha1, pathInVcs: vcs.path_in_vcs };
    }
    return { name: item.name, version: item.version, source: item.source, checksum, declaredLicense: item.license, authors: (item.authors ?? []).filter(safeText), repository: item.repository ?? null, upstream, directory, archive };
  }).sort((a, b) => order(packageKey(a), packageKey(b)));
}

function validatedFiles(item, locked, root) {
  if (!Array.isArray(locked.files) || !locked.files.length) throw Error(`Missing retained license/notice: ${item.name}@${item.version}`);
  const packaged = new Set(scanLicenseFiles(item.directory));
  const expected = new Set(locked.files.filter(file => file.origin === 'package').map(file => file.path));
  if (!sameSet(packaged, expected)) throw Error(`Installed license inventory differs: ${item.name}@${item.version}`);
  const seen = new Set();
  return locked.files.map(file => {
    const key = `${file.origin}:${file.path}`;
    if (seen.has(key) || !/^[a-f0-9]{64}$/.test(file.sha256 ?? '')) throw Error('Invalid license lock entry'); seen.add(key);
    if (!['package', 'supplement'].includes(file.origin) || !safePath(file.path)) throw Error('Invalid license origin or path');
    if (file.origin === 'supplement' && (!file.path.startsWith('config/licenses/') || !immutableURL(file.sourceUrl) || !['upstream-license', 'upstream-notice', 'upstream-notice-excerpt', 'canonical-terms'].includes(file.role))) throw Error('Unpinned supplemental license source');
    if (file.role === 'canonical-terms' && !safeText(file.licenseId)) throw Error('Canonical license identifier missing');
    const bytes = readFileSync(regularFile(file.origin === 'package' ? item.directory : root, file.path));
    if (sha256(bytes) !== file.sha256) throw Error(`License digest mismatch: ${item.name}@${item.version}`);
    if (file.origin === 'package' && item.archive) {
      if (!archiveMatches(item.archive, `${item.name}-${item.version}/${file.path}`, bytes)) throw Error(`Cargo notice differs from the locked package archive: ${item.name}@${item.version}`);
    }
    if (file.role === 'upstream-notice-excerpt') {
      if (!item.archive || !safePath(file.packageSourcePath) || !/^[a-f0-9]{64}$/.test(file.sourceSha256 ?? '') || !Number.isSafeInteger(file.lineStart) || !Number.isSafeInteger(file.lineEnd) || file.lineStart < 1 || file.lineEnd < file.lineStart) throw Error('Invalid source notice excerpt');
      const source = readFileSync(regularFile(item.directory, file.packageSourcePath));
      const excerpt = Buffer.from(source.toString('utf8').split('\n').slice(file.lineStart - 1, file.lineEnd).join('\n') + '\n');
      if (sha256(source) !== file.sourceSha256 || !archiveMatches(item.archive, `${item.name}-${item.version}/${file.packageSourcePath}`, source) || !excerpt.equals(bytes)) throw Error('Upstream notice excerpt differs from original source');
    }
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    if (!text.trim() || /\u0000/.test(text)) throw Error(`Empty or nontext license input: ${item.name}@${item.version}`);
    return { ...file, text };
  });
}

// The 1.2.0 updater checks the exact bundle inventory. Keep both project files
// in the existing notices document so older installations can accept updates.
function projectNotices(root) {
  return ['NOTICE', 'LICENSE'].map(path => {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(regularFile(root, path)));
    if (!text.trim() || text.includes('\0')) throw Error(`Empty or nontext project notice: ${path}`);
    return text;
  });
}

/** Injection is for offline fixtures; the CLI always obtains actual locked Cargo metadata. */
export function generateNotices({ root = ROOT, metadata = cargoMetadata(root), licenseLock = json(join(root, 'config/third-party-license-lock.json')), bundledNode = false } = {}) {
  if (licenseLock.schemaVersion !== 1 || licenseLock.target !== 'aarch64-apple-darwin' || !Array.isArray(licenseLock.npm) || !Array.isArray(licenseLock.cargo)) throw Error('Unsupported third-party license lock');
  const npm = npmGraph(root), cargo = cargoGraph(root, metadata);
  return assembleNotices({ root, npm, cargo, licenseLock, bundledNode });
}

/** Both platforms pass the exact set of entries expected for their graph. */
export function assembleNotices({ root, npm, cargo, licenseLock, bundledNode = false, platform = 'macOS arm64', resources = 'Contents/Resources/resources', bundled = [] }) {
  const npmLocks = new Map(licenseLock.npm.map(item => [item.path, item])), cargoLocks = new Map(licenseLock.cargo.map(item => [packageKey(item), item]));
  if (npmLocks.size !== licenseLock.npm.length || cargoLocks.size !== licenseLock.cargo.length || !sameSet(new Set(npm.map(item => item.path)), new Set(npmLocks.keys())) || !sameSet(new Set(cargo.map(packageKey)), new Set(cargoLocks.keys()))) throw Error('Dependency graph differs from reviewed license lock');
  const records = [];
  for (const [ecosystem, items, locks] of [['npm', npm, npmLocks], ['Cargo', cargo, cargoLocks]]) for (const item of items) {
    const locked = locks.get(ecosystem === 'npm' ? item.path : packageKey(item));
    for (const key of ecosystem === 'npm' ? ['name', 'version', 'source', 'integrity', 'declaredLicense'] : ['name', 'version', 'source', 'checksum', 'declaredLicense']) if (locked[key] !== item[key]) throw Error(`Dependency identity differs from license lock: ${item.name}@${item.version}`);
    if (ecosystem === 'Cargo' && (JSON.stringify(locked.authors) !== JSON.stringify(item.authors) || locked.repository !== item.repository || JSON.stringify(locked.upstream) !== JSON.stringify(item.upstream))) throw Error(`Cargo published metadata differs from reviewed lock: ${item.name}@${item.version}`);
    records.push({ ecosystem, ...item, files: validatedFiles(item, locked, root) });
  }
  const lines = [
    ...(bundledNode ? [] : [...projectNotices(root), '='.repeat(78)]),
    'Vesivo — Third-party licenses and notices',
    '',
    'This file retains the declared licenses, original notices, and source references',
    `for the locked npm production graph and the reachable ${platform} Cargo graph,`,
    'including build dependencies. It is a provenance record, not a legal conclusion.',
    'Canonical license terms are labelled separately from upstream copyright notices;',
    'template copyright placeholders are not an attribution to the dependency.',
    bundledNode
      ? 'Node.js, the Lark CLI, and Lucide notices are also retained separately under'
      : 'The Lark CLI and Lucide notices are also retained separately under',
    `${resources}/licenses/ in the application bundle.`,
    '',
    `Packages: npm ${npm.length}; Cargo ${cargo.length}.`,
    '',
  ];
  for (const component of bundled) {
    lines.push('='.repeat(78), ...component.details, `Notice SHA-256: ${component.sha256}`, '', component.text, '');
  }
  for (const item of records) {
    lines.push('='.repeat(78), `${item.ecosystem}: ${item.name} ${item.version}`, `Declared license: ${item.declaredLicense}`);
    if (item.ecosystem === 'npm') lines.push(`Locked package: ${item.path.replace(/^node_modules\//, '')}`, `Source: ${item.source}`, `Integrity: ${item.integrity}`);
    else {
      lines.push(`Source: https://static.crates.io/crates/${item.name}/${item.name}-${item.version}.crate`, `Crate archive SHA-256 (Cargo.lock): ${item.checksum}`);
      if (item.repository && secureURL(item.repository)) lines.push(`Repository: ${item.repository}`);
      if (item.upstream) {
        lines.push(`Upstream revision: ${item.upstream.revision}`);
        if (/^https:\/\/github.com\/[^/]+\/[^/]+(?:\.git)?$/.test(item.repository ?? '')) lines.push(`Unmodified upstream source: ${item.repository.replace(/\.git$/, '')}/tree/${item.upstream.revision}${item.upstream.pathInVcs ? '/' + item.upstream.pathInVcs : ''}`);
      }
      if (item.authors.length) lines.push(`Published authors: ${item.authors.join('; ')}`);
    }
    for (const file of item.files) {
      lines.push('', '-'.repeat(78), file.origin === 'package' ? `Retained package notice: ${file.path}` : `${file.role === 'canonical-terms' ? `Canonical terms (${file.licenseId}); not a project copyright notice` : file.role}: ${basename(file.path)}`, `Notice SHA-256: ${file.sha256}`);
      if (file.sourceUrl) lines.push(`Notice source: ${file.sourceUrl}`);
      if (file.role === 'upstream-notice-excerpt') lines.push(`Retained verbatim notice excerpt: source lines ${file.lineStart}–${file.lineEnd}; complete source SHA-256 ${file.sourceSha256}`);
      lines.push('', file.text, '');
    }
  }
  const text = lines.join('\n');
  if (/(?:\/Users\/|\/home\/|\/private\/(?:tmp|var)\/|file:\/\/|[A-Za-z]:\\|sk-[A-Za-z0-9_-]{16,}|-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----)/.test(text) || text.includes(root)) throw Error('Local path or credential marker in notices');
  return { text, sha256: sha256(Buffer.from(text)), npmPackages: npm.length, cargoPackages: cargo.length, licenseFiles: records.reduce((sum, item) => sum + item.files.length, bundled.length), supplementalReferences: records.reduce((sum, item) => sum + item.files.filter(file => file.origin === 'supplement').length, 0) };
}

export function writeNoticeFile(root, out, generate) {
  const target = resolve(root, out), path = relative(root, target).split(sep).join('/');
  if (!safePath(path) || path.includes(':') || path.split('/').some(part => ['.git', '.agents', '.codex', '.aws'].includes(part.toLowerCase()))) throw Error('Notice output must be a project-owned file');
  let parent = root;
  for (const part of path.split('/').slice(0, -1)) {
    parent = join(parent, part);
    if (!existsSync(parent)) mkdirSync(parent, { mode: 0o700 });
    const stat = lstatSync(parent); if (!stat.isDirectory() || stat.isSymbolicLink()) throw Error('Unsafe notice output directory');
  }
  if (existsSync(target)) regularFile(root, path);
  const result = generate(parent);
  const pending = join(dirname(target), `.notices-${randomUUID()}.pending`);
  try { writeFileSync(pending, result.text, { flag: 'wx', mode: 0o644 }); renameSync(pending, target); }
  finally { rmSync(pending, { force: true }); }
  return { ...result, out: path };
}

export function writeNotices(out, options = {}) {
  const root = realpathSync(options.root ?? ROOT);
  return writeNoticeFile(root, out, parent => generateNotices({ ...options, root, bundledNode: hasBundledNode(parent) }));
}

function hasBundledNode(parent) {
  // Historical archives retain their own notices when explicitly inspected.
  // Bind the statement to this app's payload, not to the build toolchain.
  let bundledNode = false;
  if (parent.endsWith('/Contents/Resources')) {
    const resources = join(parent, 'resources');
    const manifest = json(regularFile(resources, 'manifest.json'));
    if (![2, 3, 4, 5].includes(manifest.schemaVersion)) throw Error('Unknown runtime manifest');
    bundledNode = manifest.schemaVersion !== 5;
    for (const file of ['runtime/node', 'licenses/node-LICENSE']) {
      if (bundledNode) regularFile(resources, file);
      else if (existsSync(join(resources, file))) throw Error('Unexpected Node.js resource in v5');
    }
    if (!bundledNode && ['runtime', 'worker'].some(name => existsSync(join(resources, name))))
      throw Error('Unexpected legacy runtime or JavaScript worker resource in v5');
    for (const file of ['licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE']) regularFile(resources, file);
  }
  return bundledNode;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    if (process.argv.length !== 4 || process.argv[2] !== '--out') throw Error('Usage: node tools/phase4/notices.mjs --out <project-owned-file>');
    const { text, ...receipt } = writeNotices(process.argv[3]);
    process.stdout.write(JSON.stringify({ ok: true, ...receipt }) + '\n');
  } catch (error) {
    process.stderr.write(JSON.stringify({ ok: false, error: error instanceof Error && !/(?:\/Users\/|\/home\/|file:\/\/)/.test(error.message) ? error.message : 'Notice generation failed; no output written' }) + '\n');
    process.exitCode = 1;
  }
}
