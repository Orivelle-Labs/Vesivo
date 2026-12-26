import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
// Vite and the isolated packaging tree must use the same window entries.
export const frontendEntries = ['index.html', 'menubar.html'];
const stable = /^v(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})$/;

// Like Orbit, only stable release tags qualify. Never label a descendant as a release.
export function resolveVersion(cwd=root) {
  const git = (...args) => execFileSync('git',args,{cwd,encoding:'utf8'}).trim();
  const commit = git('rev-parse','--verify','HEAD');
  return versionIdentity(commit,git('rev-list','--count',commit),git('tag','--points-at',commit).split('\n'));
}

export function isV5Version(version) {
  if (typeof version !== 'string' || !stable.test('v'+version)) return false;
  const [major,minor] = version.split('.').map(Number);
  return major > 1 || (major === 1 && minor >= 2);
}

export function versionIdentity(commit,buildNumber,refs) {
  const tags = refs.filter(t=>stable.test(t));
  if(tags.length>1)throw Error('Ambiguous release tags at HEAD: '+tags.join(', '));
  if(!/^[1-9]\d*$/.test(buildNumber))throw Error('Expected a positive Git build number');
  const tag = tags[0]??null;
  return {commit,tag,buildNumber,version:tag?tag.slice(1):'0.0.'+buildNumber,
    label:tag??'开发版 · '+commit.slice(0,7)};
}

// Project manifests contain neutral templates. Rewrite only the root package,
// never dependencies, and keep the signed source commit and worktree unchanged.
export function versionedMetadata(cwd,identity) {
  const read = path => readFileSync(join(cwd,path),'utf8');
  const json = path => JSON.parse(read(path));
  const pkg=json('package.json'), lock=json('package-lock.json');
  const tauri=json('src-tauri/tauri.conf.json'), config=json('config/release.json');
  const {version,buildNumber}=identity;
  const targets=[pkg,lock,lock.packages[''],tauri,config];
  if(!stable.test('v'+version)||!/^[1-9]\d*$/.test(buildNumber)
      ||targets.some(x=>x.version!=='0.0.0')||config.buildNumber!=='0'||tauri.bundle.macOS.bundleVersion!=='0')
    throw Error('Version inputs must be unchanged templates');
  for(const t of targets)t.version=version;
  config.buildNumber=tauri.bundle.macOS.bundleVersion=buildNumber;
  const cargo = (file,pattern,count=1) => {
    const text=read(file);
    if(text.match(pattern)?.length!==count)throw Error('Unexpected Vesivo version count in '+file);
    return text.replace(pattern,(_,prefix)=>prefix+'"'+version+'"');
  };
  const output=x=>JSON.stringify(x,null,2)+'\n';
  return {
    'package.json':output(pkg),'package-lock.json':output(lock),
    'src-tauri/tauri.conf.json':output(tauri),'config/release.json':output(config),
    'src-tauri/Cargo.toml':cargo('src-tauri/Cargo.toml',/^(\[package\]\r?\nname = "vesivo"\r?\nversion = )"0\.0\.0"(?=\r?$)/gm),
    'Cargo.toml':cargo('Cargo.toml',/^(\[workspace\.package\]\r?\nversion = )"0\.0\.0"(?=\r?$)/gm),
    'Cargo.lock':cargo('Cargo.lock',/^(\[\[package\]\]\r?\nname = "vesivo(?:-core|-worker)?"\r?\nversion = )"0\.0\.0"(?=\r?$)/gm,3),
  };
}

export function stageBuild(cwd,directory,expected,updaterPublicKey) {
  const identity=resolveVersion(cwd);
  if(identity.commit!==expected.sourceCommit||identity.version!==expected.version||identity.buildNumber!==expected.buildNumber)
    throw Error('Git identity changed before packaging');
  const files=versionedMetadata(cwd,identity);
  if(updaterPublicKey) {
    if (!identity.tag) throw Error('Updater requires an exact release tag');
    const config=JSON.parse(files['config/release.json']);
    files['config/release.json']=JSON.stringify({...config,updateMode:'github',updaterPublicKey},null,2)+'\n';
  }
  return stageSource(cwd,directory,files,['src-tauri/resources']);
}

// The desktop sources are identical on both platforms. Windows seals its
// native resources after building the worker from the versioned source.
export function stageSource(cwd,directory,files,additional) {
  const out=join(directory,'source');
  mkdirSync(out,{mode:0o700});
  for(const path of ['crates','rust-toolchain.toml','client','shared','config',...frontendEntries,'vite.config.ts','tsconfig.json','tools/version.mjs','tools/version.d.mts',
    'src-tauri/src','src-tauri/build.rs','src-tauri/examples','src-tauri/icons','src-tauri/instructions',
    'src-tauri/certificates','src-tauri/capabilities','src-tauri/permissions','src-tauri/tauri.windows.conf.json',
    'src-tauri/entitlements',...additional]){
    cpSync(join(cwd,path),join(out,path),{recursive:true,force:false,errorOnExist:true});
  }
  for(const [file,text] of Object.entries(files))writeFileSync(join(out,file),text);
  return out;
}
