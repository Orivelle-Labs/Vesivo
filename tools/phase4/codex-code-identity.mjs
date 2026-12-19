/** File identity only. Importing this module opens no file or process. */
import fs from 'node:fs/promises';
import { constants } from 'node:fs';
import { createHash } from 'node:crypto';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { performance } from 'node:perf_hooks';

export const CODEX_EXECUTABLE = '/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex';
export const CODEX_IDENTITY_PLAN = 'docs/phase4/native/codex-current-code-identity-plan.md';
export const CODEX_IDENTITY_TOOL = 'tools/phase4/codex-code-identity.mjs';
export const CODEX_IDENTITY_LIMITS = Object.freeze({ maxBytes: 536870912, maxDurationMs: 30000, approvalBytes: 65536, hintBytes: 64, hints: 8 });
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const BASE = path.join(ROOT, '.local/codex-code-identity');
const SHA = /^[0-9a-f]{64}$/;
const CODES = new Set(['approval_rejected', 'input_rejected', 'input_unavailable', 'file_rejected', 'file_unavailable', 'file_changed', 'byte_limit', 'deadline', 'check_already_exists', 'reservation_failed', 'receipt_failed', 'close_unconfirmed', 'io_unconfirmed', 'invocation_rejected']);
export class CodeIdentityError extends Error {
  constructor(code) {
    super('Codex code identity check did not complete.');
    this.name = 'CodeIdentityError';
    Object.defineProperty(this, 'code', { value: CODES.has(code) ? code : 'io_unconfirmed', enumerable: true });
    Object.defineProperty(this, 'stack', { value: undefined });
  }
}
const fail = code => { throw new CodeIdentityError(code); };
const safeCode = error => error instanceof CodeIdentityError ? error.code : 'io_unconfirmed';
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
function closed(value, keys) {
  if (!value || typeof value !== 'object' || Array.isArray(value) ||
      ![Object.prototype, null].includes(Object.getPrototypeOf(value)) || Reflect.ownKeys(value).length !== keys.length) return false;
  const descriptors = Object.getOwnPropertyDescriptors(value);
  return keys.every(k => Object.hasOwn(descriptors, k) && Object.hasOwn(descriptors[k], 'value'));
}
const APPROVAL_KEYS = ['schemaVersion', 'ownerApproved', 'plan', 'tool', 'executable', 'maximumFileChecks', 'maxBytes', 'maxDurationMs', 'sdkExecution', 'login', 'oauth', 'models', 'configurationReads', 'configurationWrites'];
export function validateCodeIdentityApproval(value, expected) {
  if (!closed(value, APPROVAL_KEYS) || value.schemaVersion !== 1 || value.ownerApproved !== true ||
      !closed(value.plan, ['path', 'sha256']) || !closed(value.tool, ['path', 'sha256']) ||
      value.plan.path !== CODEX_IDENTITY_PLAN || value.tool.path !== CODEX_IDENTITY_TOOL ||
      typeof value.plan.sha256 !== 'string' || typeof value.tool.sha256 !== 'string' ||
      !SHA.test(value.plan.sha256) || !SHA.test(value.tool.sha256) || value.executable !== CODEX_EXECUTABLE ||
      value.maximumFileChecks !== 1 || value.maxBytes !== CODEX_IDENTITY_LIMITS.maxBytes ||
      value.maxDurationMs !== CODEX_IDENTITY_LIMITS.maxDurationMs ||
      ['sdkExecution', 'login', 'oauth', 'models', 'configurationReads', 'configurationWrites'].some(k => value[k] !== false)) fail('approval_rejected');
  if (expected && (value.plan.sha256 !== expected.planSha256 || value.tool.sha256 !== expected.toolSha256)) fail('approval_rejected');
  return value;
}

/** A small immutable fd/path stamp; no paths or code bytes enter it. */
export function codeIdentityStamp(stat, limit = CODEX_IDENTITY_LIMITS.maxBytes, privateOwner = false) {
  const keys = ['dev', 'ino', 'size', 'mode', 'mtimeNs', 'ctimeNs', 'nlink', 'uid'];
  if (typeof stat?.isFile !== 'function' || typeof stat?.isSymbolicLink !== 'function' ||
      !stat.isFile() || stat.isSymbolicLink() || keys.some(k => typeof stat[k] !== 'bigint') ||
      stat.size < 0n || stat.size > BigInt(limit) || (stat.mode & 0o022n) !== 0n) fail('file_rejected');
  if (privateOwner && (stat.uid !== BigInt(process.getuid()) || stat.nlink !== 1n || (stat.mode & 0o7777n) !== 0o600n)) fail('input_rejected');
  return Object.freeze(Object.fromEntries(keys.map(k => [k, String(stat[k])])));
}
const sameStamp = (a, b) => Object.keys(a).every(k => a[k] === b[k]);
const checkTime = (now, deadline, signal) => { if (signal?.aborted || now() >= deadline) fail('deadline'); };

