import { versionedMetadata, stageBuild } from '../version.mjs';
/** Explicit, resumable Apple release steps. No signing, upload or install on import. */
import { mkdirSync, mkdtempSync, existsSync, readFileSync, writeFileSync, renameSync, cpSync, unlinkSync, symlinkSync, lstatSync, readdirSync } from 'node:fs';
import { join, resolve, relative, basename } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { ROOT, hash, readJSON, releaseConfig, developerEnv, inventory, createManifest, inspectApp, verifySignature, readPlist } from './integrity.mjs';

const json = (path, value) => {const pending=path+'.pending-'+randomUUID();writeFileSync(pending,JSON.stringify(value,null,2)+'\n',{mode:0o600,flag:'wx'});renameSync(pending,path);};
const must = (condition, message) => { if(!condition)throw Error(message); };
const git = args => {const r=spawnSync('git',args,{cwd:ROOT,encoding:'utf8'});must(r.status===0,'Git source check failed');return r.stdout.trim();};
export function parseArgs(args) {
  const result={command:args[0]};
  for(let i=1;i<args.length;i+=2){const key=args[i];must(/^--[a-z-]+$/.test(key)&&args[i+1]!==undefined&&!args[i+1].startsWith('--')&&!Object.hasOwn(result,key.slice(2)), 'Expected unique --name value options');result[key.slice(2)]=args[i+1];}
  const allowed=new Set(['command','run','identity-sha1','team','keychain','notary-profile']);
  must(Object.keys(result).every(x=>allowed.has(x)),'Unsupported option; passwords and private keys are never command options');
  return result;
}
export function validateSigningReferences(options) {
  must(/^[A-Fa-f0-9]{40}$/.test(options['identity-sha1']??''),'An explicit Developer ID Application certificate SHA-1 is required');
  must(/^[A-Z0-9]{10}$/.test(options.team??''),'An explicit Apple Team ID is required');
  if(options.keychain)must(options.keychain.startsWith('/')&&!/[\r\n]/.test(options.keychain),'Keychain must be an existing absolute safe reference');
  if(options['notary-profile'])must(/^[A-Za-z0-9._ -]{1,100}$/.test(options['notary-profile']),'Unsafe notary profile reference');
}
export function validateNotaryReceipt(info, log, submission) {
  must(info?.id===submission?.id && info?.status==='Accepted' && log?.status==='Accepted' && log?.jobId===submission.id && /^[a-f0-9]{64}$/.test(submission.sha256??'') && log?.sha256===submission.sha256 && (log.issues===null||(Array.isArray(log.issues)&&log.issues.length===0)), 'Apple rejected the artifact, changed its binding, or reported issues; review retained notary log');
}
export function assertSourceUnchanged(sourceCommit, root=ROOT) {
  must(/^[a-f0-9]{40}$/.test(sourceCommit??''),'A full reviewed source commit is required');
  const diff=spawnSync('git',['diff','--quiet',sourceCommit,'--'],{cwd:root});
  const status=spawnSync('git',['status','--porcelain'],{cwd:root,encoding:'utf8'});
  must(/^[a-f0-9]{40}$/.test(sourceCommit??'')&&diff.status===0&&status.status===0&&!status.stdout.trim(),'Release source tree changed; preserve this run and start from reviewed committed inputs');
}
export function assertFileDigest(path,digest) {
  must(/^[a-f0-9]{64}$/.test(digest??'')&&lstatSync(path).isFile()&&!lstatSync(path).isSymbolicLink()&&hash(readFileSync(path))===digest,'Artifact bytes changed since their recorded snapshot');
}
export function assertAppStapleTransition(before,after) {
  const previous=new Map(before.map(x=>[x.path,x])),current=new Map(after.map(x=>[x.path,x])),ticket=current.get('Contents/CodeResources');
  must(previous.size===before.length&&current.size===after.length&&!previous.has('Contents/CodeResources')&&current.size===previous.size+1&&ticket?.executable===false&&/^[a-f0-9]{64}$/.test(ticket?.sha256??''),'Only one exact ordinary non-executable app ticket may be added');
  for(const [path,file] of previous)must(JSON.stringify(file)===JSON.stringify(current.get(path)),'App changed during stapling beyond the exact ticket');
  return ticket.sha256;
}
export function releaseBuildEnvironment(root=ROOT,source=process.env) {
  const env=developerEnv(root,source);
  must(!env.RUSTFLAGS&&!env.CARGO_ENCODED_RUSTFLAGS,'Release compiler flags must be reviewed; no inherited RUSTFLAGS are accepted');
  // A unit-separated single rustc argument keeps project paths containing spaces intact.
  env.CARGO_ENCODED_RUSTFLAGS=`--remap-path-prefix=${resolve(root)}=.`;
  return env;
}
const INSTALL_GUIDE='Vesivo · 连接你的数字世界。\n\n将 Vesivo.app 拖入 Applications。升级前请从菜单栏完全退出旧版。\n然后从“应用程序”打开 Vesivo。首次连接、授权、模型及恢复说明见“使用与恢复.md”。\n请保留系统默认安全保护。\n';
function runDirectory(name, create=false) {
  must(/^[a-z0-9][a-z0-9-]{0,63}$/.test(name??''),'A project-local --run name is required');
  for(const p of [join(ROOT,'.local'),join(ROOT,'.local/phase4')]){if(!existsSync(p))mkdirSync(p,{mode:0o700});must(lstatSync(p).isDirectory()&&!lstatSync(p).isSymbolicLink(),'Unsafe project output directory');}
  const dir=join(ROOT,'.local/phase4',name);
  if(create) {must(!existsSync(dir),'Run already exists; use a new name, do not overwrite evidence');mkdirSync(dir,{mode:0o700});}
  must(existsSync(dir)&&lstatSync(dir).isDirectory()&&!lstatSync(dir).isSymbolicLink(),'Run does not exist or is unsafe');return dir;
}
function toolsAndVersions() {
  releaseBuildEnvironment();
  const c=releaseConfig(),metadata=versionedMetadata(ROOT,c);
  const pkg=JSON.parse(metadata['package.json']),lock=JSON.parse(metadata['package-lock.json']),tauri=JSON.parse(metadata['src-tauri/tauri.conf.json']);
  must(process.platform==='darwin'&&process.arch==='arm64'&&process.version==='v24.18.0','Release build requires the pinned Node on Apple Silicon/macOS');
  must(pkg.version===c.version&&lock.version===c.version&&lock.packages[''].version===c.version&&tauri.version===c.version,'Package/Tauri version mismatch');
  const cargo=metadata['src-tauri/Cargo.toml'], cargoLock=metadata['src-tauri/Cargo.lock'];
  must(cargo.match(/\[package\][\s\S]*?version\s*=\s*"([^"]+)"/)?.[1]===c.version&&cargoLock.includes(`name = "vesivo"\nversion = "${c.version}"`),'Cargo version mismatch');
  must(tauri.identifier===c.bundleIdentifier&&tauri.bundle.macOS.minimumSystemVersion===c.minimumSystemVersion,'Application identity or minimum system mismatch');
  for(const tool of ['/usr/bin/codesign','/usr/bin/hdiutil','/usr/bin/ditto','/usr/bin/plutil','/usr/sbin/spctl'])must(existsSync(tool),`Missing Apple tool: ${tool}`);
  for(const tool of ['notarytool','stapler']){const p=spawnSync('/usr/bin/xcrun',['--find',tool],{env:developerEnv(),encoding:'utf8'});must(p.status===0,`Apple tool unavailable: ${tool}; prepare tools without changing global configuration`);}
  for(const [name,lock] of [['node.tar.gz','runtime-lock.json'],['lark-cli.tar.gz','cli-lock.json']])must(hash(readFileSync(join(ROOT,'.local/assets',name)))===readJSON(join(ROOT,'config',lock)).artifact.sha256,'Pinned upstream archive unavailable or changed');
  return c;
}
function references(state) { return {'identity-sha1':state.signingIdentitySha1,team:state.teamIdentifier,keychain:state.keychain}; }
function signArgs(state,entitlements,identifier,path,runtime=true) {
  return ['--force','--sign',state.signingIdentitySha1,'--timestamp',...(runtime?['--options','runtime']:[]),'--identifier',identifier,...(entitlements?['--entitlements',entitlements]:[]),...(state.keychain?['--keychain',state.keychain]:[]),path];
}
export function releasePlan() {
  const c=releaseConfig();
  return {status:'prepared_only',version:c.version,buildNumber:c.buildNumber,architecture:c.architecture,minimumSystemVersion:c.minimumSystemVersion,bundleIdentifier:c.bundleIdentifier,updateMode:c.updateMode,
    projectOutput:'.local/phase4/<run>/',
    commands:['preflight','build --run <run> --identity-sha1 <certificate-SHA1> --team <Team-ID> [--keychain <existing-path>]','submit-app --run <run> --notary-profile <existing-profile>','poll-app --run <run>','package --run <run>','submit-dmg --run <run> --notary-profile <existing-profile>','poll-dmg --run <run>','seal --run <run>'],
    effects:{build:'Project-only build outputs; reads selected signing key and contacts Apple timestamp service; no Keychain imports or defaults',submit:'Uploads only the reviewed signed application archive or signed DMG to Apple, once per artifact; records submission before waiting',poll:'Reads the recorded Apple submission; after Accepted and issue-free log, staples only the project artifact',package:'Creates a project-local branded DMG with Applications link; no installation',seal:'Read-only mounts final DMG at a project path, checks contained app, detaches, records final digests; no Applications or user-data writes'},
    requiredExternal:['Developer ID Application identity and explicit key-use/timestamp authorization','Existing notarization profile and explicit Apple submission authorization','Approved clean user, macOS15 environment, first connection/model quotas and installation/lifecycle plan'],
    notProvenByScripts:['Default-protection browser download/first launch','GUI first Feishu provisioning','Actual API/Codex inference','Keychain ACL upgrade','macOS15 runtime','Actual sleep/wake','Independent final acceptance']};
}

