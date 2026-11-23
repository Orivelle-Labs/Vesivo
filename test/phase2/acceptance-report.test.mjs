import test from 'node:test';
import assert from 'node:assert/strict';
import { privacyErrors, REQUIRED, validateReport } from '../../tools/phase2/acceptance.mjs';

const report = () => ({ schemaVersion: 1, phase: 2, status: 'complete', review: { independent: true, blockingOpen: 0 }, gaps: [], cases: REQUIRED.map(x => ({ id: x.id, status: 'passed', sources: [...x.sources], checkedAt: '2026-11-23T10:00:00.000Z', observed: 'Synthetic validator test, not acceptance evidence', evidence: ['evidence/phase2/synthetic-check.json'] })) });

test('phase-two gate rejects missing real/native checks instead of treating an offline success as product acceptance', () => {
  const r = report();
  r.cases.find(x => x.id === 'connection.gui').sources = ['offline'];
  r.cases.find(x => x.id === 'app.standalone').status = 'not_run';
  const result = validateReport(r, { gate: true });
  assert.equal(result.ok, false);
  assert.equal(result.gatePassed, false);
  assert.match(result.errors.join('\n'), /connection.gui.*direct evidence/);
  assert.match(result.errors.join('\n'), /app.standalone.*not_run/);
});

test('honest in-progress report validates while mandatory pending work cannot pass completion', () => {
  const r = report(); r.status = 'in_progress'; r.review.independent = false;
  r.cases.forEach(x => { x.status = 'not_run'; x.evidence = []; });
  assert.equal(validateReport(r).ok, true);
  assert.equal(validateReport(r, { gate: true }).gatePassed, false);
});

test('duplicate IDs, missing requirements, unreviewed changes, and blocking external gaps prevent completion', () => {
  const r = report(); r.cases[0] = r.cases[1]; r.review.independent = false; r.review.blockingOpen = 1;
  r.gaps = [{ id: 'native-permission', blocking: true }];
  const result = validateReport(r, { gate: true });
  assert.equal(result.ok, false);
  assert.match(result.errors.join('\n'), /duplicate.*|mandatory case missing/);
  assert.match(result.errors.join('\n'), /Independent review/);
  assert.match(result.errors.join('\n'), /Blocking gap/);
});

test('a pass needs evidence and timestamp; private paths and traversal are not public evidence', () => {
  const r = report(); const item = r.cases[0]; item.checkedAt = null; item.evidence = ['.local/secret.json', 'evidence/phase2/../../private.json', '/private/proof.json'];
  const result = validateReport(r);
  assert.equal(result.ok, false);
  assert.equal(result.errors.filter(x => /unsafe evidence/.test(x)).length, 3);
  assert.match(result.errors.join('\n'), /check time/);
});

test('public report rejects credentials, raw streams, platform identifiers and one-time authorization URLs', () => {
  assert.ok(privacyErrors({ nested: { apiKey: 'fixture', stdout: 'fixture' } }).length >= 2);
  for (const value of ['oc_syntheticprivate', 'ou_syntheticprivate', 'Bearer syntheticprivatevalue', 'https://accounts.feishu.cn/verify?device_code=fixture']) assert.ok(privacyErrors(value).length > 0);
  assert.deepEqual(privacyErrors({ keyConfigured: true, accountAlias: 'account-synthetic', evidenceType: 'offline', messageCount: 0 }), []);
});

test('malformed reports return diagnostics instead of throwing', () => {
  const malformed = report(); malformed.cases[0].sources = {}; malformed.gaps = {};
  for (const r of [null, {}, { schemaVersion: 1, phase: 2, status: 'complete', cases: [null] }, malformed]) assert.equal(validateReport(r).ok, false);
});
