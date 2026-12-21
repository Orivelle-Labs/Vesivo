/** Release checks never infer native launch, Apple notarization, or user acceptance. */
import { createHash, X509Certificate } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { existsSync, lstatSync, readFileSync, readdirSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { dirname, join, resolve, relative, isAbsolute } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isV5Version, resolveVersion } from '../version.mjs';
import { spawnSync } from 'node:child_process';

export const ROOT = fileURLToPath(new URL('../../', import.meta.url));
export const hash = bytes => createHash('sha256').update(bytes).digest('hex');
export const readJSON = path => JSON.parse(readFileSync(path, 'utf8'));
export function releaseConfig(root=ROOT) {
  const config=readJSON(join(root,'config/release.json'));
  if(resolve(root)===resolve(ROOT)){
    const {version,buildNumber}=resolveVersion(root);
    return {...config,version,buildNumber};
  }
  return config;
}
export const safePath = path => typeof path === 'string' && path.length > 0 && !isAbsolute(path) && !path.includes('\\') && !path.split('/').some(x => ['', '.', '..'].includes(x));
const exact = (object, keys) => object && typeof object === 'object' && !Array.isArray(object) && Object.keys(object).length === keys.length && keys.every(key => Object.hasOwn(object, key));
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

const cliPath = 'cli/lark-cli';
const v5Files = [cliPath, 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE'];
// LICENSE as shipped by the locked 1.0.100 darwin-arm64 upstream archive.
const cliLicenseSha256 = 'c969fc7e3af68e6bf40b0d8dd9c3dcc377eb685a2139535b203b39fdcad739ee';

export function assertRustResources(config) {
  if (!['engineering-only', 'self-signed-dmg'].includes(config.distribution)
      || config.resourceProtocolVersion !== 5 || !isDeepStrictEqual(config.nestedCode, [
    { path: cliPath, identifier: 'app.vesivo.client.cli.lark-cli', entitlements: 'src-tauri/entitlements/cli.plist' },
  ])) throw Error('Expected v5 with only the pinned Lark CLI in resources');
}
export function expectedResourcePaths(root = ROOT) {
  const config = readJSON(join(root, 'config/release.json'));
  if (config.resourceProtocolVersion === 5) {
    assertRustResources(config);
    return [...v5Files];
  }
  // Historical manifests are only recognized with their owning source tree.
  if (![3, 4].includes(config.resourceProtocolVersion)) throw Error('Unsupported resource policy');
  return ['runtime/node', 'cli/lark-cli', 'worker/package.json', 'worker/config/cli-lock.json', 'worker/config/runtime-lock.json', 'worker/config/phase3-assets.json', 'licenses/node-LICENSE', 'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE', ...readJSON(join(root, 'config/phase3-assets.json')).reviewedSources.map(x => `worker/${x}`)].sort();
}
export function expectedDirectories(paths) {
  const result = new Set();
  for (const path of paths) { let p = dirname(path); while (p !== '.') { result.add(p); p = dirname(p); } }
  return result;
}
const sameSet = (a,b) => a.size === b.size && [...a].every(x => b.has(x));

export function pinnedSelfSignedCertificate(root=ROOT) {
  const s=releaseConfig(root).signing;
  // Source control contains public pins only. The private identity and actual
  // embedded signing certificate are independently checked before use/sealing.
  if(!exact(s,['kind','subject','certificateSha256','certificateSha1','notarizationRequired'])||s.kind!=='self-signed'||!/^Vesivo(?: [A-Za-z0-9-]+){1,5}$/.test(s.subject??'')||s.notarizationRequired!==false||!/^[a-f0-9]{64}$/.test(s.certificateSha256??'')||!/^[a-f0-9]{40}$/.test(s.certificateSha1??''))throw Error('Self-signed public signing pins are not configured');
  return {kind:'self-signed',subject:s.subject,certificateSha256:s.certificateSha256,certificateSha1:s.certificateSha1};
}

// Unversioned development has no release signer. Trust only the exact upstream
// CLI and reviewed licenses. Never package leftover resources from a v4 build.
export function assertPreparedResources(resources, root = ROOT) {
  assertRustResources(readJSON(join(root, 'config/release.json')));
  const inv = inventory(resources);
  const files = [
    { path: cliPath, sha256: readJSON(join(root, 'config/cli-lock.json')).binary.sha256, executable: true },
    { path: 'licenses/lark-cli-LICENSE', sha256: cliLicenseSha256 },
    { path: 'licenses/lucide-LICENSE', sha256: hash(readFileSync(join(root, 'client/licenses/lucide.LICENSE'))) },
  ];
  const expected = { schemaVersion: 5, phase: 4, cliVersion: '1.0.100', files };
  if (!sameSet(new Set(inv.files.keys()), new Set([...v5Files, 'manifest.json']))
      || !sameSet(inv.directories, expectedDirectories(v5Files))
      || inv.files.get('manifest.json').executable
      || !isDeepStrictEqual(readJSON(join(resources, 'manifest.json')), expected)
      || files.some(({ path, sha256, executable }) => {
        const actual = inv.files.get(path);
        return actual.sha256 !== sha256 || actual.executable !== (executable === true);
      })) throw Error('Prepared v5 resources do not match the reviewed upstream files. Run npm run assets:prepare.');
}

export function validateManifest(manifest, root = ROOT) {
  const errors = [], c = releaseConfig(root), r = manifest?.release;
  const schema = c.resourceProtocolVersion, rust = schema === 5, selfSigned = schema === 4 || rust;
  const hex = (value, length) => typeof value === 'string' && value.length === length && /^[a-f0-9]+$/.test(value);
  const header = ['schemaVersion', 'phase', 'cliVersion', 'release', 'files'];
  if (!rust) header.push('nodeVersion');
  if (!exact(manifest, header) || manifest.schemaVersion !== schema || manifest.phase !== 4
      || (!rust && manifest.nodeVersion !== 'v24.18.0') || manifest.cliVersion !== '1.0.100'
      || !Array.isArray(manifest.files)) errors.push('Unsupported release resource protocol');
  const fields = ['protocolVersion', 'bundleIdentifier', 'version', 'buildNumber', 'sourceCommit', 'upstreamBinaries',
    ...(selfSigned ? ['signer'] : ['teamIdentifier', 'signingIdentitySha1'])];
  if (rust) fields.push('workerSha256');
  if (!exact(r, fields) || r.protocolVersion !== schema - 2 || r.bundleIdentifier !== c.bundleIdentifier
      || r.version !== c.version || r.buildNumber !== c.buildNumber || !hex(r.sourceCommit, 40)
      || (rust && (!hex(r.workerSha256, 64) || !/^[1-9]\d*$/.test(r.buildNumber)
        || !(isV5Version(r.version) || r.version === '0.0.' + r.buildNumber))))
    errors.push('Invalid release identity');
  if (selfSigned) {
    try {
      if (!isDeepStrictEqual(r?.signer, pinnedSelfSignedCertificate(root)))
        errors.push('Self-signed identity differs from compiled source pin');
    } catch { errors.push('Self-signed source signing pins cannot be validated'); }
  } else if (!/^[A-Z0-9]{10}$/.test(r?.teamIdentifier ?? '') || !/^[A-Fa-f0-9]{40}$/.test(r?.signingIdentitySha1 ?? ''))
    errors.push('Invalid Developer ID release identity');
  const locks = [[cliPath, 'cli-lock.json']];
  if (!rust) locks.push(['runtime/node', 'runtime-lock.json']);
  if (!exact(r?.upstreamBinaries, locks.map(([path]) => path))) errors.push('Invalid upstream binary source map');
  for (const [path, lock] of locks) {
    if (r?.upstreamBinaries?.[path] !== readJSON(join(root, 'config', lock)).binary.sha256)
      errors.push(`Upstream source lock changed: ${path}`);
  }
  const seen = new Set();
  for (const file of Array.isArray(manifest?.files) ? manifest.files : []) {
    const executable = locks.some(([path]) => path === file?.path);
    if (!exact(file, executable ? ['path','sha256','executable'] : ['path','sha256']) || !safePath(file?.path) || !hex(file?.sha256, 64) || seen.has(file.path) || (executable && file.executable !== true)) errors.push('Invalid, duplicate or overprivileged resource entry');
    seen.add(file?.path);
    if (rust && ((file?.path === 'licenses/lark-cli-LICENSE' && file.sha256 !== cliLicenseSha256)
        || (file?.path === 'licenses/lucide-LICENSE' && file.sha256 !== hash(readFileSync(join(root,'client/licenses/lucide.LICENSE'))))))
      errors.push('Bundled license differs from pinned source');
  }
  if (!sameSet(seen, new Set(expectedResourcePaths(root)))) errors.push('Release resource set differs from reviewed sources');
  return errors;
}

export function createManifest(resources, release, root = ROOT) {
  const inv = inventory(resources), paths = expectedResourcePaths(root);
  const schemaVersion = readJSON(join(root, 'config/release.json')).resourceProtocolVersion;
  if (schemaVersion === 5 && inv.files.get('manifest.json')?.executable === false) inv.files.delete('manifest.json');
  if (!sameSet(new Set(inv.files.keys()), new Set(paths)) || !sameSet(inv.directories, expectedDirectories(paths))) throw Error('Unreviewed file or directory in prepared resources');
  const files = paths.map(path => {
    const { sha256, executable } = inv.files.get(path);
    if (executable !== (path === cliPath || path === 'runtime/node')) throw Error('Resource executable mode mismatch');
    return { path, sha256, ...(executable ? { executable: true } : {}) };
  });
  const manifest = { schemaVersion, phase: 4, ...(schemaVersion === 5 ? {} : { nodeVersion: 'v24.18.0' }), cliVersion: '1.0.100', release, files };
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
    if (inv.files.get('manifest.json')?.executable) errors.push('Manifest must not be executable');
    if (manifest.schemaVersion === 5) {
      if (!arm64(readFileSync(join(resources, cliPath)))) errors.push('Lark CLI is not arm64 Mach-O');
    } else {
      for (const path of ['runtime/node','cli/lark-cli']) if (!arm64(readFileSync(join(resources,path)))) errors.push(`Runtime is not arm64 Mach-O: ${path}`);
      for (const path of readJSON(join(root,'config/phase3-assets.json')).reviewedSources) if (hash(readFileSync(join(root,path))) !== inv.files.get(`worker/${path}`)?.sha256) errors.push(`Worker source differs from recorded checkout: ${path}`);
      for (const name of ['cli-lock.json','runtime-lock.json','phase3-assets.json']) if (hash(readFileSync(join(root,'config',name))) !== inv.files.get(`worker/config/${name}`)?.sha256) errors.push(`Owning config differs: ${name}`);
      const workerPackage = readJSON(join(resources,'worker/package.json'));
      if (JSON.stringify(workerPackage) !== JSON.stringify({private:true,type:'module',engines:{node:'24.18.0'}})) errors.push('Unexpected worker package configuration');
      for (const path of paths.filter(x => /\.(?:js|mjs|json)$/.test(x))) if (/sk-[A-Za-z0-9_-]{16,}|localhost:1428|127\.0\.0\.1:1428|oc_fixture_|ou_fixture_/.test(readFileSync(join(resources,path),'utf8'))) errors.push(`Development data or credential marker: ${path}`);
    }
  } catch { errors.push('Resource inventory or manifest cannot be validated'); }
  return { ok: errors.length === 0, evidenceType: 'static', launched: false, manifestSha256: hash(trustedManifest), resourceCount: inv ? inv.files.size-1 : 0, release: manifest?.release ?? null, errors };
}

