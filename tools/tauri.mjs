import { copyFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { join, resolve } from 'node:path';
import { assertPreparedResources } from './phase4/integrity.mjs';
import { writeNotices } from './phase4/notices.mjs';
import { resolveVersion } from './version.mjs';
import { prepareWorker, installWorker } from './phase4/rust-worker.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const args = process.argv.slice(2);
const env = { ...process.env, CARGO_TARGET_DIR: resolve(process.env.CARGO_TARGET_DIR || join(root, 'target')) };
function run(bin, argv) {
  const result = spawnSync(bin, argv, { env, stdio: 'inherit', cwd: root });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const profile = args[0] === 'dev' || args.includes('--debug') ? 'debug' : 'release';
let helper;
if (['dev', 'build'].includes(args[0])) {
  const { version, buildNumber, tag } = resolveVersion();
  if (tag) throw Error('Use the signed release workflow for tagged builds');
  assertPreparedResources(join(root, 'src-tauri/resources'));
  const separator = args.indexOf('--');
  args.splice(separator < 0 ? args.length : separator, 0, '--config',
    JSON.stringify({ version, bundle: { macOS: { bundleVersion: buildNumber } } }));
  helper = prepareWorker(root, env, run, undefined, profile);
}
run(process.execPath, [join(root, 'node_modules/@tauri-apps/cli/tauri.js'), ...args]);
if (args[0] === 'build' && !args.includes('--no-bundle')) {
  const app = join(env.CARGO_TARGET_DIR, profile, 'bundle/macos/Vesivo.app');
  installWorker(app, helper, env);
  assertPreparedResources(join(app, 'Contents/Resources/resources'));
  writeNotices(join(app, 'Contents/Resources/THIRD-PARTY-NOTICES.txt'));
  copyFileSync(join(root, 'docs/phase4/user/guide.md'), join(app, 'Contents/Resources/Vesivo-Guide.md'));
  run('/usr/bin/codesign', ['--force', '-s', '-', '--timestamp=none', app]);
}
