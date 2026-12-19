import test from 'node:test';
import assert from 'node:assert/strict';
import { buildCodexObservationQuery } from '../../tools/phase4/codex-observation-query.mjs';

const binding = overrides => ({ schemaVersion: 1, origin: 'synthetic', pid: 4123, parentPid: 4000, processGroup: 4123, startedAt: '2026-12-31T23:59:59.250Z', endedAt: '2027-01-01T00:00:29.250Z', ...overrides });

test('query limits a single PID and exact Sandbox target across UTC day boundaries', () => {
  const query = buildCodexObservationQuery(binding());
  assert.equal(query.command, '/usr/bin/log');
  const arg = flag => query.args[query.args.indexOf(flag) + 1];
  assert.equal(arg('--start'), '2026-12-31 23:59:59+00:00');
  assert.equal(arg('--end'), '2027-01-01 00:00:30+00:00');
  assert.equal(query.queryWindowMs, 31000);
  assert.deepEqual(query.redactionWindow, { startedAt: binding().startedAt, endedAt: binding().endedAt });
  assert.match(arg('--predicate'), /^\(processIdentifier == 4123\) OR /);
  assert.match(arg('--predicate'), /composedMessage BEGINSWITH "Sandbox: codex\(4123\) deny\("/);
  assert.match(arg('--predicate'), /process == "kernel" OR process == "sandboxd"/);
  assert.equal(query.args.includes('--last'), false);
  assert.equal(query.args.includes('--archive'), false);
  assert.equal(query.executionPerformed, false);
  assert.equal(query.authorizationGranted, false);
  assert.equal(query.actualLogFormatCompatibilityProven, false);
  const precise = buildCodexObservationQuery(binding({ startedAt: '2026-11-30T00:00:00.000000001Z', endedAt: '2026-11-30T00:00:30.000000001Z' }));
  assert.equal(precise.args[precise.args.indexOf('--end') + 1], '2026-11-30 00:00:31+00:00');
  assert.equal(precise.queryWindowMs, 31000);
  assert.equal(precise.redactionWindow.endedAt, '2026-11-30T00:00:30.000000001Z');
});

test('untrusted binding cannot insert predicates, executable options or widen a window', () => {
  for (const change of [{ pid: '4123 OR TRUE' }, { pid: NaN }, { origin: 'actual; run' }, { endedAt: '2027-01-01T00:00:29.251Z' }, { startedAt: '2026-12-31 23:59:59' }]) {
    assert.throws(() => buildCodexObservationQuery(binding(change)));
  }
  assert.throws(() => buildCodexObservationQuery(binding({ command: '/bin/sh', predicate: 'TRUE', timeoutMs: 999999, maximumOutputBytes: Infinity, claimedActual: true })));
  const query = buildCodexObservationQuery(binding());
  assert.equal(query.command, '/usr/bin/log');
  assert.equal(query.inputOrigin, 'synthetic');
  assert.equal(query.maximumOutputBytes, 1024 * 1024);
  assert.equal(query.timeoutMs, 5000);
  assert.equal(query.authorizationGranted, false);
});
