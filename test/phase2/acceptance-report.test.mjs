import test from 'node:test';
import assert from 'node:assert/strict';
import { privacyErrors, REQUIRED, CONDITIONAL, validateReport } from '../../tools/phase2/acceptance.mjs';

const report = () => ({ schemaVersion: 1, phase: 2, status: 'complete', review: { independent: true, blockingOpen: 0 }, gaps: [], cases: [...REQUIRED, ...CONDITIONAL].map(x => ({ id: x.id, status: 'passed', sources: [...x.sources], checkedAt: '2026-11-23T10:00:00.000Z', observed: 'Synthetic validator test, not acceptance evidence', evidence: ['evidence/phase2/synthetic-check.json'] })) });
const conditionalScope = requirement => ({ id: requirement.conditionId, resolution: requirement.resolution, clause: requirement.clause, record: 'docs/phase2/acceptance.md', anchor: requirement.anchor, actualCalls: 0, limitation: 'Synthetic scope record only; no real validation or service calls are claimed.' });
function withDocumentedConditions() {
  const r = report();
  for (const requirement of CONDITIONAL) Object.assign(r.cases.find(item => item.id === requirement.id), { status: 'not_run', sources: [], checkedAt: undefined, evidence: ['docs/phase2/acceptance.md'], conditionalScope: conditionalScope(requirement) });
  return r;
}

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

test('only the three documented original conditional validations may stay not_run with zero calls', () => {
  const r = withDocumentedConditions(); const result = validateReport(r, { gate: true });
  assert.equal(result.ok, true); assert.equal(result.gatePassed, true);
  for (const requirement of CONDITIONAL) assert.equal(r.cases.find(item => item.id === requirement.id).status, 'not_run');
});

test('a conditional scope cannot exempt mandatory app, Keychain/native model, GUI connection, data, visual or sleep evidence', () => {
  for (const id of ['app.standalone', 'connection.gui', 'model.guiPersistence', 'data.guiPersistence', 'visual.native', 'lifecycle.sleepWake']) {
    const r = withDocumentedConditions(); const item = r.cases.find(c => c.id === id);
    item.status = 'not_run'; item.conditionalScope = conditionalScope(CONDITIONAL[0]);
    const result = validateReport(r, { gate: true }); assert.equal(result.gatePassed, false);
    assert.match(result.errors.join('\n'), /mandatory.*cannot be conditionally exempted/);
  }
});

test('undocumented, mismatched, nonzero-call and failed conditional checks cannot pass the gate', () => {
  for (const change of [item => { delete item.conditionalScope; }, item => { item.conditionalScope.resolution = 'arbitrary-waiver'; }, item => { item.conditionalScope.actualCalls = 1; }, item => { item.status = 'failed'; }, item => { item.conditionalScope.record = 'docs/phase2/unrelated.md'; }, item => { item.conditionalScope.anchor = 'unrelated-scope'; }, item => { item.conditionalScope.limitation = ''; }, item => { item.evidence = []; }]) {
    const r = withDocumentedConditions(); change(r.cases.find(c => c.id === 'model.realEndpoint'));
    assert.equal(validateReport(r, { gate: true }).gatePassed, false);
  }
});

test('conditional metadata alone cannot replace the actual owning scope document', () => {
  const r = withDocumentedConditions();
  const result = validateReport(r, { gate: true, repoRoot: '/__vesivo_synthetic_nonexistent_repository__' });
  assert.equal(result.gatePassed, false);
  for (const requirement of CONDITIONAL) assert.ok(result.errors.some(error => error.startsWith(requirement.id) && error.includes('not documented in the owning record')));
});

test('conditional cases cannot disappear and arbitrary required/exempt flags cannot redefine a completion gate', () => {
  const r = withDocumentedConditions(); r.cases = r.cases.filter(c => c.id !== 'connection.firstUse');
  assert.equal(validateReport(r, { gate: true }).gatePassed, false);
  const flagged = withDocumentedConditions(); flagged.cases.find(c => c.id === 'app.standalone').required = false;
  assert.equal(validateReport(flagged, { gate: true }).gatePassed, false);
  const unknown = withDocumentedConditions(); unknown.cases.push({ id: 'arbitrary.native', status: 'not_run', sources: [], observed: 'Synthetic extra case', evidence: ['docs/phase2/acceptance.md'], conditionalScope: conditionalScope(CONDITIONAL[0]) });
  assert.equal(validateReport(unknown, { gate: true }).gatePassed, false);
});

test('claimed passing conditional checks still require their actual native/real service evidence source', () => {
  const r = report(); r.cases.find(c => c.id === 'model.realEndpoint').sources = ['offline'];
  assert.equal(validateReport(r, { gate: true }).gatePassed, false);
});
