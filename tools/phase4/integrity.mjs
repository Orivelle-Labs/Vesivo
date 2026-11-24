/** Release checks never infer native launch, Apple notarization, or user acceptance. */
import { createHash } from 'node:crypto';
import { existsSync, lstatSync, readFileSync, readdirSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { dirname, join, resolve, relative, isAbsolute } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

export const ROOT = fileURLToPath(new URL('../../', import.meta.url));
export const hash = bytes => createHash('sha256').update(bytes).digest('hex');
export const readJSON = path => JSON.parse(readFileSync(path, 'utf8'));
export const releaseConfig = (root = ROOT) => readJSON(join(root, 'config/release.json'));
export const safePath = path => typeof path === 'string' && path.length > 0 && !isAbsolute(path) && !path.includes('\\') && !path.split('/').some(x => ['', '.', '..'].includes(x));
const exact = (object, keys) => object && typeof object === 'object' && !Array.isArray(object) && Object.keys(object).sort().join('|') === [...keys].sort().join('|');
const arm64 = bytes => bytes.length >= 8 && bytes.readUInt32LE(0) === 0xfeedfacf && bytes.readUInt32LE(4) === 0x0100000c;
export const developerEnv = (root = ROOT, source = process.env) => ({ ...source, DEVELOPER_DIR: source.DEVELOPER_DIR || '/Library/Developer/CommandLineTools', CARGO_HOME: join(root, '.local/cargo-home'), CARGO_TARGET_DIR: join(root, '.local/target'), CARGO_NET_OFFLINE: 'true' });

export function inventory(root) {
  if (!lstatSync(root).isDirectory() || lstatSync(root).isSymbolicLink()) throw Error('Inventory root must be a real directory');
  const files = new Map(), directories = new Set();
  function walk(dir, prefix = '') {
    for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a,b) => a.name < b.name ? -1 : 1)) {
      const path = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (!safePath(path)) throw Error('Unsafe inventory path');
      const full = join(root, path), st = lstatSync(full);
      if (st.isSymbolicLink()) throw Error(`Symlink in inventory: ${path}`);
      if (st.isDirectory()) { directories.add(path); walk(full, path); }
      else if (st.isFile() && st.nlink === 1) files.set(path, { sha256: hash(readFileSync(full)), executable: !!(st.mode & 0o111) });
      else throw Error(`Nonregular or aliased file: ${path}`);
    }
  }
  walk(root);
  return { files, directories };
}

