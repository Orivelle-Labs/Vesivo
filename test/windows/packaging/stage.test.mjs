import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { versionIdentity } from '../../../tools/version.mjs';
import { candidateIdentity, candidateMetadata, trialVersions } from '../../../tools/windows/stage.mjs';

const git = versionIdentity('a'.repeat(40),'237',[]);
const host = { GITHUB_ACTIONS:'true', GITHUB_REPOSITORY:'Orivelle-Labs/Vesivo',
  RUNNER_ENVIRONMENT:'github-hosted', RUNNER_OS:'Windows', RUNNER_ARCH:'X64' };

test('desktop packaging keeps a traceable engineering version and no release credentials', () => {
  const current = candidateIdentity(git,undefined,{});
  const files = candidateMetadata(current);
  assert.equal(current.version, '0.0.237');
  assert.equal(current.rehearsal, false);
  const config = JSON.parse(files['config/release.json']);
  assert.equal(config.updateMode, 'manual');
  assert.equal(config.distribution, 'engineering-only');
  assert.equal(config.version, current.version);
  assert.equal(config.sourceCommit, git.commit);
  assert.equal(config.architecture, 'x86_64');
  assert.equal(config.signing, undefined);
  assert.equal(config.updaterPublicKey, undefined);
  assert.equal(JSON.parse(files['src-tauri/tauri.conf.json']).version,current.version);
  assert.equal(files['Cargo.lock'].match(/name = "vesivo(?:-core|-worker)?"\r?\nversion = "0\.0\.237"/g).length,3);
  assert.equal(JSON.parse(readFileSync('config/release.json')).version,'0.0.0');
});

test('synthetic packaging versions cannot be selected outside the disposable rehearsal', () => {
  for (const version of trialVersions) {
    assert.equal(candidateIdentity(git,version,host).rehearsal,true);
    for (const key of Object.keys(host)) {
      assert.throws(() => candidateIdentity(git,version,{...host,[key]:''}));
    }
  }
  assert.throws(() => candidateIdentity({...git,tag:'v1.2.9'},undefined,host));
  assert.throws(() => candidateIdentity(git,'1.2.9',host));
  assert.throws(() => candidateIdentity({...git,version:'0.0.65536'},undefined,host));
});
