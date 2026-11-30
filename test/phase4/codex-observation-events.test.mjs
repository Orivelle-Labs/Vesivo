// All inputs are constructed here. No real SDK, logs, preferences or processes.
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CODEX_OBSERVATION_LIMITS as LIMITS,
  CODEX_OBSERVATION_OPERATIONS as OPERATIONS,
  CODEX_OBSERVATION_PREFERENCE_SERVICES as SERVICES,
  CodexObservationInputError,
  normalizeCodexObservationBinding as normalize,
  parseCodexObservationEvents as parse,
} from '../../tools/phase4/codex-observation-events.mjs';

const CANARY = 'PRIVATE_CANARY_/Users/private/config?key=do-not-export';
const binding = (extra = {}) => ({
  schemaVersion: 1, origin: 'synthetic', pid: 1234, parentPid: 1200, processGroup: 1234,
  startedAt: '2026-11-30T00:00:00.000Z', endedAt: '2026-11-30T00:00:30.000Z', ...extra,
});
const event = (extra = {}) => ({
  timestamp: '2026-11-30T00:00:01.000Z', processID: 1234,
  eventMessage: 'Sandbox: codex(1234) deny(1) mach-lookup com.apple.cfprefsd.agent', ...extra,
});
const input = events => JSON.stringify(events);
function rejects(fn, code) {
  assert.throws(fn, error => {
    assert.equal(error instanceof CodexObservationInputError, true);
    assert.equal(error.code, code);
    assert.equal(error.message, 'Invalid Codex observation input.');
    assert.equal(error.stack, undefined);
    assert.equal(JSON.stringify(error).includes(CANARY), false);
    return true;
  });
}

test('synthetic binding normalization is closed, UTC and bounded without getters or injected command metadata', () => {
  const b = binding({ startedAt: '2026-11-30T00:00:00+00:00', endedAt: '2026-11-30T00:00:30+0000' });
  const prior = JSON.stringify(b), out = normalize(b);
  assert.deepEqual(out, binding());
  assert.equal(Object.isFrozen(out), true);
  assert.equal(JSON.stringify(b), prior);
  assert.equal(normalize(binding({ endedAt: binding().startedAt })).endedAt, binding().startedAt);
  assert.equal(normalize(binding({ startedAt: '2026-11-30T00:00:00.000000001Z', endedAt: '2026-11-30T00:00:30.000000001Z' })).startedAt, '2026-11-30T00:00:00.000000001Z');
  for (const extra of [
    { command: CANARY }, { predicate: CANARY }, { claimedActual: true }, { approvalRef: CANARY },
    { schemaVersion: 2 }, { origin: 'actual' }, { pid: '1234' }, { parentPid: 0 },
    { processGroup: 1.5 }, { pid: Number.MAX_SAFE_INTEGER + 1 },
    { endedAt: '2026-11-30T00:00:30.000000001Z' }, { endedAt: '2026-11-29T23:59:59Z' },
    { startedAt: '2026-11-30T00:00:00' }, { startedAt: '2026-11-30T08:00:00+08:00' },
    { startedAt: '2026-02-30T00:00:00Z' },
  ]) rejects(() => normalize(binding(extra)), 'invalid_binding');
  rejects(() => normalize({ ...binding(), [Symbol('unknown')]: CANARY }), 'invalid_binding');
  let invoked = 0;
  const accessor = binding();
  Object.defineProperty(accessor, 'origin', { get() { invoked++; return 'synthetic'; } });
  rejects(() => normalize(accessor), 'invalid_binding');
  assert.equal(invoked, 0);
  rejects(() => normalize(Object.create(binding())), 'invalid_binding');
});

