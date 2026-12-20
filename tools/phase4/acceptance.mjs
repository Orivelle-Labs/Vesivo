/** Evidence bookkeeping is not a replacement for signed bytes or direct user receipts. */
import { existsSync, readFileSync, lstatSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { ROOT, safePath, readJSON, hash, releaseConfig, inventory, expectedDirectories, inspectApp, verifySignature } from './integrity.mjs';
const required = {
  engineering:['offline'], resources:['signed_native'], apple_signing:['real_apple_signing'], apple_notarization:['real_apple_notarization'], clean_install:['real_macos','real_distribution'], first_connection:['real_feishu','real_macos'], api_real:['real_model','signed_native'], codex_real:['real_model','signed_native'], upgrade:['offline','real_macos','real_keychain'], macos15:['real_macos15'], macos_newer:['real_macos_newer'], lifecycle:['real_macos'], sleep_wake:['real_sleep_wake'], documentation:['static'], independent_review:['independent_source','independent_artifact'], integration:['git']
};
const statuses=new Set(['passed','failed','not_run','skipped']);
function checkLegacyAcceptance(value,{gate=false,root=ROOT}={}) {
  const errors=[],c=releaseConfig(root),ids=new Set();
  if(value?.schemaVersion!==1||value?.phase!==4||value?.version!==c.version||value?.buildNumber!==c.buildNumber||value?.architecture!=='arm64'||value?.minimumSystemVersion!=='15.0'||typeof value?.publiclyReleased!=='boolean')errors.push('Invalid phase-four evidence header');
  for(const item of value?.cases??[]) {
    if(!Object.hasOwn(required,item.id)||ids.has(item.id)||!statuses.has(item.status)||!Array.isArray(item.sources)||!Array.isArray(item.evidence)||typeof item.observed!=='string') {errors.push('Invalid or duplicate case');continue;}ids.add(item.id);
    for(const path of item.evidence)if(!safePath(path)||!existsSync(join(root,path))||!lstatSync(join(root,path)).isFile()||lstatSync(join(root,path)).isSymbolicLink())errors.push(`Missing owning evidence: ${item.id}`);
    if(item.status==='passed'&&(!required[item.id].every(s=>item.sources.includes(s))||!item.evidence.length))errors.push(`Passed case lacks necessary direct evidence class: ${item.id}`);
    if(gate&&item.status!=='passed')errors.push(`First-release requirement not passed: ${item.id}`);
  }
  if(ids.size!==Object.keys(required).length)errors.push('Missing required first-release case');
  if(gate) {
    if(!value.review?.independent||!value.review?.complete||value.review?.blockingOpen!==0)errors.push('Final independent review not complete');
    const artifact=value.artifact;
    if(!artifact||!safePath(artifact.receipt??'')||!existsSync(join(root,artifact.receipt??'')))errors.push('Final sealed Apple artifact receipt missing');
    else {
      try {
        const r=readJSON(join(root,artifact.receipt));
        if(r.status!=='apple_sealed_acceptance_pending'||r.version!==c.version||r.buildNumber!==c.buildNumber||r.notarization?.app?.status!=='Accepted'||!r.notarization?.app?.stapled||r.notarization?.dmg?.status!=='Accepted'||!r.notarization?.dmg?.stapled||r.dmg?.sha256!==artifact.dmgSha256||!safePath(artifact.dmg??'')||hash(readFileSync(join(root,artifact.dmg)))!==artifact.dmgSha256)errors.push('Final DMG bytes or real Apple receipt binding missing');
      }catch{errors.push('Final Apple artifact cannot be verified');}
    }
  }
  return{ok:errors.length===0,gate,phase:4,complete:gate&&errors.length===0,publiclyReleased:value?.publiclyReleased===true,errors};
}
export const LEGACY_SCOPE = 'phase4-developer-id-20261124';
export const SELF_SIGNED_SCOPE = 'phase4-self-signed-20261125';
const replacements = { apple_signing: 'code_signing', apple_notarization: 'distribution_artifact' };
const selfSignedRequired = Object.fromEntries(Object.entries(required).filter(([id]) => ![...Object.keys(replacements), 'macos15'].includes(id)));
selfSignedRequired.code_signing = ['real_code_signing'];
selfSignedRequired.distribution_artifact = ['real_distribution_artifact'];
const expectedScope = {
  schemaVersion: 1, scopeId: SELF_SIGNED_SCOPE, ownerDecisionDate: '2026-11-25', distribution: 'self-signed-dmg', signingRequired: true, notarizationRequired: false,
  removedRequirements: ['macos15'], replacedRequirements: replacements,
  priorityRequirements: ['resources', 'code_signing', 'distribution_artifact', 'api_real', 'codex_real', 'upgrade'],
  minimumSystemVersionDeclaration: '15.0', macos15ActuallyTested: false, publicReleaseAuthorized: false,
};
const ownerAdjustedScope = {
  ...expectedScope, schemaVersion: 2, ownerAmendmentDate: '2026-12-01',
  ownerAmendmentEvidence: 'evidence/phase4/owner-scope-20261201.json',
  acceptanceCriteria: {
    clean_install: 'software_state_reset_same_macos_user',
    first_connection: 'existing_cli_connection_equivalence',
    api_dependency: 'unavailable_detection_simulation_plus_real_api',
    lifecycle: 'retained_close_residency_menu_restore_paused_state_quit',
    sleep_wake: 'owner_deferred_not_run',
  },
};
const digest = value => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
const sameSet = (a, b) => a.size === b.size && [...a].every(value => b.has(value));
const canonical = value => Array.isArray(value) ? value.map(canonical) : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])])) : value;
const equal = (a, b) => JSON.stringify(canonical(a)) === JSON.stringify(canonical(b));
const pin = value => ({ kind: value?.kind, subject: value?.subject, certificateSha256: value?.certificateSha256, certificateSha1: value?.certificateSha1 });
const publicArtifactErrors = new Set([
  'Self-signed seal header missing', 'Self-signed seal certificate pin mismatch',
  'Self-signed scope cannot claim Apple notarization', 'Final application/container path missing', 'Final DMG bytes differ from sealed artifact',
  'Final application must be a real directory', 'Final signed resource protocol or manifest binding missing', 'Final application inventory missing',
  'Invalid sealed application inventory', 'Self-signed distribution cannot carry an Apple ticket', 'Final application bytes or directories differ from seal',
  'Final application real signature or source verification failed', 'Final DMG real signature verification failed', 'Final native executable missing',
]);

