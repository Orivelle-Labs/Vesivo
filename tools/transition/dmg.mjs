// Local engineering media. The Finder layout must match the existing v4 DMG.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT, inventory, readJSON, hash } from '../phase4/integrity.mjs';
import { stageDmgVolume, createDmg, verifyDmgVolume } from '../phase4/dmg.mjs';

const run=process.argv[2];
assert.match(run,/^[a-z0-9-]{1,48}$/);
const t=join(ROOT,'.local',run,'R');
const proof=readJSON(join(t,'engineering.json'));
assert.equal(proof.version,'1.2.0');
assert.equal(proof.releaseReady,false);
assert.equal(proof.distribution,'engineering-only');
const app=join(t,'Vesivo.app');
const check=path=>assert.deepEqual(Object.fromEntries(inventory(path).files),proof.files);
check(app);
const dir=join(t,'media');
mkdirSync(dir,{mode:0o700});
const env={...process.env,TMPDIR:join(ROOT,'.local/tmp'),COPYFILE_DISABLE:'1',CLANG_MODULE_CACHE_PATH:join(ROOT,'.local/clang-module-cache')};
const execute=(step,program,args)=>{
  console.log(step);
  const stdio=step==='create-layout-image'?['inherit','inherit','pipe']:'inherit';
  execFileSync(program,args,{cwd:ROOT,env,stdio,timeout:240000});
};
const volume=join(dir,'volume'),dmg=join(dir,'Vesivo-1.2.0-engineering-arm64.dmg');
stageDmgVolume(volume,app);
const layout=createDmg(volume,dmg,'self-signed',execute);
const mount=mkdtempSync(join(dir,'readonly-'));
execute('verify-container','/usr/bin/hdiutil',['verify',dmg]);
execute('attach-readonly','/usr/bin/hdiutil',['attach','-readonly','-nobrowse','-noautoopen','-mountpoint',mount,dmg]);
try {
  verifyDmgVolume(mount,'self-signed',layout,execute);
  check(join(mount,'Vesivo.app'));
  execute('verify-app','/usr/bin/codesign',['--verify','--strict',join(mount,'Vesivo.app')]);
} finally {
  execute('detach-readonly','/usr/bin/hdiutil',['detach',mount]);
}
const receipt={commit:proof.commit,build:proof.build,version:proof.version,releaseReady:false,signing:proof.signing,
  archiveSha256:proof.archiveSha256,dmgSha256:hash(readFileSync(dmg)),layout,readOnlyMount:true,appFileCount:Object.keys(proof.files).length};
writeFileSync(join(dir,'verified.json'),JSON.stringify(receipt,null,2)+'\n',{flag:'wx'});
console.log(receipt);