test('synthetic PID ownership requires exact numeric identity or a closed system emitter and exact actor, never substrings', () => {
  const events = [
    event({ eventMessage: 'Failed to synchronize managed preferences', origin: 'approved_sdk_startup', claimedActual: true }),
    event({ processID: 12345, eventMessage: 'Sandbox: codex(12345) deny(1) mach-lookup com.apple.cfprefsd.agent' }),
    event({ processID: '1234', eventMessage: 'mentions codex(1234) and ' + CANARY }),
    event({ processID: 0, process: 'kernel', processImagePath: '/kernel', eventMessage: 'Sandbox: codex(1234) deny(1) mach-lookup com.apple.cfprefsd.daemon' }),
    event({ processID: 998, process: 'sandboxd', processImagePath: '/usr/libexec/sandboxd', eventMessage: 'Sandbox: codex(1234) deny(1) file-read-data ' + CANARY }),
    event({ eventMessage: 'Sandbox: codex(12345) deny(1) file-read-data ' + CANARY }),
    event({ eventMessage: 'prefix Sandbox: codex(1234) deny(1) mach-lookup com.apple.cfprefsd.agent' }),
    event({ eventMessage: 'Sandbox: otherapp(1234) deny(1) mach-lookup com.apple.cfprefsd.agent' }),
    event({ processID: 998, process: 'ordinary-editor' }),
    event({ processID: 998 }),
    event({ processID: 998, process: 'kernel', processImagePath: '/usr/libexec/sandboxd' }),
    event({ processID: 998, process: 'kernel', processImagePath: '/tmp/' + CANARY }),
    event({ processID: 998, process: 'ordinary-editor', processImagePath: '/usr/libexec/sandboxd' }),
    event({ processID: 0, processImagePath: '/kernel' }),
    event({ processID: 998, process: 'sandboxd' }),
    event({ process: 'ordinary-editor', processImagePath: '/tmp/' + CANARY }),
  ];
  const out = parse(binding(), input(events));
  assert.deepEqual(out.counts, { records: 16, tailDiscarded: 0, invalidTimestamp: 0, outsideWindow: 0,
    otherProcess: 8, attributedRecords: 8, noDenialEvidence: 3, denialRecords: 5 });
  assert.equal(out.status, 'observed');
  assert.equal(out.inputOrigin, 'synthetic');
  assert.equal(out.actualExecutionVerifiedByParser, false);
  assert.equal(out.cause, 'not_established');
  assert.equal(JSON.stringify(out).includes(CANARY), false);
  const ownInfo = parse(binding({ origin: 'approved_sdk_startup' }), input([events[0]]));
  assert.equal(ownInfo.status, 'not_observed');
  assert.equal(ownInfo.inputOrigin, 'approved_sdk_startup');
  assert.equal(ownInfo.actualExecutionVerifiedByParser, false);
  assert.equal(ownInfo.cause, 'not_established');
  assert.equal(parse(binding(), input([event({ processID: 1, eventMessage: 'Sandbox: codex(01234) deny(1) file-read-data ' + CANARY })])).status, 'not_observed');
  const duplicateEmitter = '{"timestamp":"2026-11-30T00:00:01Z","processID":0,"process":"kernel","process":"sandboxd","eventMessage":"safe"}';
  const duplicateImage = '{"timestamp":"2026-11-30T00:00:01Z","processID":0,"processImagePath":"/kernel","processImagePath":"/kernel","eventMessage":"safe"}';
  rejects(() => parse(binding(), duplicateEmitter), 'duplicate_event_field');
  rejects(() => parse(binding(), duplicateImage), 'duplicate_event_field');
});

test('synthetic denial summaries expose only closed categories and UTC, never raw operations, services or sensitive canaries', () => {
  const operations = [
    'mach-lookup com.apple.cfprefsd.agent',
    'mach-lookup com.apple.cfprefsd.daemon',
    'mach-lookup com.apple.cfprefsd.agent.' + CANARY,
    'file-read-data ' + CANARY,
    'file-write-create ' + CANARY,
    'network-outbound ' + CANARY,
    'unknown-future-operation ' + CANARY,
  ];
  const events = operations.map(op => event({ eventMessage: 'Sandbox: codex(1234) deny(1) ' + op,
    processImagePath: CANARY, user: CANARY, raw: CANARY, diagnostic: { cause: CANARY, claimedActual: true } }));
  const out = parse(binding(), input(events)), serialized = JSON.stringify(out);
  assert.equal(out.counts.denialRecords, 7);
  assert.equal(serialized.includes(CANARY), false);
  assert.equal(serialized.includes('com.apple.cfprefsd.'), false);
  assert.equal(serialized.includes('processID'), false);
  assert.equal(serialized.includes('1234'), false);
  assert.equal(out.denials.every(x => OPERATIONS.includes(x.operation) && SERVICES.includes(x.preferenceService)), true);
  assert.equal(out.denials.some(x => x.operation === 'other_denial' && x.preferenceService === 'not_applicable'), true);
  assert.equal(out.denials.some(x => x.operation === 'mach_lookup' && x.preferenceService === 'other_or_unclassified'), true);
  assert.equal(out.denials.every(x => x.firstAt === '2026-11-30T00:00:01.000Z' && x.lastAt === x.firstAt), true);
  assert.equal(Object.isFrozen(out) && Object.isFrozen(out.counts) && Object.isFrozen(out.denials), true);
  assert.equal(out.cause, 'not_established');
});

