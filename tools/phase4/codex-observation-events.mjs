/**
 * Pure parser for given JSON/NDJSON metadata, not a log reader or SDK launcher.
 * Supported event shapes are a synthetic contract, not verified macOS output.
 * The binding declares input provenance; neither it nor a message proves cause.
 */
export const CODEX_OBSERVATION_LIMITS = Object.freeze({
  inputBytes: 1024 * 1024, recordBytes: 16 * 1024, records: 512,
});
export const CODEX_OBSERVATION_OPERATIONS = Object.freeze([
  'mach_lookup', 'file_read', 'file_write', 'network_outbound', 'other_denial',
]);
export const CODEX_OBSERVATION_PREFERENCE_SERVICES = Object.freeze([
  'cfprefsd_agent', 'cfprefsd_daemon', 'other_or_unclassified', 'not_applicable',
]);

const BINDING_KEYS = ['schemaVersion', 'origin', 'pid', 'parentPid', 'processGroup', 'startedAt', 'endedAt'];
const EVENT_KEYS = new Set(['processID', 'processIdentifier', 'eventMessage', 'composedMessage', 'timestamp', 'date', 'process', 'processImagePath']);
const ERROR_CODES = new Set([
  'invalid_binding', 'input_too_large', 'invalid_encoding', 'invalid_event_format',
  'record_too_large', 'too_many_records', 'conflicting_aliases', 'duplicate_event_field',
]);
const OPS = new Map([
  ['mach-lookup', 'mach_lookup'],
  ['file-read', 'file_read'], ['file-read-data', 'file_read'], ['file-read-metadata', 'file_read'],
  ['file-read-xattr', 'file_read'],
  ['file-write', 'file_write'], ['file-write-data', 'file_write'],
  ['file-write-create', 'file_write'], ['file-write-unlink', 'file_write'],
  ['network-outbound', 'network_outbound'],
]);
const POSITIVE = n => Number.isSafeInteger(n) && n > 0;
const own = (x, key) => Object.hasOwn(x, key);

export class CodexObservationInputError extends Error {
  constructor(code) {
    super('Invalid Codex observation input.');
    this.name = 'CodexObservationInputError';
    Object.defineProperty(this, 'code', { value: ERROR_CODES.has(code) ? code : 'invalid_event_format', enumerable: true });
    // A caller can safely expose the fixed code/message, without input or paths.
    Object.defineProperty(this, 'stack', { value: undefined });
  }
}
const fail = code => { throw new CodexObservationInputError(code); };
const record = x => x !== null && typeof x === 'object' && !Array.isArray(x) &&
  [Object.prototype, null].includes(Object.getPrototypeOf(x));

function utc(ns) {
  let seconds = ns / 1000000000n, fraction = ns % 1000000000n;
  if (fraction < 0n) { seconds--; fraction += 1000000000n; }
  const prefix = new Date(Number(seconds) * 1000).toISOString().slice(0, -5);
  let digits = fraction.toString().padStart(9, '0').replace(/0+$/, '');
  digits = digits.padEnd(3, '0');
  return prefix + '.' + digits + 'Z';
}

function timestamp(value, binding = false) {
  if (typeof value !== 'string') return null;
  const m = value.match(/^(\d{4})-(\d{2})-(\d{2})([T ])(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,9}))?(Z|[+-]\d{2}:?\d{2})$/);
  if (!m) return null;
  const [year, month, day, hour, minute, second] = [m[1], m[2], m[3], m[5], m[6], m[7]].map(Number);
  if (month < 1 || month > 12 || day < 1 || hour > 23 || minute > 59 || second > 59) return null;
  let offset = 0;
  if (m[9] !== 'Z') {
    const digits = m[9].slice(1).replace(':', ''), h = Number(digits.slice(0, 2)), min = Number(digits.slice(2));
    if (h > 23 || min > 59) return null;
    offset = (h * 60 + min) * (m[9][0] === '+' ? 1 : -1);
  }
  if (binding && (m[4] !== 'T' || offset !== 0)) return null;
  const date = new Date(0);
  date.setUTCFullYear(year, month - 1, day);
  date.setUTCHours(hour, minute, second, 0);
  if (date.getUTCFullYear() !== year || date.getUTCMonth() !== month - 1 ||
      date.getUTCDate() !== day || date.getUTCHours() !== hour ||
      date.getUTCMinutes() !== minute || date.getUTCSeconds() !== second) return null;
  const ns = BigInt(date.getTime()) * 1000000n +
    BigInt((m[8] ?? '').padEnd(9, '0')) - BigInt(offset) * 60000000000n;
  return { ns, utc: utc(ns) };
}

