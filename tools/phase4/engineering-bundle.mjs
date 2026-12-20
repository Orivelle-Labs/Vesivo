/** Build validation for the explicitly unsigned engineering app, never release acceptance. */
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import { inspectBundle } from '../phase2/acceptance-bundle.mjs';
import { phase3Options } from '../phase3/acceptance-bundle.mjs';
import { ROOT, inventory, expectedDirectories, expectedResourcePaths, readPlist, releaseConfig, hash, readJSON } from './integrity.mjs';

export function inspectEngineeringApp(app) {
  const result=inspectBundle(app,phase3Options()), errors=[...result.errors], c=releaseConfig();
  let files=[];
  try {
    const p=readPlist(join(app,'Contents/Info.plist'));
    if(p.CFBundleIdentifier!==c.bundleIdentifier||p.CFBundleShortVersionString!==c.version||String(p.CFBundleVersion)!==c.buildNumber||p.LSEnvironment!==undefined)errors.push('Engineering metadata or environment mismatch');
    const manifest=readFileSync(join(app,'Contents/Resources/resources/manifest.json'));
    const binary=readFileSync(join(app,'Contents/MacOS/vesivo'));
    if(!binary.includes(manifest))errors.push('Engineering executable does not embed the exact prepared manifest');
    if(binary.includes(Buffer.from(resolve(ROOT)))||binary.includes(Buffer.from('localhost:1428'))||binary.includes(Buffer.from('127.0.0.1:1428')))errors.push('Engineering executable retains build paths or development configuration');
    const inv=inventory(app),expected=new Set(['Contents/Info.plist','Contents/Helpers/vesivo-worker','Contents/MacOS/vesivo','Contents/Resources/Vesivo.icns','Contents/Resources/THIRD-PARTY-NOTICES.txt','Contents/Resources/Vesivo-Guide.md','Contents/Resources/resources/manifest.json',...expectedResourcePaths().map(x=>'Contents/Resources/resources/'+x)]),dirs=expectedDirectories(expected);
    const helper=inv.files.get('Contents/Helpers/vesivo-worker');
    if(!helper?.executable||!binary.includes(Buffer.from(helper.sha256)))errors.push('Rust worker not bound to host');
    if(inv.files.size!==expected.size||[...expected].some(x=>!inv.files.has(x))||inv.directories.size!==dirs.size||[...dirs].some(x=>!inv.directories.has(x)))errors.push('Unexpected engineering app file or directory');
    for(const path of readJSON(join(ROOT,'config/phase3-assets.json')).reviewedSources)if(inv.files.get('Contents/Resources/resources/worker/'+path)?.sha256!==hash(readFileSync(join(ROOT,path))))errors.push('Engineering worker differs from source');
    if(inv.files.get('Contents/Resources/Vesivo.icns')?.sha256!==hash(readFileSync(join(ROOT,'src-tauri/icons/Vesivo.icns')))||inv.files.get('Contents/Resources/Vesivo-Guide.md')?.sha256!==hash(readFileSync(join(ROOT,'docs/phase4/user/guide.md'))))errors.push('Engineering guide or icon differs from owning source');
    files=[...inv.files].map(([path,data])=>({path,...data}));
  } catch {errors.push('Engineering package could not be inspected');}
  const source=spawnSync('git',['rev-parse','HEAD'],{cwd:ROOT,encoding:'utf8'});
  return {...result,ok:errors.length===0,status:'unsigned_engineering_only',releaseReady:false,launched:false,sourceCommit:source.status===0?source.stdout.trim():null,version:c.version,buildNumber:c.buildNumber,files,errors};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{if(!process.argv[2]?.endsWith('.app'))throw Error('App path required');const result=inspectEngineeringApp(resolve(process.argv[2]));console.log(JSON.stringify(result,null,2));process.exitCode=result.ok?0:1;}catch{console.error('Engineering app prerequisites missing; no release artifact was verified');process.exitCode=1;}}
