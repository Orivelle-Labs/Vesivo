import type { AuthNavigationDiagnostics, AuthNavigationRejection } from '../shared/ipc';

const schemes = ['https', 'http', 'about_blank', 'about_other', 'data', 'blob', 'file', 'other'] as const;
const hosts = ['open_feishu', 'accounts_feishu', 'passport_feishu', 'login_feishu', 'accounts_doubao', 'other', 'none'] as const;
const reasons = ['scheme', 'credentials', 'port', 'host'] as const;

function exactRecord(value: unknown, keys: string[]): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== Object.prototype && prototype !== null) return false;
  const own = Reflect.ownKeys(value);
  return own.length === keys.length && own.every(key => typeof key === 'string' && keys.includes(key)
    && Object.getOwnPropertyDescriptor(value, key)?.get === undefined
    && Object.getOwnPropertyDescriptor(value, key)?.set === undefined);
}

function decodeRejection(value: unknown): AuthNavigationRejection | null {
  if (!exactRecord(value, ['schemeClass', 'hostClass', 'hostSha256', 'reason', 'frame'])
    || !schemes.includes(value.schemeClass as AuthNavigationRejection['schemeClass'])
    || !hosts.includes(value.hostClass as AuthNavigationRejection['hostClass'])
    || !reasons.includes(value.reason as AuthNavigationRejection['reason']) || value.frame !== 'not_exposed') return null;
  if (value.hostClass === 'other'
    ? typeof value.hostSha256 !== 'string' || !/^[a-f0-9]{64}$/.test(value.hostSha256)
    : value.hostSha256 !== null) return null;
  return { schemeClass: value.schemeClass as AuthNavigationRejection['schemeClass'],
    hostClass: value.hostClass as AuthNavigationRejection['hostClass'], hostSha256: value.hostSha256 as string | null,
    reason: value.reason as AuthNavigationRejection['reason'], frame: 'not_exposed' };
}

/** Reject unknown versions, extra diagnostics and raw URL/error fields; return fresh public data only. */
export function decodeAuthNavigationDiagnostics(value: unknown): AuthNavigationDiagnostics | null {
  if (!exactRecord(value, ['schemaVersion', 'purpose', 'rejectedCount', 'countSaturated', 'first', 'latest'])
    || value.schemaVersion !== 1 || value.purpose !== 'feishu' || typeof value.rejectedCount !== 'number'
    || !Number.isInteger(value.rejectedCount) || value.rejectedCount < 0 || value.rejectedCount > 65535
    || typeof value.countSaturated !== 'boolean' || value.countSaturated !== (value.rejectedCount === 65535)) return null;
  if (value.rejectedCount === 0) return value.first === null && value.latest === null && !value.countSaturated
    ? { schemaVersion: 1, purpose: 'feishu', rejectedCount: 0, countSaturated: false, first: null, latest: null } : null;
  const first = decodeRejection(value.first), latest = decodeRejection(value.latest);
  if (!first || !latest || value.rejectedCount === 1 && JSON.stringify(first) !== JSON.stringify(latest)) return null;
  return { schemaVersion: 1, purpose: 'feishu', rejectedCount: value.rejectedCount,
    countSaturated: value.countSaturated, first, latest };
}
