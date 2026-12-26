import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { checks, verify } from '../receipts.mjs';
import { trialVersions } from '../../../tools/windows/stage.mjs';

const commit = 'a'.repeat(40);
const sha = 'b'.repeat(64);
const other = 'c'.repeat(64);
const common = kind => ({
  os: 'Microsoft Windows NT 10.0.26100.0', commit, step: 'complete', status: 'passed',
  live_login: 'not_tested', cleanup_errors: [], checks: [...checks[kind]],
});
const pins = JSON.parse(readFileSync('config/windows-assets.json'));

function native(kind) {
  return {
    ...common(kind), scope: 'offline_windows_' + kind, worker_sha256: sha,
    probe_sha256: other, cli_sha256: pins.binarySha256, installer: 'not_tested',
    system_profile: 'retained_by_windows_until_vm_disposal',
    ...(kind === 'desktop' && { desktop_sha256: 'd'.repeat(64) }),
  };
}

test('both native receipts require the pinned CLI, production worker and successful cleanup', () => {
  for (const kind of ['service','desktop']) {
    const receipt = native(kind);
    assert.deepEqual(verify(kind,commit,receipt), { [kind]: receipt });
    for (const missing of ['final_inventory_empty', 'service_unregistered', 'desktop_accounts_removed',
      kind === 'desktop' ? 'owner_released' : 'clear']) {
      assert.throws(() => verify(kind,commit,{...receipt,checks: receipt.checks.filter(x => x !== missing)}));
    }
    for (const extra of [{commit:'d'.repeat(40)}, {worker_sha256:other}, {cli_sha256:sha}, {cleanup_errors:['stop']},
      {live_login:'passed'}, {system_profile:'unknown'}, {raw:'private-synthetic-value'}]) {
      assert.throws(() => verify(kind,commit,{...receipt,...extra}), e => !e.message.includes('private-synthetic-value'));
    }
  }
});

function rehearsal() {
  const packageInfo = (version, sha256) => ({
    version, commit, platform:'windows-x86_64', build:'299', sha256,
    installer:`Vesivo-v${version}-windows-x86_64-setup.exe`,
    engineeringOnly:true, rehearsal:true, authenticode:false, published:false, onlineUpdates:false,
  });
  const previous = packageInfo(trialVersions[0],other);
  const candidate = packageInfo(trialVersions[1],sha);
  return [{
    ...common('installer'), previous, candidate, interactive_uac:'not_tested',
    service_hives:'windows_managed_on_disposable_runner',
  }, {
    ok:true, channel:'release.json', platforms:['darwin-aarch64','windows-x86_64'], bytes:41235,
    version:candidate.version, installer:candidate.installer, sha256:sha, signature:'ephemeral-test',
    nativeVerified:true, onlineUpdates:false, installed:false, published:false,
  }];
}

test('installation and signed rehearsal must match the same unpublished engineering package', () => {
  const [report,update] = rehearsal();
  assert.deepEqual(verify('installer',commit,report,update), {installer:report,update});
  for (const alter of [
    r => r.cleanup_errors.push('temporary_link'),
    r => r.checks.pop(),
    r => { r.checks = r.checks.filter(x => x !== 'interrupted_shortcut'); },
    r => { r.previous.sha256 = sha; },
    r => { r.candidate.commit = 'e'.repeat(40); },
    r => { r.previous.build = '101'; },
    r => { r.interactive_uac = 'passed'; },
    r => { r.candidate.published = true; },
    r => { r.candidate.debug = true; },
  ]) {
    const copy = structuredClone(report);
    alter(copy);
    assert.throws(() => verify('installer',commit,copy,update));
  }
  for (const extra of [{sha256:other},{signature:'production'},{published:true},{nativeVerified:false},
    {onlineUpdates:true},{platforms:['windows-x86_64']},{installer:'other.exe'},{bytes:0},{url:'synthetic'}]) {
    assert.throws(() => verify('installer',commit,report,{...update,...extra}));
  }
});

test('the hosted workflow can upload only validated Windows receipts and cannot publish', () => {
  const workflow = readFileSync('.github/workflows/windows.yml','utf8');
  assert.match(workflow,/permissions:\s+contents: read/);
  assert.doesNotMatch(workflow,/secrets\.|:\s*write\b|pull_request_target|environment:\s*codesign|gh release|\.pfx\b/i);
  for (const [,action] of workflow.matchAll(/uses: (\S+)/g)) assert.match(action,/^actions\/[\w/-]+@[0-9a-f]{40}$/);
  const uploads = workflow.split('      - uses: actions/upload-artifact@').slice(1);
  assert.equal(uploads.length,2);
  assert.equal(workflow.match(/run: node test\/windows\/receipts\.mjs /g)?.length,2);
  for (const [i,entry] of uploads.entries()) {
    const step = entry.split('\n      - ')[0];
    assert.doesNotMatch(step,/always\(|continue-on-error|include-hidden-files|\*\.json/);
    const files = step.split('path:')[1].split('if-no-files-found: error')[0]
      .replace('|','').trim().split(/\r?\n/).map(line => line.trim());
    assert.deepEqual(files, i ? ['evidence/windows/installer.json','evidence/windows/update.json']
      : ['evidence/windows/${{ matrix.suite }}.json']);
  }
});
