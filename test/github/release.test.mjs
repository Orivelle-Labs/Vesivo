import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { assembleRelease, assertReleaseChannel, olderVersion, releaseDigest, releaseNames, releaseVersion, sourceCommit, transitionReceipt, verifiedTransition, verifyPublishedRelease, verifyUpdaterSignature } from '../../tools/github/release.mjs';
import { githubIdentity } from '../../tools/github/signing.mjs';
import { ClientService } from '../../src/client/service.mjs';
import { validateRequest } from '../../src/client/schema.mjs';

const sample = JSON.parse(readFileSync(new URL('updater-wire.json', import.meta.url)));
// Use a fresh in-memory test key for each rehearsal. Neither private material
// nor a trusted release configuration is loaded or persisted.
function issuer() {
  const {publicKey, privateKey}=generateKeyPairSync('ed25519');
  const id=randomBytes(8);
  const encode=data=>Buffer.from(data).toString('base64');
  const key=Buffer.concat([Buffer.from('Ed'),id,publicKey.export({format:'der',type:'spki'}).subarray(-32)]);
  const wireKey=encode('untrusted comment: Vesivo isolated test key\n'+encode(key)+'\n');
  return version=>{
    const body='isolated updater payload '+version;
    const comment='timestamp:1700000000\tversion:'+version;
    const signed=sign(null,createHash('blake2b512').update(body).digest(),privateKey);
    const packet=Buffer.concat([Buffer.from('ED'),id,signed]);
    const global=sign(null,Buffer.concat([signed,Buffer.from(comment)]),privateKey);
    const signature=encode(['untrusted comment: rehearsal only', encode(packet),
      'trusted comment: '+comment,encode(global),''].join('\n'));
    return {version,body,signature,publicKey:wireKey};
  };
}

