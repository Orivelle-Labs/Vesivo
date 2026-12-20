import test from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { ROOT, hash, inventory, readJSON, releaseConfig } from '../../../tools/phase4/integrity.mjs';
import { actualReceiptMatches, checkAcceptance, LEGACY_SCOPE, SELF_SIGNED_SCOPE } from '../../../tools/phase4/acceptance.mjs';

const allSources = ['offline','static','signed_native','real_code_signing','real_distribution_artifact','real_macos','real_distribution','real_feishu','real_model','real_keychain','real_macos_newer','real_sleep_wake','independent_source','independent_artifact','git'];
function fixture(t, legacy = false) {
  mkdirSync(join(ROOT, '.local/phase4-test'), { recursive: true, mode: 0o700 });
  const root = mkdtempSync(join(ROOT, '.local/phase4-test/acceptance-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, bytes, executable = false) => { const full = join(root, path); mkdirSync(dirname(full), { recursive: true }); writeFileSync(full, bytes); chmodSync(full, executable ? 0o755 : 0o644); return full; };
  const json = (path, value) => put(path, JSON.stringify(value));
  const value = readJSON(join(ROOT, legacy ? 'evidence/phase4/ui/acceptance-developer-id-20261124.json' : 'evidence/phase4/acceptance.json'));
  const c = releaseConfig();
  if (legacy) { c.version = value.version; c.buildNumber = value.buildNumber; c.distribution = 'developer-id-notarized-dmg'; c.resourceProtocolVersion = 3; delete c.signing; }
  else {
    delete c.signing.publicCertificate; // Current policy pins the embedded certificate, not a source DER file.
    // Each scenario owns its synthetic progress, never the current real ledger.
    value.version = c.version;
    value.buildNumber = c.buildNumber;
    value.artifact = null;
    value.review = { independent: false, complete: false, blockingOpen: null, finalSignedArtifactReviewed: false };
    for (const item of value.cases) if (!retired(item.id)) {
      item.status = 'not_run'; item.sources = []; item.evidence = [];
    }
  }
  for (const item of value.cases) for (const path of item.evidence) put(path, path.endsWith('.json') ? '{}' : 'Synthetic owning-path fixture; no real acceptance.');
  put('docs/phase4/plan.md', 'Synthetic plan, never direct real acceptance.');
  json('config/release.json', c);
  if (!legacy) {
    const scope = readJSON(join(ROOT, 'config/release-scope.json'));
    json('config/release-scope.json', scope);
    if (scope.schemaVersion === 2) {
      json(scope.ownerAmendmentEvidence, readJSON(join(ROOT, scope.ownerAmendmentEvidence)));
      const sleep = value.cases.find(item => item.id === 'sleep_wake');
      sleep.ownerDeferred = true; sleep.evidence = [scope.ownerAmendmentEvidence];
    }
  }
  return { root, value, c, put, json, check: gate => checkAcceptance(value, { root, gate }) };
}
const retired = id => ['apple_signing', 'apple_notarization', 'macos15'].includes(id);
function claimedProof(caseId, binding) {
  return { schemaVersion: 1, phase: 4, scopeId: SELF_SIGNED_SCOPE, caseId, status: 'passed', actual: true, simulated: false, sources: allSources, nonAuthor: true, blockingOpen: 0, acceptanceCriterion: readJSON(join(ROOT, 'config/release-scope.json')).acceptanceCriteria?.[caseId], ...binding };
}
function claimCases(f, proof = false, binding = { nativeSha256: 'a'.repeat(64), manifestSha256: 'b'.repeat(64), dmgSha256: 'c'.repeat(64) }) {
  for (const item of f.value.cases) if (!retired(item.id)) {
    item.status = 'passed'; item.sources = allSources;
    item.evidence = proof ? [`evidence/${item.id}.json`] : ['docs/phase4/plan.md'];
    if (proof) f.json(item.evidence[0], claimedProof(item.id, binding));
  }
  f.value.review = { independent: true, complete: true, blockingOpen: 0, finalSignedArtifactReviewed: true };
}
function fakeSeal(f, schemaVersion = 5) {
  const signing = { kind: f.c.signing.kind, subject: f.c.signing.subject, certificateSha256: f.c.signing.certificateSha256, certificateSha1: f.c.signing.certificateSha1 };
  const manifest = JSON.stringify({ schemaVersion, phase: 4, release: { protocolVersion: schemaVersion - 2, sourceCommit: 'a'.repeat(40), signer: signing } });
  const app = 'run/Vesivo.app';
  f.put(app + '/Contents/MacOS/vesivo', 'Synthetic bytes; this is not executable native code.', true);
  f.put(app + '/Contents/Resources/resources/manifest.json', manifest);
  f.put(app + '/Contents/_CodeSignature/CodeResources', 'Synthetic signature placeholder, not a valid signature.');
  f.put('run/Vesivo.dmg', 'Synthetic container; no real code signature.');
  const receipt = { schemaVersion: 1, status: 'self_signed_sealed_acceptance_pending', readyForPublicDistribution: false, version: f.c.version, buildNumber: f.c.buildNumber, architecture: 'arm64', minimumSystemVersion: '15.0', bundleIdentifier: f.c.bundleIdentifier, sourceCommit: 'a'.repeat(40), sourceTree: 'b'.repeat(40), signing, notarization: { performed: false }, app: { path: 'Vesivo.app' }, appFiles: [...inventory(join(f.root, app)).files].map(([path, file]) => ({ path, ...file })), manifestSha256: hash(manifest), dmg: { path: 'Vesivo.dmg', sha256: hash(readFileSync(join(f.root, 'run/Vesivo.dmg'))) } };
  const save = () => f.json('run/artifact.json', receipt);
  save(); f.value.artifact = { receipt: 'run/artifact.json', dmg: 'run/Vesivo.dmg', dmgSha256: receipt.dmg.sha256 };
  return { receipt, save, binding: { nativeSha256: receipt.appFiles.find(file => file.path === 'Contents/MacOS/vesivo').sha256, manifestSha256: receipt.manifestSha256, dmgSha256: receipt.dmg.sha256 } };
}

test('legacy deferred certificate and unavailable real environments remain incomplete without breaking evidence bookkeeping', t => {
  const f = fixture(t, true), evidence = f.value;
  evidence.artifact = null; evidence.review = { independent: false, complete: false, blockingOpen: null };
  for (const item of evidence.cases) if (['apple_signing','macos15'].includes(item.id)) { item.status = 'not_run'; item.sources = []; item.evidence = []; }
  assert.equal(f.check(false).ok, true);
  const r = f.check(true); assert.equal(r.ok, false); assert.equal(r.complete, false); assert.equal(r.scopeId, LEGACY_SCOPE);
  assert.ok(r.errors.some(error => error.includes('apple_signing'))); assert.ok(r.errors.some(error => error.includes('macos15')));
});
test('legacy renaming every case passed cannot promote offline work or a plan to formal release', t => {
  const f = fixture(t, true);
  for (const item of f.value.cases) { item.status = 'passed'; item.sources = ['offline']; item.evidence = ['docs/phase4/plan.md']; }
  f.value.review = { independent: true, complete: true, blockingOpen: 0 };
  const result = f.check(true); assert.equal(result.ok, false);
  assert.ok(result.errors.some(error => error.includes('direct evidence class'))); assert.ok(result.errors.some(error => error.includes('receipt missing')));
});
test('legacy Apple Accepted and both staple requirements remain strict', t => {
  const f = fixture(t, true), bytes = 'Synthetic immutable Apple-container fixture'; f.put('run/Vesivo.dmg', bytes);
  const receipt = { status: 'apple_sealed_acceptance_pending', version: f.c.version, buildNumber: f.c.buildNumber, notarization: { app: { status: 'Accepted', stapled: true }, dmg: { status: 'Accepted', stapled: true } }, dmg: { sha256: hash(bytes) } };
  f.value.artifact = { receipt: 'run/artifact.json', dmg: 'run/Vesivo.dmg', dmgSha256: hash(bytes) };
  f.json('run/artifact.json', receipt); assert.ok(!f.check(true).errors.some(error => error.includes('real Apple receipt binding')));
  for (const kind of ['app', 'dmg']) { const changed = structuredClone(receipt); changed.notarization[kind].stapled = false; f.json('run/artifact.json', changed); assert.ok(f.check(true).errors.some(error => error.includes('real Apple receipt binding'))); }
});
test('acceptance rejects a ledger for a different build even when the version matches', t => {
  const f = fixture(t);
  f.value.buildNumber = String(Number(f.c.buildNumber) + 1);
  assert.ok(f.check(false).errors.includes('Invalid phase-four evidence header'));
});
test('owner-adjusted scope retains all real gates while explicitly deferring untested physical sleep', t => {
  const f = fixture(t); assert.equal(f.check(false).ok, true);
  const r = f.check(true); assert.equal(r.ok, false); assert.equal(r.complete, false);
  assert.deepEqual(r.removedByOwner, ['macos15']); assert.deepEqual(r.deferredByOwner, ['sleep_wake']);
  assert.equal(r.errors.filter(error => error.startsWith('First-release requirement')).length, 14);
  for (const id of ['code_signing','distribution_artifact','resources','api_real','codex_real','upgrade','clean_install','first_connection','lifecycle','integration']) assert.ok(r.errors.some(error => error.endsWith(': ' + id)), id);
  assert.ok(!r.errors.some(error => error === 'First-release requirement not passed: sleep_wake'));
  assert.ok(!r.errors.some(error => /First-release requirement.*(?:apple_signing|apple_notarization|macos15)/.test(error)));
});
test('owner deferral requires its exact decision and cannot waive API or become a physical sleep pass', t => {
  const f = fixture(t); f.value.cases.find(item => item.id === 'sleep_wake').ownerDeferred = false;
  assert.ok(f.check(true).errors.includes('First-release requirement not passed: sleep_wake'));
  f.value.cases.find(item => item.id === 'api_real').ownerDeferred = true;
  assert.ok(f.check(true).errors.includes('First-release requirement not passed: api_real'));
  const g = fixture(t); g.value.cases.find(item => item.id === 'sleep_wake').status = 'passed';
  assert.ok(g.check(false).errors.some(error => error.includes('direct evidence class: sleep_wake')));
  rmSync(join(g.root, g.value.scope.ownerAmendmentEvidence));
  assert.ok(g.check(false).errors.includes('Explicit owner amendment evidence missing or inconsistent'));
});
test('amended clean-install and lifecycle receipts must state the actual accepted criterion', t => {
  for (const id of ['clean_install', 'first_connection', 'lifecycle']) {
    const f = fixture(t); claimCases(f, true);
    const item = f.value.cases.find(item => item.id === id), proof = readJSON(join(f.root, item.evidence[0]));
    assert.ok(!f.check(false).errors.some(error => error.endsWith(': ' + id)));
    delete proof.acceptanceCriterion; f.json(item.evidence[0], proof);
    assert.ok(f.check(false).errors.some(error => error.includes('actual owning receipt') && error.endsWith(': ' + id)));
  }
});
test('dependency simulation remains simulated and cannot replace signed real API acceptance', t => {
  const f = fixture(t);
  const simulation = { status: 'passed', actual: false, simulated: true, codexUnavailableDetected: true, apiRestartAndSavedCredentialReferencePreserved: true, productionBridgeLocalHttpToolLoopPassed: true, realProviderCalls: 0, installedArtifactChanged: false };
  const p = 'evidence/phase4/api-without-codex-simulation-result.json'; f.json(p, simulation);
  assert.ok(!f.check(true).errors.some(error => error.includes('dependency simulation')));
  assert.ok(f.check(true).errors.includes('First-release requirement not passed: api_real'));
  f.json(p, { ...simulation, actual: true, simulated: false });
  assert.ok(f.check(true).errors.some(error => error.includes('dependency simulation')));
});
test('scope or status edits cannot remove other requirements or claim removed/replaced rows passed', t => {
  const f = fixture(t); f.value.scope.removedRequirements.push('api_real'); f.json('config/release-scope.json', f.value.scope);
  assert.ok(f.check(false).errors.some(error => error.includes('only the two replacements')));
  for (const id of ['apple_signing','apple_notarization','macos15']) { const g = fixture(t); g.value.cases.find(item => item.id === id).status = 'passed'; assert.ok(g.check(false).errors.some(error => error.includes('misreported as a pass'))); }
  const g = fixture(t); g.value.cases.find(item => item.id === 'api_real').status = 'removed_by_owner'; assert.equal(g.check(false).ok, false);
});
test('self-signed configuration cannot downgrade evidence to the old Developer ID scope', t => {
  const f = fixture(t); f.value.schemaVersion = 1; delete f.value.scope; f.value.scopeId = LEGACY_SCOPE;
  assert.ok(f.check(false).errors.some(error => error.includes('Legacy Developer ID scope')));
});
test('all real source labels and passed flags still cannot turn a plan into actual self-signed acceptance', t => {
  const f = fixture(t); claimCases(f);
  const r = f.check(true); assert.equal(r.ok, false); assert.ok(r.errors.some(error => error.includes('actual owning receipt'))); assert.ok(r.errors.some(error => error.includes('sealed self-signed artifact receipt missing')));
});
test('actual receipts bind every final digest and independent review cannot be authored or blocked', () => {
  const binding = { nativeSha256: 'a'.repeat(64), manifestSha256: 'b'.repeat(64), dmgSha256: 'c'.repeat(64) };
  const proof = claimedProof('api_real', binding);
  assert.equal(actualReceiptMatches(proof, { caseId: 'api_real', binding }), true);
  for (const changes of [{ scopeId: LEGACY_SCOPE }, { actual: false }, { simulated: true }, { caseId: 'codex_real' }, { nativeSha256: 'd'.repeat(64) }, { manifestSha256: 'd'.repeat(64) }, { dmgSha256: 'd'.repeat(64) }]) assert.equal(actualReceiptMatches({ ...proof, ...changes }, { caseId: 'api_real', binding }), false);
  const review = claimedProof('independent_review', binding);
  assert.equal(actualReceiptMatches(review, { caseId: 'independent_review', binding }), true);
  for (const changes of [{ nonAuthor: false }, { blockingOpen: 1 }]) assert.equal(actualReceiptMatches({ ...review, ...changes }, { caseId: 'independent_review', binding }), false);
});
test('self-signed seals refuse ad-hoc/wrong pins and fictional Apple notarization before signature use', t => {
  for (const change of [r => { r.signing.kind = 'adhoc'; }, r => { r.signing.certificateSha256 = '0'.repeat(64); }, r => { r.notarization.performed = true; }, r => { r.schemaVersion = 99; }]) {
    const f = fixture(t), seal = fakeSeal(f); change(seal.receipt); seal.save();
    const r = f.check(true); assert.equal(r.ok, false); assert.ok(r.errors.some(error => /pin mismatch|claim Apple notarization|seal header missing/.test(error)));
  }
});
test('sealed DMG/app mutation and extra directories are rejected before any native launch', t => {
  for (const [change, message] of [
    [f => f.put('run/Vesivo.dmg', 'Changed container bytes'), 'Final DMG bytes differ'],
    [f => f.put('run/Vesivo.app/Contents/MacOS/vesivo', 'Changed program', true), 'application bytes or directories'],
    [f => mkdirSync(join(f.root, 'run/Vesivo.app/extra')), 'application bytes or directories'],
    [f => f.put('run/Vesivo.app/Contents/CodeResources', 'Fictional Apple ticket'), 'cannot carry an Apple ticket'],
  ]) { const f = fixture(t); fakeSeal(f); change(f); assert.ok(f.check(true).errors.some(error => error.includes(message))); }
});
test('an otherwise coherent simulated seal cannot satisfy real code signature checks', t => {
  const f = fixture(t), seal = fakeSeal(f); claimCases(f, true, seal.binding);
  const r = f.check(true); assert.equal(r.ok, false); assert.equal(r.complete, false);
  assert.ok(!r.errors.some(error => error.startsWith('First-release requirement')));
  assert.ok(!r.errors.some(error => error.includes('actual owning receipt')));
  assert.ok(r.errors.length > 0, 'the synthetic application/container has no actual pinned signature');
});
test('an evidence ancestor symlink cannot redirect reads outside the fixture root', t => {
  const f = fixture(t); mkdirSync(join(f.root, 'outside'), { recursive: true }); f.put('outside/proof.json', '{}'); symlinkSync(join(f.root, 'outside'), join(f.root, 'redirect'));
  f.value.cases.find(item => item.id === 'resources').evidence = ['redirect/proof.json'];
  assert.ok(f.check(false).errors.some(error => error.includes('Missing owning evidence: resources')));
});
test('invalid receipt diagnostics never echo file contents or local paths', t => {
  const f = fixture(t), marker = 'synthetic-private-invalid-json-marker';
  f.put('run/private-receipt.json', marker); f.value.artifact = { receipt: 'run/private-receipt.json' };
  const result = f.check(true); assert.equal(result.ok, false);
  assert.ok(result.errors.includes('Final self-signed artifact cannot be verified'));
  assert.ok(!JSON.stringify(result).includes(marker)); assert.ok(!JSON.stringify(result).includes(f.root));
});


test('v4 seals remain scoped to the old release and cannot be used with v5', t => {
  const f = fixture(t);
  fakeSeal(f, 4);
  assert.ok(f.check(true).errors.includes('Final signed resource protocol or manifest binding missing'));
  const g = fixture(t);
  g.c.resourceProtocolVersion = 4;
  g.c.version = g.value.version = '1.1.0';
  g.json('config/release.json', g.c);
  fakeSeal(g, 4);
  assert.ok(g.check(false).ok);
  assert.ok(!g.check(true).errors.includes('Final signed resource protocol or manifest binding missing'));
  g.c.version = g.value.version = '1.2.0';
  g.json('config/release.json', g.c);
  assert.ok(g.check(false).errors.includes('Self-signed scope does not match pinned release configuration'));
});