export function ownedFile(root, path) {
  if (!safePath(path)) throw Error('Unsafe evidence path');
  let full = root;
  const parts = path.split('/');
  for (let index = 0; index < parts.length; index++) {
    full = join(full, parts[index]); const stat = lstatSync(full);
    if (stat.isSymbolicLink() || (index < parts.length - 1 ? !stat.isDirectory() : !stat.isFile() || stat.nlink !== 1)) throw Error('Nonregular evidence path');
  }
  return full;
}
export function owningJSON(root, path) {
  const full = ownedFile(root, path);
  if (lstatSync(full).size > 4 * 1024 * 1024) throw Error('Evidence receipt too large');
  return readJSON(full);
}

export function actualReceiptMatches(receipt, { caseId, binding = null }) {
  const sources = selfSignedRequired[caseId];
  return !!sources && receipt?.schemaVersion === 1 && receipt.phase === 4 && receipt.scopeId === SELF_SIGNED_SCOPE && receipt.caseId === caseId && receipt.status === 'passed' && receipt.actual === true && receipt.simulated === false
    && Array.isArray(receipt.sources) && sources.every(source => receipt.sources.includes(source))
    && digest(receipt.nativeSha256) && digest(receipt.manifestSha256) && digest(receipt.dmgSha256)
    && (caseId !== 'independent_review' || receipt.nonAuthor === true && receipt.blockingOpen === 0)
    && (!binding || receipt.nativeSha256 === binding.nativeSha256 && receipt.manifestSha256 === binding.manifestSha256 && receipt.dmgSha256 === binding.dmgSha256);
}
function owningProof(item, value, root, binding, errors) {
  const receipts = [];
  for (const path of item.evidence) {
    if (typeof path !== 'string' || !path.endsWith('.json')) continue;
    try { receipts.push(owningJSON(root, path)); } catch { /* Common path checks own unreadable files. */ }
  }
  const criterion = value.scope?.schemaVersion === 2 && ['clean_install', 'first_connection', 'lifecycle'].includes(item.id)
    ? ownerAdjustedScope.acceptanceCriteria[item.id] : null;
  const proof = receipts.find(receipt => actualReceiptMatches(receipt, { caseId: item.id, binding })
    && (!criterion || receipt.acceptanceCriterion === criterion));
  if (!proof) errors.push(`Passed case lacks an actual owning receipt bound to the final artifact: ${item.id}`);
}

