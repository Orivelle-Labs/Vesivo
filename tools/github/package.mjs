import {prepareWorker,installWorker,sealWorkerManifest} from '../phase4/rust-worker.mjs';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync, mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { resolveVersion, stageBuild } from '../version.mjs';
import { ROOT, hash, inspectApp, readJSON } from '../phase4/integrity.mjs';
import { inspectEngineeringApp } from '../phase4/engineering-bundle.mjs';
import { assertSourceUnchanged, releaseBuildEnvironment } from '../phase4/release.mjs';
import { writeNotices } from '../phase4/notices.mjs';
import { assembleRelease, assertReleaseChannel, releaseDigest, releaseNames, validatePredecessor, verifiedTransition } from './release.mjs';
import { checkModelRuntime } from '../transition/model-runtime.mjs';

const [mode, run] = process.argv.slice(2);
const privateKey = process.env.TAURI_SIGNING_PRIVATE_KEY;
const password = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
delete process.env.TAURI_SIGNING_PRIVATE_KEY;
delete process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
const env = {...releaseBuildEnvironment(), COPYFILE_DISABLE:'1',
  TMPDIR:join(ROOT,'.local/tmp'), CLANG_MODULE_CACHE_PATH:join(ROOT,'.local/clang-module-cache')};
const id = resolveVersion();
const must = (ok, msg) => { if (!ok) throw Error(msg); };
const execute = (bin,args,opts={}) => {
  const result = spawnSync(bin,args,{env,cwd:ROOT,timeout:3600000,stdio:'inherit',...opts});
  must(result.status===0,'Packaging step failed');
};
const digest = path => hash(readFileSync(path));
const verifyNativeModel = (stage, app) => checkModelRuntime(
  readFileSync(join(env.CARGO_TARGET_DIR,'release/vesivo.d'),'utf8'), stage,
  readFileSync(join(app,'Contents/MacOS/vesivo')));
const publicKey = process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY;
must(process.arch==='arm64' && process.platform==='darwin','Expected native Apple Silicon Mac');
assertSourceUnchanged(id.commit);
mkdirSync(env.TMPDIR,{recursive:true,mode:0o700});

