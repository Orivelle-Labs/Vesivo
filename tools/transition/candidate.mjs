// Local, non-distributable transition pair. Never opens a signing keychain,
// enables an updater, creates a tag or contacts a release service.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, mkdirSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { resolveVersion, stageBuild, versionedMetadata } from '../version.mjs';
import { ROOT, createManifest, hash, inventory, pinnedSelfSignedCertificate, readJSON, readPlist, verifySignature } from '../phase4/integrity.mjs';
import { assertSourceUnchanged, releaseBuildEnvironment } from '../phase4/release.mjs';
import { installWorker, prepareWorker, workerPath } from '../phase4/rust-worker.mjs';
import { writeNotices } from '../phase4/notices.mjs';
import { checkModelRuntime } from './model-runtime.mjs';

const [run, oldBundle] = process.argv.slice(2);
assert.match(run, /^[a-z0-9-]{1,48}$/);
const old = resolve(oldBundle);
const out = join(ROOT,'.local',run);
const provisional = run.startsWith('prototype-');
const identity = resolveVersion(ROOT);
assert(!identity.tag && process.platform === 'darwin' && process.arch === 'arm64');
if (!provisional) assertSourceUnchanged(identity.commit);
const env = {...releaseBuildEnvironment(), TMPDIR:join(ROOT,'.local/tmp'), COPYFILE_DISABLE:'1',
  NPM_CONFIG_CACHE:join(ROOT,'.local/npm'), NPM_CONFIG_UPDATE_NOTIFIER:'false', NPM_CONFIG_OFFLINE:'true'};
