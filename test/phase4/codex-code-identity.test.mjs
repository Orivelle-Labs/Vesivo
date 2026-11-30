// Synthetic bytes/fake probes only. Never run the normal CLI or installed SDK.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { CODEX_EXECUTABLE, CODEX_IDENTITY_PLAN, CODEX_IDENTITY_TOOL, CODEX_IDENTITY_LIMITS as LIMITS,
  CodeIdentityError, validateCodeIdentityApproval, codeIdentityStamp, inspectCodeIdentity,
  readCodeIdentityInput, runCodeIdentityCheck } from '../../tools/phase4/codex-code-identity.mjs';

const sha = b => createHash('sha256').update(b).digest('hex');
const approved = () => ({ schemaVersion: 1, ownerApproved: true, plan: { path: CODEX_IDENTITY_PLAN, sha256: 'a'.repeat(64) },
  tool: { path: CODEX_IDENTITY_TOOL, sha256: 'b'.repeat(64) }, executable: CODEX_EXECUTABLE,
  maximumFileChecks: 1, maxBytes: LIMITS.maxBytes, maxDurationMs: LIMITS.maxDurationMs,
  sdkExecution: false, login: false, oauth: false, models: false, configurationReads: false, configurationWrites: false });
const metadata = (size, extra = {}) => ({ isFile: () => true, isSymbolicLink: () => false,
  dev: 1n, ino: 2n, size: BigInt(size), mode: 0o100755n, uid: BigInt(process.getuid()), nlink: 1n, mtimeNs: 20n, ctimeNs: 30n, ...extra });
function probe(chunks, extra = {}) { const before = metadata(chunks.reduce((n, b) => n + b.length, 0));
  return { before, async *chunks() { yield* chunks; }, after: async () => before, pathAfter: async () => before, close: async () => {}, ...extra }; }
const options = () => ({ now: () => 0, deadline: 30000 });
const fixed = code => error => error instanceof CodeIdentityError && error.code === code && error.stack === undefined && !JSON.stringify(error).includes('PRIVATE_CANARY');

test('unapproved or mismatched entry never reserves or opens a target; approved entry reserves before one read', async () => {
  for (const mutate of [o => { o.ownerApproved = false; }, o => { o.extra = 'PRIVATE_CANARY'; },
    o => { o.maximumFileChecks = 2; }, o => { o.maxDurationMs = 30001; }, o => { o.maxBytes++; },
    o => { o.plan.path = 'old-plan'; }, o => { o.tool.sha256 = 'B'.repeat(64); },
    o => { o.sdkExecution = true; }, o => { o.configurationReads = true; }]) {
    const record = approved(); mutate(record); let sideEffects = 0;
    await assert.rejects(runCodeIdentityCheck({ loadApproval: async () => ({ record, sha256: 'c'.repeat(64) }),
      loadSourceBindings: async () => { sideEffects++; }, reserve: async () => { sideEffects++; }, openFixedExecutable: async () => { sideEffects++; } }), fixed('approval_rejected'));
    assert.equal(sideEffects, 0);
  }
  let opened = 0, reserved = 0;
  await assert.rejects(runCodeIdentityCheck({ loadApproval: async () => ({ record: approved(), sha256: 'c'.repeat(64) }),
    loadSourceBindings: async () => ({ planSha256: 'd'.repeat(64), toolSha256: 'b'.repeat(64) }),
    reserve: async () => { reserved++; }, openFixedExecutable: async () => { opened++; } }), fixed('approval_rejected'));
  assert.equal(reserved, 0); assert.equal(opened, 0);
  const order = [], bytes = Buffer.from('synthetic code'); let saved;
  const out = await runCodeIdentityCheck({ loadApproval: async () => ({ record: approved(), sha256: 'c'.repeat(64) }),
    loadSourceBindings: async () => ({ planSha256: 'a'.repeat(64), toolSha256: 'b'.repeat(64) }),
    reserve: async () => { order.push('reserve'); }, openFixedExecutable: async () => { order.push('open'); return probe([bytes], { close: async () => order.push('close') }); },
    saveResult: async value => { saved = value; order.push('save'); }, now: () => 0 });
  assert.deepEqual(order, ['reserve', 'open', 'close', 'save']); assert.equal(out, saved);
  assert.equal(saved.status, 'stable_code_identity'); assert.equal(saved.identity.sha256, sha(bytes));
  assert.equal(saved.sdkExecutions, 0); assert.equal(saved.externalProcesses, 0); assert.equal(saved.runtimeVersionVerified, false);
});