export async function main(argv=process.argv.slice(2)) {
  const options=parseArgs(argv), command=options.command;
  if(command==='plan'){console.log(JSON.stringify(releasePlan(),null,2));return;}
  if(command==='preflight'){console.log(JSON.stringify({ok:true,evidenceType:'static',appleCredentialsAccessed:false,release:toolsAndVersions()},null,2));return;}
  must(['build','submit-app','poll-app','package','submit-dmg','poll-dmg','seal'].includes(command),'Usage: release.mjs plan | preflight | build | submit-app | poll-app | package | submit-dmg | poll-dmg | seal');
  if(command==='build') {validateSigningReferences(options);toolsAndVersions();must(!git(['status','--porcelain']),'Commit/review source changes before release build');}
  const dir=runDirectory(options.run,command==='build'), statePath=join(dir,'state.json');
  let state=command==='build'?{schemaVersion:1,status:'building',sourceCommit:git(['rev-parse','HEAD']),sourceTree:git(['rev-parse','HEAD^{tree}']),version:releaseConfig().version,buildNumber:releaseConfig().buildNumber,signingIdentitySha1:options['identity-sha1'].toLowerCase(),teamIdentifier:options.team,...(options.keychain?{keychain:options.keychain}:{}),steps:[],actualAppleSubmissions:0}:readJSON(statePath);
  const save=()=>json(statePath,state);
  const env=releaseBuildEnvironment(); for(const key of Object.keys(env)) if(key.startsWith('APPLE_'))delete env[key];
  mkdirSync(join(dir,'tmp'),{recursive:true,mode:0o700});env.TMPDIR=join(dir,'tmp');env.CLANG_MODULE_CACHE_PATH=join(ROOT,'.local/clang-module-cache');env.npm_config_cache=join(ROOT,'.local/npm-cache');
  const execute=(label,bin,args,cwd=ROOT)=>{
    const log=join(dir,`${String(state.steps.length+1).padStart(3,'0')}-${label}-${randomUUID()}.log`);
    const result=spawnSync(bin,args,{cwd,env,encoding:'utf8',maxBuffer:64*1024*1024});
    writeFileSync(log,(result.stdout??'')+(result.stderr??''),{mode:0o600,flag:'wx'});
    state.steps.push({label,exitCode:result.status,log:relative(dir,log),checkedAt:new Date().toISOString()});save();
    must(result.status===0,`${label} failed; retained ${relative(ROOT,log)}`);return result.stdout;
  };
  const trusted=()=>readFileSync(join(dir,'build-manifest.json'),'utf8'), signedApp=join(dir,'signed/Vesivo.app');
  const appPath=()=>state.appSubmission?.stapled?join(dir,state.stapledAppPath):signedApp;
  const sourceUnchanged=()=>assertSourceUnchanged(state.sourceCommit);
  const inspectOptions=()=>({trustedManifest:trusted(),expectedSourceCommit:state.sourceCommit,supplementHashes:state.supplementHashes,...(state.appSubmission?.stapled?{ticketSha256:state.appSubmission.ticketSha256}:{})});
  const appCheck=()=>{sourceUnchanged();const x=inspectApp(appPath(),inspectOptions());must(x.ok,x.errors.join('; '));const expected=state.appSubmission?.stapled?state.stapledAppFiles:state.signedAppFiles;if(expected)must(JSON.stringify(x.files)===JSON.stringify(expected),'Signed application bytes changed after snapshot');return x;};
  const bindingUnchanged=assertFileDigest;
  save();
  try {
    if(command==='build') {
      const c=releaseConfig(), resources=join(ROOT,'src-tauri/resources');
      execute('prepare-upstream',process.execPath,[join(ROOT,'tools/phase3/prepare-assets.mjs')]);
      for(const item of c.nestedCode) {
        const lock=readJSON(join(ROOT,'config',item.path==='runtime/node'?'runtime-lock.json':'cli-lock.json'));
        must(hash(readFileSync(join(resources,item.path)))===lock.binary.sha256,'Original upstream binary verification failed');
        execute('sign-'+item.path.split('/')[0],'/usr/bin/codesign',signArgs(state,join(ROOT,item.entitlements),item.identifier,join(resources,item.path)));
        const proof=verifySignature(join(resources,item.path),{...state,identifier:item.identifier,entitlements:readPlist(join(ROOT,item.entitlements))});must(proof.ok,proof.errors.join('; '));
      }
      unlinkSync(join(resources,'manifest.json'));
      const text=createManifest(resources,{protocolVersion:1,bundleIdentifier:c.bundleIdentifier,version:c.version,buildNumber:c.buildNumber,sourceCommit:state.sourceCommit,teamIdentifier:state.teamIdentifier,signingIdentitySha1:state.signingIdentitySha1,upstreamBinaries:{'runtime/node':readJSON(join(ROOT,'config/runtime-lock.json')).binary.sha256,'cli/lark-cli':readJSON(join(ROOT,'config/cli-lock.json')).binary.sha256}});
      writeFileSync(join(resources,'manifest.json'),text);writeFileSync(join(dir,'build-manifest.json'),text,{mode:0o600});
      execute('compile-no-recursive-signing',process.execPath,[join(ROOT,'node_modules/@tauri-apps/cli/tauri.js'),'build','--config',join(ROOT,'config/release-build.json'),'--bundles','app','--no-sign','--ci','--','--locked','--offline'],stageBuild(ROOT,dir,state));
      mkdirSync(join(dir,'signed'),{mode:0o700});const app=signedApp;
      cpSync(join(ROOT,'.local/target/release/bundle/macos/Vesivo.app'),app,{recursive:true,errorOnExist:true,force:false});
      execute('third-party-notices',process.execPath,[join(ROOT,'tools/phase4/notices.mjs'),'--out',join(app,'Contents/Resources/THIRD-PARTY-NOTICES.txt')]);
      cpSync(join(ROOT,'docs/phase4/user/guide.md'),join(app,'Contents/Resources/Vesivo-Guide.md'));
      state.supplementHashes=Object.fromEntries(['Contents/Resources/Vesivo-Guide.md','Contents/Resources/THIRD-PARTY-NOTICES.txt'].map(path=>[path,hash(readFileSync(join(app,path)))]));save();
      execute('sign-app','/usr/bin/codesign',signArgs(state,join(ROOT,'src-tauri/entitlements/main.plist'),c.bundleIdentifier,app));
      const checked=appCheck();json(join(dir,'signed-app.json'),checked);state.signedAppFiles=checked.files;state.status='signed_not_notarized';save();
    } else if(command.startsWith('submit-')) {
      validateSigningReferences({...references(state),'notary-profile':options['notary-profile']});must(options['notary-profile'],'An existing --notary-profile is required; do not pass credentials');
      const kind=command.slice(7);must(!state[kind+'Submission'],'Submission already recorded; poll it instead of re-uploading');appCheck();
      let payload;
      if(kind==='app') {must(state.status==='signed_not_notarized','App is not ready for notarization');payload=join(dir,'app-submission.zip');execute('archive-app','/usr/bin/ditto',['-c','-k','--keepParent','--sequesterRsrc',signedApp,payload]);}
      else {must(state.status==='dmg_signed_not_notarized','DMG is not ready for notarization');payload=join(dir,state.dmg);bindingUnchanged(payload,state.dmgBeforeNotarizationSha256);}
      // Persist upload intent first. A lost submit response must be reconciled, never blindly retried.
      state[kind+'Submission']={status:'submission_unknown',profile:options['notary-profile'],payload:relative(dir,payload),sha256:hash(readFileSync(payload))};save();
      const r=JSON.parse(execute('submit-'+kind,'/usr/bin/xcrun',['notarytool','submit',payload,'--keychain-profile',options['notary-profile'],'--output-format','json']));
      must(/^[0-9a-f-]{36}$/i.test(r.id??''),'Apple submission ID missing; reconcile retained upload intent');
      Object.assign(state[kind+'Submission'],{id:r.id,status:r.status??'In Progress'});state.actualAppleSubmissions++;save();
    } else if(command.startsWith('poll-')) {
      const kind=command.slice(5), s=state[kind+'Submission'];must(s?.id&&!s.stapled,'No pending submission ID; reconcile unknown upload or use the completed ticket');
      const payload=join(dir,s.payload);bindingUnchanged(payload,s.sha256);appCheck();
      const r=JSON.parse(execute('info-'+kind,'/usr/bin/xcrun',['notarytool','info',s.id,'--keychain-profile',s.profile,'--output-format','json']));
      must(r.id===s.id,'Apple returned a different submission');s.status=r.status;save();
      if(r.status==='In Progress') {console.log(JSON.stringify({status:'pending',submissionId:s.id}));return;}
      const log=join(dir,kind+'-notary-log-'+state.steps.length+'.json');execute('log-'+kind,'/usr/bin/xcrun',['notarytool','log',s.id,log,'--keychain-profile',s.profile]);
      const receipt=readJSON(log);validateNotaryReceipt(r,receipt,s);
      // Never staple the submitted original in place. An interrupted attempt is
      // retained; explicit resume starts a fresh copy of the same accepted bytes.
      const attempt=mkdtempSync(join(dir,kind+'-stapling-')),target=join(attempt,kind==='app'?'Vesivo.app':basename(payload));
      state.staplingAttempts??=[];state.staplingAttempts.push({kind,path:relative(dir,target),status:'started'});save();
      if(kind==='app')cpSync(signedApp,target,{recursive:true,errorOnExist:true,force:false});
      else{cpSync(payload,target,{errorOnExist:true,force:false});bindingUnchanged(target,s.sha256);}
      execute('staple-'+kind,'/usr/bin/xcrun',['stapler','staple',target]);execute('validate-ticket-'+kind,'/usr/bin/xcrun',['stapler','validate',target]);
      if(kind==='app') {
        const after=[...inventory(target).files].map(([path,file])=>({path,...file}));
        const ticketSha256=assertAppStapleTransition(state.signedAppFiles,after);
        const checked=inspectApp(target,{...inspectOptions(),ticketSha256});must(checked.ok,checked.errors.join('; '));
        s.ticketSha256=ticketSha256;state.stapledAppPath=relative(dir,target);state.stapledAppFiles=checked.files;
      } else {state.dmg=relative(dir,target);state.dmgAfterStaplingSha256=hash(readFileSync(target));}
      state.staplingAttempts.at(-1).status='completed';s.stapled=true;state.status=kind==='app'?'app_notarized_stapled':'dmg_notarized_stapled';save();appCheck();
    } else if(command==='package') {
      must(state.status==='app_notarized_stapled'&&state.appSubmission?.stapled,'Stapled notarized app required before DMG packaging');appCheck();
      const volume=join(dir,'volume');must(!existsSync(volume),'Volume staging already exists; inspect evidence instead of overwriting');mkdirSync(volume,{mode:0o700});
      cpSync(appPath(),join(volume,'Vesivo.app'),{recursive:true});symlinkSync('/Applications',join(volume,'Applications'));
      execute('validate-staged-app-ticket','/usr/bin/xcrun',['stapler','validate',join(volume,'Vesivo.app')]);
      writeFileSync(join(volume,'安装 Vesivo.txt'),INSTALL_GUIDE);
      cpSync(join(ROOT,'docs/phase4/user/guide.md'),join(volume,'使用与恢复.md'));
      state.volumeFileHashes=Object.fromEntries(['安装 Vesivo.txt','使用与恢复.md'].map(path=>[path,hash(readFileSync(join(volume,path)))]));save();
      const name=`Vesivo-${state.version}-build${state.buildNumber}-arm64.dmg`, dmg=join(dir,name);
      execute('create-dmg','/usr/bin/hdiutil',['create','-srcfolder',volume,'-volname','Vesivo','-format','UDZO','-fs','HFS+',dmg]);
      execute('sign-dmg','/usr/bin/codesign',signArgs(state,null,releaseConfig().bundleIdentifier+'.dmg',dmg,false));
      const signature=verifySignature(dmg,{...state,identifier:releaseConfig().bundleIdentifier+'.dmg',runtime:false,entitlements:{}});must(signature.ok,signature.errors.join('; '));
      state.dmg=name;state.dmgBeforeNotarizationSha256=hash(readFileSync(dmg));state.status='dmg_signed_not_notarized';save();
    } else if(command==='seal') {
      must(state.status==='dmg_notarized_stapled'&&state.appSubmission?.stapled&&state.dmgSubmission?.stapled,'Both real Apple acceptances and tickets are required');
      const checked=appCheck(),app=appPath(),dmg=join(dir,state.dmg),mount=mkdtempSync(join(dir,'verification-volume-'));
      bindingUnchanged(dmg,state.dmgAfterStaplingSha256);
      const signature=verifySignature(dmg,{...state,identifier:releaseConfig().bundleIdentifier+'.dmg',runtime:false,entitlements:{}});must(signature.ok,signature.errors.join('; '));
      execute('verify-dmg','/usr/bin/hdiutil',['verify',dmg]);execute('assess-app','/usr/sbin/spctl',['--assess','--type','execute','--verbose=4',app]);execute('assess-dmg','/usr/sbin/spctl',['--assess','--type','open','--context','context:primary-signature','--verbose=4',dmg]);
      execute('validate-final-dmg-ticket','/usr/bin/xcrun',['stapler','validate',dmg]);execute('validate-final-app-ticket','/usr/bin/xcrun',['stapler','validate',app]);let mounted=false;
      try {
        execute('mount-final-dmg','/usr/bin/hdiutil',['attach','-readonly','-nobrowse','-mountpoint',mount,dmg]);mounted=true;
        must(readdirSync(mount).sort().join('|')===['Applications','Vesivo.app','使用与恢复.md','安装 Vesivo.txt'].sort().join('|'),'Unexpected DMG root contents');
        const link=spawnSync('/usr/bin/readlink',[join(mount,'Applications')],{encoding:'utf8'});must(lstatSync(join(mount,'Applications')).isSymbolicLink()&&link.stdout.trim()==='/Applications','Invalid Applications installation link');
        for(const path of ['安装 Vesivo.txt','使用与恢复.md'])bindingUnchanged(join(mount,path),state.volumeFileHashes?.[path]);
        const inside=inspectApp(join(mount,'Vesivo.app'),inspectOptions());must(inside.ok&&JSON.stringify(inside.files)===JSON.stringify(checked.files),'Final DMG app differs from verified candidate');
        execute('validate-packaged-app-ticket','/usr/bin/xcrun',['stapler','validate',join(mount,'Vesivo.app')]);
      } finally {if(mounted)execute('detach-final-dmg','/usr/bin/hdiutil',['detach',mount]);}
      bindingUnchanged(dmg,state.dmgAfterStaplingSha256);sourceUnchanged();
      const receipt={schemaVersion:1,status:'apple_sealed_acceptance_pending',readyForPublicDistribution:false,evidenceType:'real_apple_notarization_and_static_container',nativeLaunched:false,sourceCommit:state.sourceCommit,sourceTree:state.sourceTree,version:state.version,buildNumber:state.buildNumber,architecture:'arm64',minimumSystemVersion:'15.0',bundleIdentifier:releaseConfig().bundleIdentifier,teamIdentifier:state.teamIdentifier,signingIdentitySha1:state.signingIdentitySha1,manifestSha256:hash(trusted()),supplementHashes:state.supplementHashes,app:{path:relative(dir,app),ticketSha256:state.appSubmission.ticketSha256},appFiles:checked.files,dmg:{path:state.dmg,sha256:state.dmgAfterStaplingSha256},volumeFileHashes:state.volumeFileHashes,notarization:{app:state.appSubmission,dmg:state.dmgSubmission},actualAppleSubmissions:state.actualAppleSubmissions,remainingAcceptance:releasePlan().notProvenByScripts,sealedAt:new Date().toISOString()};
      json(join(dir,'artifact.json'),receipt);state.status=receipt.status;save();
    }
    console.log(JSON.stringify({status:state.status,run:options.run,publiclyReleased:false,acceptanceComplete:false}));
  } catch(error) {state.firstFailure??={step:command,message:error.message,at:new Date().toISOString()};save();throw error;}
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href)main().catch(error=>{console.error(error.message);process.exitCode=1;});
