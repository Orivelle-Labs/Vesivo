// Public Actions artifacts must never contain an installable unsigned EXE.
// Only the recipient's public key travels to the hosted job.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash, createPublicKey, generateKeyPairSync, privateDecrypt, publicEncrypt, randomBytes } from 'node:crypto';
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { resolveVersion } from '../../../tools/version.mjs';

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const privateFile = '.local/windows/recipient.pem';
const checks = [
  'install', 'profile_fresh', 'profile_desktop', 'profile_reopen', 'profile_blocked',
  'register_second', 'profile_fresh', 'profile_foreign', 'uninstalled_preserving_profiles',
  'reinstall', 'profile_reopen', 'profile_blocked', 'uninstalled_preserving_profiles',
];

export function verifiedCandidate(identity, report, file, digest) {
  const { commit, buildNumber: build, tag, version } = identity;
  const candidate = {
    commit, build, version, platform: 'windows-x86_64', installer: `Vesivo-v${version}-windows-x86_64-setup.exe`,
    sha256: digest, engineeringOnly: true, rehearsal: false, authenticode: false, onlineUpdates: false, published: false,
  };
  if (tag || !/^[0-9a-f]{40}$/.test(commit) || !/^[1-9]\d*$/.test(build) || version !== '0.0.' + build ||
      !/^[0-9a-f]{64}$/.test(digest) || basename(file) !== candidate.installer ||
      !/^Microsoft Windows NT 10\.0\.\d{4,6}\.\d{1,6}$/.test(report?.os) ||
      !isDeepStrictEqual(report, {
        commit, os: report.os, status: 'passed', step: 'complete', checks, cleanup_errors: [],
        candidate, previous: null, live_login: 'not_tested', interactive_uac: 'not_tested',
        service_hives: 'windows_managed_on_disposable_runner',
      })) throw Error('The tested installer did not match the untagged checkout or the complete installation receipt.');
  return candidate;
}

export function recipient(encoded) {
  if (!/^[A-Za-z0-9+/]{500,900}={0,2}$/.test(encoded)) throw Error('Expected one base64 public key.');
  const key = createPublicKey({ key: Buffer.from(encoded, 'base64'), type: 'spki', format: 'der' });
  if (key.asymmetricKeyType !== 'rsa' || key.asymmetricKeyDetails.modulusLength !== 3072 ||
      key.export({ type: 'spki', format: 'der' }).toString('base64') !== encoded) throw Error('Expected an RSA-3072 public key.');
  return key;
}

function jobKey() {
  const env = process.env;
  if (env.GITHUB_REPOSITORY !== 'Orivelle-Labs/Vesivo' || env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
      env.RUNNER_OS !== 'Windows' || env.RUNNER_ARCH !== 'X64') throw Error('Expected the disposable Windows job.');
  if (env.GITHUB_EVENT_NAME === 'workflow_dispatch' && env.GITHUB_REF === 'refs/heads/develop') return recipient(env.RECIPIENT);
  if (env.GITHUB_EVENT_NAME === 'push' && env.GITHUB_REF === 'refs/heads/feature/windows-test-installer') {
    const trailer = '%(trailers:key=Vesivo-Test-Recipient,valueonly)';
    return recipient(execFileSync('git', ['log', '-1', '--format=' + trailer], { encoding: 'utf8' }).trim());
  }
  throw Error('Unexpected test installer source.');
}

function pack(file) {
  const key = jobKey();
  const identity = resolveVersion();
  if (identity.commit !== process.env.GITHUB_SHA) throw Error('The checkout changed.');
  const report = JSON.parse(readFileSync('.local/windows/receipts/installer.json', 'utf8'));
  const info = verifiedCandidate(identity, report, file, sha256(readFileSync(file)));
  const out = resolve('private-test');
  mkdirSync(out);
  const zip = join(out, 'Vesivo-Windows-x64.zip');
  const password = randomBytes(24).toString('base64url');
  console.log('::add-mask::' + password);
  const seven = join(process.env.ProgramFiles, '7-Zip', '7z.exe');
  // Avoid printing process arguments on failure. Check the same bytes after extraction.
  const run = args => spawnSync(seven, args, { cwd: dirname(file), maxBuffer: 512 * 1024 * 1024 });
  const option = '-p' + password;
  if (run(['a', '-tzip', '-mem=AES256', '-mx=0', option, zip, info.installer]).status !== 0 ||
      run(['t', '-pwrong', zip]).status !== 2) throw Error('Expected a password-protected ZIP.');
  const payload = run(['x', '-so', option, zip, info.installer]);
  if (payload.status !== 0 || sha256(payload.stdout) !== info.sha256) throw Error('Encrypted ZIP verification failed.');
  writeFileSync(join(out, 'password.enc'), publicEncrypt({ key, oaepHash: 'sha256' }, Buffer.from(password)));
  writeFileSync(join(out, 'candidate.json'), JSON.stringify(info, null, 2) + '\n');
  const summary = `Windows x64 · ${info.version} · ${info.commit}\n\n${checks.length} checks passed. Unsigned, no online updates, no Release.\n\nSHA-256: ${info.sha256}\n`;
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary);
  console.log(summary);
}

if (import.meta.main) {
  const [, , command, path] = process.argv;
  if (command === 'request') {
    const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 3072 });
    mkdirSync(dirname(privateFile), { recursive: true });
    writeFileSync(privateFile, privateKey.export({ type: 'pkcs8', format: 'pem' }), { flag: 'wx', mode: 0o600 });
    console.log(publicKey.export({ type: 'spki', format: 'der' }).toString('base64'));
  } else if (command === 'password') {
    const key = readFileSync(privateFile);
    const value = privateDecrypt({ key, oaepHash: 'sha256' }, readFileSync(path)).toString();
    if (!/^[A-Za-z0-9_-]{32}$/.test(value)) throw Error('Invalid ZIP password.');
    writeFileSync(join(dirname(privateFile), 'password.txt'), value + '\n', { flag: 'wx', mode: 0o600 });
  } else if (command === 'check') jobKey();
  else if (command === 'pack') pack(path);
  else throw Error('Expected request, check, pack or password.');
}