function bindingDetails(input) {
  if (!record(input) || Reflect.ownKeys(input).length !== BINDING_KEYS.length) fail('invalid_binding');
  const descriptors = Object.getOwnPropertyDescriptors(input);
  for (const key of BINDING_KEYS) {
    if (!own(descriptors, key) || !own(descriptors[key], 'value')) fail('invalid_binding');
  }
  if (input.schemaVersion !== 1 || !['synthetic', 'approved_sdk_startup'].includes(input.origin) ||
      ![input.pid, input.parentPid, input.processGroup].every(POSITIVE)) fail('invalid_binding');
  const start = timestamp(input.startedAt, true), end = timestamp(input.endedAt, true);
  if (!start || !end || end.ns < start.ns || end.ns - start.ns > 30000000000n) fail('invalid_binding');
  return {
    value: Object.freeze({ schemaVersion: 1, origin: input.origin, pid: input.pid,
      parentPid: input.parentPid, processGroup: input.processGroup, startedAt: start.utc, endedAt: end.utc }),
    start, end,
  };
}

/** Same seven fields only. Producer approval/reservation metadata stays outside. */
export function normalizeCodexObservationBinding(binding) {
  return bindingDetails(binding).value;
}

function json(text) {
  try { return JSON.parse(text); } catch { fail('invalid_event_format'); }
}

function arraySlices(text) {
  const pieces = []; let start = 1, depth = 0, quoted = false, escaped = false;
  for (let i = 1; i < text.length - 1; i++) {
    const c = text[i];
    if (quoted) {
      if (escaped) escaped = false;
      else if (c === '\\') escaped = true;
      else if (c === '"') quoted = false;
    } else if (c === '"') quoted = true;
    else if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    else if (c === ',' && depth === 0) { pieces.push(text.slice(start, i)); start = i + 1; }
  }
  const last = text.slice(start, -1);
  if (last.trim()) pieces.push(last);
  return pieces;
}

function records(input) {
  let text;
  if (typeof input === 'string') {
    if (Buffer.byteLength(input, 'utf8') > CODEX_OBSERVATION_LIMITS.inputBytes) fail('input_too_large');
    text = input;
  } else if (Buffer.isBuffer(input)) {
    if (input.length > CODEX_OBSERVATION_LIMITS.inputBytes) fail('input_too_large');
    try { text = new TextDecoder('utf-8', { fatal: true }).decode(input); }
    catch { fail('invalid_encoding'); }
  } else fail('invalid_event_format');
  const trimmed = text.trim();
  if (!trimmed) return [];
  let slices;
  if (trimmed[0] === '[') {
    const value = json(trimmed);
    if (!Array.isArray(value)) fail('invalid_event_format');
    if (value.length > CODEX_OBSERVATION_LIMITS.records) fail('too_many_records');
    slices = arraySlices(trimmed);
  } else {
    let whole;
    try { whole = JSON.parse(text); } catch { /* It may be NDJSON. */ }
    slices = whole !== undefined ? [text] : text.split('\n').map(x => x.endsWith('\r') ? x.slice(0, -1) : x).filter(x => x.trim());
  }
  if (slices.length > CODEX_OBSERVATION_LIMITS.records) fail('too_many_records');
  return slices.map(raw => {
    if (Buffer.byteLength(raw, 'utf8') > CODEX_OBSERVATION_LIMITS.recordBytes) fail('record_too_large');
    const value = json(raw);
    if (!record(value)) fail('invalid_event_format');
    return { value, raw };
  });
}

function duplicateSemanticKeys(raw) {
  const seen = new Set(); let depth = 0;
  for (let i = 0; i < raw.length; i++) {
    const c = raw[i];
    if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    else if (c === '"') {
      const start = i; let escaped = false;
      while (++i < raw.length) {
        if (escaped) escaped = false;
        else if (raw[i] === '\\') escaped = true;
        else if (raw[i] === '"') break;
      }
      if (depth !== 1) continue;
      let next = i + 1; while (/[ \t\r\n]/.test(raw[next] ?? '') && next < raw.length) next++;
      if (raw[next] !== ':') continue;
      const key = json(raw.slice(start, i + 1));
      if (!EVENT_KEYS.has(key)) continue;
      if (seen.has(key)) fail('duplicate_event_field');
      seen.add(key);
    }
  }
}