test('synthetic explicit-offset timestamps normalize to UTC with inclusive and nanosecond-exact bounds; naive dates give no evidence', () => {
  const stamps = [
    '2026-11-30 08:00:00.000000+0800', '2026-11-29T19:00:30.000000-05:00',
    '2026-11-30T00:00:00.000000001Z',
    '2026-11-29T23:59:59.999999999Z', '2026-11-30T00:00:30.000000001Z',
    '2026-11-30 00:00:10.000000', '2026-02-30T00:00:01Z', '2026-11-30T00:00:01+24:00',
  ];
  const out = parse(binding(), stamps.map(timestamp => JSON.stringify(event({ timestamp }))).join('\n'));
  assert.equal(out.counts.denialRecords, 3);
  assert.equal(out.counts.outsideWindow, 2);
  assert.equal(out.counts.invalidTimestamp, 3);
  assert.deepEqual(out.denials, [{ operation: 'mach_lookup', preferenceService: 'cfprefsd_agent',
    count: 3, firstAt: binding().startedAt, lastAt: binding().endedAt }]);
  const missing = parse(binding(), input([{ processID: 1234, eventMessage: event().eventMessage }]));
  assert.equal(missing.status, 'not_observed');
  assert.equal(missing.counts.invalidTimestamp, 1);
  assert.equal(missing.cause, 'not_established');
});

test('synthetic JSON/NDJSON aliases must strictly agree; finished presence discards every semantic field without establishing completion', () => {
  const one = event(), aliases = { ...one, processIdentifier: one.processID,
    composedMessage: one.eventMessage, date: one.timestamp };
  assert.deepEqual(parse(binding(), Buffer.from(input([aliases]))), parse(binding(), JSON.stringify(aliases) + '\r\n'));
  for (const extra of [
    { processIdentifier: 12345 }, { composedMessage: CANARY },
    { date: '2026-11-30T08:00:01.000+08:00' },
  ]) rejects(() => parse(binding(), input([{ ...one, ...extra }])), 'conflicting_aliases');
  const duplicate = '{"timestamp":"2026-11-30T00:00:01Z","processID":1234,"process\\u0049D":1234,"eventMessage":"safe"}';
  rejects(() => parse(binding(), duplicate), 'duplicate_event_field');
  const tails = [false, true, 0, null, CANARY, { secret: CANARY }].map(finished => ({
    ...one, finished, timestamp: CANARY, date: 'conflict', processIdentifier: 12345, extra: CANARY,
  }));
  const out = parse(binding(), input(tails));
  assert.equal(out.status, 'not_observed');
  assert.equal(out.counts.records, 6);
  assert.equal(out.counts.tailDiscarded, 6);
  assert.equal(out.counts.denialRecords, 0);
  assert.equal(JSON.stringify(out).includes(CANARY), false);
  assert.equal(out.cause, 'not_established');
  assert.equal(parse(binding(), '').status, 'not_observed');
  assert.equal(parse(binding(), '[]').status, 'not_observed');
  assert.equal(parse(binding(), input([one, { finished: CANARY }])).counts.denialRecords, 1);
});

test('synthetic byte/record/format limits fail closed with fixed errors and no partial evidence', () => {
  const ordinary = event({ eventMessage: 'ordinary information', padding: '' });
  function padded(size) {
    const empty = JSON.stringify(ordinary), padding = 'x'.repeat(size - Buffer.byteLength(empty));
    return JSON.stringify({ ...ordinary, padding });
  }
  const exact = padded(LIMITS.recordBytes);
  assert.equal(Buffer.byteLength(exact), LIMITS.recordBytes);
  assert.equal(parse(binding(), exact).counts.records, 1);
  rejects(() => parse(binding(), padded(LIMITS.recordBytes + 1)), 'record_too_large');
  rejects(() => parse(binding(), JSON.stringify({ ...ordinary, padding: '界'.repeat(6000) })), 'record_too_large');
  const maximumInput = '[' + [...Array(63).fill(exact), padded(LIMITS.recordBytes - 65)].join(',') + ']';
  assert.equal(Buffer.byteLength(maximumInput), LIMITS.inputBytes);
  assert.equal(parse(binding(), maximumInput).counts.records, 64);
  rejects(() => parse(binding(), maximumInput + ' '), 'input_too_large');
  assert.equal(parse(binding(), input(Array(LIMITS.records).fill(ordinary))).counts.records, LIMITS.records);
  rejects(() => parse(binding(), input(Array(LIMITS.records + 1).fill({ finished: true }))), 'too_many_records');
  rejects(() => parse(binding(), Buffer.from([0xc3, 0x28])), 'invalid_encoding');
  rejects(() => parse(binding(), '{"eventMessage":"' + CANARY), 'invalid_event_format');
  rejects(() => parse(binding(), JSON.stringify(event()) + '\nnot-json-' + CANARY), 'invalid_event_format');
  rejects(() => parse(binding(), input([event(), 1])), 'invalid_event_format');
  rejects(() => parse(binding(), 'null'), 'invalid_event_format');
  rejects(() => parse(binding(), ordinary), 'invalid_event_format');
});
