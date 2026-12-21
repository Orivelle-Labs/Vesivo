import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, copyFileSync, writeFileSync, readFileSync, chmodSync, rmSync, symlinkSync, unlinkSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { ROOT, hash, readJSON, createManifest, inspectResources, validateManifest, validateSignatureDetails, releaseConfig, pinnedSelfSignedCertificate } from '../../../tools/phase4/integrity.mjs';
import { parseArgs, validateSigningReferences, validateNotaryReceipt, releasePlan, assertSourceUnchanged, assertFileDigest, assertAppStapleTransition, releaseBuildEnvironment } from '../../../tools/phase4/release.mjs';

function fixture(t,{selfSigned=false}={}) {
  mkdirSync(join(ROOT,'.local/phase4-test'),{recursive:true,mode:0o700});
  const dir=mkdtempSync(join(ROOT,'.local/phase4-test/release-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const put=(path,bytes,executable=false)=>{mkdirSync(dirname(join(dir,path)),{recursive:true});writeFileSync(join(dir,path),bytes);chmodSync(join(dir,path),executable?0o755:0o644);};
  for(const path of readJSON(join(ROOT,'config/phase3-assets.json')).reviewedSources){mkdirSync(dirname(join(dir,'worker',path)),{recursive:true});copyFileSync(join(ROOT,path),join(dir,'worker',path));chmodSync(join(dir,'worker',path),0o644);}
  for(const name of ['cli-lock.json','runtime-lock.json','phase3-assets.json'])put('worker/config/'+name,readFileSync(join(ROOT,'config',name)));
  put('worker/package.json',JSON.stringify({private:true,type:'module',engines:{node:'24.18.0'}})+'\n');
  for(const name of ['node-LICENSE','lark-cli-LICENSE','lucide-LICENSE'])put('licenses/'+name,'Synthetic license fixture\n');
  for(const path of ['runtime/node','cli/lark-cli']){const bytes=Buffer.alloc(40,0x72);bytes.writeUInt32LE(0xfeedfacf);bytes.writeUInt32LE(0x0100000c,4);put(path,bytes,true);}
  const c=releaseConfig(), release={protocolVersion:selfSigned?2:1,bundleIdentifier:c.bundleIdentifier,version:c.version,buildNumber:c.buildNumber,sourceCommit:'a'.repeat(40),...(selfSigned?{signer:pinnedSelfSignedCertificate()}:{teamIdentifier:'ABCDEFGHIJ',signingIdentitySha1:'b'.repeat(40)}),upstreamBinaries:{'runtime/node':readJSON(join(ROOT,'config/runtime-lock.json')).binary.sha256,'cli/lark-cli':readJSON(join(ROOT,'config/cli-lock.json')).binary.sha256}};
  // Keep the v3/v4 positive and negative tests with their own release policy.
  // The current v5 checkout must reject these same files, even with a valid pin.
  const root=mkdtempSync(join(ROOT,'.local/phase4-test/legacy-source-'));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  for (const path of ['config/phase3-assets.json','config/cli-lock.json','config/runtime-lock.json',
      ...readJSON(join(ROOT,'config/phase3-assets.json')).reviewedSources]) {
    mkdirSync(dirname(join(root,path)),{recursive:true});copyFileSync(join(ROOT,path),join(root,path));
  }
  writeFileSync(join(root,'config/release.json'),JSON.stringify({...c,resourceProtocolVersion:selfSigned?4:3}));
  const trusted=createManifest(dir,release,root);put('manifest.json',trusted);
  assert.ok(validateManifest(JSON.parse(trusted)).length);
  return {dir,trusted,release,put,root,inspect:()=>inspectResources(dir,{trustedManifest:trusted,root})};
}
test('signed-resource protocol keeps upstream provenance distinct from changed final executable bytes',t=>{
  const f=fixture(t),m=JSON.parse(f.trusted);assert.notEqual(m.files.find(x=>x.path==='runtime/node').sha256,f.release.upstreamBinaries['runtime/node']);
  const r=f.inspect();assert.equal(r.ok,true,JSON.stringify(r.errors));assert.equal(r.launched,false);assert.equal(r.evidenceType,'static');assert.equal(r.resourceCount,32);
  const sources=readJSON(join(ROOT,'config/phase3-assets.json')).reviewedSources;
  for(const name of ['client/inbox','agent/commitments','agent/learning','agent/reply','agent/focus'])assert.ok(sources.includes('src/'+name+'.mjs'));
  m.release.upstreamBinaries['runtime/node']=m.files.find(x=>x.path==='runtime/node').sha256;assert.match(validateManifest(m,f.root).join('|'),/Upstream source lock changed/);
});
test('disk manifest cannot authorize tampered code even when its local digest is updated',t=>{
  const f=fixture(t),m=JSON.parse(f.trusted);f.put('worker/src/client/worker.mjs','unreviewed replacement');m.files.find(x=>x.path==='worker/src/client/worker.mjs').sha256=hash('unreviewed replacement');f.put('manifest.json',JSON.stringify(m));
  assert.equal(f.inspect().ok,false);assert.match(f.inspect().errors.join('|'),/Disk manifest differs|Resource digest|Worker source differs/);assert.equal(inspectResources(f.dir).ok,false);
});
test('extra empty directory and extra file are both refused',t=>{
  const f=fixture(t);mkdirSync(join(f.dir,'unreviewed-empty'));assert.equal(f.inspect().ok,false);rmSync(join(f.dir,'unreviewed-empty'),{recursive:true});f.put('licenses/unreviewed','extra');assert.equal(f.inspect().ok,false);
});
test('symlink resources and executable privilege changes are refused',t=>{
  const f=fixture(t);chmodSync(join(f.dir,'worker/package.json'),0o755);assert.equal(f.inspect().ok,false);chmodSync(join(f.dir,'worker/package.json'),0o644);
  unlinkSync(join(f.dir,'worker/package.json'));symlinkSync(join(ROOT,'package.json'),join(f.dir,'worker/package.json'));assert.equal(f.inspect().ok,false);
});
test('unsafe paths, duplicate entries, unknown fields and missing reviewed code are refused',t=>{
  const f=fixture(t),original=JSON.parse(f.trusted);
  for(const mutate of [m=>m.files[0].path='../escape',m=>m.files.push(m.files[0]),m=>m.release.ignoreHash=true,m=>m.files.pop(),m=>m.files[0].optional=true,m=>m.release.version='0.3.0']){const m=structuredClone(original);mutate(m);assert.ok(validateManifest(m,f.root).length);}
});
test('Developer ID, exact subject, Hardened Runtime and secure timestamp are independent requirements',()=>{
  const good='Identifier=app.vesivo.client\nAuthority=Developer ID Application: Test (ABCDEFGHIJ)\nTeamIdentifier=ABCDEFGHIJ\nCodeDirectory v=20500 flags=0x10000(runtime) hashes=1\nTimestamp=Nov 24, 2026 at 1:00:00 PM\n';
  const options={identifier:'app.vesivo.client',teamIdentifier:'ABCDEFGHIJ'};assert.deepEqual(validateSignatureDetails(good,options),[]);
  for(const bad of [good.replace('Developer ID Application','Apple Development'),good.replaceAll('ABCDEFGHIJ','WRONGTEAM1'),good.replace('0x10000(runtime)','0x0(none)'),good.replace(/Timestamp=.*\n/,''),good+'Signature=adhoc\n'])assert.ok(validateSignatureDetails(bad,options).length);
});
test('notary Accepted must bind exact submission and archive, with no ignored warnings',()=>{
  const submission={id:'11111111-1111-1111-1111-111111111111',sha256:'a'.repeat(64)},info={id:submission.id,status:'Accepted'},log={jobId:submission.id,status:'Accepted',sha256:submission.sha256,issues:null};
  assert.doesNotThrow(()=>validateNotaryReceipt(info,log,submission));assert.doesNotThrow(()=>validateNotaryReceipt(info,{...log,issues:[]},submission));
  for(const bad of [{...log,status:'Invalid'},{...log,jobId:'wrong'},{...log,sha256:'b'.repeat(64)},{...log,issues:[{severity:'warning'}]},{...log,issues:undefined}])assert.throws(()=>validateNotaryReceipt(info,bad,submission));
  assert.throws(()=>validateNotaryReceipt({...info,status:'In Progress'},log,submission));
});
test('release tooling has explicit safe-reference options and does not mistake a plan for distribution',()=>{
  assert.throws(()=>parseArgs(['build','--password','secret']));assert.throws(()=>parseArgs(['build','--run','a','--run','b']));assert.throws(()=>validateSigningReferences({'identity-sha1':'-',team:'ABCDEFGHIJ'}));
  assert.doesNotThrow(()=>validateSigningReferences({'identity-sha1':'a'.repeat(40),team:'ABCDEFGHIJ','notary-profile':'prepared-profile'}));
  const plan=releasePlan();assert.equal(plan.status,'prepared_only');assert.equal(plan.updateMode,'manual');assert.ok(plan.notProvenByScripts.includes('Actual sleep/wake'));assert.ok(plan.effects.seal.includes('no Applications'));
});
test('the complete source tree rejects build-input drift and untracked additions',t=>{
  mkdirSync(join(ROOT,'.local/phase4-test'),{recursive:true,mode:0o700});const dir=mkdtempSync(join(ROOT,'.local/phase4-test/source-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const files=['vite.config.ts','index.html','menubar.html','tsconfig.json','tools/phase2/prepare-assets.mjs','tools/phase3/prepare-assets.mjs','tools/phase3/locked-archive.mjs','tools/phase4/rust-worker.mjs'];
  for(const path of files){mkdirSync(dirname(join(dir,path)),{recursive:true});writeFileSync(join(dir,path),'reviewed input\n');}
  const git=args=>execFileSync('git',args,{cwd:dir,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  git(['init','--initial-branch=feature/release-fixture']);git(['add','.']);git(['-c','user.name=Release fixture','-c','user.email=release-fixture@example.invalid','commit','-m','Synthetic reviewed inputs']);
  const commit=git(['rev-parse','HEAD']).trim();assert.doesNotThrow(()=>assertSourceUnchanged(commit,dir));
  for(const path of files){writeFileSync(join(dir,path),'unreviewed input\n');assert.throws(()=>assertSourceUnchanged(commit,dir),/source tree changed/);writeFileSync(join(dir,path),'reviewed input\n');}
  writeFileSync(join(dir,'extra-build-input'),'unreviewed');assert.throws(()=>assertSourceUnchanged(commit,dir),/source tree changed/);
});
test('app stapling permits only one exact non-executable ticket and freezes all signed bytes',()=>{
  const before=[{path:'Contents/Info.plist',sha256:'a'.repeat(64),executable:false},{path:'Contents/MacOS/vesivo',sha256:'b'.repeat(64),executable:true}],ticket={path:'Contents/CodeResources',sha256:'c'.repeat(64),executable:false};
  assert.equal(assertAppStapleTransition(before,[...before,ticket]),ticket.sha256);
  for(const after of [[...before],[...before,{...ticket,executable:true}],[...before,{...ticket,path:'Contents/other-ticket'}],[...before,ticket,{path:'Contents/extra',sha256:'d'.repeat(64),executable:false}],[{...before[0],sha256:'e'.repeat(64)},before[1],ticket]])assert.throws(()=>assertAppStapleTransition(before,after));
});
test('a frozen post-staple container refuses later changes or symlink replacement',t=>{
  mkdirSync(join(ROOT,'.local/phase4-test'),{recursive:true,mode:0o700});const dir=mkdtempSync(join(ROOT,'.local/phase4-test/frozen-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const path=join(dir,'synthetic-container.dmg'),bytes='synthetic final container; no Apple validation is claimed';writeFileSync(path,bytes);const expected=hash(bytes);assert.doesNotThrow(()=>assertFileDigest(path,expected));writeFileSync(path,bytes+'modified');assert.throws(()=>assertFileDigest(path,expected));
  const original=join(dir,'retained-original');writeFileSync(original,bytes);unlinkSync(path);symlinkSync(original,path);assert.throws(()=>assertFileDigest(path,expected));
});
test('release builds remap paths containing spaces as one compiler argument and reject inherited flags',()=>{
  const env=releaseBuildEnvironment('/project with spaces/Vesivo',{});assert.equal(env.CARGO_ENCODED_RUSTFLAGS,'--remap-path-prefix=/project with spaces/Vesivo=.');assert.ok(!env.RUSTFLAGS);
  assert.equal(releaseBuildEnvironment('/project with spaces/Vesivo/',{}).CARGO_ENCODED_RUSTFLAGS,env.CARGO_ENCODED_RUSTFLAGS);
  assert.throws(()=>releaseBuildEnvironment('/project',{RUSTFLAGS:'--cfg unreviewed'}),/compiler flags/);assert.throws(()=>releaseBuildEnvironment('/project',{CARGO_ENCODED_RUSTFLAGS:'unreviewed'}),/compiler flags/);
});
test('release configuration removes development startup fields while preserving the approved base configuration',()=>{
  const overlay=readJSON(join(ROOT,'config/release-build.json')),base=readJSON(join(ROOT,'src-tauri/tauri.conf.json'));
  assert.deepEqual(overlay,{build:{devUrl:null,beforeDevCommand:null}});assert.equal(base.build.devUrl,'http://localhost:1428');assert.equal(base.identifier,'app.vesivo.client');assert.equal(base.bundle.macOS.minimumSystemVersion,'15.0');
});
test('inherited Cargo paths and network flags cannot replace project-owned offline build settings',()=>{
  const env=releaseBuildEnvironment('/project with spaces/Vesivo',{CARGO_HOME:'/outside/cache',CARGO_TARGET_DIR:'/outside/target',CARGO_NET_OFFLINE:'false',PATH:'/existing/tools'});
  assert.equal(env.CARGO_HOME,'/project with spaces/Vesivo/.local/cargo-home');assert.equal(env.CARGO_TARGET_DIR,'/project with spaces/Vesivo/.local/target');assert.equal(env.CARGO_NET_OFFLINE,'true');assert.equal(env.PATH,'/existing/tools');
});
test('self-signed resource protocol binds the real source certificate without an invented Apple Team',t=>{
 const f=fixture(t,{selfSigned:true}),m=JSON.parse(f.trusted);assert.equal(m.schemaVersion,4);assert.equal(m.release.protocolVersion,2);assert.equal(f.inspect().ok,true);assert.equal(m.release.teamIdentifier,undefined);
 for(const mutate of [m=>m.release.signer.certificateSha256='f'.repeat(64),m=>m.release.signer.subject='Other Publisher',m=>m.release.teamIdentifier='ABCDEFGHIJ',m=>m.schemaVersion=3,m=>m.release.protocolVersion=1,m=>m.release.signer.kind='adhoc',m=>delete m.release.signer]){const copy=structuredClone(m);mutate(copy);assert.ok(validateManifest(copy,f.root).length);}
});
test('self-signed resources preserve tamper, extra-directory, disk-manifest and source-lock refusal',t=>{
 const f=fixture(t,{selfSigned:true});mkdirSync(join(f.dir,'worker/extra-empty'));assert.equal(f.inspect().ok,false);rmSync(join(f.dir,'worker/extra-empty'),{recursive:true});const m=JSON.parse(f.trusted);m.release.upstreamBinaries['runtime/node']='0'.repeat(64);f.put('manifest.json',JSON.stringify(m));assert.equal(f.inspect().ok,false);f.put('manifest.json',f.trusted);f.put('cli/lark-cli','changed final code',true);assert.equal(f.inspect().ok,false);
});