function hintScanner() {
  let token = '', overflow = false, truncated = false;
  const hints = new Set();
  // Restrict prereleases to known public channel labels, not arbitrary strings/IDs.
  const semver = /^(?:0|[1-9]\d{0,5})\.(?:0|[1-9]\d{0,5})\.(?:0|[1-9]\d{0,5})(?:-(?:alpha|beta|rc|dev|nightly)(?:\.(?:0|[1-9]\d{0,5})){0,2})?$/;
  function finish() {
    if (!overflow && token.length <= CODEX_IDENTITY_LIMITS.hintBytes && semver.test(token) && !hints.has(token)) {
      if (hints.size < CODEX_IDENTITY_LIMITS.hints) hints.add(token); else truncated = true;
    }
    token = ''; overflow = false;
  }
  return {
    update(bytes) {
      for (const c of bytes) {
        const word = c >= 48 && c <= 57 || c >= 65 && c <= 90 || c >= 97 && c <= 122 || c === 45 || c === 46 || c === 43;
        if (!word) { finish(); continue; }
        if (token.length < CODEX_IDENTITY_LIMITS.hintBytes && !overflow) token += String.fromCharCode(c);
        else { token = ''; overflow = true; }
      }
    },
    result() {
      finish();
      return Object.freeze({ status: truncated || hints.size > 1 ? 'ambiguous' : hints.size ? 'single_embedded_candidate' : 'not_observed',
        candidates: Object.freeze([...hints]), truncated, runtimeVersionVerified: false, mayBeDependencyVersion: true });
    },
  };
}

/** Explicit probe only; there is no default SDK-opening dependency in tests. */
export async function inspectCodeIdentity(probe, { now, deadline, signal }) {
  checkTime(now, deadline, signal);
  const before = codeIdentityStamp(probe.before);
  const hash = createHash('sha256'), hints = hintScanner();
  let bytes = 0;
  for await (const chunk of probe.chunks(signal)) {
    checkTime(now, deadline, signal);
    if (!Buffer.isBuffer(chunk) && !(chunk instanceof Uint8Array)) fail('file_rejected');
    if (bytes + chunk.byteLength > CODEX_IDENTITY_LIMITS.maxBytes) fail('byte_limit');
    if (BigInt(bytes + chunk.byteLength) > probe.before.size) fail('file_changed');
    bytes += chunk.byteLength; hash.update(chunk); hints.update(chunk);
  }
  checkTime(now, deadline, signal);
  const after = codeIdentityStamp(await probe.after());
  const finalPath = codeIdentityStamp(await probe.pathAfter());
  checkTime(now, deadline, signal);
  if (!sameStamp(before, after) || !sameStamp(after, finalPath) || String(bytes) !== before.size) fail('file_changed');
  return Object.freeze({ sha256: hash.digest('hex'), bytes, stableMetadata: true, metadata: after, versionHints: hints.result() });
}

/** The CLI and fixture entry use the exact same approval -> reserve -> open ordering. */
export async function runCodeIdentityCheck(io) {
  const approvalInput = await io.loadApproval();
  const approved = validateCodeIdentityApproval(approvalInput.record);
  const expected = await io.loadSourceBindings();
  validateCodeIdentityApproval(approved, expected);
  const reservation = { schemaVersion: 1, origin: 'approved_code_file_check', planSha256: expected.planSha256,
    toolSha256: expected.toolSha256, ownerApprovalSha256: approvalInput.sha256, maximumFileChecks: 1,
    maxBytes: CODEX_IDENTITY_LIMITS.maxBytes, maxDurationMs: CODEX_IDENTITY_LIMITS.maxDurationMs,
    sdkExecution: false, startedAt: new Date().toISOString() };
  await io.reserve(reservation); // Exclusive check-01 and reservation before even target lstat/open.
  const now = io.now ?? (() => performance.now()), start = now(), deadline = start + CODEX_IDENTITY_LIMITS.maxDurationMs;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), CODEX_IDENTITY_LIMITS.maxDurationMs);
  let probe, identity, failure;
  try {
    probe = await io.openFixedExecutable(controller.signal);
    identity = await inspectCodeIdentity(probe, { now, deadline, signal: controller.signal });
  } catch (error) { failure = safeCode(error); }
  finally {
    clearTimeout(timer);
    if (probe) { try { await probe.close(); } catch { failure ??= 'close_unconfirmed'; } }
  }
  // Late read/metadata/close must never become an accepted stable identity.
  if (now() >= deadline) failure = 'deadline';
  const result = { schemaVersion: 1, origin: 'approved_code_file_check', status: failure ? 'not_confirmed' : 'stable_code_identity',
    errorClass: failure ?? null, endedAt: new Date().toISOString(), monotonicElapsedMs: Math.max(0, now() - start),
    fileChecksReserved: 1, identity: failure ? null : identity, sdkExecutions: 0, externalProcesses: 0,
    configurationReads: false, configurationWrites: false, login: false, oauth: false, models: false,
    runtimeVersionVerified: false, rawCodePersisted: false, rawErrorsPersisted: false };
  await io.saveResult(result);
  return result;
}

