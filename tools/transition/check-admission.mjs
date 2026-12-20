// Exercise staged host checks only in private test copies. Production trust,
// resources and the original app stay untouched. Run T, R and legacy in order.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { appendFileSync, copyFileSync, cpSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { stableFixture } from './stable-fixture.mjs';
import { ROOT, readJSON, inventory } from '../phase4/integrity.mjs';

const [run, phase] = process.argv.slice(2);
assert.match(run, /^[a-z0-9-]{1,48}$/);
assert(['T', 'R', 'legacy', 'stable-T', 'stable-R'].includes(phase));
const stable = phase.startsWith('stable-');
const kind = phase.endsWith('R') ? 'R' : 'T';
const root = join(ROOT, '.local', run);
const name = join(root, kind);
assert.equal(realpathSync(name), name);
const proof = readJSON(join(name, 'engineering.json'));
assert.equal(proof.version, kind === 'T' ? '1.1.0' : '1.2.0');
assert.equal(proof.distribution, 'engineering-only');
assert.equal(proof.releaseReady, false);
assert.equal(proof.provisional, false);
assert.deepEqual(Object.fromEntries(inventory(join(name, 'Vesivo.app')).files), proof.files);
if (kind === 'R') assert.equal(readJSON(join(root, 'T/engineering.json')).commit, proof.commit);
const stage = join(root, 'acceptance-' + phase);
mkdirSync(stage, { mode: 0o700 });
cpSync(join(name, 'source'), stage, { recursive: true, errorOnExist: true, force: false });
mkdirSync(join(stage, 'test/github'), { recursive: true });
copyFileSync(join(ROOT, 'test/github/updater-wire.json'), join(stage, 'test/github/updater-wire.json'));
const src = join(stage, 'src-tauri/src');
const env = { ...process.env, VESIVO_WORKER_SHA256: proof.workerSha256 };
let filter;
if (phase === 'legacy') {
  // Compile the exact original extractor, certificate checks and trust config.
  // A signed 1.0.0 app must pass. The ad-hoc host must fail the same verifier.
  env.VESIVO_TEST_ORIGINAL = realpathSync(resolve(process.env.VESIVO_TEST_ORIGINAL));
  const old = path => execFileSync('git', ['show', '15aeb373d7bb4ab39020ae0725fcdb89425a4500:' + path],
    { cwd: ROOT, encoding: 'utf8' });
  const original = old('src-tauri/src/update_install.rs');
  const start = original.indexOf('fn extract(');
  const end = original.indexOf('fn swap(');
  assert(start > 0 && end > start && original.slice(start, end).includes('fn verify_bundle('));
  writeFileSync(join(src, 'original-release.json'), old('config/release.json'), { flag: 'wx' });
  writeFileSync(join(src, 'original-verifier.rs'), 'use super::*;\nconst CONFIG: &str = include_str!("original-release.json");\n'
    + original.slice(start, end) + '\ninclude!("acceptance-legacy.rs");\n', { flag: 'wx' });
  copyFileSync(new URL('acceptance-legacy.rs', import.meta.url), join(src, 'acceptance-legacy.rs'));
  appendFileSync(join(src, 'update_install.rs'), '\n#[cfg(test)]\n#[path="original-verifier.rs"]\nmod original_verifier;\n');
  filter = 'original_verifier::engineering_bridge_cannot_pass_original_gate';
} else {
  if (phase === 'stable-T') stableFixture(root);
  if (stable) {
    const dir = join(root, 'v1-source/src-tauri/src/takeover/tests');
    for (const file of ['legacy-client.sql', 'legacy-messages.sql']) {
      copyFileSync(join(dir, file), join(src, 'takeover/tests', file));
    }
    copyFileSync(join(dir, 'expected-key.txt'), join(src, 'stable-key.txt'));
    appendFileSync(join(src, 'worker.rs'), '\n#[cfg(test)]\nconst FIXTURE: (&str, &str) = ("stable-data", include_str!("stable-key.txt"));\n');
  } else {
    appendFileSync(join(src, 'worker.rs'), '\n#[cfg(test)]\nconst FIXTURE: (&str, &str) = ("synthetic", "3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de");\n');
  }
  copyFileSync(new URL('acceptance-start.rs', import.meta.url), join(src, 'admission.rs'));
  appendFileSync(join(src, 'worker.rs'), '\n#[cfg(test)]\n#[path="admission.rs"]\nmod admission;\n');
  filter = 'admission::candidate_opens_legacy_store';
}
const result = execFileSync('cargo', ['test', '--locked', '--offline', '--manifest-path', join(stage, 'src-tauri/Cargo.toml'),
  '--lib', '--message-format', 'short', filter, '--', '--nocapture'], { cwd: ROOT, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
process.stdout.write(result);
assert.match(result, /test result: ok\. 1 passed; 0 failed; 0 ignored;/);