// Older receipts are checked only against their original protocol and version.
// A v4 manifest cannot authorize a v5 application or substitute for its seal.
function selfSignedProtocol(c) {
  if (c.resourceProtocolVersion === 5) return 3;
  if (c.resourceProtocolVersion === 4 && /^1\.[01]\.0$/.test(c.version)) return 2;
  return null;
}

/** Read-only verification; never launch code, sign, upload, install or access private keys. */
export function selfSignedArtifact(value, c, root, errors) {
  const artifact = value?.artifact;
  if (!artifact || !safePath(artifact.receipt ?? '')) { errors.push('Final sealed self-signed artifact receipt missing'); return null; }
  try {
    const receipt = owningJSON(root, artifact.receipt), signer = pin(receipt.signing);
    if (receipt.schemaVersion !== 1 || receipt.status !== 'self_signed_sealed_acceptance_pending' || receipt.readyForPublicDistribution !== false || receipt.version !== c.version || receipt.buildNumber !== c.buildNumber || receipt.architecture !== 'arm64' || receipt.minimumSystemVersion !== '15.0' || receipt.bundleIdentifier !== c.bundleIdentifier || !/^[a-f0-9]{40}$/.test(receipt.sourceCommit ?? '') || !/^[a-f0-9]{40}$/.test(receipt.sourceTree ?? '') || !digest(receipt.manifestSha256)) throw Error('Self-signed seal header missing');
    if (!equal(signer, pin(c.signing)) || signer.kind !== 'self-signed' || !equal(receipt.signing, signer) || !digest(signer.certificateSha256) || !/^[a-f0-9]{40}$/.test(signer.certificateSha1 ?? '')) throw Error('Self-signed seal certificate pin mismatch');
    if (!equal(receipt.notarization, { performed: false }) || receipt.actualAppleSubmissions !== undefined && receipt.actualAppleSubmissions !== 0) throw Error('Self-signed scope cannot claim Apple notarization');
    if (!safePath(receipt.app?.path ?? '') || !safePath(receipt.dmg?.path ?? '') || !digest(receipt.dmg?.sha256)) throw Error('Final application/container path missing');
    const base = dirname(join(root, artifact.receipt)), app = resolve(base, receipt.app.path), dmg = resolve(base, receipt.dmg.path);
    const appPath = relative(root, app), dmgPath = relative(root, dmg);
    if (!safePath(appPath) || !safePath(dmgPath) || artifact.dmg !== dmgPath || artifact.dmgSha256 !== receipt.dmg.sha256 || hash(readFileSync(ownedFile(root, dmgPath))) !== receipt.dmg.sha256) throw Error('Final DMG bytes differ from sealed artifact');
    const appStat = lstatSync(app);
    if (!appStat.isDirectory() || appStat.isSymbolicLink()) throw Error('Final application must be a real directory');
    const manifestText = readFileSync(ownedFile(root, `${appPath}/Contents/Resources/resources/manifest.json`), 'utf8'), manifest = JSON.parse(manifestText);
    if (hash(manifestText) !== receipt.manifestSha256 || !selfSignedProtocol(c) || manifest.schemaVersion !== c.resourceProtocolVersion || manifest.phase !== 4 || manifest.release?.protocolVersion !== selfSignedProtocol(c) || manifest.release?.sourceCommit !== receipt.sourceCommit || !equal(manifest.release?.signer, signer)) throw Error('Final signed resource protocol or manifest binding missing');
    const actual = inventory(app), expected = new Map();
    if (!Array.isArray(receipt.appFiles) || !receipt.appFiles.length) throw Error('Final application inventory missing');
    for (const file of receipt.appFiles) {
      if (!safePath(file?.path) || !digest(file?.sha256) || typeof file.executable !== 'boolean' || expected.has(file.path) || Object.keys(file).sort().join('|') !== 'executable|path|sha256') throw Error('Invalid sealed application inventory');
      expected.set(file.path, { sha256: file.sha256, executable: file.executable });
    }
    if (actual.files.has('Contents/CodeResources')) throw Error('Self-signed distribution cannot carry an Apple ticket');
    if (!sameSet(new Set(actual.files.keys()), new Set(expected.keys())) || !sameSet(actual.directories, expectedDirectories(expected.keys())) || [...actual.files].some(([path, item]) => !equal(item, expected.get(path)))) throw Error('Final application bytes or directories differ from seal');
    const checked = inspectApp(app, { root, trustedManifest: manifestText, expectedSourceCommit: receipt.sourceCommit, supplementHashes: receipt.supplementHashes });
    if (!checked.ok || !equal(checked.files, receipt.appFiles)) throw Error('Final application real signature or source verification failed');
    const container = verifySignature(dmg, { ...signer, identifier: c.bundleIdentifier + '.dmg', entitlements: {}, runtime: false, root });
    if (!container.ok) throw Error('Final DMG real signature verification failed');
    const native = actual.files.get('Contents/MacOS/vesivo');
    if (!native?.executable) throw Error('Final native executable missing');
    return { nativeSha256: native.sha256, manifestSha256: receipt.manifestSha256, dmgSha256: receipt.dmg.sha256 };
  } catch (error) {
    errors.push(error instanceof Error && publicArtifactErrors.has(error.message) ? error.message : 'Final self-signed artifact cannot be verified');
    return null;
  }
}

