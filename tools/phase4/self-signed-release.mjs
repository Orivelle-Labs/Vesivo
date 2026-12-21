import {prepareWorker,installWorker,sealWorkerManifest} from './rust-worker.mjs';
import { createDmg, stageDmgVolume, verifyDmgVolume } from './dmg.mjs';
import { githubIdentity } from '../github/signing.mjs';
import { assertReleaseChannel, updaterPublicKey, validatePredecessor, verifiedPredecessor, verifiedTransition } from '../github/release.mjs';
import { resolveVersion, versionedMetadata, stageBuild } from '../version.mjs';
/** Owner-selected self-signed distribution. No Apple submission or system trust changes. */
import {mkdirSync,existsSync,readFileSync,writeFileSync,renameSync,cpSync} from 'node:fs';
import {join,resolve,relative} from 'node:path';import {pathToFileURL} from 'node:url';import {spawnSync} from 'node:child_process';import {randomUUID} from 'node:crypto';
import {ROOT,hash,readJSON,releaseConfig,pinnedSelfSignedCertificate,readPlist,assertRustResources,inspectApp,verifySignature} from './integrity.mjs';
import {releaseBuildEnvironment,assertSourceUnchanged,assertFileDigest,assertReleaseCommand} from './release.mjs';
import {withSigningKeychain,privateProjectPath} from './self-signed-keychain.mjs';
const must=(x,msg)=>{if(!x)throw Error(msg);};
const json=(path,value)=>{const pending=path+'.pending-'+randomUUID();writeFileSync(pending,JSON.stringify(value,null,2)+'\n',{mode:0o600,flag:'wx'});renameSync(pending,path);};
const git=args=>{const r=spawnSync('git',args,{cwd:ROOT,encoding:'utf8'});must(r.status===0,'Git metadata unavailable');return r.stdout.trim();};
export function selfSignedPlan(){const c=releaseConfig(),s=pinnedSelfSignedCertificate();return{schemaVersion:1,scopeId:'phase4-self-signed-20261125',status:'prepared_only',resourceProtocolVersion:c.resourceProtocolVersion,nestedCode:c.nestedCode,version:c.version,buildNumber:c.buildNumber,signing:s,notarization:{required:false,performed:false},minimumSystemVersionDeclaration:'15.0',macos15ActuallyTested:false,projectOutput:'.local/phase4-self-signed/<run>/',identityStorage:'Owner-selected ~/Downloads/Vesivo-Signing-<name>; only public pins are kept in Git',keychainEffect:'Unique project keychain may be temporarily registered in the user search list; only that chain is deleted afterwards. Default keychain and trust settings are not changed.',commands:['probe --run <new-run> --identity <absolute-Downloads/Vesivo-Signing-directory> --allow-temporary-keychain yes','candidate --run <new-run> --identity <absolute-Downloads/Vesivo-Signing-directory> --allow-temporary-keychain yes'],realModelCalls:0,applicationsInstalled:false,publiclyReleased:false};}
function parse(args){const o={command:args[0]??'plan'};for(let i=1;i<args.length;i+=2){must(/^--[a-z-]+$/.test(args[i])&&args[i+1]!==undefined&&!args[i+1].startsWith('--')&&!Object.hasOwn(o,args[i].slice(2)),'Expected unique --name value options');o[args[i].slice(2)]=args[i+1];}must(Object.keys(o).every(k=>['command','run','identity','allow-temporary-keychain'].includes(k)),'Unsupported signing option; no secrets are command arguments');return o;}
export function selfSignedArguments(signing,keychain,identifier,path,{entitlements,runtime=true}={}){
 must(signing.kind==='self-signed'&&/^[a-f0-9]{40}$/.test(signing.certificateSha1)&&/^[a-zA-Z0-9._-]+$/.test(identifier),'Invalid self-signed signing references');
 return ['--force','--sign',signing.certificateSha1,'--keychain',keychain,'--timestamp=none',...(runtime?['--options','runtime']:[]),'--identifier',identifier,'--requirements',`=designated => identifier "${identifier}" and certificate leaf = H"${signing.certificateSha1}"`,...(entitlements?['--entitlements',entitlements]:[]),path];
}
// Only report known codesign diagnostics. Never print the process environment,
// raw command output, or a signing keychain path in a public job log.
export function signingFailureReason(result) {
 const stderr=result.stderr??'';
 const known=[
   'no identity found','ambiguous','The specified item could not be found in the keychain',
   'unable to build chain to self-signed root','User interaction is not allowed',
   'errSecInternalComponent','errSecAuthFailed','errSecInteractionNotAllowed',
   'CSSMERR_TP_NOT_TRUSTED','CSSMERR_TP_CERT_EXPIRED','CSSMERR_TP_CERT_NOT_VALID_YET',
   'resource fork','invalid or unsupported format','invalid entitlements','invalid signature',
   'code object is not signed at all','Operation not permitted','Permission denied',
 ];
 const matches=known.filter(message=>stderr.toLowerCase().includes(message.toLowerCase()));
 return matches.join(', ')||`codesign exit ${result.status??'unavailable'}`;
}
function preflight(){
 const c=releaseConfig(),metadata=versionedMetadata(ROOT,c);
 const t=JSON.parse(metadata['src-tauri/tauri.conf.json']),pkg=JSON.parse(metadata['package.json']),lock=JSON.parse(metadata['package-lock.json']);
 must(process.platform==='darwin'&&process.arch==='arm64'&&process.version==='v24.18.0','Pinned Apple Silicon/macOS Node required');
 must(c.distribution==='self-signed-dmg'&&c.resourceProtocolVersion===5&&c.signing?.notarizationRequired===false&&t.version===c.version&&t.bundle.macOS.bundleVersion===c.buildNumber&&t.identifier===c.bundleIdentifier&&t.bundle.macOS.minimumSystemVersion==='15.0'&&pkg.version===c.version&&lock.version===c.version&&lock.packages[''].version===c.version,'Self-signed release metadata mismatch');
 assertRustResources(c);
 const {tag}=resolveVersion();
 if(tag)assertReleaseChannel(tag);
 pinnedSelfSignedCertificate();releaseBuildEnvironment();
 // Check the actual interpreter/library-loader/argv combination before any
 // signing identity is imported. Node is used by the build tools only.
 const buildTool=spawnSync(process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'build','--help'],{cwd:ROOT,env:releaseBuildEnvironment(),encoding:'utf8',timeout:20000,maxBuffer:1024*1024});
 must(buildTool.status===0,'Build Node cannot load or invoke Tauri; use the original locked project build Node at a stable path ending /bin/node');
 must(hash(readFileSync(join(ROOT,'.local/assets/lark-cli.tar.gz')))===readJSON(join(ROOT,'config/cli-lock.json')).artifact.sha256,'Pinned upstream archive missing or changed');
 return c;
}
export function createSigningRun(name,root=ROOT) {
 must(/^[a-z0-9][a-z0-9-]{0,63}$/.test(name??''),'A new project run name is required');
 const parent=privateProjectPath(join(root,'.local/phase4-self-signed'),root,{mustExist:false});mkdirSync(parent,{recursive:true,mode:0o700});privateProjectPath(parent,root);
 const dir=privateProjectPath(join(parent,name),root,{mustExist:false});must(!existsSync(dir),'Run already exists; retain it and use a new run name');mkdirSync(dir,{mode:0o700});privateProjectPath(dir,root);
 return dir;
}
export async function main(args=process.argv.slice(2)) {
 const o=parse(args);
 const github=githubIdentity(process.env,o.command);
 const updater=process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY;
 if (updater || process.env.VESIVO_RELEASE_TAG) {
   must((github || (o.identity && !process.env.GITHUB_ACTIONS)) && o.command==='candidate' && process.env.VESIVO_RELEASE_TAG && resolveVersion().tag===process.env.VESIVO_RELEASE_TAG,'Update channel requires the exact release tag');
   updaterPublicKey(updater);
   const prior=validatePredecessor(process.env.VESIVO_RELEASE_TAG,JSON.parse(process.env.VESIVO_PREDECESSOR));
   const bridge=await verifiedTransition(join(ROOT,'.local/transition-release'),updater);
   await verifiedPredecessor(join(ROOT,'.local/previous-release'),updater,bridge,prior);
 }
 if(o.command==='plan'){console.log(JSON.stringify(selfSignedPlan(),null,2));return;}
 if(o.command==='preflight'){console.log(JSON.stringify({ok:true,release:preflight(),keychainImported:false,notarized:false}));return;}
 must(['probe','candidate'].includes(o.command),'Use plan, probe or candidate');must(o['allow-temporary-keychain']==='yes','Permission for the concrete temporary keychain/search-list impact is required');
 must(/^[a-z0-9][a-z0-9-]{0,63}$/.test(o.run??''),'A new project run name is required');must(github?!o.identity:!!o.identity,'Expected one signing identity source');
 const c=preflight(),sourceCommit=git(['rev-parse','HEAD']);assertSourceUnchanged(sourceCommit);
 const dir=createSigningRun(o.run);
 const state={schemaVersion:1,scopeId:'phase4-self-signed-20261125',status:'preparing',command:o.command,sourceCommit,sourceTree:git(['rev-parse','HEAD^{tree}']),steps:[],signing:pinnedSelfSignedCertificate(),notarization:{required:false,performed:false},actualModelCalls:0,publiclyReleased:false},save=()=>json(join(dir,'state.json'),state);
 const env=releaseBuildEnvironment();for(const key of Object.keys(env))if(key.startsWith('APPLE_'))delete env[key];mkdirSync(join(dir,'tmp'),{mode:0o700});env.TMPDIR=join(dir,'tmp');env.CLANG_MODULE_CACHE_PATH=join(ROOT,'.local/clang-module-cache');env.npm_config_cache=join(ROOT,'.local/npm-cache');
 const execute=(label,bin,argv,{acceptNonzero=false,input,commandEnv=env,cwd=ROOT,timeout,privateUmask=false}={})=>{let result;const oldUmask=privateUmask?process.umask(0o077):null;try{result=spawnSync(bin,argv,{cwd,env:commandEnv,input,timeout,encoding:'utf8',maxBuffer:64*1024*1024});}finally{if(oldUmask!==null)process.umask(oldUmask);}const log=join(dir,`${state.steps.length+1}-${label}-${randomUUID()}.log`);writeFileSync(log,(result.stdout??'')+(result.stderr??''),{mode:0o600,flag:'wx'});state.steps.push({label,exitCode:result.status,log:relative(dir,log),at:new Date().toISOString()});save();if(!acceptNonzero)assertReleaseCommand(bin,result,`${label} failed; first evidence retained`);return result;};
 save();let draft;
 try {
  const transaction=await withSigningKeychain({identityDirectory:o.identity,github,runDirectory:dir,allowTemporaryKeychain:true,onEvent:event=>{state.steps.push({label:event.label,exitCode:event.exitCode,at:event.at});save();}},async({keychain,signing})=>{
   const sign=(path,identifier,entitlements,runtime=true)=>{
     const label='sign-'+identifier;
     const result=execute(label,'/usr/bin/codesign',selfSignedArguments(signing,keychain,identifier,path,{entitlements,runtime}),{acceptNonzero:true});
     if(result.status!==0)throw Error(`${label} failed (${signingFailureReason(result)}), first evidence retained`);
   };
   const check=(path,identifier,entitlements,runtime=true)=>{const proof=verifySignature(path,{...signing,identifier,entitlements,runtime});must(proof.ok,proof.errors.join('; '));return proof;};
   const probe=join(dir,'signer-probe'),probeSource=join(dir,'signer-probe.c');writeFileSync(probeSource,'int main(void) { return 0; }\n');execute('compile-signer-probe','/usr/bin/clang',['-arch','arm64','-mmacosx-version-min=15.0',probeSource,'-o',probe]);sign(probe,c.bundleIdentifier+'.signer-probe',join(ROOT,'src-tauri/entitlements/main.plist'));const probeProof=check(probe,c.bundleIdentifier+'.signer-probe',{});execute('run-signer-probe',probe,[]);
   if(o.command==='probe')return{schemaVersion:1,status:'self_signed_probe_passed',signing,probe:probeProof,realModelCalls:0,notarization:{performed:false}};
   execute('prepare-upstream',process.execPath,[join(ROOT,'tools/phase3/prepare-assets.mjs')]);
   const source=stageBuild(ROOT,dir,{...c,sourceCommit},updater);
   // Sign in the private staging tree. Root resources remain suitable for development.
   const resources=join(source,'src-tauri/resources');
   for(const item of c.nestedCode){
     const lock=readJSON(join(ROOT,'config/cli-lock.json'));
     must(hash(readFileSync(join(resources,item.path)))===lock.binary.sha256,'Original binary does not match the unchanged upstream lock');
     sign(join(resources,item.path),item.identifier,join(ROOT,item.entitlements));
     check(join(resources,item.path),item.identifier,readPlist(join(ROOT,item.entitlements)));
   }
   const helper=prepareWorker(source,env,(bin,args)=>execute('build-worker',bin,args),(out,id)=>{
     sign(out,id,join(ROOT,'src-tauri/entitlements/cli.plist'));check(out,id,{});
   });
   const trusted=sealWorkerManifest(source,helper,sourceCommit);
   writeFileSync(join(dir,'build-manifest.json'),trusted,{mode:0o600,flag:'wx'});
   execute('compile-owned-runtime-plan','cargo',['build','--manifest-path',join(ROOT,'src-tauri/Cargo.toml'),'--example','owned_runtime_plan','--release','--locked','--offline']);
   const plan=JSON.parse(execute('prepare-owned-runtime-plan',join(ROOT,'.local/target/release/examples/owned_runtime_plan'),[resources,join(dir,'isolated-smoke'),helper]).stdout);must(plan.schemaVersion===1&&typeof plan.sandbox==='string','Owned runtime smoke plan unavailable');
   const isolated=(label,runtime,argv)=>execute(label,'/usr/bin/sandbox-exec',['-p',plan.sandbox,runtime.binary,...argv],{commandEnv:runtime.environment,cwd:runtime.cwd,timeout:20000,privateUmask:true});
   const probeResult=execute('signed-rust-worker','/usr/bin/sandbox-exec',['-p',plan.sandbox,plan.worker.binary],{commandEnv:plan.worker.environment,cwd:plan.worker.cwd,input:JSON.stringify({requestId:'probe',method:'snapshot',params:{}})+'\n',timeout:20000,privateUmask:true});
   const initial=JSON.parse(probeResult.stdout);
   must(initial.ok&&initial.data.runtime.engine==='rust'&&initial.data.runtime.paused,'Rust startup smoke failed');
   const cli=isolated('signed-cli-version',plan.cli,['--version']);must(/1\.0\.100/.test(cli.stdout??''),'Signed CLI fixed version probe failed');
   execute('compile-pinned-self-signed-app',process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'build','--config',join(ROOT,'config/release-build.json'),'--bundles','app','--no-sign','--ci','--','--locked','--offline'],{cwd:source});assertSourceUnchanged(sourceCommit);
   const app=join(dir,'Vesivo.app');cpSync(join(ROOT,'.local/target/release/bundle/macos/Vesivo.app'),app,{recursive:true,errorOnExist:true,force:false});installWorker(app,helper,env);execute('prepare-notices',process.execPath,[join(ROOT,'tools/phase4/notices.mjs'),'--out',join(app,'Contents/Resources/THIRD-PARTY-NOTICES.txt')]);cpSync(join(ROOT,'docs/phase4/user/guide.md'),join(app,'Contents/Resources/Vesivo-Guide.md'));
   const supplementHashes=Object.fromEntries(['Contents/Resources/THIRD-PARTY-NOTICES.txt','Contents/Resources/Vesivo-Guide.md'].map(path=>[path,hash(readFileSync(join(app,path)))]));sign(app,c.bundleIdentifier,join(ROOT,'src-tauri/entitlements/main.plist'));
   const inspectOptions={trustedManifest:trusted,expectedSourceCommit:sourceCommit,supplementHashes},checked=inspectApp(app,inspectOptions);must(checked.ok,checked.errors.join('; '));json(join(dir,'signed-app.json'),checked);
   const volume=join(dir,'volume');
   stageDmgVolume(volume,app);
   const dmgName=`Vesivo-${c.version}-build${c.buildNumber}-arm64-self-signed.dmg`,dmg=join(dir,dmgName);
   const volumeFileHashes=createDmg(volume,dmg,'self-signed',execute);
   sign(dmg,c.bundleIdentifier+'.dmg',null,false);const dmgProof=check(dmg,c.bundleIdentifier+'.dmg',{},false),dmgSha256=hash(readFileSync(dmg));execute('verify-dmg-container','/usr/bin/hdiutil',['verify',dmg]);
   const mount=join(dir,'verify-volume');mkdirSync(mount,{mode:0o700});let mounted=false;
   try{execute('mount-final-dmg','/usr/bin/hdiutil',['attach','-readonly','-nobrowse','-noautoopen','-mountpoint',mount,dmg]);mounted=true;
     verifyDmgVolume(mount,'self-signed',volumeFileHashes,execute);
     const inside=inspectApp(join(mount,'Vesivo.app'),inspectOptions);must(inside.ok&&JSON.stringify(inside.files)===JSON.stringify(checked.files),'Contained app differs from signed source app');}
   finally{if(mounted)execute('detach-final-dmg','/usr/bin/hdiutil',['detach',mount]);}
   assertFileDigest(dmg,dmgSha256);assertSourceUnchanged(sourceCommit);
   const appAssessment=execute('gatekeeper-observation','/usr/sbin/spctl',['--assess','--type','execute','--verbose=4',app],{acceptNonzero:true});
   return{schemaVersion:1,phase:4,scopeId:'phase4-self-signed-20261125',status:'self_signed_sealed_acceptance_pending',updateMode:updater?'github':'manual',readyForPublicDistribution:false,sourceCommit,sourceTree:state.sourceTree,version:c.version,buildNumber:c.buildNumber,bundleIdentifier:c.bundleIdentifier,architecture:'arm64',minimumSystemVersion:'15.0',signing,notarization:{performed:false},manifestSha256:hash(trusted),supplementHashes,app:{path:'Vesivo.app'},appFiles:checked.files,appDirectories:[...new Set(checked.files.flatMap(file=>file.path.split('/').slice(0,-1).map((_,i)=>file.path.split('/').slice(0,i+1).join('/'))))].sort(),dmg:{path:dmgName,sha256:dmgSha256},volumeFileHashes,dmgSignature:dmgProof,containerVerified:{actual:true,appFilesSha256:hash(JSON.stringify(checked.files))},gatekeeper:{assessed:true,accepted:appAssessment.status===0,exitCode:appAssessment.status,notarizationClaimed:false},signedRuntime:{rustWorkerAndSQLite:true,nodeBundled:false,nodeExecution:false,workerSha256:env.VESIVO_WORKER_SHA256,cliFixedVersion:true,nativeAppLaunched:false},actualModelCalls:0,publiclyReleased:false};
  });
  draft=transaction.result;draft.keychain=transaction.keychainEvidence;must(transaction.keychainEvidence.cleanupVerified,'Temporary signing state not cleaned up');
  // Verify again after deleting our temporary chain. The host process must have
  // normal macOS access to trust services; no trust settings are changed here.
  if(o.command==='probe') {
    const checked=verifySignature(join(dir,'signer-probe'),{...draft.signing,identifier:c.bundleIdentifier+'.signer-probe',entitlements:{},runtime:true});
    json(join(dir,'post-cleanup-probe-verification.json'),checked);must(checked.ok,checked.errors.join('; '));draft.verificationAfterCleanup={actual:true,policy:'unchanged_strict_codesign',probe:checked};
  } else {
    const checked=inspectApp(join(dir,draft.app.path),{trustedManifest:readFileSync(join(dir,'build-manifest.json'),'utf8'),expectedSourceCommit:sourceCommit,supplementHashes:draft.supplementHashes});
    json(join(dir,'post-cleanup-app-verification.json'),checked);must(checked.ok&&JSON.stringify(checked.files)===JSON.stringify(draft.appFiles),'Final application failed unchanged strict verification after keychain cleanup');
    const container=verifySignature(join(dir,draft.dmg.path),{...draft.signing,identifier:c.bundleIdentifier+'.dmg',entitlements:{},runtime:false});
    json(join(dir,'post-cleanup-dmg-verification.json'),container);must(container.ok,container.errors.join('; '));assertFileDigest(join(dir,draft.dmg.path),draft.dmg.sha256);
    draft.verificationAfterCleanup={actual:true,policy:'unchanged_strict_codesign',appSignatures:checked.signatures,dmgSignature:container};
  }
  assertSourceUnchanged(sourceCommit);json(join(dir,o.command==='probe'?'probe.json':'artifact.json'),draft);state.status=draft.status;state.keychainCleanupVerified=true;save();console.log(JSON.stringify({status:draft.status,run:o.run,certificateSha256:state.signing.certificateSha256,keychainCleanupVerified:true,verifiedAfterKeychainCleanup:true,notarized:false,realModelCalls:0,publiclyReleased:false,...(draft.dmg?{dmg:draft.dmg}:{})}));
 }catch(error){state.status='failed';state.firstFailure??={message:error.message,at:new Date().toISOString()};save();throw error;}
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href)main().catch(error=>{console.error(error.message);process.exitCode=1;});
