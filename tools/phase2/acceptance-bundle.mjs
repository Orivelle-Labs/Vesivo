/** Read-only bundle inspection. This is static evidence and never proves an app launched. */
import { createHash } from 'node:crypto';
import { existsSync, lstatSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

const hash = b => createHash('sha256').update(b).digest('hex');
export const isArm64MachO = bytes => bytes.length >= 8 && bytes.readUInt32LE(0) === 0xfeedfacf && bytes.readUInt32LE(4) === 0x0100000c;
export function hasDeveloperDependencies(output) {
  // otool's first line names the inspected file itself, which may live in /Users.
  // Only indented dylib records are dependencies, not that executable heading.
  return output.split(/\r?\n/).slice(1).map(line => line.trim().match(/^(.+?)\s+\((?:compatibility|current) version /)?.[1]).filter(Boolean)
    .some(path => /^\/(?:opt\/homebrew|Users|usr\/local)\//.test(path));
}
const safePath = p => typeof p === 'string' && p.length > 0 && !isAbsolute(p) && !p.includes('\\') && !p.split('/').some(x => ['.', '..', ''].includes(x));
const regularPath = (root, path) => {
  let current = root;
  if (lstatSync(root).isSymbolicLink()) return false;
  const parts = path.split('/');
  return parts.every((part, index) => {
    current = join(current, part); const st = lstatSync(current);
    return !st.isSymbolicLink() && (index === parts.length - 1 ? st.isFile() : st.isDirectory());
  });
};

export function inspectResources(resources, { nodeDigest, cliDigest, expectedManifestDigest, phase=2, reviewedSources=[] } = {}) {
  const errors = [];
  const manifestPath = join(resources, 'manifest.json');
  let raw, manifest;
  try { if (!regularPath(resources, 'manifest.json')) throw new Error(); raw = readFileSync(manifestPath); manifest = JSON.parse(raw); } catch { return { ok: false, evidenceType: 'static', launched: false, errors: ['Missing or invalid resource manifest'] }; }
  if (expectedManifestDigest && hash(raw) !== expectedManifestDigest) errors.push('Bundle manifest differs from reviewed build manifest');
  if ((phase===2?manifest.schemaVersion!==1||manifest.phase!==undefined:phase!==3||manifest.schemaVersion!==2||manifest.phase!==3) || manifest.nodeVersion !== 'v24.18.0' || manifest.cliVersion !== '1.0.100' || !Array.isArray(manifest.files)) errors.push('Unsupported manifest or versions');
  const entries = new Map();
  for (const item of Array.isArray(manifest.files) ? manifest.files : []) {
    if (!safePath(item?.path) || !/^[a-f0-9]{64}$/.test(item?.sha256 ?? '') || entries.has(item.path)) { errors.push('Unsafe or duplicate manifest entry'); continue; }
    entries.set(item.path, item);
    const path = join(resources, item.path);
    try {
      const st = lstatSync(path);
      if (!st.isFile() || !regularPath(resources, item.path)) { errors.push(`Nonregular resource: ${item.path}`); continue; }
      if (hash(readFileSync(path)) !== item.sha256) errors.push(`Resource digest mismatch: ${item.path}`);
      if (item.executable === true && !(st.mode & 0o111)) errors.push(`Resource is not executable: ${item.path}`);
    } catch { errors.push(`Missing resource: ${item.path}`); }
  }
  for (const required of ['runtime/node', 'cli/lark-cli', 'worker/package.json', 'worker/src/client/worker.mjs', 'worker/src/client/service.mjs', 'worker/src/cli/adapter.js', 'worker/src/state/store.js', 'worker/src/messages/poller.js', 'worker/config/cli-lock.json', 'worker/config/runtime-lock.json', 'licenses/node-LICENSE', 'licenses/lark-cli-LICENSE']) if (!entries.has(required)) errors.push(`Required runtime resource absent: ${required}`);
  function walk(dir, prefix = '') {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isSymbolicLink()) { errors.push(`Resource symlink: ${path}`); continue; }
      if (entry.isDirectory()) walk(join(dir, entry.name), path);
      else if (path !== 'manifest.json' && !entries.has(path)) errors.push(`Unreviewed resource: ${path}`);
    }
  }
  try { walk(resources); } catch { errors.push('Cannot enumerate runtime resources'); }
  for (const [path, expected] of [['runtime/node', nodeDigest], ['cli/lark-cli', cliDigest]]) {
    if (expected && entries.get(path)?.sha256 !== expected) errors.push(`Resource differs from pinned binary: ${path}`);
    try { if (regularPath(resources, path) && !isArm64MachO(readFileSync(join(resources, path)))) errors.push(`Runtime is not arm64 Mach-O: ${path}`); } catch { /* missing reported above */ }
  }
  if (phase===2&&existsSync(join(resources, 'worker/src/messages/send-service.js'))) errors.push('Phase-two worker includes SendService');
  if(phase===3){
    const approved=new Set(reviewedSources.map(p=>'worker/'+p));
    if(!approved.size)errors.push('Phase-three reviewed source list missing');
    for(const required of ['worker/config/phase3-assets.json',...approved])if(!entries.has(required))errors.push(`Phase-three required resource absent: ${required}`);
    for(const path of entries.keys())if(path.startsWith('worker/src/')&&!approved.has(path))errors.push(`Phase-three unreviewed source: ${path}`);
    try{const review=JSON.parse(readFileSync(join(resources,'worker/config/phase3-assets.json')));if(review.phase!==3||JSON.stringify(review.reviewedSources)!==JSON.stringify(reviewedSources))errors.push('Phase-three review list differs from owning source');}catch{errors.push('Phase-three review list unreadable');}
  }
  for (const path of entries.keys()) if (path.endsWith('.js') || path.endsWith('.mjs') || path.endsWith('.json')) {
    let contents;
    try { if (!regularPath(resources, path)) continue; contents = readFileSync(join(resources, path), 'utf8'); } catch { continue; }
    if (/\/Users\/[^\s"'`]+|localhost:1428|127\.0\.0\.1:1428|oc_fixture_|ou_fixture_|sk-[A-Za-z0-9_-]{16,}/.test(contents)) errors.push(`Development path, fixture or credential in resource: ${path}`);
  }
  return { ok: errors.length === 0, evidenceType: 'static', launched: false, nodeVersion: manifest.nodeVersion, cliVersion: manifest.cliVersion, resourceCount: entries.size, manifestDigest: hash(raw), errors };
}

export function inspectBundle(bundlePath, options = {}) {
  const errors = [];
  let plist;
  const converted = spawnSync('/usr/bin/plutil', ['-convert', 'json', '-o', '-', join(bundlePath, 'Contents/Info.plist')], { encoding: 'utf8' });
  try { if (converted.status !== 0) throw new Error(); plist = JSON.parse(converted.stdout); } catch { return { ok: false, evidenceType: 'static', launched: false, errors: ['Unreadable app Info.plist'] }; }
  if (!/^[A-Za-z0-9._-]+$/.test(plist.CFBundleExecutable ?? '')) errors.push('Unsafe executable name');
  else {
    const binary = join(bundlePath, 'Contents/MacOS', plist.CFBundleExecutable);
    try {
      if (!isArm64MachO(readFileSync(binary))) errors.push('Native executable is not arm64 Mach-O');
      const developerEnv = { ...process.env, ...(process.env.DEVELOPER_DIR ? {} : existsSync('/Library/Developer/CommandLineTools') ? { DEVELOPER_DIR: '/Library/Developer/CommandLineTools' } : {}) };
      const dependencies = spawnSync('/usr/bin/otool', ['-L', binary], { encoding: 'utf8', env: developerEnv });
      if (dependencies.status !== 0 || hasDeveloperDependencies(dependencies.stdout)) errors.push('Native executable depends on developer-installed libraries');
    } catch { errors.push('Native executable missing'); }
  }
  if (Number.parseInt(plist.LSMinimumSystemVersion, 10) !== 15) errors.push('Minimum supported macOS must remain 15');
  const candidates = [join(bundlePath, 'Contents/Resources/resources'), join(bundlePath, 'Contents/Resources')];
  const resources = candidates.find(path => existsSync(join(path, 'manifest.json')));
  const result = resources ? inspectResources(resources, options) : { ok: false, errors: ['Bundle resources missing'] };
  return { ...result, ok: result.ok && errors.length === 0, evidenceType: 'static', launched: false, architecture: 'arm64', minimumSystemVersion: plist.LSMinimumSystemVersion ?? null, errors: [...errors, ...result.errors] };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  if (!process.argv[2]?.endsWith('.app')) { process.stderr.write('Usage: node tools/phase2/acceptance-bundle.mjs /absolute/path/Vesivo.app\n'); process.exitCode = 2; }
  else {
    try {
      const cli = JSON.parse(readFileSync(join(repoRoot, 'config/cli-lock.json')));
      const runtime = JSON.parse(readFileSync(join(repoRoot, 'config/runtime-lock.json')));
      const reviewedManifest = readFileSync(join(repoRoot, 'src-tauri/resources/manifest.json'));
      const result = inspectBundle(resolve(process.argv[2]), { cliDigest: cli.binary.sha256, nodeDigest: runtime.binary.sha256, expectedManifestDigest: hash(reviewedManifest) });
      process.stdout.write(`${JSON.stringify(result, null, 2)}\n`); process.exitCode = result.ok ? 0 : 1;
    } catch { process.stdout.write('{"ok":false,"evidenceType":"static","launched":false,"errors":["Bundle inspection prerequisites missing"]}\n'); process.exitCode = 1; }
  }
}
