import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { recipient, verifiedCandidate } from './share.mjs';

const commit = 'a'.repeat(40);
const digest = 'b'.repeat(64);
const identity = { commit, version: '0.0.100', buildNumber: '100', tag: null };
const installer = 'Vesivo-v0.0.100-windows-x86_64-setup.exe';
const candidate = {
  commit, version: '0.0.100', build: '100', platform: 'windows-x86_64', installer, sha256: digest,
  engineeringOnly: true, rehearsal: false, authenticode: false, published: false, onlineUpdates: false,
};
const report = {
  commit, os: 'Microsoft Windows NT 10.0.26100.0', step: 'complete', status: 'passed', cleanup_errors: [],
  candidate, previous: null, live_login: 'not_tested', interactive_uac: 'not_tested',
  service_hives: 'windows_managed_on_disposable_runner',
  checks: [
    'install', 'profile_fresh', 'profile_desktop', 'profile_reopen', 'profile_blocked', 'register_second',
    'profile_fresh', 'profile_foreign', 'uninstalled_preserving_profiles', 'reinstall', 'profile_reopen',
    'profile_blocked', 'uninstalled_preserving_profiles',
  ],
};

test('only an offline untagged installer with the same tested bytes and a complete cleanup can be shared', () => {
  assert.deepEqual(verifiedCandidate(identity, report, installer, digest), candidate);
  for (const changes of [
    { tag: 'v1.2.10' }, { version: '1.3.0' }, { buildNumber: '101' }, { commit: 'c'.repeat(40) },
  ]) assert.throws(() => verifiedCandidate({ ...identity, ...changes }, report, installer, digest));
  assert.throws(() => verifiedCandidate(identity, report, installer, 'c'.repeat(64)));
  assert.throws(() => verifiedCandidate(identity, report, 'another.exe', digest));
  for (const changes of [
    { previous: candidate }, { live_login: 'passed' }, { cleanup_errors: ['desktop_user'] },
    { checks: report.checks.filter(x => x !== 'profile_desktop') }, { status: 'failed' },
    ...['engineeringOnly', 'authenticode', 'published', 'onlineUpdates', 'rehearsal', 'unexpected']
      .map(name => ({ candidate: { ...candidate, [name]: !candidate[name] } })),
  ]) assert.throws(() => verifiedCandidate(identity, { ...report, ...changes }, installer, digest));
});

test('the recipient must be a single public SPKI key', () => {
  const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 3072 });
  const input = publicKey.export({ type: 'spki', format: 'der' }).toString('base64');
  assert(recipient(input).equals(publicKey));
  for (const wrong of ['', input + 'A', input + '\n' + input, 'A'.repeat(564),
    privateKey.export({ type: 'pkcs8', format: 'der' }).toString('base64')]) assert.throws(() => recipient(wrong));
});

test('the separate test job cannot publish, sign, run from PRs or upload the unencrypted installation tree', () => {
  const job = readFileSync('.github/workflows/windows-test-installer.yml', 'utf8');
  assert.match(job, /permissions:\s+contents: read/);
  assert.match(job, /persist-credentials: false\s+fetch-depth: 0/);
  assert.match(job, /branches: \[feature\/windows-test-installer\]/);
  assert.match(job, /workflow_dispatch' && github\.ref == 'refs\/heads\/develop'/);
  assert.doesNotMatch(job, /secrets\.|:\s*write\b|pull_request|tags:|gh release|environment:|always\(|continue-on-error|-Trial\b|include-hidden-files/i);
  for (const [, action] of job.matchAll(/uses: (\S+)/g)) assert.match(action, /^actions\/[\w/-]+@[0-9a-f]{40}$/);
  assert.match(job, /package\.ps1 -UnsignedEngineering\s+& [^\n]+install\.ps1 -Engineering -Candidate \$candidate\s+node [^\n]+share\.mjs pack \$candidate\.Installer/);
  const uploads = job.split('      - uses: actions/upload-artifact@').slice(1);
  assert.equal(uploads.length, 1);
  assert.match(uploads[0], /if-no-files-found: error\s+retention-days: 7/);
  assert.deepEqual(uploads[0].split('path: |')[1].split('compression-level:')[0].trim().split(/\s+/), [
    'private-test/Vesivo-Windows-x64.zip', 'private-test/password.enc', 'private-test/candidate.json',
  ]);
});