export function readPlist(path) {
  const r = spawnSync('/usr/bin/plutil',['-convert','json','-o','-',path],{encoding:'utf8'});
  if (r.status !== 0) throw Error('Cannot read property list');
  return JSON.parse(r.stdout);
}

export function validateSignatureDetails(details, {kind='developer-id',teamIdentifier, identifier, runtime = true}) {
  const value = key => details.split(/\r?\n/).find(x => x.startsWith(key+'='))?.slice(key.length+1);
  const errors = [];
  if(value('Identifier')!==identifier)errors.push('Signature identifier binding mismatch');
  if(/Signature=adhoc|flags=.*adhoc/.test(details))errors.push('Certificate signature required; ad-hoc is not a self-signed certificate');
  if(kind==='developer-id') {
    if(value('TeamIdentifier')!==teamIdentifier)errors.push('Signature identity binding mismatch');
    if(!/^Developer ID Application: .+/.test(value('Authority')??''))errors.push('Developer ID Application signature required');
    if(!value('Timestamp')||value('Timestamp')==='none')errors.push('Secure timestamp missing');
  } else if(kind!=='self-signed')errors.push('Unsupported signing policy');
  if (runtime && !/flags=0x[0-9a-f]+\([^\n)]*\bruntime\b/.test(details)) errors.push('Hardened Runtime missing');
  return errors;
}