export function expectedResourcePaths(root = ROOT) {
  return ['runtime/node', 'cli/lark-cli', 'worker/package.json', 'worker/config/cli-lock.json', 'worker/config/runtime-lock.json', 'worker/config/phase3-assets.json', 'licenses/node-LICENSE', 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE', ...readJSON(join(root, 'config/phase3-assets.json')).reviewedSources.map(x => `worker/${x}`)].sort();
}
export function expectedDirectories(paths) {
  const result = new Set();
  for (const path of paths) { let p = dirname(path); while (p !== '.') { result.add(p); p = dirname(p); } }
  return result;
}
const sameSet = (a,b) => a.size === b.size && [...a].every(x => b.has(x));

export function validateManifest(manifest, root = ROOT) {
  const errors = [], c = releaseConfig(root), r = manifest?.release;
  if (!exact(manifest, ['schemaVersion','phase','nodeVersion','cliVersion','release','files']) || manifest.schemaVersion !== 3 || manifest.phase !== 4 || manifest.nodeVersion !== 'v24.18.0' || manifest.cliVersion !== '1.0.100') errors.push('Unsupported release resource protocol');
  if (!exact(r, ['protocolVersion','bundleIdentifier','version','buildNumber','sourceCommit','teamIdentifier','signingIdentitySha1','upstreamBinaries']) || r?.protocolVersion !== 1 || r?.bundleIdentifier !== c.bundleIdentifier || r?.version !== c.version || r?.buildNumber !== c.buildNumber || !/^[a-f0-9]{40}$/.test(r?.sourceCommit ?? '') || !/^[A-Z0-9]{10}$/.test(r?.teamIdentifier ?? '') || !/^[A-Fa-f0-9]{40}$/.test(r?.signingIdentitySha1 ?? '')) errors.push('Invalid release identity');
  if (!exact(r?.upstreamBinaries, ['runtime/node','cli/lark-cli'])) errors.push('Invalid upstream binary source map');
  for (const [path, lock] of [['runtime/node','runtime-lock.json'],['cli/lark-cli','cli-lock.json']]) if (r?.upstreamBinaries?.[path] !== readJSON(join(root, 'config', lock)).binary.sha256) errors.push(`Upstream source lock changed: ${path}`);
  const seen = new Set();
  for (const file of Array.isArray(manifest?.files) ? manifest.files : []) {
    const executable = ['runtime/node','cli/lark-cli'].includes(file?.path);
    if (!exact(file, executable ? ['path','sha256','executable'] : ['path','sha256']) || !safePath(file?.path) || !/^[a-f0-9]{64}$/.test(file?.sha256 ?? '') || seen.has(file.path) || (executable && file.executable !== true)) errors.push('Invalid, duplicate or overprivileged resource entry');
    seen.add(file?.path);
  }
  if (!sameSet(seen, new Set(expectedResourcePaths(root)))) errors.push('Release resource set differs from reviewed sources');
  return errors;
}

export function createManifest(resources, release, root = ROOT) {
  const inv = inventory(resources), paths = expectedResourcePaths(root);
  if (!sameSet(new Set(inv.files.keys()), new Set(paths)) || !sameSet(inv.directories, expectedDirectories(paths))) throw Error('Unreviewed file or directory in prepared resources');
  const manifest = { schemaVersion: 3, phase: 4, nodeVersion: 'v24.18.0', cliVersion: '1.0.100', release, files: paths.map(path => ({ path, sha256: inv.files.get(path).sha256, ...(['runtime/node','cli/lark-cli'].includes(path) ? { executable: true } : {}) })) };
  const errors = validateManifest(manifest, root); if (errors.length) throw Error(errors.join('; '));
  return JSON.stringify(manifest, null, 2) + '\n';
}

export function inspectResources(resources, { trustedManifest, root = ROOT } = {}) {
  const errors = [];
  if (typeof trustedManifest !== 'string' || !trustedManifest.length) return { ok: false, evidenceType: 'static', launched: false, errors: ['A separately trusted build manifest is required'] };
  let manifest, inv;
  try {
    inv = inventory(resources);
    if (readFileSync(join(resources,'manifest.json'),'utf8') !== trustedManifest) errors.push('Disk manifest differs from trusted build manifest');
    manifest = JSON.parse(trustedManifest); errors.push(...validateManifest(manifest,root));
    const paths = expectedResourcePaths(root);
    if (!sameSet(new Set(inv.files.keys()), new Set([...paths,'manifest.json'])) || !sameSet(inv.directories, expectedDirectories(paths))) errors.push('Unreviewed resource file or directory');
    for (const file of manifest.files ?? []) {
      if (!safePath(file.path)) continue;
      const actual = inv.files.get(file.path);
      if (!actual || actual.sha256 !== file.sha256 || (actual.executable !== (file.executable === true))) errors.push(`Resource digest or mode mismatch: ${file.path}`);
    }
    for (const path of ['runtime/node','cli/lark-cli']) if (!arm64(readFileSync(join(resources,path)))) errors.push(`Runtime is not arm64 Mach-O: ${path}`);
    for (const path of readJSON(join(root,'config/phase3-assets.json')).reviewedSources) if (hash(readFileSync(join(root,path))) !== inv.files.get(`worker/${path}`)?.sha256) errors.push(`Worker source differs from recorded checkout: ${path}`);
    for (const name of ['cli-lock.json','runtime-lock.json','phase3-assets.json']) if (hash(readFileSync(join(root,'config',name))) !== inv.files.get(`worker/config/${name}`)?.sha256) errors.push(`Owning config differs: ${name}`);
    const workerPackage = readJSON(join(resources,'worker/package.json'));
    if (JSON.stringify(workerPackage) !== JSON.stringify({private:true,type:'module',engines:{node:'24.18.0'}})) errors.push('Unexpected worker package configuration');
    for (const path of paths.filter(x => /\.(?:js|mjs|json)$/.test(x))) if (/sk-[A-Za-z0-9_-]{16,}|localhost:1428|127\.0\.0\.1:1428|oc_fixture_|ou_fixture_/.test(readFileSync(join(resources,path),'utf8'))) errors.push(`Development data or credential marker: ${path}`);
  } catch { errors.push('Resource inventory or manifest cannot be validated'); }
  return { ok: errors.length === 0, evidenceType: 'static', launched: false, manifestSha256: hash(trustedManifest), resourceCount: inv ? inv.files.size-1 : 0, release: manifest?.release ?? null, errors };
}

export function readPlist(path) {
  const r = spawnSync('/usr/bin/plutil',['-convert','json','-o','-',path],{encoding:'utf8'});
  if (r.status !== 0) throw Error('Cannot read property list');
  return JSON.parse(r.stdout);
}

export function validateSignatureDetails(details, {teamIdentifier, identifier, runtime = true}) {
  const value = key => details.split(/\r?\n/).find(x => x.startsWith(key+'='))?.slice(key.length+1);
  const errors = [];
  if (value('Identifier') !== identifier || value('TeamIdentifier') !== teamIdentifier) errors.push('Signature identity binding mismatch');
  if (!/^Developer ID Application: .+/.test(value('Authority') ?? '') || /Signature=adhoc|flags=.*adhoc/.test(details)) errors.push('Developer ID Application signature required');
  if (!value('Timestamp') || value('Timestamp') === 'none') errors.push('Secure timestamp missing');
  if (runtime && !/flags=0x[0-9a-f]+\([^\n)]*\bruntime\b/.test(details)) errors.push('Hardened Runtime missing');
  return errors;
}

export function verifySignature(path, { teamIdentifier, identifier, signingIdentitySha1, entitlements, runtime = true, root = ROOT }) {
  const verify = spawnSync('/usr/bin/codesign',['--verify','--strict','--verbose=2',path],{encoding:'utf8'});
  const display = spawnSync('/usr/bin/codesign',['--display','--verbose=4',path],{encoding:'utf8'});
  const errors = validateSignatureDetails(display.stderr + display.stdout,{teamIdentifier,identifier,runtime});
  if (verify.status !== 0 || display.status !== 0) errors.push('Code signature validation failed');
  mkdirSync(join(root,'.local'),{recursive:true,mode:0o700}); const tmp=mkdtempSync(join(root,'.local/phase4-certificate-'));
  try {
    const prefix=join(tmp,'cert');
    const extracted=spawnSync('/usr/bin/codesign',['--display','--extract-certificates',prefix,path],{encoding:'utf8'});
    if(extracted.status!==0 || !existsSync(prefix+'0') || createHash('sha1').update(readFileSync(prefix+'0')).digest('hex')!==signingIdentitySha1.toLowerCase()) errors.push('Signing certificate fingerprint mismatch');
  } finally { rmSync(tmp,{recursive:true,force:true}); }
  const claims = spawnSync('/usr/bin/codesign',['--display','--entitlements',':-',path],{encoding:'utf8'});
  let actual = {};
  if (claims.stdout.trim()) {
    const converted = spawnSync('/usr/bin/plutil',['-convert','json','-o','-','-'],{input:claims.stdout,encoding:'utf8'});
    try { if(converted.status!==0)throw Error(); actual=JSON.parse(converted.stdout); } catch { errors.push('Cannot read signed entitlements'); }
  }
  if (claims.status!==0 || JSON.stringify(Object.entries(actual).sort())!==JSON.stringify(Object.entries(entitlements??{}).sort())) errors.push('Signed entitlement set differs from reviewed policy');
  return {ok:errors.length===0,identifier,teamIdentifier,signingIdentitySha1:signingIdentitySha1.toLowerCase(),runtime,entitlements:actual,errors};
}

export function inspectApp(app, { trustedManifest, expectedSourceCommit, supplementHashes, ticketSha256, requireSignature = true, root = ROOT } = {}) {
  const resources=join(app,'Contents/Resources/resources'), result=inspectResources(resources,{trustedManifest,root}), errors=[...result.errors], c=releaseConfig(root);
  let tree;
  try {
    if(!/^[a-f0-9]{40}$/.test(expectedSourceCommit??'') || result.release?.sourceCommit!==expectedSourceCommit) errors.push('Trusted source commit binding missing or changed');
    const p=readPlist(join(app,'Contents/Info.plist'));
    if(p.CFBundleIdentifier!==c.bundleIdentifier || p.CFBundleShortVersionString!==c.version || String(p.CFBundleVersion)!==c.buildNumber || p.LSMinimumSystemVersion!==c.minimumSystemVersion || p.CFBundleExecutable!=='vesivo' || p.LSEnvironment!==undefined) errors.push('App metadata or execution environment differs from release policy');
    const binary=readFileSync(join(app,'Contents/MacOS/vesivo'));
    if(!arm64(binary)||!binary.includes(Buffer.from(trustedManifest??''))) errors.push('Native architecture or embedded manifest mismatch');
    if(binary.includes(Buffer.from(resolve(root)))||binary.includes(Buffer.from('localhost:1428'))||binary.includes(Buffer.from('127.0.0.1:1428')))errors.push('Native binary contains local build paths or development configuration');
    tree=inventory(app);
    const allowed=new Set(['Contents/Info.plist','Contents/MacOS/vesivo','Contents/Resources/Vesivo.icns','Contents/Resources/THIRD-PARTY-NOTICES.txt','Contents/Resources/Vesivo-Guide.md',...expectedResourcePaths(root).map(x=>'Contents/Resources/resources/'+x),'Contents/Resources/resources/manifest.json',...(requireSignature?['Contents/_CodeSignature/CodeResources']:[]),...(ticketSha256?['Contents/CodeResources']:[])]);
    if(!sameSet(new Set(tree.files.keys()),allowed)||!sameSet(tree.directories,expectedDirectories(allowed)))errors.push('Unexpected app file or directory');
    if(ticketSha256&&(!/^[a-f0-9]{64}$/.test(ticketSha256)||tree.files.get('Contents/CodeResources')?.sha256!==ticketSha256||tree.files.get('Contents/CodeResources')?.executable!==false))errors.push('Stapled application ticket differs from its verified snapshot');
    for(const [path,owning] of [['Contents/Resources/Vesivo-Guide.md','docs/phase4/user/guide.md'],['Contents/Resources/THIRD-PARTY-NOTICES.txt',null]]) {
      const expected=supplementHashes?.[path];
      if(!/^[a-f0-9]{64}$/.test(expected??'')||tree.files.get(path)?.sha256!==expected||(owning&&hash(readFileSync(join(root,owning)))!==expected)) errors.push('Release guide or notices differ from reviewed source');
    }
    const deps=spawnSync('/usr/bin/otool',['-L',join(app,'Contents/MacOS/vesivo')],{encoding:'utf8',env:developerEnv(root)});
    if(deps.status!==0 || deps.stdout.split(/\r?\n/).slice(1).some(x=>/^\s*\/(?:opt\/homebrew|Users|usr\/local)\//.test(x)))errors.push('Native development library dependency');
  } catch { errors.push('App structure cannot be validated'); }
  const signatures=[];
  if(requireSignature && result.release) {
    const common={...result.release,root};
    for(const item of c.nestedCode) signatures.push(verifySignature(join(resources,item.path),{...common,identifier:item.identifier,entitlements:readPlist(join(root,item.entitlements))}));
    signatures.push(verifySignature(app,{...common,identifier:c.bundleIdentifier,entitlements:readPlist(join(root,'src-tauri/entitlements/main.plist'))}));
    for(const s of signatures)errors.push(...s.errors);
  }
  return {...result,ok:errors.length===0,architecture:c.architecture,minimumSystemVersion:c.minimumSystemVersion,signatures,files:tree?[...tree.files].map(([path,v])=>({path,...v})):[],errors};
}
