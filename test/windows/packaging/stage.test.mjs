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

test('NSIS extraction, hashed inputs and the elevated inventory agree', () => {
  const setup = readFileSync('tools/windows/installer.nsi','utf8');
  const build = readFileSync('tools/windows/package.ps1','utf8');
  const native = readFileSync('crates/vesivo-worker/src/windows/admin/setup/files.rs','utf8');
  const entries = [...build.match(/\$entries = @\(([^)]*)\)/)[1].matchAll(/'([^']+)'/g)].map(m=>m[1]);
  const names = [...native.match(/const FILES:[^=]+= \[([^\]]+)\];/)[1].replace('HOST,','"Vesivo.exe",').matchAll(/"([^"]+)"/g)].map(m=>m[1]);
  const extracted = [...setup.split('Section "Vesivo"')[1].matchAll(/File "\$\{PAYLOAD\}\\([^"]+)"/g)].map(m=>m[1].replaceAll('\\','/'));
  assert.deepEqual([...entries,'Uninstall.exe'],names);
  assert.deepEqual(extracted.sort(),[...entries].sort());
  assert.equal(entries.length,new Set(entries).size);
  assert.match(setup,/WriteUninstaller "\$Stage\\app\\Uninstall.exe"/);
  assert.doesNotMatch(setup,/RMDir \/r|taskkill|takeown|PowerShell|ExecWait.*INSTDIR/i);
  assert.match(setup,/RequestExecutionLevel user/);
  assert.match(setup,/OpenProcessToken[^]*ExecShellWait "runas" "\$EXEPATH" "\/OwnerSid=\$OwnerSid"/);
  assert.match(setup,/LookupAccountSidW/);
  assert.match(setup,/!uninstfinalize .*\/fd SHA256 .*\/td SHA256/);
  assert.match(setup,/!uninstfinalize .*verify \/pa \/tw/);
  const steps = readFileSync('tools/windows/build.ps1','utf8');
  assert.match(steps,/Set-VesivoSignature \$Signer \$copy[^]*prepare-assets.ps1[^]*tauri\/custom-protocol[^]*Set-VesivoSignature \$Signer \$hostFile/);
  assert.doesNotMatch(steps,/windows-acceptance|Set-VesivoSignature .*lark/i);
});