function scratch(t) {
  mkdirSync('.local', {recursive:true});
  const dir = mkdtempSync(resolve('.local/workflow-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  return dir;
}

test('the sealed compatibility inventory accounts for every Rust contract extension', () => {
  const inventory = execFileSync(process.execPath, ['tools/transition/inventory.mjs'], {encoding:'utf8'});
  assert.equal(inventory, readFileSync('docs/testing/rust-baseline.md', 'utf8'));
});

test('only a unique, exact stable tag on main can be selected', t => {
  const cwd = scratch(t);
  const git = (...args) => execFileSync('git', [
    '-c','user.name=CI fixture','-c','user.email=fixture@example.invalid',
    '-c','commit.gpgsign=false','-c','tag.gpgsign=false',...args
  ], {cwd, encoding:'utf8'}).trim();
  git('init','-b','main');
  git('commit','--allow-empty','-m','first');
  const sha = git('rev-parse','HEAD');
  git('tag','v1.0.0');
  git('commit','--allow-empty','-m','second');
  git('update-ref','refs/remotes/origin/main','HEAD');
  assert.equal(sourceCommit('v1.0.0',cwd),sha);
  git('tag','v1.0.1',sha);
  assert.throws(()=>sourceCommit('v1.0.0',cwd),/unique/);
  git('commit','--allow-empty','-m','not merged');
  git('tag','v1.0.2');
  assert.throws(()=>sourceCommit('v1.0.2',cwd));
  for (const tag of ['1.0.0','v1.01.1','v1.0.0-rc.1','v1.0','v1.0.0/other']) assert.throws(()=>releaseVersion(tag));
  assert(olderVersion('v1.9.3','v1.10.0'));
  assert(!olderVersion('v1.0.0','v1.0.0'));
  assert(!olderVersion('v2.0.0','v1.0.0'));
});

test('existing updater wire fixture still requires the exact signed version',async t=>{
  const archive=join(scratch(t),releaseNames(sample.version).update);
  writeFileSync(archive,sample.body);
  await verifyUpdaterSignature(archive,sample.signature,sample.version,sample.publicKey);
  await assert.rejects(verifyUpdaterSignature(archive,sample.signature,'2.3.5',sample.publicKey),/version/);
  writeFileSync(archive,sample.body+'changed');
  await assert.rejects(verifyUpdaterSignature(archive,sample.signature,sample.version,sample.publicKey),/invalid/);
});

test('the release manifest can only describe the four verified macOS files',async t=>{
  const dir=scratch(t);
  const {version,body,signature,publicKey}=issuer()('1.1.0');
  const names=releaseNames(version);
  const write=(name,data)=>writeFileSync(join(dir,name),data);
  const assemble=()=>assembleRelease(dir,'v'+version,publicKey);
  write(names.macos,'dmg fixture');
  write(names.update,body);
  await assert.rejects(assemble,/Missing/);
  write(names.signature,signature);
  const proof=await assemble();
  assert.equal(proof.length,4);
  assert(proof.every(file=>file.bytes>0 && /^[0-9a-f]{64}$/.test(file.sha256)));
  assert.deepEqual(await assemble(),proof);
  assert.deepEqual(JSON.parse(readFileSync(join(dir,'latest.json'))),{
    version,platforms:{'darwin-aarch64':{signature,
      url:'https://github.com/Orivelle-Labs/Vesivo/releases/download/v1.1.0/Vesivo-v1.1.0-macos-arm64.app.tar.gz'}}
  });
  await assert.rejects(verifyUpdaterSignature(join(dir,names.update),signature,'2.3.5',publicKey),/version/);
  write('latest.json','{}');
  await assert.rejects(assemble,/Manifest/);
  write(names.update,body+'changed');
  await assert.rejects(assemble,/invalid/);
  write('unintended-file','test');
  await assert.rejects(assemble,/unexpected/);
});

test('signing inputs stay out of child environments and untrusted builds are rejected',()=>{
  const env = {GITHUB_ACTIONS:'true', RUNNER_ENVIRONMENT:'github-hosted', GITHUB_REPOSITORY:'Orivelle-Labs/Vesivo',
    GITHUB_REF:'refs/heads/main', GITHUB_EVENT_NAME:'workflow_dispatch',
    CODESIGN_CERTIFICATE_P12_BASE64:'dGVzdA==', CODESIGN_CERTIFICATE_PASSWORD:'test-only'};
  for (const changes of [{GITHUB_REPOSITORY:'example/Vesivo'}, {GITHUB_EVENT_NAME:'pull_request'},
                         {RUNNER_ENVIRONMENT:'self-hosted'},{GITHUB_REF:'refs/heads/develop'}]) {
    const copy = {...env,...changes};
    assert.throws(()=>githubIdentity(copy,'candidate'),/authorized/);
    assert(!Object.keys(copy).some(k=>k.startsWith('CODESIGN_')));
  }
  assert.equal(githubIdentity(env,'candidate').p12.toString(),'test');
  assert(!Object.keys(env).some(k=>k.startsWith('CODESIGN_')));
});

test('only native code may close admission when worker, agent and login are idle',async()=>{
  const request = {requestId:'test-update',method:'runtime.prepareUpdate',params:{}};
  assert.throws(()=>validateRequest(request,{internal:false}));
  validateRequest(request,{internal:true});
  const fresh = () => ({tasks:new Set(),controllers:new Map(),
    db:{prepare:()=>({get:()=>undefined})},inbox:{cancel(){this.cancelled=true;}}});
  const prepare=ctx=>ClientService.prototype.dispatch.call(ctx,request.method,{});
  for (const busy of [{sleeping:true},{connectionTask:true},{ephemeral:{}},{inbox:{running:true}},
      {tasks:new Set([1])},{agent:{active:true}},{agent:{pending:new Set([1])}},
      {db:{prepare:()=>({get:()=>({})})}}]) {
    const ctx = {...fresh(),...busy};
    await assert.rejects(prepare(ctx),e=>e.kind==='conflict');
    assert(!ctx.maintenance);
  }
  const ctx=fresh();
  assert.deepEqual(await prepare(ctx),{ready:true});
  assert(ctx.maintenance && ctx.inbox.cancelled);
  await assert.rejects(prepare(ctx),e=>e.kind==='conflict');
});

test('workflow signing, artifact and publication scopes remain distinct',()=>{
  const workflow = name => readFileSync('.github/workflows/'+name+'.yml','utf8');
  const ci=workflow('build'), signed=workflow('macos-self-signed'), release=workflow('release');
  for(const file of [ci,signed,release]) {
    assert.doesNotMatch(file,/windows|pull_request_target/i);
    assert.match(file,/fetch-depth: 0/);
    assert.match(file,/include-hidden-files: true/);
    for(const [,action] of file.matchAll(/uses: (actions\/\S+)/g)) assert.match(action,/@[0-9a-f]{40}$/);
  }
  assert.doesNotMatch(ci,/secrets\.|contents: write|environment: codesign/);
  assert.doesNotMatch(signed,/TAURI_SIGNING|contents: write/);
  assert.match(signed,/environment: codesign/);
  const [build,publish]=release.split('\n  publish:');
  assert.match(build,/environment: codesign/);
  assert.match(build,/updates::install::tests::release_archive/);
  const original = build.indexOf('bash tools/transition/verify-original.sh');
  const verify = build.indexOf('updates::install::tests::release_archive');
  const launch = build.indexOf('node tools/transition/signed-startup.mjs');
  assert(original > 0 && original < verify && verify < launch && launch < build.indexOf('uses: actions/upload-artifact@'));
  assert.match(build, /VESIVO_TEST_UPGRADE_PAIR: '1'/);
  assert.doesNotMatch(build.slice(original,launch),/\bif:/);
  const baseline = build.indexOf('node tools/github/release.mjs transition');
  assert(baseline>0 && baseline<build.indexOf('CODESIGN_CERTIFICATE_P12_BASE64'));
  for (const tag of ['v1.0.0','v1.1.0','$VESIVO_PREVIOUS_TAG','$VESIVO_RELEASE_TAG'])
    assert(build.slice(launch).includes('Vesivo-'+tag+'-macos-arm64.app.tar.gz'));
  assert.match(build,/VESIVO_PREVIOUS_TAG: \$\{\{ fromJSON\(needs.source.outputs.predecessor\).tag \}\}/);
  for(const job of [build,publish])
    assert.match(job,/VESIVO_PREDECESSOR: \$\{\{ needs.source.outputs.predecessor \}\}/);
  const originalChecks=readFileSync('tools/transition/verify-original.sh','utf8');
  // The rolling predecessor may embed files outside its Rust workspace.
  // In 1.2.4 the login page needs two SVGs from client/assets at compile time.
  assert.match(originalChecks,/^git archive "\$v5" \| tar -xf - -C "\$predecessor"$/m,
    'archive the complete pinned predecessor, including compiler inputs outside src-tauri');
  assert.match(originalChecks,/verify_pair "\$transition" "\$previous" "\$current" "\$VESIVO_RELEASE_TAG"/);
  assert.match(originalChecks,/verify_pair "\$predecessor" "\$stable" "\$current" "\$VESIVO_RELEASE_TAG"/);
  // Every archived workspace declares the same version. Its verifier cannot
  // share Cargo artifacts with the other installers or the current app.
  assert.match(originalChecks, /cargo test --offline --locked --target-dir "\$src\/\.local\/target"/);
  const checked = build.indexOf('node tools/github/release.mjs checked');
  assert(launch<checked && checked<build.indexOf('uses: actions/upload-artifact@'));
  assert.match(build,/digest: \$\{\{ steps\.checked\.outputs\.digest \}\}/);
  assert.match(build,/VESIVO_SIGNED_DIGEST: \$\{\{ steps\.archive\.outputs\.digest \}\}/);
  assert.match(build, /Verified signed bundle swap, interrupted activation, rollback and retry/);
  assert.doesNotMatch(build,/contents: write/);
  assert.match(publish,/if: github.event_name == 'push'/);
  assert.match(publish,/contents: write/);
  assert.match(publish,/VESIVO_RELEASE_DIGEST: \$\{\{ needs\.macos\.outputs\.digest \}\}/);
  assert.match(publish,/node tools\/github\/release\.mjs transition[\s\S]+GH_TOKEN:/);
  assert.doesNotMatch(publish,/secrets\.|environment: codesign/);
});

test('real worker closes admission for installation without persisting a pause',async t=>{
  const dataDir=scratch(t);
  const options={dataDir,cliPath:join(dataDir,'unused'),environment:{}};
  const client=new ClientService(options);
  try {
    const save = (requestId,params)=>client.handle({requestId,method:'preferences.save',params,expectedRevision:client.revision});
    assert((await save('disable',{appearance:'system',defaultMarker:false,automaticUpdates:false})).ok);
    assert((await save('appearance',{appearance:'dark',defaultMarker:true})).ok);
    const request={requestId:'prepare',method:'runtime.prepareUpdate',params:{}};
    const ready=await client.handle(request,{internal:true});
    assert(ready.ok && ready.data.ready);
    const blocked=await client.handle({requestId:'other',method:'runtime.pause',params:{paused:false},expectedRevision:ready.revision});
    assert.equal(blocked.error.kind,'conflict');
  } finally { await client.shutdown(); }
  const next=new ClientService(options);
  try {
    assert.equal(next.maintenance,false);
    assert.equal(next.preferences.automaticUpdates,false);
    assert.equal(next.preferences.appearance,'dark');
  }
  finally { await next.shutdown(); }
});

test('publication resumes only an identical draft and verifies remote hashes before making it latest',async t=>{
  const cwd=scratch(t);
  const assets=join(cwd,'assets');
  mkdirSync(assets);
  const issue=issuer(),sample=issue('1.2.1'), T=issue('1.1.0'), prior=issue('1.2.0');
  const files=releaseNames(sample.version);
  writeFileSync(join(assets,files.update),sample.body);
  writeFileSync(join(assets,files.signature),sample.signature);
  writeFileSync(join(assets,files.macos),'dmg fixture');
  const git=(...args)=>execFileSync('git',['-c','user.name=CI fixture','-c','user.email=test@example.invalid',
    '-c','commit.gpgsign=false','-c','tag.gpgsign=false',...args],{cwd,encoding:'utf8'}).trim();
  const tag='v'+sample.version;
  git('init','-b','main');
  git('commit','--allow-empty','-m','transition');
  git('tag','v1.1.0');
  const previousCommit=git('rev-parse','HEAD');
  git('commit','--allow-empty','-m','first v5');
  git('tag','v1.2.0');
  const priorCommit=git('rev-parse','HEAD');
  git('commit','--allow-empty','-m','stable');
  const commit=git('rev-parse','HEAD');
  git('tag',tag);
  git('update-ref','refs/remotes/origin/main','HEAD');
  // The test copy pins its own predecessor. Production has no override for
  // the checked-in receipt. No real signing inputs, network or GH CLI.
  const script=join(cwd,'release.mjs');
  copyFileSync('tools/github/release.mjs',script);
  const directory=join(cwd,'transition');
  mkdirSync(directory);
  const names=releaseNames(T.version);
  writeFileSync(join(directory,names.update),T.body);
  writeFileSync(join(directory,names.signature),T.signature);
  writeFileSync(join(directory,names.macos),'transition dmg fixture');
  await assembleRelease(directory,'v1.1.0',T.publicKey);
  const bridge={directory,commit:previousCommit,receipt:await transitionReceipt(directory,previousCommit,T.publicKey)};
  writeFileSync(join(cwd,'transition-receipt.json'),JSON.stringify(bridge.receipt));
  await assert.rejects(verifiedTransition(directory,T.publicKey),/frozen T/);
  const assembled=await assembleRelease(assets,tag,sample.publicKey,bridge);
  const transition={id:10,tag_name:'v1.1.0',draft:false,prerelease:false,
    assets:bridge.receipt.assets.map(a=>({state:'uploaded',name:a.name,size:a.bytes,digest:'sha256:'+a.sha256}))};
  writeFileSync(join(cwd,'previous.json'),JSON.stringify(transition));
  const v5=join(cwd,'v5');
  mkdirSync(v5);
  const priorNames=releaseNames(prior.version);
  writeFileSync(join(v5,priorNames.update),prior.body);
  writeFileSync(join(v5,priorNames.signature),prior.signature);
  writeFileSync(join(v5,priorNames.macos),'v5 dmg fixture');
  const priorAssets=await assembleRelease(v5,'v1.2.0',prior.publicKey,bridge);
  const predecessor={tag:'v1.2.0',sourceCommit:priorCommit,assets:priorAssets};
  writeFileSync(join(cwd,'first-v5-receipt.json'),JSON.stringify(predecessor));
  const stable={id:11,tag_name:'v1.2.0',draft:false,prerelease:false,
    assets:priorAssets.map(a=>({state:'uploaded',name:a.name,size:a.bytes,digest:'sha256:'+a.sha256}))};
  writeFileSync(join(cwd,'v5.json'),JSON.stringify(stable));
  writeFileSync(join(cwd,'curl'),`#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
const args=process.argv.slice(2);
if(process.env.GH_TOKEN || !args.includes('--fail') || !args.includes('--max-filesize'))process.exit(2);
const url=args.at(-1), base='https://github.com/Orivelle-Labs/Vesivo/releases/';
if (url===base+'latest/download/latest.json') {
  process.stdout.write(fs.existsSync('bad-global')?'{}':fs.readFileSync('transition/latest.json'));
} else if (url===base+'download/v1.2.1/release.json') {
  process.stdout.write(fs.readFileSync('assets/release.json'));
} else if (url.startsWith(base+'download/v1.2.0/') && args.includes('--output')) {
  fs.copyFileSync('v5/'+path.basename(url),args[args.indexOf('--output')+1]);
} else if (url.startsWith(base+'download/v1.1.0/') && args.includes('--output')) {
  fs.copyFileSync('transition/'+path.basename(url),args[args.indexOf('--output')+1]);
} else process.exit(3);
`,{mode:0o700});
  const cli=join(cwd,'gh');
  writeFileSync(cli,`#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
const args=process.argv.slice(2),route=args[1];
const state=JSON.parse(fs.readFileSync('draft.json'));
const transition=JSON.parse(fs.readFileSync('previous.json'));
const stable=JSON.parse(fs.readFileSync('v5.json'));
const respond=data=>console.log(JSON.stringify(data));
if (args[0]==='release' && route==='upload') {
  const b=fs.readFileSync(args[3]);
  state.assets.push({id:state.assets.length+1,state:'uploaded',name:path.basename(args[3]),size:b.length,
    digest:(process.env.CORRUPT==='1'?'invalid:':'sha256:')+crypto.createHash('sha256').update(b).digest('hex')});
} else if (route.endsWith('/commits/v1.1.0')) respond({sha:process.env.PREVIOUS_COMMIT});
else if (route.endsWith('/commits/v1.2.0')) respond({sha:process.env.V5_COMMIT});
else if (route.endsWith('/commits/v1.2.1')) respond({sha:process.env.VESIVO_RELEASE_COMMIT});
else if (route.includes('/commits/')) respond({sha:process.env.GITHUB_SHA});
else if (route.endsWith('/latest')) respond(state.draft ? (process.env.STALE ? transition : stable) : state);
else if (route.endsWith('/releases/tags/v1.1.0')) respond(transition);
else if (route.endsWith('/releases/tags/v1.2.0')) respond(stable);
else if (route.includes('/releases/tags/')) respond(state);
else if (route.includes('/releases/assets/')) {
  const asset=state.assets.find(a=>a.id===Number(route.split('/').at(-1)));
  if(!asset || !['latest.json','release.json'].includes(asset.name) || !args.includes('Accept: application/octet-stream'))process.exit(4);
  process.stdout.write(process.env.BAD_CHANNEL===asset.name?'{}':fs.readFileSync('assets/'+asset.name));
}
else if (route==='--paginate' && args.at(-1).includes('select(')) console.log('v1.1.0\\nv1.2.0\\nv1.2.1');
else if (route==='--paginate'||route.endsWith('/releases/1')) respond(state);
else if (args[2]==='PATCH' && args.includes('draft=false') && args.includes('make_latest=true')) state.draft=false;
else process.exit(3);
fs.writeFileSync('draft.json',JSON.stringify(state));
`,{mode:0o700});
  const bin=join(cwd,'bin');
  mkdirSync(bin);
  for(const [name,target] of [['node',process.execPath],['git','/usr/bin/git']]) symlinkSync(target,join(bin,name));
  const env={GITHUB_ACTIONS:'true',GITHUB_REPOSITORY:'Orivelle-Labs/Vesivo',GITHUB_SHA:commit,GITHUB_EVENT_NAME:'push',
    GITHUB_REF:'refs/tags/'+tag,VESIVO_RELEASE_COMMIT:commit,VESIVO_RELEASE_UPDATER_PUBLIC_KEY:sample.publicKey,
    GH_TOKEN:'fixture',PREVIOUS_COMMIT:previousCommit,V5_COMMIT:priorCommit,GITHUB_OUTPUT:join(cwd,'output'),
    HOME:cwd,TMPDIR:cwd,DEVELOPER_DIR:process.env.DEVELOPER_DIR,PATH:cwd+':'+bin};
  const execute=(command,ref=tag)=>execFileSync(process.execPath,[script,command,ref,assets],{
    cwd,env,encoding:'utf8',stdio:'pipe'
  });
  const publish=()=>execute('publish');
  const state=join(cwd,'draft.json');
  const save=assets=>writeFileSync(state,JSON.stringify({id:1,draft:true,prerelease:false,tag_name:tag,assets}));
  save([]);
  const source=ref=>{
    env.GITHUB_OUTPUT=join(cwd,'source');
    writeFileSync(env.GITHUB_OUTPUT,'');
    execute('source',ref);
    const result=JSON.parse(readFileSync(env.GITHUB_OUTPUT,'utf8').match(/^predecessor=(.+)$/m)[1]);
    env.GITHUB_OUTPUT=join(cwd,'output');
    return result;
  };
  assert.deepEqual(source(tag),predecessor);
  env.VESIVO_PREDECESSOR=JSON.stringify(predecessor);
  assert.throws(publish,/transition-release/);
  env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY=issuer()('1.2.1').publicKey;
  assert.throws(()=>execute('transition'),/configured updater key differs/);
  env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY=sample.publicKey;
  execute('transition');
  assert.throws(()=>execute('checked'),/Missing signing evidence/);
  env.VESIVO_SIGNED_DIGEST=releaseDigest(tag,commit,bridge.receipt,assembled,predecessor);
  const priorDmg=join(cwd,'.local/previous-release',priorNames.macos);
  writeFileSync(priorDmg,'changed');
  assert.throws(()=>execute('checked'),/assets differ/);
  writeFileSync(priorDmg,'v5 dmg fixture');
  execute('checked');
  assert.throws(publish,/macOS release evidence/);
  env.VESIVO_RELEASE_DIGEST=readFileSync(env.GITHUB_OUTPUT,'utf8').match(/^digest=([a-f0-9]{64})\n$/)[1];
  writeFileSync(join(assets,files.macos),'replacement');
  assert.throws(publish,/macOS release evidence/);
  writeFileSync(join(assets,files.macos),'dmg fixture');
  rmSync(join(assets,'latest.json'));
  assert.throws(publish,/Missing/);
  assert.throws(()=>readFileSync(join(assets,'latest.json')),/ENOENT/);
  copyFileSync(join(directory,'latest.json'),join(assets,'latest.json'));
  env.PREVIOUS_COMMIT=commit;
  assert.throws(publish,/original signed/);
  env.PREVIOUS_COMMIT=previousCommit;
  env.V5_COMMIT=commit;
  assert.throws(publish,/original signed v1\.2\.0/);
  env.V5_COMMIT=priorCommit;
  env.STALE='1';
  assert.throws(publish,/v1\.2\.0 release as Latest/);
  delete env.STALE;
  writeFileSync(join(cwd,'v5.json'),JSON.stringify({...stable,assets:stable.assets.slice(1)}));
  assert.throws(publish,/original signed v1\.2\.0/);
  writeFileSync(join(cwd,'v5.json'),JSON.stringify(stable));
  writeFileSync(join(cwd,'bad-global'),'');
  assert.throws(publish,/Public latest.json/);
  rmSync(join(cwd,'bad-global'));
  assert.deepEqual(JSON.parse(readFileSync(state)).assets,[]);
  save([{state:'uploaded',name:files.update,size:1,digest:'sha256:wrong'}]);
  assert.throws(publish,/Refusing to replace/);
  assert.equal(JSON.parse(readFileSync(state)).draft,true);
  save([]);
  env.CORRUPT='1';
  assert.throws(publish,/assets do not match/);
  assert.equal(JSON.parse(readFileSync(state)).draft,true);
  delete env.CORRUPT;
  for (const name of ['latest.json','release.json']) {
    save([]);
    env.BAD_CHANNEL=name;
    assert.throws(publish,/channel bytes differ/);
  }
  delete env.BAD_CHANNEL;
  save([]);
  const report=publish();
  assert.match(report,/Published verified release/);
  const receipt=JSON.parse(report.trim().split('\n').at(-1));
  assert.equal(receipt.tag,'v1.2.1');
  assert.equal(receipt.sourceCommit,commit);
  assert.equal(receipt.fingerprint,env.VESIVO_RELEASE_DIGEST);
  assert.deepEqual(receipt.transition,bridge.receipt);
  assert.deepEqual(receipt.predecessor,predecessor);
  assert.deepEqual(Buffer.from(receipt.transition.latestBase64,'base64'),readFileSync(join(assets,'latest.json')));
  const published=JSON.parse(readFileSync(state));
  assert.equal(published.draft,false);
  assert.equal(published.assets.length,5);
  assert.throws(publish,/published release/);
  assert.throws(()=>source(tag),/older than the target/);
  env.GITHUB_EVENT_NAME='workflow_dispatch';
  env.GITHUB_REF='refs/heads/main';
  assert.deepEqual(source(tag),predecessor);
  assert.throws(publish,/requires a verified stable tag push/);
  // The next release must use the newly published installer without editing the workflow.
  git('commit','--allow-empty','-m','next patch');
  git('tag','v1.2.2');
  git('update-ref','refs/remotes/origin/main','HEAD');
  env.GITHUB_EVENT_NAME='push';
  env.GITHUB_REF='refs/tags/v1.2.2';
  env.GITHUB_SHA=git('rev-parse','HEAD');
  assert.deepEqual(source('v1.2.2'),{tag,sourceCommit:commit,assets:assembled});
});

test('v5 rehearsal retains the exact T receipt on both channels and fails closed on drift',async t=>{
  const issue=issuer(), T=issue('1.1.0'), R=issue('1.2.0');
  const seed=sample=>{
    const directory=scratch(t);
    const names=releaseNames(sample.version);
    writeFileSync(join(directory,names.macos),'synthetic dmg '+sample.version);
    writeFileSync(join(directory,names.signature),sample.signature+'\n');
    writeFileSync(join(directory,names.update),sample.body);
    return directory;
  };
  const remote=(tag,assets,id)=>({id,tag_name:tag,draft:false,prerelease:false,assets:assets.map(asset=>({
    state:'uploaded',name:asset.name,size:asset.bytes,digest:'sha256:'+asset.sha256
  }))});
  const directory=seed(T);
  const commit='a'.repeat(40);
  const tag='v1.1.0';
  const {publicKey}=T;
  for(const target of ['v1.2.1','v1.2.2','v1.3.0','v2.0.0']) assertReleaseChannel(target);
  for(const target of ['v1.0.0','v1.1.0','v1.1.9','v1.2.0'])
    assert.throws(()=>assertReleaseChannel(target),/newer than the first v5/);
  for(const target of ['v1.2.1-rc1','v1.2.01','v1.2','1.2.1'])
    assert.throws(()=>assertReleaseChannel(target),/Expected a release tag/);
  await assert.rejects(transitionReceipt(directory,commit,publicKey),/Missing/);
  const tAssets=await assembleRelease(directory,tag,publicKey);
  const manifest=readFileSync(join(directory,'latest.json'));
  const transition=remote(tag,tAssets,10);
  const receipt=await verifyPublishedRelease({directory,tag,commit,publicKey},{
    commit,tagged:transition,latest:transition,globalManifest:manifest,taggedManifest:manifest
  });
  assert.deepEqual(receipt,await transitionReceipt(directory,commit,publicKey));
  assert.equal(receipt.assets.length,4);
  assert.equal(receipt.latestBase64,manifest.toString('base64'));
  const bridge={directory,receipt,commit};
  const second=seed(R);
  const assemble=proof=>assembleRelease(second,'v1.2.0',publicKey,proof);
  await assert.rejects(assemble(),/Missing verified T/);
  await assert.rejects(assemble({...bridge,commit:'f'.repeat(40)}),/frozen T/);
  await assert.rejects(assemble({...bridge,receipt:{...receipt,latestBase64:'e30='}}),/frozen T/);
  const assets=await assemble(bridge);
  const legacy=readFileSync(join(second,'latest.json'));
  const modern=readFileSync(join(second,'release.json'));
  assert.equal(assets.length,5);
  assert.deepEqual(assets.map(a=>a.name),[...Object.values(releaseNames('1.2.0')),'latest.json','release.json'].sort());
  assert.deepEqual(await assemble(bridge),assets);
  assert.deepEqual(legacy,manifest);
  assert.deepEqual(JSON.parse(modern),{
    version:'1.2.0',platforms:{'darwin-aarch64':{signature:R.signature,
      url:'https://github.com/Orivelle-Labs/Vesivo/releases/download/v1.2.0/Vesivo-v1.2.0-macos-arm64.app.tar.gz'}}
  });
  const request={directory:second,tag:'v1.2.0',commit:'b'.repeat(40),publicKey,bridge};
  const tagged=remote(request.tag,assets,11);
  const observed={commit:request.commit,tagged,latest:tagged,globalManifest:legacy,taggedManifest:modern,
    transition,transitionCommit:commit};
  const verify=changes=>verifyPublishedRelease(request,{...observed,...changes});
  assert.deepEqual(await verify({}),{tag:'v1.2.0',assets});
  for(const changes of [
    {commit}, {latest:transition}, {latest:{...tagged,draft:true}}, {tagged:{...tagged,prerelease:true}},
    {tagged:{...tagged,assets:[...tagged.assets,...tagged.assets]}},
    {globalManifest:modern}, {taggedManifest:legacy}, {transitionCommit:'c'.repeat(40)},
    {transition:{...transition,assets:transition.assets.slice(1)}},
    {transition:{...transition,assets:transition.assets.map(a=>({...a,digest:'sha256:bad'}))}}
  ]) await assert.rejects(verify(changes));
  writeFileSync(join(second,'latest.json'),modern);
  await assert.rejects(assemble(bridge),/Manifest differs/);
  assert.deepEqual(readFileSync(join(second,'latest.json')),modern);
  writeFileSync(join(second,'latest.json'),legacy);
  writeFileSync(join(directory,'latest.json'),Buffer.concat([manifest,Buffer.from('\n')]));
  await assert.rejects(assemble(bridge),/Manifest differs/);
  writeFileSync(join(directory,'latest.json'),manifest);
  const tFiles=releaseNames(T.version);
  writeFileSync(join(directory,tFiles.macos),'changed');
  await assert.rejects(assemble(bridge),/frozen T/);
  writeFileSync(join(directory,tFiles.macos),'synthetic dmg '+T.version);
  writeFileSync(join(directory,tFiles.update),'ad hoc engineering archive');
  await assert.rejects(assemble(bridge),/invalid/);
  writeFileSync(join(directory,tFiles.update),T.body);
  rmSync(join(directory,'latest.json'));
  await assert.rejects(assemble(bridge),/Missing/);
  assert.throws(()=>readFileSync(join(directory,'latest.json')),/ENOENT/);
});

test('an ad hoc engineering package cannot substitute for a sealed release',async t=>{
  const directory=scratch(t);
  const sample=issuer()('1.1.0');
  const names=releaseNames(sample.version);
  mkdirSync(join(directory,'Vesivo.app'));
  writeFileSync(join(directory,'Vesivo.app.tar.gz'),'engineering archive');
  const assemble=()=>assembleRelease(directory,'v1.1.0',sample.publicKey);
  await assert.rejects(assemble,/Missing or unexpected/);
  const renamed=scratch(t);
  writeFileSync(join(renamed,names.update),'engineering archive');
  writeFileSync(join(renamed,names.signature),sample.signature);
  writeFileSync(join(renamed,names.macos),'engineering dmg');
  await assert.rejects(assembleRelease(renamed,'v1.1.0',sample.publicKey),/invalid/);
  await assert.rejects(assembleRelease(renamed,'v1.1.0',issuer()('1.1.0').publicKey),/configured key/);
});
