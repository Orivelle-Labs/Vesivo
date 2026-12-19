/** Pure query construction. Calling this module never opens the log service. */
import { normalizeCodexObservationBinding } from './codex-observation-events.mjs';

export function buildCodexObservationQuery(input) {
  const binding = normalizeCodexObservationBinding(input);
  // Normalize preserves nanoseconds. Date.parse on the full stamp would truncate
  // a nonzero submillisecond end and could omit its final second from the query.
  const wholeSecond = stamp => Date.parse(stamp.slice(0, stamp.indexOf('.')) + 'Z');
  const outerStart = wholeSecond(binding.startedAt);
  const endHasFraction = /[1-9]/.test(binding.endedAt.slice(binding.endedAt.indexOf('.') + 1, -1));
  const outerEnd = wholeSecond(binding.endedAt) + (endHasFraction ? 1000 : 0);
  const utcArgument = ms => new Date(ms).toISOString().slice(0, 19).replace('T', ' ') + '+00:00';
  const predicate = `(processIdentifier == ${binding.pid}) OR ((process == "kernel" OR process == "sandboxd") AND composedMessage BEGINSWITH "Sandbox: codex(${binding.pid}) deny(")`;
  return {
    schemaVersion: 1,
    command: '/usr/bin/log',
    args: ['show', '--style', 'ndjson', '--timezone', 'UTC', '--start', utcArgument(outerStart), '--end', utcArgument(outerEnd), '--predicate', predicate, '--no-pager'],
    environment: { PATH: '/usr/bin:/bin', LANG: 'C', LC_ALL: 'C', TZ: 'UTC' },
    inputOrigin: binding.origin,
    queryWindowMs: outerEnd - outerStart,
    redactionWindow: { startedAt: binding.startedAt, endedAt: binding.endedAt },
    maximumOutputBytes: 1024 * 1024,
    timeoutMs: 5000,
    executionPerformed: false,
    authorizationGranted: false,
    actualLogFormatCompatibilityProven: false,
  };
}
