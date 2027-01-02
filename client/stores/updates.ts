import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { useClientStore } from './client';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ProductReply, ProductRequest } from '../../shared/ipc';

declare const __VESIVO_VERSION__: string;

type Status = 'idle' | 'disabled' | 'current' | 'available' | 'verified' | 'major';
type Action = 'check' | 'download' | 'install' | 'openNotes';
type Progress = { requestId: string; downloaded: number; total: number | null };
type InstallProgress = { requestId: string; phase: 'installing' };
const interval = 2 * 60 * 60 * 1000;

// An unexpected IPC result must never start a download or expose an install button.
function validTarget(status: Status, current: string, target: string) {
  const stable = /^(?:0|[1-9]\d{0,9})(?:\.(?:0|[1-9]\d{0,9})){2}$/;
  if (typeof current !== 'string' || typeof target !== 'string' || !stable.test(current) || !stable.test(target)) return false;
  // A tagged build knows its own version independently of the IPC reply.
  if (__VESIVO_VERSION__.startsWith('v') && __VESIVO_VERSION__ !== 'v' + current) return false;
  const [major, minor, patch] = current.split('.').map(Number);
  const [nextMajor, nextMinor, nextPatch] = target.split('.').map(Number);
  if (status === 'major') return nextMajor === major + 1;
  return nextMajor === major && (nextMinor === minor + 1 || nextMinor === minor && nextPatch > patch);
}

export const useUpdates = defineStore('updates', () => {
  const client = useClientStore();
  // Wait for the persisted preference before any background network request.
  const automatic = computed(() => !!client.snapshot && client.snapshot.preferences.automaticUpdates !== false);
  // Windows engineering builds have no online channel. Keep the UI inert
  // even when an existing profile has automatic checks turned off.
  const status = ref<Status>(isTauri() && !client.isWindows ? 'idle' : 'disabled');
  const operation = ref<Action | null>(null);
  const waitingForIdle = ref(false);
  const target = ref('');
  const error = ref('');
  const cancelling = ref(false);
  const progress = ref<Progress | null>(null);
  let active = '';
  let periodic: ReturnType<typeof setInterval> | undefined;
  let stop: UnlistenFn | undefined;
  let unwatch: (() => void) | undefined;
  const ready = computed(() => status.value === 'verified');
  const offered = computed(() => status.value === 'available' || ready.value || status.value === 'major');
  const percent = computed(() => progress.value?.total
    ? Math.min(100, Math.floor(100 * progress.value.downloaded / progress.value.total)) : undefined);
  const progressLabel = computed(() => {
    if (percent.value !== undefined) return percent.value + '%';
    const bytes = progress.value?.downloaded;
    if (!bytes) return '';
    if (bytes < 1024) return bytes + ' B';
    if (bytes < 1024 * 1024) return Math.floor(bytes / 1024) + ' KB';
    return (bytes / (1024 * 1024)).toFixed(1) + ' MB';
  });

  async function perform(action: Action, background = false) {
    if (operation.value || status.value === 'disabled') return;
    if (action === 'download' && status.value !== 'available'
      || action === 'install' && (!ready.value || background)
      || action === 'openNotes' && (status.value !== 'major' || background)) return;
    const requestId = crypto.randomUUID();
    active = requestId;
    operation.value = action;
    if (action === 'check') {
      // Native rechecks revoke the last offer, including on network failure.
      status.value = 'idle';
      target.value = '';
    }
    if (action === 'install') {
      client.installingUpdate = true;
      waitingForIdle.value = true;
    }
    progress.value = null;
    error.value = '';
    const request: ProductRequest = action === 'check'
      ? { requestId, method: 'update.check', params: {} }
      : { requestId, method: `update.${action}`,
          params: { version: target.value, confirm: true } };
    try {
      const reply = await invoke<ProductReply>('vesivo_call', { request });
      if (reply.requestId !== active) throw Error();
      if (!reply.ok) {
        // Cancellation returns to the available version, ready for a manual retry.
        if (!cancelling.value || reply.error.message !== '下载已取消。') error.value = reply.error.message;
        return;
      }
      const result = reply.data as {status: Status; currentVersion: string; version: string};
      if (!['disabled','current','available','verified','major'].includes(result.status)) throw Error();
      const hasTarget = ['available','verified','major'].includes(result.status);
      if (hasTarget && !validTarget(result.status, result.currentVersion, result.version)) throw Error();
      if (action !== 'check' && (result.version !== target.value ||
          result.status !== (action === 'openNotes' ? 'major' : 'verified'))) throw Error();
      target.value = hasTarget ? result.version : '';
      status.value = result.status;
    } catch {
      error.value = '更新服务不可用，请稍后重试。';
      return;
    } finally {
      if (action === 'install') {
        client.installingUpdate = false;
        waitingForIdle.value = false;
      }
      active = '';
      operation.value = null;
      cancelling.value = false;
    }
    if (action === 'check' && background && automatic.value && periodic !== undefined &&
        status.value === 'available') {
      await perform('download', true);
    }
  }
  async function cancel() {
    if (operation.value !== 'download' || cancelling.value) return;
    cancelling.value = true;
    const downloadId = active;
    try {
      const request: ProductRequest<'update.cancel'> = {
        requestId: crypto.randomUUID(), method:'update.cancel', params:{downloadId},
      };
      const result = await invoke<ProductReply>('vesivo_call',{request});
      if (!result.ok) throw Error();
    } catch { if (active === downloadId) cancelling.value = false; }
  }
  function start() {
    if (status.value === 'disabled' || periodic !== undefined) return;
    periodic = setInterval(() => {
      if (automatic.value) void perform('check', true);
    }, interval);
    void listen<Progress | InstallProgress>('vesivo://update-progress', ({payload}) => {
      if (payload.requestId !== active) return;
      if ('phase' in payload) {
        if (operation.value === 'install' && payload.phase === 'installing') waitingForIdle.value = false;
      } else if (operation.value === 'download') progress.value = payload;
    }).then(unlisten => { if (periodic === undefined) unlisten(); else stop=unlisten; }).catch(()=>{});
    unwatch = watch(automatic, enabled => {
      if (enabled) void perform('check', true);
    }, { immediate: true });
  }
  function dispose() {
    unwatch?.();
    unwatch = undefined;
    clearInterval(periodic);
    periodic = undefined;
    stop?.();
    stop = undefined;
  }
  return {
    version: __VESIVO_VERSION__, status, automatic, operation, target, error, ready, offered,
    waitingForIdle, cancelling, percent, progressLabel, perform, cancel, start, dispose,
  };
});