function alias(event, a, b) {
  if (own(event, a) && own(event, b) && event[a] !== event[b]) fail('conflicting_aliases');
  return own(event, a) ? event[a] : event[b];
}

function sandbox(message) {
  if (typeof message !== 'string' || /[\r\n\0]/.test(message)) return null;
  const m = message.match(/^Sandbox:[ \t]+codex\(([1-9]\d{0,15})\)[ \t]+deny\(\d+\)[ \t]+([a-z][a-z0-9-]*)(?:[ \t]+(.*))?$/);
  if (!m) return null;
  const operation = OPS.get(m[2]) ?? 'other_denial';
  let preferenceService = 'not_applicable';
  if (operation === 'mach_lookup') {
    const service = (m[3] ?? '').split(/[ \t]/, 1)[0];
    preferenceService = service === 'com.apple.cfprefsd.agent' ? 'cfprefsd_agent'
      : service === 'com.apple.cfprefsd.daemon' ? 'cfprefsd_daemon' : 'other_or_unclassified';
  }
  return { actor: m[1], operation, preferenceService };
}

// Explicit synthetic schema values, not a claim about real macOS output fields.
function systemEmitter(event) {
  const sources = [
    ['process', new Map([['kernel', 'kernel'], ['sandboxd', 'sandboxd']])],
    ['processImagePath', new Map([['/kernel', 'kernel'], ['/usr/libexec/sandboxd', 'sandboxd']])],
  ];
  let emitter;
  for (const [key, known] of sources) {
    if (!own(event, key)) continue;
    const candidate = typeof event[key] === 'string' ? known.get(event[key]) : undefined;
    if (!candidate || emitter !== undefined && emitter !== candidate) return false;
    emitter = candidate;
  }
  return emitter !== undefined;
}

/**
 * Returns only fixed classes, UTC and counts. A denial in supplied metadata does
 * not establish that it caused startup failure, even for an approved binding.
 * An own finished field discards that record's semantics regardless of value.
 */
export function parseCodexObservationEvents(binding, input) {
  const bound = bindingDetails(binding), rows = records(input), groups = new Map();
  const counts = { records: rows.length, tailDiscarded: 0, invalidTimestamp: 0,
    outsideWindow: 0, otherProcess: 0, attributedRecords: 0, noDenialEvidence: 0, denialRecords: 0 };
  for (const { value: event, raw } of rows) {
    if (own(event, 'finished')) { counts.tailDiscarded++; continue; }
    duplicateSemanticKeys(raw);
    const processID = alias(event, 'processID', 'processIdentifier');
    const message = alias(event, 'eventMessage', 'composedMessage');
    const date = timestamp(alias(event, 'timestamp', 'date'));
    if (!date) { counts.invalidTimestamp++; continue; }
    if (date.ns < bound.start.ns || date.ns > bound.end.ns) { counts.outsideWindow++; continue; }
    const denial = sandbox(message), target = String(bound.value.pid);
    // A contradictory explicit actor never becomes this process's denial.
    if (denial && denial.actor !== target) { counts.otherProcess++; continue; }
    const direct = POSITIVE(processID) && processID === bound.value.pid;
    if (!direct && !(denial?.actor === target && systemEmitter(event))) {
      counts.otherProcess++; continue;
    }
    counts.attributedRecords++;
    if (!denial) { counts.noDenialEvidence++; continue; }
    counts.denialRecords++;
    const key = denial.operation + ':' + denial.preferenceService, old = groups.get(key);
    if (old) {
      old.count++;
      if (date.ns < old.first) old.first = date.ns;
      if (date.ns > old.last) old.last = date.ns;
    } else groups.set(key, { operation: denial.operation, preferenceService: denial.preferenceService,
      count: 1, first: date.ns, last: date.ns });
  }
  const denials = [...groups.values()].sort((a, b) => {
    const left = a.operation + a.preferenceService, right = b.operation + b.preferenceService;
    return left < right ? -1 : left > right ? 1 : 0;
  })
    .map(x => Object.freeze({ operation: x.operation, preferenceService: x.preferenceService,
      count: x.count, firstAt: utc(x.first), lastAt: utc(x.last) }));
  return Object.freeze({
    schemaVersion: 1, inputOrigin: bound.value.origin, actualExecutionVerifiedByParser: false,
    status: counts.denialRecords ? 'observed' : 'not_observed', cause: 'not_established',
    window: Object.freeze({ startedAt: bound.value.startedAt, endedAt: bound.value.endedAt }),
    counts: Object.freeze(counts), denials: Object.freeze(denials),
  });
}
