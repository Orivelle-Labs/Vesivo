#!/usr/bin/env node
import { readFileSync, existsSync } from 'node:fs';
import { dirname, resolve, relative, isAbsolute } from 'node:path';
import { fileURLToPath } from 'node:url';

const requirement = (id, purpose, validationType) => Object.freeze({ id, purpose, validationType });
export const REQUIREMENTS = Object.freeze([
  requirement('cli_contract', 'Locked CLI version, source, help/schema, output envelope and safe dry-run', 'dry_run'),
  requirement('auth_identity', 'Authorized real user identity and stable tenant/application binding', 'real_read'),
  requirement('credential_isolation', 'Actual config/data/Keychain isolation and refresh limitations', 'real_read'),
  requirement('discovery_p2p', 'Existing private chats, explicit user identity and pagination completeness', 'real_read'),
  requirement('discovery_group', 'Existing groups, explicit user identity and pagination completeness', 'real_read'),
  requirement('history_p2p', 'Bounded history of the selected private chat, baseline only', 'real_read'),
  requirement('history_group', 'Bounded history of the selected group, baseline only', 'real_read'),
  requirement('incremental_p2p', 'New message acquisition in the selected private chat', 'real_read'),
  requirement('incremental_group', 'New message acquisition in the selected group', 'real_read'),
  requirement('send_p2p', 'Approved ordinary private-chat send and platform readback verification', 'real_write'),
  requirement('reply_p2p', 'Approved original-message private-chat reply and relationship verification', 'real_write'),
  requirement('send_group', 'Approved ordinary group send and platform readback verification', 'real_write'),
  requirement('reply_group', 'Approved original-message group reply and relationship verification', 'real_write'),
  requirement('poll_measurements', 'Measured chat count, interval, requests, discovery latency and rate-limit observations', 'real_read'),
  requirement('fault_time_pagination', 'Seconds/milliseconds, exclusive bounds, equal timestamps, complete pagination', 'local_simulation'),
  requirement('fault_duplicate_overlap', 'Overlapping reads and duplicate message IDs do not duplicate delivery', 'local_simulation'),
  requirement('fault_concurrent_insert', 'Bounded windows and overlap recover additions during pagination', 'local_simulation'),
  requirement('fault_network_recovery', 'Network failure preserves durable cursor and supports bounded recovery', 'local_simulation'),
  requirement('fault_restart', 'Process restart resumes durable messages/cursor and unresolved sends', 'local_simulation'),
  requirement('fault_permission_auth', 'Missing scopes and expired authorization remain diagnostic and stop progress', 'local_simulation'),
  requirement('fault_rate_limit', 'Rate-limit retry delay, retry bound and polling cancellation', 'local_simulation'),
  requirement('fault_send_unknown', 'Unknown write outcomes are durable and never unconditionally resent', 'local_simulation'),
  requirement('send_records', 'Immutable operation IDs, platform idempotency keys and verified send records', 'local_simulation'),
  requirement('self_echo', 'Known send IDs identify agent echoes; other self messages stay unattributed', 'local_simulation'),
  requirement('account_isolation', 'Tenant/user/app/config bindings isolate cursors, selections and operations', 'local_simulation'),
  requirement('independent_review', 'Independent review completed and acceptance-impacting findings fixed', 'local_simulation'),
  requirement('design_archive', 'Final approved ink-blue source and design constraints versioned without redesign', 'local_simulation'),
  requirement('handoff_contract', 'Reusable interfaces, repeatable commands and accurate stage-two handoff', 'local_simulation'),
]);

const statuses = new Set(['pending', 'passed', 'failed', 'blocked']);
const types = new Set(['local_simulation', 'dry_run', 'real_read', 'real_write']);
const versionPattern = /^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$/;
const aliasPattern = /^[a-z][a-z0-9]*-[a-z0-9][a-z0-9-]{0,63}$/;
const realCase = c => c.validationType === 'real_read' || c.validationType === 'real_write';
const textPresent = v => typeof v === 'string' && v.trim().length > 0;

