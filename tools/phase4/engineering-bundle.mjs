/** Static verification of the unsigned CI ZIP. Never a release signature. */
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { ROOT, hash, inspectApp, readJSON } from './integrity.mjs';
import { generateNotices } from './notices.mjs';
import { resolveVersion } from '../version.mjs';

export function inspectEngineeringApp(app, {
  trustedManifest = readFileSync(join(ROOT, '.local/candidate/source/src-tauri/resources/manifest.json'), 'utf8'),
  noticesSha256 = generateNotices().sha256,
} = {}) {
  const { commit, version, buildNumber } = resolveVersion();
  const supplementHashes = {
    'Contents/Resources/Vesivo-Guide.md': hash(readFileSync(join(ROOT, 'docs/phase4/user/guide.md'))),
    'Contents/Resources/THIRD-PARTY-NOTICES.txt': noticesSha256,
  };
  const result = inspectApp(app, { trustedManifest, expectedSourceCommit: commit, supplementHashes, requireSignature: false });
  const errors = [...result.errors];
  const digest = path => result.files.find(f => f.path === path)?.sha256;
  if (digest('Contents/Resources/resources/cli/lark-cli') !== readJSON(join(ROOT, 'config/cli-lock.json')).binary.sha256)
    errors.push('Engineering CLI differs from upstream lock');
  if (digest('Contents/Resources/Vesivo.icns') !== hash(readFileSync(join(ROOT, 'src-tauri/icons/Vesivo.icns'))))
    errors.push('Engineering icon differs from owning source');
  return { ...result, ok: errors.length === 0, status: 'unsigned_engineering_only', releaseReady: false,
    launched: false, sourceCommit: commit, version, buildNumber, errors };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    if (!process.argv[2]?.endsWith('.app')) throw Error('App path required');
    const result = inspectEngineeringApp(resolve(process.argv[2]));
    console.log(JSON.stringify(result, null, 2));
    process.exitCode = result.ok ? 0 : 1;
  } catch {
    console.error('Engineering app prerequisites missing; no release artifact was verified');
    process.exitCode = 1;
  }
}
