/** Executes only the phase-two synthetic/offline Node suite and publishes a redacted summary. */
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const tests = readdirSync(join(root, 'test/phase2')).filter(name => name.endsWith('.test.mjs')).sort().map(name => `test/phase2/${name}`);
const source = [];
for (const dir of ['src/client', 'test/phase2']) for (const name of readdirSync(join(root, dir)).sort()) if (/\.(?:mjs|js)$/.test(name)) source.push(`${dir}/${name}`);
source.push('src/contracts.js', 'src/cli/adapter.js', 'src/state/store.js', 'src/messages/poller.js', 'shared/ipc.ts');
const digest = createHash('sha256');
for (const path of [...source].sort()) digest.update(path).update('\0').update(readFileSync(join(root, path))).update('\0');
// Development evidence follows the already selected developer Git. This avoids macOS's
// /usr/bin/git Xcode shim without accepting a license or changing system selection.
const git = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' });
const sourceDirty = spawnSync('git', ['status', '--porcelain', '--', 'src/client', 'src/cli/adapter.js', 'src/state/store.js', 'src/messages/poller.js', 'shared/ipc.ts', 'test/phase2'], { cwd: root, encoding: 'utf8' });
const env = { ...process.env }; delete env.VESIVO_TEST_PRODUCT_ROOT;
const started = performance.now();
const execution = tests.length ? spawnSync(process.execPath, ['--no-warnings', '--test', '--test-reporter=tap', ...tests], { cwd: root, env, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024, timeout: 90000 }) : { status: 1, stdout: '' };
const count = name => { const match = execution.stdout?.match(new RegExp(`^# ${name} (\\d+)$`, 'm')); return match ? Number(match[1]) : null; };
const counts = { tests: count('tests'), passed: count('pass'), failed: count('fail'), cancelled: count('cancelled'), skipped: count('skipped'), todo: count('todo') };
const sourceRevision = git.status === 0 && /^[a-f0-9]{40}$/.test(git.stdout?.trim() ?? '') ? git.stdout.trim() : null;
const metadataAvailable = sourceRevision !== null && sourceDirty.status === 0;
const passed = metadataAvailable && execution.status === 0 && counts.tests > 0 && counts.passed === counts.tests && counts.failed === 0 && counts.cancelled === 0 && counts.skipped === 0 && counts.todo === 0;
const report = {
  schemaVersion: 1, phase: 2, evidenceType: 'offline', status: passed ? 'passed' : 'failed', checkedAt: new Date().toISOString(),
  command: 'node --no-warnings --test --test-reporter=tap test/phase2/*.test.mjs', nodeVersion: process.version,
  sourceRevision,
  sourceDirty: sourceDirty.status !== 0 || !!sourceDirty.stdout?.trim(), sourceDigestSha256: digest.digest('hex'),
  durationMs: Math.round(performance.now() - started), counts, files: tests,
  scope: 'Actual client service/worker and locked contract code, synthetic adapters, secure-memory substitutes and isolated project data only.',
  realOperations: { feishuCalls: 0, remoteModelCalls: 0, keychainOperations: 0, sentMessages: 0 },
  limitations: ['Does not prove macOS app launch or lifecycle.', 'Does not prove actual Keychain or real Feishu/model connection.', 'Subprocess raw output and fixture bodies are intentionally not published.'],
};
const destination = join(root, 'evidence/phase2/offline-run.json'); mkdirSync(dirname(destination), { recursive: true });
writeFileSync(destination, JSON.stringify(report, null, 2) + '\n');
process.stdout.write(JSON.stringify({ status: report.status, evidenceType: report.evidenceType, counts, evidence: relative(root, destination) }) + '\n');
process.exitCode = passed ? 0 : 1;