export function verifySignature(path, { kind='developer-id',subject,certificateSha256,certificateSha1,teamIdentifier, identifier, signingIdentitySha1, entitlements, runtime = true, root = ROOT }) {
  const selfSigned=kind==='self-signed',leafSha1=selfSigned?certificateSha1:signingIdentitySha1;
  if(!/^[a-fA-F0-9]{40}$/.test(leafSha1??'')||!/^[a-zA-Z0-9._-]+$/.test(identifier??'')||(selfSigned&&(!/^[a-f0-9]{64}$/.test(certificateSha256??'')||typeof subject!=='string')))return {ok:false,kind,errors:['Missing exact signing certificate or identifier reference']};
  const requirement=`=identifier "${identifier}" and certificate leaf = H"${leafSha1}"`;
  const verify = spawnSync('/usr/bin/codesign',['--verify','--strict','--verbose=2',...(selfSigned?['-R',requirement]:[]),path],{encoding:'utf8'});
  const display = spawnSync('/usr/bin/codesign',['--display','--verbose=4',path],{encoding:'utf8'});
  const errors = validateSignatureDetails(display.stderr + display.stdout,{kind,teamIdentifier,identifier,runtime});
  if (verify.status !== 0 || display.status !== 0) errors.push('Code signature validation failed');
  mkdirSync(join(root,'.local'),{recursive:true,mode:0o700}); const tmp=mkdtempSync(join(root,'.local/phase4-certificate-'));
  try {
    const prefix=join(tmp,'cert');
    const extracted=spawnSync('/usr/bin/codesign',['--display','--extract-certificates='+prefix,path],{encoding:'utf8'});
    if(extracted.status!==0||!existsSync(prefix+'0'))errors.push('Embedded certificate missing');
    else {
      const bytes=readFileSync(prefix+'0');if(createHash('sha1').update(bytes).digest('hex')!==leafSha1.toLowerCase())errors.push('Signing certificate fingerprint mismatch');
      if(selfSigned)try{const cert=new X509Certificate(bytes);if(hash(bytes)!==certificateSha256||!cert.raw.equals(bytes)||cert.subject!==`CN=${subject}`||cert.issuer!==cert.subject||!cert.verify(cert.publicKey)||cert.ca||cert.keyUsage?.length!==1||cert.keyUsage[0]!=='1.3.6.1.5.5.7.3.3'||Date.parse(cert.validTo)<=Date.now()||Date.parse(cert.validFrom)>Date.now())errors.push('Embedded self-signed identity or purpose differs');}catch{errors.push('Embedded self-signed certificate unreadable');}
    }
  } finally { rmSync(tmp,{recursive:true,force:true}); }
  const claims = spawnSync('/usr/bin/codesign',['--display','--entitlements',':-',path],{encoding:'utf8'});
  let actual = {};
  if (claims.stdout.trim()) {
    const converted = spawnSync('/usr/bin/plutil',['-convert','json','-o','-','-'],{input:claims.stdout,encoding:'utf8'});
    try { if(converted.status!==0)throw Error(); actual=JSON.parse(converted.stdout); } catch { errors.push('Cannot read signed entitlements'); }
  }
  if (claims.status!==0 || JSON.stringify(Object.entries(actual).sort())!==JSON.stringify(Object.entries(entitlements??{}).sort())) errors.push('Signed entitlement set differs from reviewed policy');
  return {ok:errors.length===0,kind,identifier,...(selfSigned?{subject,certificateSha256,certificateSha1:leafSha1.toLowerCase()}:{teamIdentifier,signingIdentitySha1:leafSha1.toLowerCase()}),runtime,entitlements:actual,errors};
}