export function checkAcceptance(value, { gate = false, root = ROOT } = {}) {
  const c = releaseConfig(root);
  if (value?.schemaVersion === 1) {
    const result = checkLegacyAcceptance(value, { gate, root });
    if (value.scope !== undefined || value.scopeId !== undefined && value.scopeId !== LEGACY_SCOPE || c.distribution !== 'developer-id-notarized-dmg' || c.signing?.kind === 'self-signed') result.errors.push('Legacy Developer ID scope does not match release configuration');
    return { ...result, scopeId: LEGACY_SCOPE, ok: result.errors.length === 0, complete: gate && result.errors.length === 0 };
  }
  const errors = [], ids = new Set(), boundCases = [];
  let configuredScope;
  try { configuredScope = owningJSON(root, 'config/release-scope.json'); } catch { errors.push('Explicit owner scope record missing'); }
  if (value?.schemaVersion !== 2 || value?.scopeId !== SELF_SIGNED_SCOPE) errors.push('Unsupported phase-four acceptance scope');
  const amended = equal(value?.scope, ownerAdjustedScope);
  const acceptedScope = amended ? ownerAdjustedScope : expectedScope;
  if (!equal(configuredScope, acceptedScope) || !equal(value?.scope, acceptedScope)) errors.push('Owner scope permits only the two replacements, macos15 removal and the explicit 2026-12-01 amendment');
  if (amended) {
    try {
      const decision = owningJSON(root, ownerAdjustedScope.ownerAmendmentEvidence);
      if (decision.schemaVersion !== 1 || decision.phase !== 4 || decision.decisionDate !== '2026-12-01' || decision.source !== 'owner_current_message'
        || decision.cleanInstall?.accepted !== 'software_state_reset_and_same_macos_user_reinstall'
        || decision.firstConnection?.newFeishuUserNotRequiredForThisScope !== true
        || decision.apiDependency?.physicallyAbsentSdkMacNotRequiredForThisScope !== true
        || decision.lifecycle?.unperformedMenuPauseToggleNotPromotedToActualPass !== true
        || decision.sleepWake?.status !== 'not_run' || decision.sleepWake?.ownerDeferred !== true
        || decision.publicReleaseAuthorized !== false || decision.hostSharedConfigurationChangesAuthorized !== false) throw Error('owner amendment');
    } catch { errors.push('Explicit owner amendment evidence missing or inconsistent'); }
  }
  if (c.distribution !== 'self-signed-dmg' || !selfSignedProtocol(c) || c.signing?.kind !== 'self-signed' || c.signing?.notarizationRequired !== false) errors.push('Self-signed scope does not match pinned release configuration');
  if (value?.phase !== 4 || value?.version !== c.version || value?.buildNumber !== c.buildNumber || value?.architecture !== 'arm64' || value?.minimumSystemVersion !== '15.0' || typeof value?.publiclyReleased !== 'boolean' || !Array.isArray(value?.cases)) errors.push('Invalid phase-four evidence header');
  if (value?.publiclyReleased === true) errors.push('Public release is not authorized by this owner scope');
  const expectedIds = new Set([...Object.keys(selfSignedRequired), ...Object.keys(replacements), 'macos15']);
  for (const item of Array.isArray(value?.cases) ? value.cases : []) {
    const retired = Object.hasOwn(replacements, item?.id) || item?.id === 'macos15';
    if (!expectedIds.has(item?.id) || ids.has(item.id) || !Array.isArray(item.sources) || !Array.isArray(item.evidence) || typeof item.observed !== 'string' || !item.observed.trim() || !retired && !statuses.has(item.status)) { errors.push('Invalid or duplicate case'); continue; }
    ids.add(item.id);
    for (const path of item.evidence) { try { ownedFile(root, path); } catch { errors.push(`Missing owning evidence: ${item.id}`); } }
    if (retired) {
      if (item.id === 'macos15' ? item.status !== 'removed_by_owner' || item.replacement !== undefined : item.status !== 'replaced' || item.replacement !== replacements[item.id]) errors.push(`Owner replacement/removal was misreported as a pass: ${item.id}`);
      continue;
    }
    if (item.status === 'passed' && (!selfSignedRequired[item.id].every(source => item.sources.includes(source)) || !item.evidence.length)) errors.push(`Passed case lacks necessary direct evidence class: ${item.id}`);
    if (item.status === 'passed' && !['engineering', 'documentation'].includes(item.id)) boundCases.push(item);
    const ownerDeferredSleep = amended && item.id === 'sleep_wake' && item.status === 'not_run' && item.ownerDeferred === true
      && item.evidence.includes(ownerAdjustedScope.ownerAmendmentEvidence);
    if (gate && item.status !== 'passed' && !ownerDeferredSleep) errors.push(`First-release requirement not passed: ${item.id}`);
  }
  if (!sameSet(ids, expectedIds)) errors.push('Missing required first-release case');
  let binding = null;
  if (gate) {
    if (!value?.review?.independent || !value?.review?.complete || value?.review?.blockingOpen !== 0 || value?.review?.finalSignedArtifactReviewed !== true) errors.push('Final independent review not complete');
    binding = selfSignedArtifact(value, c, root, errors);
    if (amended) {
      try {
        const proof = owningJSON(root, 'evidence/phase4/api-without-codex-simulation-result.json');
        if (proof.status !== 'passed' || proof.actual !== false || proof.simulated !== true || proof.codexUnavailableDetected !== true
          || proof.apiRestartAndSavedCredentialReferencePreserved !== true || proof.productionBridgeLocalHttpToolLoopPassed !== true
          || proof.realProviderCalls !== 0 || proof.installedArtifactChanged !== false) throw Error('dependency simulation');
      } catch { errors.push('Codex-unavailable dependency simulation evidence missing or inconsistent'); }
    }
  }
  for (const item of boundCases) owningProof(item, value, root, binding, errors);
  return { ok: errors.length === 0, gate, phase: 4, scopeId: SELF_SIGNED_SCOPE, complete: gate && errors.length === 0, publiclyReleased: value?.publiclyReleased === true, removedByOwner: ['macos15'], deferredByOwner: amended ? ['sleep_wake'] : [], replacedRequirements: { ...replacements }, errors };
}

if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{const result=checkAcceptance(readJSON(join(ROOT,'evidence/phase4/acceptance.json')),{gate:process.argv.includes('--gate')});console.log(JSON.stringify(result,null,2));process.exitCode=result.ok?0:1;}catch{console.error('Phase-four evidence unreadable');process.exitCode=1;}}
