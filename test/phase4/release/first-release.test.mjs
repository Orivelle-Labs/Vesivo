import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { ROOT, readJSON } from '../../../tools/phase4/integrity.mjs';
import { firstRelease, receiptMatches } from '../../../tools/phase4/first-release.mjs';

const historical = join(ROOT, 'evidence/phase4/acceptance.json');
const digests = ['native', 'manifest', 'dmg', 'update', 'signature', 'latest'];
const binding = Object.fromEntries(digests.map((name, i) => [name + 'Sha256', String(i).repeat(64)]));
const write = (path, data) => writeFileSync(path, JSON.stringify(data));
async function fixture(t) {
  const parent = join(ROOT, '.local/phase4-test');
  mkdirSync(parent, { recursive: true, mode: 0o700 });
  const root = mkdtempSync(join(parent, 'first-release-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const init = await firstRelease('--init', root);
  const path = join(root, init.report), plan = readJSON(path);
  function proof(id) {
    return { schemaVersion: plan.schemaVersion, scopeId: plan.scopeId, candidate: plan.candidate,
      caseId: id, checks: plan.cases.find(c => c.id === id).checks,
      status: 'passed', actual: true, simulated: false, observed: 'Isolated receipt validation fixture' };
  }
  return { root, init, path, plan, proof, check: (mode = '--check') => firstRelease(mode, root) };
}

test('first release creates a private pending ledger without writing or adopting build 27', async t => {
  const old = readFileSync(historical);
  const { root, init, path, plan, check } = await fixture(t);
  assert.equal(init.ok, true); assert.equal(init.gate, false); assert.equal(init.complete, false);
  assert.equal(plan.candidate.version, '1.0.0'); assert.equal(plan.candidate.updateMode, 'github');
  assert.equal(init.report, `.local/first-release/1.0.0/${plan.candidate.sourceCommit}/acceptance.json`);
  assert.ok(plan.cases.every(row => row.status === 'not_run'));
  assert.deepEqual(init.pending, ['engineering', 'clean_install', 'feishu', 'api_key', 'chatgpt_loopback',
    'agent', 'signing', 'update_schedule', 'update_recovery', 'independent_review']);
  assert.deepEqual(await check(), init);
  const gate = await check('--gate');
  assert.equal(gate.ok, false); assert.equal(gate.complete, false);
  assert.ok(gate.errors.includes('Missing signed release run'));
  assert.ok(gate.errors.includes('Incomplete first-release checks'));
  if (init.currentTag !== 'v1.0.0') assert.ok(gate.errors.some(e => e.includes('v1.0.0')));
  await assert.rejects(firstRelease('--init', root), { code: 'EEXIST' });
  assert.deepEqual(readJSON(path), plan);
  writeFileSync(path, old);
  assert.equal((await check()).ok, false);
  assert.deepEqual(readFileSync(historical), old);
});

test('first release rejects an altered source, removed updater checks and duplicated or waived rows', async t => {
  const { path, plan, check } = await fixture(t);
  for (const alter of [
    v => v.candidate.sourceCommit = '0'.repeat(40), v => v.candidate.sourceTree = '1'.repeat(40),
    v => v.candidate.version = '0.0.69', v => v.candidate.buildNumber = '0',
    v => v.candidate.updateMode = 'manual', v => v.publiclyReleased = true,
    v => v.cases.pop(), v => v.cases[2] = v.cases[1], v => v.cases[0].status = 'waived',
    v => v.cases.find(c => c.id === 'update_schedule').checks.pop(),
    v => v.cases.find(c => c.id === 'update_schedule').checks.splice(2, 2),
    v => v.cases.find(c => c.id === 'feishu').checks.splice(3, 1),
    v => v.cases.find(c => c.id === 'chatgpt_loopback').id = 'codex_real',
    v => v.cases[3].receipt = '../../../evidence/phase4/acceptance.json',
  ]) {
    const copy = structuredClone(plan); alter(copy); write(path, copy);
    assert.equal((await check()).ok, false);
  }
  plan.cases[0].status = 'failed'; plan.cases[3].status = 'skipped';
  write(path, plan);
  assert.equal((await check()).ok, true);
  assert.equal((await check('--gate')).ok, false);
});

test('source-only work may be recorded separately from the real package and model receipts', async t => {
  const { path, plan, proof, check } = await fixture(t);
  const row = plan.cases[0]; row.status = 'passed'; write(path, plan);
  assert.equal((await check()).ok, false);
  write(join(dirname(path), row.receipt), proof(row.id));
  assert.equal((await check()).ok, true);
  assert.equal((await check()).pending.includes(row.id), false);
  for (const c of plan.cases.slice(1)) {
    c.status = 'passed'; write(join(dirname(path), c.receipt), { ...proof(c.id), binding });
  }
  write(path, plan);
  const gate = await check('--gate');
  assert.equal(gate.complete, false);
  for (const c of plan.cases.slice(1)) assert.ok(gate.errors.includes('Missing or mismatched receipt: ' + c.id));
  plan.run = '../old-package'; write(path, plan);
  assert.ok((await check()).errors.some(e => e.includes('updater assets')));
});

test('first-release receipts require explicit current evidence and all six immutable digests', async t => {
  const { plan, proof } = await fixture(t);
  const id = 'chatgpt_loopback', base = { ...proof(id), binding };
  const matches = changes => receiptMatches({ ...base, ...changes }, id, plan.candidate, binding);
  assert.equal(matches({}), true);
  for (const changes of [{ actual: false }, { simulated: true }, { status: 'not_run' }, { observed: '' },
    { caseId: 'codex_real' }, { checks: [] }, { scopeId: 'phase4-self-signed-20261125' },
    { candidate: { ...plan.candidate, buildNumber: '0' } }]) assert.equal(matches(changes), false);
  for (const key of Object.keys(binding)) assert.equal(matches({ binding: { ...binding, [key]: 'f'.repeat(64) } }), false);
  const review = { ...proof('independent_review'), binding, nonAuthor: true, blockingOpen: 0 };
  assert.equal(receiptMatches(review, review.caseId, plan.candidate, binding), true);
  for (const changes of [{ nonAuthor: false }, { blockingOpen: 1 }])
    assert.equal(receiptMatches({ ...review, ...changes }, review.caseId, plan.candidate, binding), false);
});

test('first-release evidence cannot be redirected through symlinks', async t => {
  const { path, plan, proof, check } = await fixture(t);
  plan.cases[0].status = 'passed'; write(path, plan);
  const elsewhere = join(dirname(path), 'elsewhere.json');
  write(elsewhere, proof('engineering'));
  symlinkSync(elsewhere, join(dirname(path), plan.cases[0].receipt));
  assert.equal((await check()).ok, false);
});
