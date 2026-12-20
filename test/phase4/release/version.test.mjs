import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { versionIdentity,versionedMetadata,resolveVersion } from '../../../tools/version.mjs';
import { ROOT,releaseConfig } from '../../../tools/phase4/integrity.mjs';

const commit='abc0123'+'0'.repeat(33);
test('only one stable tag on the packaged commit can name a release',()=>{
  const dev=versionIdentity(commit,'54',['v2.5.0-rc.1','v01.3.5','v3','1.2.3','docs/v4.2.1']);
  assert.deepEqual(dev,{commit,buildNumber:'54',version:'0.0.54',tag:null,label:'开发版 · abc0123'});
  const v=versionIdentity(commit,'55',['v2.3.4','v2.3.4-rc.1']);
  assert.equal(v.version,'2.3.4');assert.equal(v.label,'v2.3.4');
  assert.throws(()=>versionIdentity(commit,'55',['v2.3.4','v3.0.0']),/Ambiguous/);
  assert.throws(()=>versionIdentity(commit,'0',[]),/positive/);
});
test('tagged and development metadata stamp only Vesivo and preserve the dependency graph',()=>{
  const before=JSON.parse(readFileSync('package-lock.json','utf8'));
  for(const refs of [['v2.3.4'],[]]){
    const identity=versionIdentity(commit,'58',refs);
    const files=versionedMetadata(ROOT,identity),pkg=JSON.parse(files['package.json']);
    const tauri=JSON.parse(files['src-tauri/tauri.conf.json']),config=JSON.parse(files['config/release.json']);
    assert.equal(pkg.version,identity.version);
    assert.equal(tauri.version,pkg.version);assert.equal(config.version,pkg.version);
    assert.equal(config.buildNumber,'58');assert.equal(tauri.bundle.macOS.bundleVersion,'58');
    const lock=JSON.parse(files['package-lock.json']);
    assert.equal(lock.version,pkg.version);assert.equal(lock.packages[''].version,pkg.version);
    lock.version=lock.packages[''].version='0.0.0';assert.deepEqual(lock,before);
    for(const name of ['vesivo-core','vesivo-worker'])assert.ok(files['Cargo.lock'].includes('name = "'+name+'"\nversion = "'+pkg.version+'"'));
    assert.ok(files['Cargo.toml'].includes('[workspace.package]\nversion = "'+pkg.version+'"'));
    for(const path of ['Cargo.lock','src-tauri/Cargo.toml']){
      assert.ok(files[path].includes('name = "vesivo"\nversion = "'+pkg.version+'"'));
    }
  }
  assert.equal(JSON.parse(readFileSync('package.json','utf8')).version,'0.0.0');
  const head=resolveVersion(),config=releaseConfig();
  assert.equal(config.version,head.version);assert.equal(config.buildNumber,head.buildNumber);
});
