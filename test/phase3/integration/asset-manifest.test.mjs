import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { chmodSync,mkdirSync,mkdtempSync,readFileSync,rmSync,writeFileSync } from 'node:fs';
import { dirname,join,resolve } from 'node:path';
import { inspectResources } from '../../../tools/phase3/acceptance-bundle.mjs';
const hash=x=>createHash('sha256').update(x).digest('hex');
function fixture(t){
 mkdirSync('.local/phase3-test',{recursive:true,mode:0o700});const dir=mkdtempSync(resolve('.local/phase3-test','assets-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));const review=JSON.parse(readFileSync('config/phase3-assets.json'));
 const paths=['runtime/node','cli/lark-cli','worker/package.json','worker/config/cli-lock.json','worker/config/runtime-lock.json','worker/config/phase3-assets.json','licenses/node-LICENSE','licenses/lark-cli-LICENSE',...review.reviewedSources.map(p=>'worker/'+p)];
 const files=paths.map(path=>{const target=join(dir,path);mkdirSync(dirname(target),{recursive:true});const executable=path==='runtime/node'||path==='cli/lark-cli';let data=path==='worker/config/phase3-assets.json'?JSON.stringify(review):'{}\n';if(executable){data=Buffer.alloc(32);data.writeUInt32LE(0xfeedfacf);data.writeUInt32LE(0x0100000c,4);}writeFileSync(target,data);if(executable)chmodSync(target,0o755);return{path,sha256:hash(data),...(executable?{executable:true}:{})};});
 const manifest={schemaVersion:2,phase:3,nodeVersion:'v24.18.0',cliVersion:'1.0.100',files};const save=()=>writeFileSync(join(dir,'manifest.json'),JSON.stringify(manifest));save();return{dir,manifest,save,options:{phase:3,reviewedSources:review.reviewedSources}};
}
test('phase-three static checker requires the complete reviewed agent tool path while historical phase-two exclusion stays closed',t=>{
 const f=fixture(t);const r=inspectResources(f.dir,f.options);assert.equal(r.ok,true);assert.equal(r.launched,false);assert.equal(inspectResources(f.dir).ok,false);
 f.manifest.files=f.manifest.files.filter(x=>x.path!=='worker/src/messages/send-service.js');f.save();assert.equal(inspectResources(f.dir,f.options).ok,false);
});
test('phase-three tamper checks reject replaced manifests and extra reviewed-by-name-only sources',t=>{
 const f=fixture(t),trusted=hash(readFileSync(join(f.dir,'manifest.json')));const path='worker/src/agent/unreviewed.mjs';writeFileSync(join(f.dir,path),'export {}');f.manifest.files.push({path,sha256:hash('export {}')});f.save();const r=inspectResources(f.dir,{...f.options,expectedManifestDigest:trusted});assert.equal(r.ok,false);assert.match(r.errors.join('\n'),/manifest differs/);assert.match(r.errors.join('\n'),/unreviewed source/);
});