export function inspectApp(app, { trustedManifest, expectedSourceCommit, supplementHashes, ticketSha256, requireSignature = true, root = ROOT } = {}) {
  const resources=join(app,'Contents/Resources/resources'), result=inspectResources(resources,{trustedManifest,root}), errors=[...result.errors], c=releaseConfig(root);
  const original = c.resourceProtocolVersion === 4 && c.version === '1.0.0';
  let tree;
  try {
    if(result.release?.signer&&ticketSha256)errors.push('A self-signed distribution must not claim an Apple staple');
    if(!/^[a-f0-9]{40}$/.test(expectedSourceCommit??'') || result.release?.sourceCommit!==expectedSourceCommit) errors.push('Trusted source commit binding missing or changed');
    const p=readPlist(join(app,'Contents/Info.plist'));
    if(p.CFBundleIdentifier!==c.bundleIdentifier || p.CFBundleShortVersionString!==c.version || String(p.CFBundleVersion)!==c.buildNumber || p.LSMinimumSystemVersion!==c.minimumSystemVersion || p.CFBundleExecutable!=='vesivo' || p.LSEnvironment!==undefined) errors.push('App metadata or execution environment differs from release policy');
    const binary=readFileSync(join(app,'Contents/MacOS/vesivo'));
    if(!arm64(binary)||!binary.includes(Buffer.from(trustedManifest??''))) errors.push('Native architecture or embedded manifest mismatch');
    if(binary.includes(Buffer.from(resolve(root)))||binary.includes(Buffer.from('localhost:1428'))||binary.includes(Buffer.from('127.0.0.1:1428')))errors.push('Native binary contains local build paths or development configuration');
    tree=inventory(app);
    const allowed=new Set(['Contents/Info.plist','Contents/Helpers/vesivo-worker','Contents/MacOS/vesivo','Contents/Resources/Vesivo.icns','Contents/Resources/THIRD-PARTY-NOTICES.txt','Contents/Resources/Vesivo-Guide.md',...expectedResourcePaths(root).map(x=>'Contents/Resources/resources/'+x),'Contents/Resources/resources/manifest.json',...(requireSignature?['Contents/_CodeSignature/CodeResources']:[]),...(ticketSha256?['Contents/CodeResources']:[])]);
    if(original)allowed.delete('Contents/Helpers/vesivo-worker');
    const helper=tree.files.get('Contents/Helpers/vesivo-worker');
    if(c.resourceProtocolVersion===5){
      if(helper?.sha256!==result.release?.workerSha256)errors.push('Worker digest differs from signed resource manifest');
      const executables=new Set(['Contents/MacOS/vesivo','Contents/Helpers/vesivo-worker','Contents/Resources/resources/cli/lark-cli']);
      if(!sameSet(new Set([...tree.files].filter(([,info])=>info.executable).map(([name])=>name)),executables))errors.push('Unexpected executable permissions');
    }
    if(!original&&(!helper?.executable||!binary.includes(Buffer.from(helper.sha256))||!arm64(readFileSync(join(app,'Contents/Helpers/vesivo-worker')))))errors.push('Missing or substituted arm64 Rust worker');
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
    const common={...(result.release.signer ?? result.release),root};
    for(const item of c.nestedCode) signatures.push(verifySignature(join(resources,item.path),{...common,identifier:item.identifier,entitlements:readPlist(join(root,item.entitlements))}));
    if(!original)signatures.push(verifySignature(join(app,'Contents/Helpers/vesivo-worker'),{...common,identifier:'app.vesivo.client.worker',entitlements:{}}));
    signatures.push(verifySignature(app,{...common,identifier:c.bundleIdentifier,entitlements:readPlist(join(root,'src-tauri/entitlements/main.plist'))}));
    for(const s of signatures)errors.push(...s.errors);
  }
  return {...result,ok:errors.length===0,architecture:c.architecture,minimumSystemVersion:c.minimumSystemVersion,signatures,files:tree?[...tree.files].map(([path,v])=>({path,...v})):[],errors};
}
