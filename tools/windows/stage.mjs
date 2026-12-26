import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { resolveVersion, stageSource, versionedMetadata } from '../version.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const windows = 'windows-x86_64';
export const trialVersions = Object.freeze(['1.2.99', '1.3.0']);

export function candidateIdentity(git, trial, env) {
  if (git.tag) throw Error('A Windows candidate cannot be built from a release tag');
  if (trial && (!trialVersions.includes(trial) || env.GITHUB_ACTIONS !== 'true' ||
      env.GITHUB_REPOSITORY !== 'Orivelle-Labs/Vesivo' || env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
      env.RUNNER_OS !== 'Windows' || env.RUNNER_ARCH !== 'X64')) {
    throw Error('Version rehearsals are restricted to the disposable Windows job');
  }
  const version = trial || git.version;
  if (!/^\d+\.\d+\.\d+$/.test(version) || version.split('.').some(x => Number(x) > 65535)) {
    throw Error('Invalid Windows file version');
  }
  return { ...git, version, platform:windows, engineeringOnly:true, rehearsal:Boolean(trial) };
}

export function candidateMetadata(identity) {
  const metadata = versionedMetadata(root, identity);
  const mac = JSON.parse(metadata['config/release.json']);
  if (mac.updateMode !== 'manual' || mac.bundleIdentifier !== 'app.vesivo.client' ||
      mac.resourceProtocolVersion !== 5 || mac.updaterPublicKey) throw Error('Unexpected release template');
  // This is a build input in the isolated staging tree. No updater URL,
  // private key, macOS certificate or entitlements belong in the Windows host.
  const config = {
    schemaVersion:mac.schemaVersion, version:mac.version, buildNumber:mac.buildNumber,
    bundleIdentifier:mac.bundleIdentifier, resourceProtocolVersion:mac.resourceProtocolVersion,
    distribution:'engineering-only', architecture:'x86_64', updateMode:'manual',
    sourceCommit:identity.commit,
  };
  metadata['config/release.json'] = JSON.stringify(config, null, 2) + '\n';
  return metadata;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.platform !== 'win32' || process.arch !== 'x64' || process.argv.length > 3) {
    throw Error('A Windows x64 build host is required');
  }
  const git = (...args) => execFileSync('git', args, { cwd:root, encoding:'utf8' }).trim();
  if (git('status','--porcelain','--untracked-files=normal')) throw Error('A clean source tree is required');
  const identity = candidateIdentity(resolveVersion(root), process.argv[2], process.env);
  const base = join(root,'.local','windows');
  mkdirSync(base,{recursive:true});
  const directory = mkdtempSync(join(base, identity.version + '-'));
  const source = stageSource(root,directory,candidateMetadata(identity),['test/github/updater-wire.json','test/windows/release/dual-wire.json']);
  if (git('rev-parse','HEAD') !== identity.commit) throw Error('Source changed during staging');
  console.log(JSON.stringify({ ...identity, directory, source }));
}
