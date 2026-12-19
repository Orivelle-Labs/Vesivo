import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { assembleRelease, olderVersion, releaseNames, releaseVersion, sourceCommit, verifyUpdaterSignature } from '../../tools/github/release.mjs';
import { githubIdentity } from '../../tools/github/signing.mjs';
import { ClientService } from '../../src/client/service.mjs';
import { validateRequest } from '../../src/client/schema.mjs';

const sample = JSON.parse(readFileSync(new URL('updater-wire.json', import.meta.url)));
function scratch(t) {
  mkdirSync('.local', {recursive:true});
  const dir = mkdtempSync(resolve('.local/workflow-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  return dir;
}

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

test('the release manifest can only describe the four verified macOS files',async t=>{
  const dir=scratch(t);
  const {version,body,signature,publicKey}=sample;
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
      url:'https://github.com/Orivelle-Labs/Vesivo/releases/download/v2.3.4/Vesivo-v2.3.4-macos-arm64.app.tar.gz'}}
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
  assert.doesNotMatch(build,/contents: write/);
  assert.match(publish,/if: github.event_name == 'push'/);
  assert.match(publish,/contents: write/);
  assert.doesNotMatch(publish,/secrets\.|environment: codesign/);
});
