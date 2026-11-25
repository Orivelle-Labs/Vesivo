import { ref, shallowRef } from 'vue';
import type { CodexLoginAttempt } from '../shared/ipc';

interface LoginPort {
  start(installationId: string): Promise<unknown>;
  status(attemptId: string): Promise<unknown>;
  open(attemptId: string): Promise<unknown>;
  cancel(attemptId: string): Promise<unknown>;
}
interface LoginOptions {
  now?: () => number;
  ready?: () => boolean;
  later?: (run: () => void) => ReturnType<typeof setTimeout>;
  clear?: (timer: ReturnType<typeof setTimeout>) => void;
}
export function isCodexLoginAttempt(value: unknown): value is CodexLoginAttempt {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const v = value as CodexLoginAttempt;
  return Object.keys(v).sort().join('|') === 'attemptId|canOpen|expiresAtMs|reason|status'
    && typeof v.attemptId === 'string' && /^[A-Za-z0-9_.:-]{1,160}$/.test(v.attemptId) && ['waiting', 'complete', 'canceled', 'failed', 'expired'].includes(v.status)
    && Number.isSafeInteger(v.expiresAtMs) && v.expiresAtMs > 0 && typeof v.canOpen === 'boolean'
    && (v.status === 'waiting' || !v.canOpen) && (v.reason === null || typeof v.reason === 'string' && v.reason.length <= 1200);
}

/** Owned attempt only: no URL, credential, host profile or SDK command reaches this controller. */
export function createCodexLoginFlow(port: LoginPort, { now = Date.now, ready = () => false,
  later = (run: () => void) => setTimeout(run, 1500), clear = (timer: ReturnType<typeof setTimeout>) => clearTimeout(timer),
}: LoginOptions = {}) {
  const attempt = shallowRef<CodexLoginAttempt | null>(null), pending = ref(false), stopping = ref(false), blocked = ref(false), error = ref<string | null>(null);
  let epoch = 0, closed = false, startInFlight = false, timer: ReturnType<typeof setTimeout> | undefined;
  const clearTimer = () => { if (timer !== undefined) clear(timer); timer = undefined; };
  async function call(run: () => Promise<unknown>) { try { return await run(); } catch { return undefined; } }
  async function stopOwned(id: string) {
    stopping.value = true;
    try {
      const result = await call(() => port.cancel(id));
      if (!isCodexLoginAttempt(result) || result.attemptId !== id || !['canceled', 'expired', 'complete'].includes(result.status)) {
        blocked.value = true; error.value = '独立登录停止尚未确认，请完全退出 Vesivo 后再试。'; return null;
      }
      error.value = null; return result;
    } finally { stopping.value = false; }
  }
  function schedule(generation: number) {
    clearTimer();
    if (!closed && generation === epoch && attempt.value?.status === 'waiting') timer = later(() => { void refresh(); });
  }
  async function refresh() {
    const current = attempt.value, generation = epoch;
    if (closed || !ready() || pending.value || current?.status !== 'waiting') return;
    if (current.expiresAtMs <= now()) {
      clearTimer(); attempt.value = { ...current, status: 'expired', canOpen: false }; await stopOwned(current.attemptId); return;
    }
    pending.value = true;
    try {
      const value = await call(() => port.status(current.attemptId));
      if (closed || generation !== epoch || attempt.value?.attemptId !== current.attemptId || !ready()) return;
      if (!isCodexLoginAttempt(value) || value.attemptId !== current.attemptId) { error.value = '独立登录状态未能确认，请重新核对状态或取消本次登录。'; return; }
      attempt.value = value; error.value = null; schedule(generation);
    } finally { if (generation === epoch) pending.value = false; }
  }
  async function start(installationId: string) {
    if (closed || !ready() || startInFlight || pending.value || stopping.value || blocked.value || attempt.value?.status === 'waiting') return;
    const generation = ++epoch; clearTimer(); attempt.value = null; error.value = null; pending.value = true; startInFlight = true;
    try {
      const value = await call(() => port.start(installationId));
      if (!isCodexLoginAttempt(value)) { if (generation === epoch) error.value = '未取得可核对的独立登录状态。'; return; }
      if (closed || generation !== epoch || !ready()) { if (value.status === 'waiting') await stopOwned(value.attemptId); return; }
      attempt.value = value; schedule(generation);
    } finally { startInFlight = false; if (generation === epoch) pending.value = false; }
  }
  async function open() {
    const current = attempt.value, generation = epoch;
    if (closed || !ready() || pending.value || current?.status !== 'waiting' || !current.canOpen || current.expiresAtMs <= now()) return;
    pending.value = true;
    try {
      const value = await call(() => port.open(current.attemptId));
      if (generation === epoch && isCodexLoginAttempt(value) && value.attemptId === current.attemptId) { attempt.value = value; schedule(generation); }
    } finally { if (generation === epoch) pending.value = false; }
  }
  async function reset() {
    const current = attempt.value; ++epoch; clearTimer(); attempt.value = null; pending.value = false;
    if (current?.status === 'waiting') return stopOwned(current.attemptId);
    return null;
  }
  async function cancel() {
    const cleanup = reset(), generation = epoch, result = await cleanup;
    if (!closed && generation === epoch && result) attempt.value = result;
  }
  async function dispose() { closed = true; await reset(); }
  return { attempt, pending, stopping, blocked, error, start, refresh, open, reset, cancel, dispose };
}