if (mode==='candidate') {
  const out = join(ROOT,'.local/candidate');
  mkdirSync(out,{mode:0o700});
  const stage = stageBuild(ROOT,out,{...id,sourceCommit:id.commit});
  const configPath=join(stage,'config/release.json');
  writeFileSync(configPath,JSON.stringify({...readJSON(configPath),distribution:'engineering-only'},null,2)+'\n');
  const helper=prepareWorker(stage,env,execute);
  const trustedManifest=sealWorkerManifest(stage,helper,id.commit);
  execute(process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'build',
    '--config',join(ROOT,'config/release-build.json'),'--bundles','app','--no-sign','--ci','--','--locked','--offline'],{cwd:stage});
  const app = join(ROOT,'.local/target/release/bundle/macos/Vesivo.app');
  installWorker(app,helper,env);
  const {sha256:noticesSha256}=writeNotices(join(app,'Contents/Resources/THIRD-PARTY-NOTICES.txt'));
  copyFileSync(join(ROOT,'docs/phase4/user/guide.md'),join(app,'Contents/Resources/Vesivo-Guide.md'));
  const proof = inspectEngineeringApp(app,{trustedManifest,noticesSha256});
  must(proof.ok,'Engineering package failed verification: '+proof.errors.join(', '));
  const modelRuntime=verifyNativeModel(stage,app);
  const zip = join(out,'Vesivo-macos-arm64-candidate.zip');
  execute('/usr/bin/ditto',['-c','-k','--keepParent',app,zip]);
  const unpacked = join(out,'unpacked');
  execute('/usr/bin/ditto',['-x','-k',zip,unpacked]);
  const inside = inspectEngineeringApp(join(unpacked,'Vesivo.app'),{trustedManifest,noticesSha256});
  must(inside.ok && JSON.stringify(inside.files)===JSON.stringify(proof.files),'ZIP payload differs');
  writeFileSync(join(out,'candidate-manifest.json'), JSON.stringify({...proof,modelRuntime,sha256:digest(zip)},null,2)+'\n');
} else if (mode==='release') {
  must(id.tag && id.tag===process.env.VESIVO_RELEASE_TAG && /^[a-z0-9-]+$/.test(run??''),'Release tag or run mismatch');
  assertReleaseChannel(id.tag);
  must(privateKey && password,'Missing updater signing inputs');
  const predecessor=validatePredecessor(id.tag,JSON.parse(process.env.VESIVO_PREDECESSOR));
  const bridge=await verifiedTransition(join(ROOT,'.local/transition-release'),publicKey);
  const dir=join(ROOT,'.local/phase4-self-signed',run);
  const receipt=readJSON(join(dir,'artifact.json'));
  must(receipt.sourceCommit===id.commit && receipt.version===id.version && receipt.buildNumber===id.buildNumber &&
    receipt.status==='self_signed_sealed_acceptance_pending' && receipt.updateMode==='github' &&
    receipt.keychain.cleanupVerified && receipt.verificationAfterCleanup.actual &&
    receipt.containerVerified?.actual && receipt.dmgSignature?.ok &&
    receipt.signedRuntime?.rustWorkerAndSQLite && receipt.signedRuntime.nodeBundled===false &&
    receipt.signedRuntime.nodeExecution===false && receipt.containerVerified.appFilesSha256===hash(JSON.stringify(receipt.appFiles)) &&
    receipt.signedRuntime.cliFixedVersion && receipt.signedRuntime.workerSha256 &&
    receipt.app.path==='Vesivo.app' && receipt.dmg.path==='Vesivo-'+id.version+'-build'+id.buildNumber+'-arm64-self-signed.dmg',
    'Expected a sealed, verified release with an embedded update channel');
  const manifest = readFileSync(join(dir,'build-manifest.json'),'utf8');
  const resource=JSON.parse(manifest);
  must(hash(manifest)===receipt.manifestSha256 && resource.schemaVersion===5 &&
    resource.release.workerSha256===receipt.signedRuntime.workerSha256,
    'Missing the sealed v5 manifest');
  const options = {trustedManifest:manifest,expectedSourceCommit:id.commit,supplementHashes:receipt.supplementHashes};
  const out=join(ROOT,'.local/github-release');
  mkdirSync(out,{mode:0o700});
  const names=releaseNames(id.version);
  const dmg=join(out,names.macos);
  copyFileSync(join(dir,receipt.dmg.path),dmg);
  must(digest(dmg)===receipt.dmg.sha256,'DMG changed');
  const archive=join(out,names.update);
  execute('/usr/bin/tar',['-czf',archive,'-C',dir,'Vesivo.app']);
  const unpacked=mkdtempSync(join(env.TMPDIR,'app-check-'));
  try {
    execute('/usr/bin/tar',['-xzf',archive,'-C',unpacked]);
    const app=join(unpacked,'Vesivo.app');
    const proof=inspectApp(app,options);
    must(proof.ok,'Update archive failed verification: '+proof.errors.join(', '));
    verifyNativeModel(join(dir,'source'),app);
    must(JSON.stringify(proof.files)===JSON.stringify(receipt.appFiles),'Update archive differs from signed DMG application');
    must(readFileSync(join(app,'Contents/MacOS/vesivo')).includes(Buffer.from(publicKey)),'Update public key missing from binary');
  } finally {rmSync(unpacked,{recursive:true,force:true});}
  execute(process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'signer','sign','--app-version',id.version,archive],{
    env:{...env,TAURI_SIGNING_PRIVATE_KEY:privateKey,TAURI_SIGNING_PRIVATE_KEY_PASSWORD:password},stdio:'ignore',timeout:90000});
  const assets=await assembleRelease(out,id.tag,publicKey,bridge);
  if (process.env.GITHUB_ACTIONS==='true') {
    const digest=releaseDigest(id.tag,id.commit,bridge.receipt,assets,predecessor);
    writeFileSync(process.env.GITHUB_OUTPUT,'digest='+digest+'\n',{flag:'a'});
  }
  console.log(JSON.stringify(assets));
} else throw Error('Use candidate or release');
assertSourceUnchanged(id.commit);