test('one synthetic stream yields exact SHA/bytes and only bounded ambiguous version hints, not a runtime version', async () => {
  const chunks = [Buffer.from(['PRIVATE_CANARY', 'version', '0.171.0-al'].join('\0')), Buffer.from(['pha.13', 'library', '1.2.3', ''].join('\0'))];
  const out = await inspectCodeIdentity(probe(chunks), options());
  assert.equal(out.sha256, sha(Buffer.concat(chunks))); assert.equal(out.bytes, Buffer.concat(chunks).length);
  assert.deepEqual(out.versionHints.candidates, ['0.171.0-alpha.13', '1.2.3']); assert.equal(out.versionHints.status, 'ambiguous');
  assert.equal(out.versionHints.runtimeVersionVerified, false); assert.equal(JSON.stringify(out).includes('PRIVATE_CANARY'), false);
  const hints = Array.from({ length: 12 }, (_, n) => `${n}.2.3`).join('\0');
  const many = await inspectCodeIdentity(probe([Buffer.from(hints)]), options());
  assert.equal(many.versionHints.candidates.length, 8); assert.equal(many.versionHints.truncated, true);
  const none = await inspectCodeIdentity(probe([Buffer.from('not-a-version PRIVATE_CANARY')]), options());
  assert.equal(none.versionHints.status, 'not_observed'); assert.equal(none.sha256, sha(Buffer.from('not-a-version PRIVATE_CANARY')));
});

test('metadata, exact byte count, size cap and absolute deadline reject unstable synthetic identity', async () => {
  assert.equal(codeIdentityStamp(metadata(LIMITS.maxBytes)).size, String(LIMITS.maxBytes));
  assert.throws(() => codeIdentityStamp(metadata(LIMITS.maxBytes + 1)), fixed('file_rejected'));
  for (const changed of ['dev', 'ino', 'size', 'mode', 'mtimeNs', 'ctimeNs']) {
    const p = probe([Buffer.from('abc')]); p.after = async () => ({ ...p.before, [changed]: p.before[changed] + 1n });
    await assert.rejects(inspectCodeIdentity(p, options()), error => error instanceof CodeIdentityError);
  }
  await assert.rejects(inspectCodeIdentity(probe([Buffer.from('abc')], { before: metadata(4) }), options()), fixed('file_changed'));
  await assert.rejects(inspectCodeIdentity(probe([Buffer.from('abc')], { pathAfter: async () => metadata(3, { ino: 99n }) }), options()), fixed('file_changed'));
  await assert.rejects(inspectCodeIdentity(probe([Buffer.from('abc')], { before: metadata(3, { mode: 0o100775n }) }), options()), fixed('file_rejected'));
  await assert.rejects(inspectCodeIdentity(probe([Buffer.from('abc')]), { now: () => 30000, deadline: 30000 }), fixed('deadline'));
  let time = 0, saved;
  await runCodeIdentityCheck({ loadApproval: async () => ({ record: approved(), sha256: 'c'.repeat(64) }),
    loadSourceBindings: async () => ({ planSha256: 'a'.repeat(64), toolSha256: 'b'.repeat(64) }), reserve: async () => {},
    openFixedExecutable: async () => probe([Buffer.from('abc')], { close: async () => { time = 30000; } }),
    saveResult: async value => { saved = value; }, now: () => time });
  assert.equal(saved.status, 'not_confirmed'); assert.equal(saved.errorClass, 'deadline'); assert.equal(saved.identity, null);
});

test('private approval reader rejects synthetic symlinks, hardlinks, loose modes and oversized files without following', async () => {
  const dir = await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(), 'vesivo-code-identity-fixture-')));
  try {
    const file = path.join(dir, 'owner.json'); const bytes = Buffer.from('{"synthetic":true}');
    await fs.writeFile(file, bytes, { mode: 0o600 }); assert.deepEqual(await readCodeIdentityInput(file, 65536, true), bytes);
    const link = path.join(dir, 'alias'); await fs.symlink(file, link);
    await assert.rejects(readCodeIdentityInput(link, 65536, true), error => error instanceof CodeIdentityError);
    const realParent = path.join(dir, 'real-parent'); await fs.mkdir(realParent);
    await fs.writeFile(path.join(realParent, 'synthetic.json'), bytes, { mode: 0o600 });
    const parentAlias = path.join(dir, 'parent-alias'); await fs.symlink(realParent, parentAlias);
    await assert.rejects(readCodeIdentityInput(path.join(parentAlias, 'synthetic.json'), 65536, true), fixed('file_rejected'));
    const hard = path.join(dir, 'hard'); await fs.link(file, hard);
    await assert.rejects(readCodeIdentityInput(file, 65536, true), fixed('input_rejected')); await fs.unlink(hard);
    await fs.chmod(file, 0o644); await assert.rejects(readCodeIdentityInput(file, 65536, true), fixed('input_rejected'));
    await fs.chmod(file, 0o600); await fs.writeFile(file, Buffer.alloc(65537));
    await assert.rejects(readCodeIdentityInput(file, 65536, true), fixed('file_rejected'));
  } finally { await fs.rm(dir, { recursive: true, force: true }); }
});