export function newAcceptanceReport() {
  return {
    schemaVersion: 1, product: 'Vesivo', phase: 'phase1', status: 'incomplete',
    cli: { version: null, lockFile: 'config/cli-lock.json' },
    cases: REQUIREMENTS.map(r => ({
      ...r, cliVersion: null, status: 'pending', bindingAlias: null, chatAlias: null,
      inputSummary: 'Not executed; exact permitted scope will be recorded before execution.',
      actualResult: null, evidence: [], limitations: ['Not executed.'],
    })),
    review: { status: 'pending', reviewer: null, independent: true, findings: [] },
    measurements: {
      status: 'pending', validationType: 'real_read', chatCount: null, pollIntervalMs: null,
      durationMs: null, requestCount: null, discoveredMessageCount: null,
      discoveryLatencyMs: [], rateLimitObserved: null, recoverySummary: null,
    },
    note: 'No account authorization or real read/write acceptance has occurred. Simulations never replace real acceptance.',
  };
}

/** Validates reporting invariants; human evidence review remains necessary. */
export function validateAcceptance(report, { gate = false, rootDir } = {}) {
  const errors = [];
  const fail = (path, message) => errors.push(`${path}: ${message}`);
  if (!report || typeof report !== 'object' || Array.isArray(report)) return { ok: false, gatePassed: false, errors: ['report: expected an object'] };
  if (report.schemaVersion !== 1 || report.product !== 'Vesivo' || report.phase !== 'phase1') fail('report', 'wrong schema/product/phase');
  if (!['incomplete', 'complete'].includes(report.status)) fail('status', 'expected incomplete or complete');
  if (!report.cli || !(report.cli.version === null || versionPattern.test(report.cli.version))) fail('cli.version', 'expected a locked semantic version or pending null');
  if (report.cli?.lockFile !== 'config/cli-lock.json') fail('cli.lockFile', 'expected the version-controlled lock file');
  if (!Array.isArray(report.cases)) return { ok: false, gatePassed: false, errors: [...errors, 'cases: expected array'] };
  const byId = new Map();
  for (const [i, c] of report.cases.entries()) {
    const path = `cases[${i}]`;
    if (!c || typeof c !== 'object') { fail(path, 'expected object'); continue; }
    if (byId.has(c.id)) fail(path, 'duplicate case ID');
    byId.set(c.id, c);
    if (!REQUIREMENTS.some(r => r.id === c.id)) fail(path, 'unrecognized case ID');
    for (const k of ['purpose', 'inputSummary']) if (!textPresent(c[k])) fail(`${path}.${k}`, 'required nonempty summary');
    if (!statuses.has(c.status)) fail(`${path}.status`, 'unrecognized execution status');
    if (!types.has(c.validationType)) fail(`${path}.validationType`, 'unrecognized evidence category');
    if (!(c.cliVersion === null || versionPattern.test(c.cliVersion))) fail(`${path}.cliVersion`, 'expected locked version or pending null');
    if (!Array.isArray(c.evidence)) fail(`${path}.evidence`, 'expected evidence pointers array');
    const pointers = Array.isArray(c.evidence) ? c.evidence : [];
    if (!Array.isArray(c.limitations) || c.limitations.some(v => typeof v !== 'string')) fail(`${path}.limitations`, 'expected limitations array');
    for (const k of ['bindingAlias', 'chatAlias']) if (c[k] !== null && !aliasPattern.test(c[k])) fail(`${path}.${k}`, 'use an alias, never a real platform ID');
    const required = REQUIREMENTS.find(r => r.id === c.id);
    if (required && c.validationType !== required.validationType) fail(`${path}.validationType`, `case requires ${required.validationType}; evidence types cannot substitute for one another`);
    for (const [n, pointer] of pointers.entries()) {
      const ep = `${path}.evidence[${n}]`;
      if (!pointer || !textPresent(pointer.path) || !textPresent(pointer.summary)) { fail(ep, 'requires path and summary'); continue; }
      if (pointer.kind === 'private_ref') {
        if (!/^private:\/\/[a-z0-9][a-z0-9/-]*$/.test(pointer.path)) fail(ep, 'private evidence must be a pseudonymous private:// reference');
      } else if (pointer.kind === 'public') {
        const target = rootDir && resolve(rootDir, pointer.path);
        const rel = target && relative(resolve(rootDir), target);
        if (isAbsolute(pointer.path) || pointer.path.split(/[\\/]/).includes('..') || pointer.path.startsWith('.local/')) fail(ep, 'public evidence must remain inside tracked project paths');
        if (rootDir && (rel.startsWith('..') || isAbsolute(rel) || !existsSync(target))) fail(ep, 'public evidence path is missing or outside repository');
      } else fail(ep, 'kind must be public or private_ref');
    }
    if (c.status === 'passed') {
      if (!versionPattern.test(c.cliVersion ?? '') || c.cliVersion !== report.cli?.version) fail(`${path}.cliVersion`, 'passed case must use the selected locked CLI version');
      if (!textPresent(c.actualResult)) fail(`${path}.actualResult`, 'passed case requires an observed result');
      if (!pointers.length) fail(`${path}.evidence`, 'passed case requires concrete evidence pointers');
      if (realCase(c)) {
        if (!aliasPattern.test(c.bindingAlias ?? '')) fail(`${path}.bindingAlias`, 'real execution requires stable pseudonymous account binding');
        if (c.id !== 'auth_identity' && c.id !== 'credential_isolation' && c.id !== 'poll_measurements' && !aliasPattern.test(c.chatAlias ?? '')) fail(`${path}.chatAlias`, 'real chat case requires selected chat alias');
        if (!c.authorization || !aliasPattern.test(c.authorization.reference ?? '') || !textPresent(c.authorization.scopeSummary)) fail(`${path}.authorization`, 'real execution needs an explicit authorization reference and bounded scope');
        if (!pointers.some(p => p?.kind === 'private_ref')) fail(`${path}.evidence`, 'real execution requires retained private evidence reference');
      }
      if (c.validationType === 'real_write') {
        const v = c.verification;
        if (!v || v.platformAccepted !== true || v.readbackVerified !== true || v.senderVerified !== true || v.chatVerified !== true || !aliasPattern.test(v.messageAlias ?? '')) fail(`${path}.verification`, 'write acceptance requires returned message ID alias and sender/chat readback verification');
        if (c.id.startsWith('reply_') && (v.replyRelationVerified !== true || !aliasPattern.test(v.originalMessageAlias ?? ''))) fail(`${path}.verification`, 'reply acceptance requires original-message alias and verified relation');
        if (v?.recipientReceived !== undefined && typeof v.recipientReceived !== 'boolean') fail(`${path}.verification`, 'recipientReceived must be independently observed boolean or omitted');
        if (v?.recipientRead !== undefined && typeof v.recipientRead !== 'boolean') fail(`${path}.verification`, 'recipientRead must be independently observed boolean or omitted');
      }
    } else if (c.status === 'pending' && c.actualResult !== null) fail(`${path}.actualResult`, 'pending execution must not claim an actual result');
    if (gate && c.status !== 'passed') fail(path, `required case ${c.id} has status ${c.status}`);
  }
  for (const r of REQUIREMENTS) if (!byId.has(r.id)) fail('cases', `missing required case ${r.id}`);
  const review = report.review;
  if (!review || !statuses.has(review.status) || review.independent !== true || !Array.isArray(review.findings)) fail('review', 'requires independent review status and findings');
  if (review?.status === 'passed' && !textPresent(review.reviewer)) fail('review.reviewer', 'independent reviewer identity required');
  for (const finding of (Array.isArray(review?.findings) ? review.findings : [])) {
    if (!finding || typeof finding !== 'object') { fail('review.findings', 'invalid finding'); continue; }
    if (!textPresent(finding.id) || !['open', 'fixed', 'accepted_nonblocking'].includes(finding.status) || typeof finding.affectsAcceptance !== 'boolean') fail('review.findings', 'invalid finding');
    if (finding.status === 'fixed' && !textPresent(finding.resolutionEvidence)) fail('review.findings', 'fixed finding needs resolution evidence');
    if (finding.affectsAcceptance && finding.status !== 'fixed' && (gate || review.status === 'passed')) fail('review.findings', 'acceptance-impacting finding remains unresolved');
  }
  if (gate && review?.status !== 'passed') fail('review', 'independent review has not passed');
  const m = report.measurements;
  if (!m || !statuses.has(m.status) || m.validationType !== 'real_read') fail('measurements', 'requires real_read measurement status');
  if (m?.status === 'passed') {
    for (const k of ['chatCount', 'pollIntervalMs', 'durationMs', 'requestCount', 'discoveredMessageCount']) if (!Number.isFinite(m[k]) || m[k] <= 0) fail(`measurements.${k}`, 'positive measured value required');
    if (!Array.isArray(m.discoveryLatencyMs) || !m.discoveryLatencyMs.length || m.discoveryLatencyMs.some(n => !Number.isFinite(n) || n < 0)) fail('measurements.discoveryLatencyMs', 'actual nonnegative samples required');
    if (typeof m.rateLimitObserved !== 'boolean' || !textPresent(m.recoverySummary)) fail('measurements', 'state whether real rate limiting was observed and the supported recovery conclusion');
  }
  if (gate && m?.status !== 'passed') fail('measurements', 'real polling measurements have not passed');
  const serialized = JSON.stringify(report);
  if (/\b(?:(?:ou_|oc_|om_)[a-zA-Z0-9]{8,}|cli_[0-9a-f]{8,})/.test(serialized)) fail('privacy', 'raw platform identifier detected; replace with a stable alias');
  if (/"(?:app[_-]?secret|access[_-]?token|refresh[_-]?token|authorization[_-]?header)"\s*:/i.test(serialized)) fail('privacy', 'credential-bearing key detected');
  const allPassed = report.cases.length === REQUIREMENTS.length && report.cases.every(c => c.status === 'passed') && review?.status === 'passed' && m?.status === 'passed';
  if (report.status === 'complete' && !allPassed) fail('status', 'complete cannot be claimed before every required gate passes');
  if (gate && report.status !== 'complete') fail('status', 'report remains incomplete');
  return { ok: errors.length === 0, gatePassed: errors.length === 0 && allPassed && report.status === 'complete', errors };
}

function main(args) {
  if (args.includes('--help')) {
    console.log('node tools/acceptance.mjs [--check|--gate] [path]\n--check validates honest incomplete reports; --gate requires all real acceptance and review.');
    return;
  }
  const unknown = args.filter(a => a.startsWith('--') && !['--check', '--gate'].includes(a));
  if (unknown.length || (args.includes('--check') && args.includes('--gate'))) throw new Error('Use either --check or --gate, then an optional report path');
  const filenames = args.filter(a => !a.startsWith('--'));
  if (filenames.length > 1) throw new Error('Expected at most one report path');
  const rootDir = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  const path = resolve(rootDir, filenames[0] ?? 'evidence/phase1/acceptance.json');
  const report = JSON.parse(readFileSync(path, 'utf8'));
  const result = validateAcceptance(report, { gate: args.includes('--gate'), rootDir });
  console.log(JSON.stringify({ mode: args.includes('--gate') ? 'gate' : 'check', reportStatus: report.status, ...result }, null, 2));
  if (!result.ok) process.exitCode = 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { main(process.argv.slice(2)); }
  catch (error) { console.error(JSON.stringify({ ok: false, message: error.message })); process.exitCode = 1; }
}
