import { readFileSync, existsSync, realpathSync } from 'node:fs';
import { dirname, isAbsolute, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const REQUIRED = Object.freeze([
  { id: 'phase1.regression', sources: ['offline'] },
  { id: 'phase1.strictGate', sources: ['static'] },
  { id: 'frontend.production', sources: ['static'] },
  { id: 'native.build', sources: ['static'] },
  { id: 'worker.integration', sources: ['offline'] },
  { id: 'app.standalone', sources: ['native'] },
  { id: 'connection.boundaries', sources: ['offline'] },
  { id: 'connection.gui', sources: ['native', 'feishu'] },
  { id: 'permissions.boundaries', sources: ['offline'] },
  { id: 'model.protocolFixture', sources: ['offline'] },
  { id: 'model.guiPersistence', sources: ['native'] },
  { id: 'data.boundaries', sources: ['offline'] },
  { id: 'data.guiPersistence', sources: ['native'] },
  { id: 'lifecycle.windowTrayExit', sources: ['native'] },
  { id: 'lifecycle.sleepWake', sources: ['native'] },
  { id: 'visual.native', sources: ['native'] },
  { id: 'review.independent', sources: ['static'] },
]);
/** Only the original goal's expressly conditional validations may remain unrun at completion. */
export const CONDITIONAL = Object.freeze([
  { id: 'reading.realBounded', sources: ['native', 'feishu'], conditionId: 'new_message_read_permission', resolution: 'not_authorized_this_round', clause: '§7.5', anchor: 'scope-message-observation' },
  { id: 'model.realEndpoint', sources: ['model'], conditionId: 'remote_model_validation', resolution: 'deferred_by_owner', clause: '§7.6', anchor: 'scope-model-remote' },
  { id: 'connection.firstUse', sources: ['native', 'feishu'], conditionId: 'first_user_organization_validation', resolution: 'unverified_new_user_organization', clause: '§7.4', anchor: 'scope-first-user' },
]);
const CONDITIONAL_RECORD = 'docs/phase2/acceptance.md';
const SOURCES = new Set(['static', 'offline', 'browser', 'native', 'feishu', 'model']);
const STATUSES = new Set(['passed', 'failed', 'skipped', 'not_run']);
const sensitiveKey = /^(?:api[_-]?key|app[_-]?secret|access[_-]?token|refresh[_-]?token|device[_-]?code|authorization|stdout|stderr|rawOutput|messageText|chatText|userOpenId|tenantId|appId|chatId)$/i;
const unsafeValue = /(?:\b(?:oc_|om_|ou_|cli_)[A-Za-z0-9_-]{5,}|\b(?:sk-|Bearer\s+)[A-Za-z0-9_-]{8,}|https:\/\/[^\s"<>]*(?:device_code|user_code|verification_uri|ticket|token|code)=)/i;

export function privacyErrors(value, at = '$', errors = []) {
  if (typeof value === 'string' && unsafeValue.test(value)) errors.push(`${at}: private identifier, credential or one-time URL`);
  if (Array.isArray(value)) value.forEach((item, i) => privacyErrors(item, `${at}[${i}]`, errors));
  else if (value && typeof value === 'object') for (const [key, item] of Object.entries(value)) {
    if (sensitiveKey.test(key)) errors.push(`${at}.${key}: forbidden private field`);
    privacyErrors(item, `${at}.${key}`, errors);
  }
  return errors;
}

export function validateReport(report, { gate = false, repoRoot } = {}) {
  const errors = [];
  if (!report || report.schemaVersion !== 1 || report.phase !== 2 || !['in_progress', 'complete'].includes(report.status)) return { ok: false, gatePassed: false, errors: ['Invalid phase-two report header'] };
  privacyErrors(report, '$', errors);
  const cases = Array.isArray(report.cases) ? report.cases : [];
  if (!Array.isArray(report.cases)) errors.push('cases must be an array');
  const byId = new Map();
  for (const item of cases) {
    if (!item || typeof item.id !== 'string' || byId.has(item.id)) { errors.push('Missing or duplicate case ID'); continue; }
    byId.set(item.id, item);
    if (['required', 'mandatory', 'exempt', 'waived'].some(key => Object.hasOwn(item, key))) errors.push(`${item.id}: report flags cannot change a required evidence gate`);
    if (!STATUSES.has(item.status)) errors.push(`${item.id}: invalid status`);
    if (!Array.isArray(item.sources) || item.sources.some(x => !SOURCES.has(x)) || new Set(item.sources).size !== item.sources.length) errors.push(`${item.id}: invalid evidence sources`);
    if (typeof item.observed !== 'string' || !item.observed.trim()) errors.push(`${item.id}: observed facts or missing reason required`);
    const evidence = Array.isArray(item.evidence) ? item.evidence : [];
    if (!Array.isArray(item.evidence)) errors.push(`${item.id}: evidence list required`);
    if (item.status === 'passed' && (!evidence.length || !/^\d{4}-\d\d-\d\dT/.test(item.checkedAt ?? ''))) errors.push(`${item.id}: passing requires evidence and check time`);
    for (const path of evidence) {
      if (typeof path !== 'string' || isAbsolute(path) || path.split(/[\\/]/).includes('..') || !/^(?:evidence\/phase2\/|docs\/phase2\/)/.test(path) || path.includes('.local')) { errors.push(`${item.id}: unsafe evidence path`); continue; }
      if (repoRoot) {
        const target = resolve(repoRoot, path);
        if (!existsSync(target)) { errors.push(`${item.id}: missing evidence file`); continue; }
        const rel = relative(realpathSync(repoRoot), realpathSync(target));
        if (rel === '..' || rel.startsWith(`..${sep}`) || isAbsolute(rel)) errors.push(`${item.id}: evidence symlink escapes repository`);
      }
    }
  }
  for (const requirement of REQUIRED) {
    const item = byId.get(requirement.id);
    if (!item) { errors.push(`${requirement.id}: mandatory case missing`); continue; }
    if (item.conditionalScope !== undefined) errors.push(`${item.id}: mandatory native/product evidence cannot be conditionally exempted`);
    if (item.status === 'passed' && requirement.sources.some(source => !Array.isArray(item.sources) || !item.sources.includes(source))) errors.push(`${item.id}: required direct evidence cannot be replaced by a substitute`);
    if ((gate || report.status === 'complete') && item.status !== 'passed') errors.push(`${item.id}: mandatory check is ${item.status}`);
  }
  for (const requirement of CONDITIONAL) {
    const item = byId.get(requirement.id);
    if (!item) { errors.push(`${requirement.id}: conditional case must remain explicitly recorded`); continue; }
    if (item.status === 'passed') {
      if (requirement.sources.some(source => !Array.isArray(item.sources) || !item.sources.includes(source))) errors.push(`${item.id}: required direct evidence cannot be replaced by a substitute`);
      if (item.conditionalScope !== undefined) errors.push(`${item.id}: a passed check cannot claim an unfulfilled condition`);
      continue;
    }
    const scope = item.conditionalScope;
    if (!scope) {
      if (gate || report.status === 'complete') errors.push(`${item.id}: unrun conditional validation needs its documented scope decision`);
      continue;
    }
    const keys = ['id', 'resolution', 'clause', 'record', 'anchor', 'actualCalls', 'limitation'];
    const valid = scope && typeof scope === 'object' && !Array.isArray(scope)
      && !Object.keys(scope).some(key => !keys.includes(key))
      && scope.id === requirement.conditionId && scope.resolution === requirement.resolution
      && scope.clause === requirement.clause && scope.record === CONDITIONAL_RECORD && scope.anchor === requirement.anchor
      && scope.actualCalls === 0 && typeof scope.limitation === 'string' && scope.limitation.trim().length >= 16
      && ['not_run', 'skipped'].includes(item.status)
      && Array.isArray(item.evidence) && item.evidence.includes(CONDITIONAL_RECORD);
    if (!valid) errors.push(`${item.id}: condition does not match the original goal and documented zero-call scope`);
    else if (repoRoot) {
      try {
        const path = resolve(repoRoot, scope.record);
        const rel = relative(realpathSync(repoRoot), realpathSync(path));
        if (rel === '..' || rel.startsWith(`..${sep}`) || isAbsolute(rel) || !readFileSync(path, 'utf8').includes(`<!-- ${scope.anchor} -->`)) errors.push(`${item.id}: conditional scope is not documented in the owning record`);
      } catch { errors.push(`${item.id}: conditional scope is not documented in the owning record`); }
    }
  }
  for (const item of cases) if (item?.conditionalScope !== undefined && ![...REQUIRED, ...CONDITIONAL].some(requirement => requirement.id === item.id)) errors.push(`${item.id}: arbitrary conditional exemptions are not supported`);
  if (!Array.isArray(report.gaps)) errors.push('gaps must be an array');
  for (const gap of Array.isArray(report.gaps) ? report.gaps : []) if (gap?.blocking !== false && (gate || report.status === 'complete')) errors.push(`Blocking gap: ${gap?.id ?? 'unnamed'}`);
  if ((report.status === 'complete' || gate) && !report.review?.independent) errors.push('Independent review has not completed');
  if ((gate || report.status === 'complete') && (report.review?.blockingOpen ?? 1) !== 0) errors.push('Blocking review findings remain');
  return { ok: errors.length === 0, gatePassed: gate && errors.length === 0 && report.status === 'complete', errors };
}

const executed = process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (executed) {
  const mode = process.argv[2] ?? '--check';
  const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  if (!['--check', '--gate'].includes(mode)) { process.stderr.write('Usage: node tools/phase2/acceptance.mjs [--check|--gate]\n'); process.exitCode = 2; }
  else {
    try {
      const report = JSON.parse(readFileSync(resolve(repoRoot, 'evidence/phase2/acceptance.json'), 'utf8'));
      const result = validateReport(report, { gate: mode === '--gate', repoRoot });
      process.stdout.write(`${JSON.stringify({ mode, reportStatus: report.status, ...result }, null, 2)}\n`);
      process.exitCode = result.ok && (mode !== '--gate' || result.gatePassed) ? 0 : 1;
    } catch { process.stdout.write('{"ok":false,"gatePassed":false,"errors":["Could not read phase-two acceptance report"]}\n'); process.exitCode = 1; }
  }
}
