/** A project-only key store with explicitly approved, temporary search-list impact. */
import { validateGithubIdentity } from '../github/signing.mjs';
import { randomBytes, randomUUID } from 'node:crypto';
import { existsSync, unlinkSync, mkdirSync, readFileSync, writeFileSync, lstatSync, realpathSync } from 'node:fs';
import { join, resolve, relative } from 'node:path';
import { spawnSync } from 'node:child_process';
import { ROOT, pinnedSelfSignedCertificate } from './integrity.mjs';
import { verifyIdentityFiles,readPrivateIdentityFile,privateDownloadMaterialsPath } from './self-signed-identity.mjs';

export function privateProjectPath(path,root=ROOT,{mustExist=true}={}) {
  root=realpathSync(root);path=resolve(root,path);const rel=relative(root,path);
  if(!rel.startsWith('.local/')||rel.split('/').some(x=>['','..','.'].includes(x)))throw Error('Signing private paths must remain in this project .local directory');
  let current=root;for(const part of rel.split('/')){current=join(current,part);let st;try{st=lstatSync(current);}catch(error){if(error.code!=='ENOENT')throw error;if(mustExist)throw Error('Private signing path is missing');continue;}if(st.isSymbolicLink()||!st.isDirectory())throw Error('Private signing paths must be real directories without links');}
  return path;
}
export function readSearchList(text) {
  return text.split(/\r?\n/).map(x=>x.trim()).filter(Boolean).map(line=>{if(!/^"(?:[^"\\]|\\.)*"$/.test(line))throw Error('Unrecognized keychain search-list metadata');return JSON.parse(line);});
}
// Hosted runners can create a keychain without registering it. Keep their
// current entries and the default keychain intact, including on cleanup.
export function registerRunnerKeychain(security,keychain) {
  const list=label=>readSearchList(security(label,['list-keychains','-d','user']).stdout);
  const current=list('read-runner-search-list');
  if(current.includes(keychain))return;
  security('register-project-keychain',['list-keychains','-d','user','-s',keychain,...current]);
  const updated=list('verify-runner-search-list');
  if(!updated.includes(keychain)||!current.every(path=>updated.includes(path)))
    throw Error('Runner keychain search list did not retain the required entries');
}
export async function withSigningKeychain({identityDirectory,github=null,runDirectory,allowTemporaryKeychain=false,root=ROOT,onEvent=()=>{}},operation) {
  if(!allowTemporaryKeychain)throw Error('Explicit permission for the project temporary keychain and its temporary search-list entry is required');
  const run=privateProjectPath(runDirectory,root),pin=pinnedSelfSignedCertificate(root);
  if (github) validateGithubIdentity(github,pin);
  const identity=github?null:privateDownloadMaterialsPath(identityDirectory);
  const verified=github?pin:verifyIdentityFiles(identity);
  if(verified.certificateSha256!==pin.certificateSha256||verified.certificateSha1!==pin.certificateSha1)throw Error('Private identity does not match the reviewed public pin');
  const runStat=lstatSync(run);if(runStat.uid!==process.getuid()||(runStat.mode&0o777)!==0o700)throw Error('Signing run must be an owner-only directory');
  const tmp=privateProjectPath(join(run,'tmp'),root);const tmpStat=lstatSync(tmp);if(tmpStat.uid!==process.getuid()||(tmpStat.mode&0o777)!==0o700)throw Error('Signing temporary directory must be owner-only');
  const work=privateProjectPath(join(run,'signing-'+randomUUID()),root,{mustExist:false});mkdirSync(work,{mode:0o700});privateProjectPath(work,root);const keychain=join(work,'vesivo.keychain-db'),password=randomBytes(32).toString('base64url');
  const events=[],state={schemaVersion:1,kind:'temporary_project_keychain',keychain:relative(realpathSync(root),keychain),certificateSha256:pin.certificateSha256,approvedTemporarySearchListEntry:true,defaultKeychainChanged:false,trustSettingsChanged:false,events,created:false,deleted:false,cleanupVerified:false};
  const statePath=join(work,'lease.json'),save=()=>writeFileSync(statePath,JSON.stringify(state,null,2)+'\n',{mode:0o600});
  const security=(label,args,{optional=false}={})=>{
    const r=spawnSync('/usr/bin/security',args,{env:{...process.env,TMPDIR:tmp},encoding:'utf8',timeout:30000,maxBuffer:1024*1024});
    const event={label,exitCode:r.status,at:new Date().toISOString()};events.push(event);save();onEvent(event);
    // Commands contain generated passphrases in memory. Never log argv or raw
    // stdout/stderr, even on failure; public metadata is consumed below only.
    if(r.status!==0&&!optional)throw Error('Temporary signing keychain operation failed at '+label);
    return r;
  };
  const beforeDefault=security('read-default-before',['default-keychain','-d','user']).stdout.trim(),before=readSearchList(security('read-search-list-before',['list-keychains','-d','user']).stdout);save();
  let result,operationError,cleanupError;
  try {
    security('create-project-keychain',['create-keychain','-p',password,keychain]);state.created=true;save();
    if(github)registerRunnerKeychain(security,keychain);
    security('set-project-keychain-timeout',['set-keychain-settings','-lut','900',keychain]);
    security('unlock-project-keychain',['unlock-keychain','-p',password,keychain]);
    const p12 = join(identity ?? work,'identity.p12');
    if (github) writeFileSync(p12,github.p12,{mode:0o600,flag:'wx'});
    try {
      const pass = github ? github.password : readPrivateIdentityFile(identity,'p12-password').toString('utf8');
      security('import-project-identity',['import',p12,'-k',keychain,'-f','pkcs12','-P',pass,'-T','/usr/bin/codesign']);
    } finally {
      if (github) { github.p12.fill(0); github.password=''; unlinkSync(p12); }
    }
    security('set-owned-key-partition',['set-key-partition-list','-S','apple-tool:,apple:,codesign:','-s','-k',password,keychain]);
    if(github)security('unlock-imported-identity',['unlock-keychain','-p',password,keychain]);
    const identities=security('check-pinned-identity',['find-identity','-p','codesigning',keychain]).stdout;
    if(!identities.toLowerCase().includes(pin.certificateSha1))throw Error('Temporary keychain has no matching private signing identity');
    const during=readSearchList(security('read-search-list-during',['list-keychains','-d','user']).stdout);
    state.temporarySearchEntryObserved=during.some(path=>resolve(path)===resolve(keychain));
    if(github&&!state.temporarySearchEntryObserved)throw Error('Runner cannot locate the temporary signing keychain');
    state.unrelatedSearchEntriesPreserved=before.every(path=>during.includes(path));save();
    if(!state.unrelatedSearchEntriesPreserved)throw Error('Unrelated keychain search entries changed during creation');
    result=await operation({keychain,signing:pin,leasePath:statePath});
  } catch(error){operationError=error;state.operationFailure=error.message;save();}
  finally {
    try {
      // SecKeychainCreate may register the chain before returning an error.
      // Delete only this unique project chain; never restore a stale full list.
      if(state.created||existsSync(keychain)){security('delete-project-keychain',['delete-keychain',keychain]);state.deleted=true;}
      const after=readSearchList(security('read-search-list-after',['list-keychains','-d','user']).stdout),afterDefault=security('read-default-after',['default-keychain','-d','user']).stdout.trim();
      state.defaultKeychainChanged=afterDefault!==beforeDefault;
      state.cleanupVerified=!after.some(path=>resolve(path)===resolve(keychain))&&!existsSync(keychain)&&before.every(path=>after.includes(path))&&!state.defaultKeychainChanged;
      state.otherConcurrentEntriesPreserved=after.filter(path=>!before.includes(path)).length;save();
      if(!state.cleanupVerified)throw Error('Temporary keychain cleanup or unchanged default/search entries could not be confirmed');
    } catch(error){cleanupError=error;state.cleanupFailure=error.message;save();}
  }
  if(cleanupError)throw cleanupError;if(operationError)throw operationError;
  return {result,keychainEvidence:{...state,leasePath:relative(realpathSync(root),statePath)}};
}