async function canonicalDirectory(directory, privateMode = false) {
  let stat;
  try { stat = await fs.lstat(directory, { bigint: true }); } catch { fail('input_unavailable'); }
  if (!stat.isDirectory() || stat.isSymbolicLink() || await fs.realpath(directory) !== directory ||
      privateMode && (stat.uid !== BigInt(process.getuid()) || (stat.mode & 0o7777n) !== 0o700n)) fail('input_rejected');
}

async function openRegular(file, limit, privateOwner) {
  let handle;
  try {
    if (await fs.realpath(file) !== file) fail('file_rejected');
    const pathBefore = codeIdentityStamp(await fs.lstat(file, { bigint: true }), limit, privateOwner);
    handle = await fs.open(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    const before = await handle.stat({ bigint: true });
    if (!sameStamp(pathBefore, codeIdentityStamp(before, limit, privateOwner))) fail('file_changed');
    return { before,
      async *chunks(signal) {
        const buffer = Buffer.alloc(65536); let position = 0;
        // Stop at the initial fd size: never read more than the approved byte cap.
        while (BigInt(position) < before.size) {
          if (signal?.aborted) fail('deadline');
          const count = Math.min(buffer.length, Number(before.size - BigInt(position)));
          const { bytesRead } = await handle.read(buffer, 0, count, position);
          if (signal?.aborted) fail('deadline');
          if (!bytesRead) break;
          position += bytesRead; yield buffer.subarray(0, bytesRead);
        }
      },
      after: () => handle.stat({ bigint: true }),
      async pathAfter() { if (await fs.realpath(file) !== file) fail('file_changed'); return fs.lstat(file, { bigint: true }); },
      close: () => handle.close(),
    };
  } catch (error) {
    if (handle) { try { await handle.close(); } catch { /* No result may be accepted. */ } }
    if (error instanceof CodeIdentityError) throw error;
    fail(privateOwner ? 'input_unavailable' : 'file_unavailable');
  }
}

/** Shared regular/no-follow/bounded reader, exercised only on synthetic fixture files. */
export async function readCodeIdentityInput(file, limit, privateOwner = false) {
  const probe = await openRegular(file, limit, privateOwner);
  try {
    const chunks = []; let length = 0;
    for await (const bytes of probe.chunks()) { length += bytes.length; if (length > limit) fail('input_rejected'); chunks.push(Buffer.from(bytes)); }
    const after = codeIdentityStamp(await probe.after(), limit, privateOwner), finalPath = codeIdentityStamp(await probe.pathAfter(), limit, privateOwner);
    if (!sameStamp(codeIdentityStamp(probe.before, limit, privateOwner), after) || !sameStamp(after, finalPath) || String(length) !== after.size) fail('file_changed');
    return Buffer.concat(chunks, length);
  } finally { await probe.close(); }
}

async function exclusiveJson(file, value) {
  let handle;
  try { handle = await fs.open(file, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o600);
    await handle.writeFile(JSON.stringify(value, null, 2) + '\n'); await handle.sync();
  } catch { fail('receipt_failed'); } finally { if (handle) await handle.close(); }
}

function realIo() {
  const check = path.join(BASE, 'check-01');
  return {
    async loadApproval() {
      await canonicalDirectory(ROOT); await canonicalDirectory(path.join(ROOT, '.local')); await canonicalDirectory(BASE, true);
      const bytes = await readCodeIdentityInput(path.join(BASE, 'owner-approval.json'), CODEX_IDENTITY_LIMITS.approvalBytes, true);
      let record; try { record = JSON.parse(bytes.toString('utf8')); } catch { fail('approval_rejected'); }
      return { record, sha256: digest(bytes) };
    },
    async loadSourceBindings() {
      for (const dir of ['docs', 'docs/phase4', 'docs/phase4/native', 'tools', 'tools/phase4']) await canonicalDirectory(path.join(ROOT, dir));
      const plan = await readCodeIdentityInput(path.join(ROOT, CODEX_IDENTITY_PLAN), 1048576);
      const tool = await readCodeIdentityInput(path.join(ROOT, CODEX_IDENTITY_TOOL), 1048576);
      return { planSha256: digest(plan), toolSha256: digest(tool) };
    },
    async reserve(record) {
      await canonicalDirectory(BASE, true);
      try { await fs.mkdir(check, { mode: 0o700 }); } catch (error) { fail(error?.code === 'EEXIST' ? 'check_already_exists' : 'reservation_failed'); }
      await canonicalDirectory(check, true);
      await exclusiveJson(path.join(check, 'reservation.json'), record);
    },
    openFixedExecutable: () => openRegular(CODEX_EXECUTABLE, CODEX_IDENTITY_LIMITS.maxBytes, false),
    saveResult: result => exclusiveJson(path.join(check, 'result.json'), result),
  };
}

async function main() {
  if (process.argv.length !== 2) fail('invocation_rejected');
  const result = await runCodeIdentityCheck(realIo());
  // The code identity and embedded hints stay in the private result, never stdout.
  console.log(JSON.stringify({ status: result.status, receiptSaved: true }));
}
if (process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url) {
  main().catch(error => { console.error(JSON.stringify({ status: 'not_confirmed', errorClass: safeCode(error) })); process.exitCode = 1; });
}