for (const k of Object.keys(env)) if (/^(APPLE_|TAURI_SIGNING_|VESIVO_RELEASE_|VESIVO_WORKER_)/.test(k)) delete env[k];
const exec = (bin,args,cwd=ROOT) => execFileSync(bin,args,{env,cwd,stdio:'inherit'});
const digest = path => hash(readFileSync(path));
const json = (path,obj) => writeFileSync(path, JSON.stringify(obj,null,2)+'\n');
const signer = pinnedSelfSignedCertificate();
const original = join(old,'Contents/Resources/resources');
const previous = readJSON(join(original,'manifest.json'));
assert.equal(previous.schemaVersion,4);
assert.deepEqual(previous.release.signer,signer);
const config = readJSON(join(ROOT,'config/release.json'));
const upstreamBinaries = {};
for (const item of config.nestedCode) {
  const binary = join(original,item.path);
  const proof = verifySignature(binary,{...signer,identifier:item.identifier,entitlements:readPlist(join(ROOT,item.entitlements))});
  assert(proof.ok,proof.errors.join(', '));
  assert.equal(digest(binary),previous.files.find(f=>f.path===item.path).sha256);
  const upstream = readJSON(join(ROOT,'config',item.path==='runtime/node'?'runtime-lock.json':'cli-lock.json')).binary.sha256;
  assert.equal(previous.release.upstreamBinaries[item.path],upstream);
  upstreamBinaries[item.path]=upstream;
}
mkdirSync(out,{mode:0o700});
for (const [kind,version,schema] of [['T','1.1.0',4],['R','1.2.0',5]]) {
  const dir=join(out,kind);
  mkdirSync(dir,{mode:0o700});
  const stage=stageBuild(ROOT,dir,{...identity,sourceCommit:identity.commit});
  const meta=versionedMetadata(ROOT,{...identity,version});
  const cfg=JSON.parse(meta['config/release.json']);
  cfg.resourceProtocolVersion=schema;
  cfg.distribution='engineering-only';
  cfg.updateMode='manual';
  if (schema===5) cfg.nestedCode=cfg.nestedCode.filter(c=>c.path==='cli/lark-cli');
  for (const [file,text] of Object.entries(meta)) writeFileSync(join(stage,file),text);
  json(join(stage,'config/release.json'),cfg);
  const helper=prepareWorker(stage,env,exec);
  const resources=join(stage,'src-tauri/resources');
  const manifest=join(resources,'manifest.json');
  unlinkSync(manifest);
  for (const item of cfg.nestedCode) {
    copyFileSync(join(original,item.path),join(resources,item.path));
    chmodSync(join(resources,item.path),0o755);
  }
  const release={protocolVersion:2,bundleIdentifier:cfg.bundleIdentifier,version,buildNumber:identity.buildNumber,
    sourceCommit:identity.commit,signer,upstreamBinaries};
  if (schema===4) writeFileSync(manifest,createManifest(resources,release,stage));
  else {
    // Strip the private staging copy only. No production switch disables verification.
    for (const file of ['worker','runtime','licenses/node-LICENSE']) rmSync(join(resources,file),{recursive:true});
    const inv=inventory(resources);
    assert.deepEqual([...inv.files.keys()].sort(),['cli/lark-cli','licenses/lark-cli-LICENSE','licenses/lucide-LICENSE']);
    const files=[...inv.files].map(([path,info])=>({path,sha256:info.sha256,...(info.executable?{executable:true}:{})}));
    json(manifest,{schemaVersion:5,phase:4,cliVersion:'1.0.100',
      release:{...release,protocolVersion:3,workerSha256:digest(helper),upstreamBinaries:{'cli/lark-cli':upstreamBinaries['cli/lark-cli']}},files});
  }
  exec(process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'build',
    '--config',join(ROOT,'config/release-build.json'),'--bundles','app','--no-sign','--ci','--','--locked','--offline'],stage);
  const app=join(dir,'Vesivo.app');
  cpSync(join(env.CARGO_TARGET_DIR,'release/bundle/macos/Vesivo.app'),app,{recursive:true,errorOnExist:true,force:false});
  installWorker(app,helper,env);
  writeNotices(join(app,'Contents/Resources/THIRD-PARTY-NOTICES.txt'));
  copyFileSync(join(ROOT,'docs/phase4/user/guide.md'),join(app,'Contents/Resources/Vesivo-Guide.md'));
  exec('/usr/bin/codesign',['--force','-s','-','--timestamp=none','--options','runtime','--entitlements',join(ROOT,'src-tauri/entitlements/main.plist'),app]);
  exec('/usr/bin/codesign',['--verify','--strict',app]);
  const plist=readPlist(join(app,'Contents/Info.plist'));
  assert.equal(plist.CFBundleShortVersionString,version);
  assert.equal(plist.CFBundleVersion,identity.buildNumber);
  const binary=readFileSync(join(app,'Contents/MacOS/vesivo'));
  const modelRuntime=checkModelRuntime(readFileSync(join(env.CARGO_TARGET_DIR,'release/vesivo.d'),'utf8'),stage,binary);
  assert(binary.includes(readFileSync(manifest)) && binary.includes(Buffer.from(digest(helper))));
  assert(!binary.includes(Buffer.from(resolve(ROOT)))&&!binary.includes(Buffer.from('localhost:1428')));
  const tree=inventory(app);
  const executables=[...tree.files].filter(([,f])=>f.executable).map(([n])=>n).sort();
  assert.deepEqual(executables,['Contents/MacOS/vesivo',workerPath,...cfg.nestedCode.map(x=>'Contents/Resources/resources/'+x.path)].sort());
  const archive=join(dir,'Vesivo.app.tar.gz');
  exec('/usr/bin/tar',['-czf',archive,'-C',dir,'Vesivo.app']);
  json(join(dir,'engineering.json'),{kind,version,build:identity.buildNumber,commit:identity.commit,provisional,resourceProtocol:schema,
    releaseReady:false,distribution:'engineering-only',signing:'adhoc host + worker',pinnedResources:cfg.nestedCode.map(n=>n.path),modelRuntime,
    updater:'manual',workerSha256:digest(join(app,workerPath)),archiveSha256:digest(archive),files:Object.fromEntries(tree.files)});
  console.log(kind,version,digest(archive));
}
if (!provisional) assertSourceUnchanged(identity.commit);
