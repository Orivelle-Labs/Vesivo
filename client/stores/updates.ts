import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { useClientStore } from './client';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ProductReply, ProductRequest } from '../../shared/ipc';

type Status = 'idle' | 'disabled' | 'current' | 'available' | 'verified';
type Action = 'check' | 'download' | 'install';
type Progress = { requestId: string; downloaded: number; total: number | null };
const interval = 2 * 60 * 60 * 1000;

export const useUpdates = defineStore('updates', () => {
  const client = useClientStore();
  // Wait for the persisted preference before any background network request.
  const automatic = computed(() => !!client.snapshot && client.snapshot.preferences.automaticUpdates !== false);
  const open = ref(false);
  const status = ref<Status>(isTauri() ? 'idle' : 'disabled');
  const operation = ref<Action | null>(null);
  const target = ref('');
  const error = ref('');
  const cancelling = ref(false);
  const progress = ref<Progress | null>(null);
  let active = '';
  let periodic: ReturnType<typeof setInterval> | undefined;
  let stop: UnlistenFn | undefined;
  let unwatch: (() => void) | undefined;
  const ready = computed(() => status.value === 'verified');
  const offered = computed(() => status.value === 'available' || ready.value);
  const percent = computed(() => progress.value?.total
    ? Math.min(100, Math.floor(100 * progress.value.downloaded / progress.value.total)) : undefined);
  const message = computed(() => {
    if (operation.value === 'check') return '正在检查更新…';
    if (operation.value === 'install') return '正在备份并安装，请勿退出…';
    if (operation.value === 'download') {
      if (cancelling.value) return '正在取消下载…';
      if (percent.value === 100) return '正在验证更新包…';
      const size = ((progress.value?.downloaded ?? 0) / 1048576).toFixed(1);
      return '正在下载 · ' + (percent.value === undefined ? size + ' MB' : percent.value + '%');
    }
    if (error.value) return error.value;
    switch (status.value) {
      case 'current': return '已是最新版本';
      case 'disabled': return '此版本需下载 DMG 手动升级。';
      case 'available': return '发现新版本 v' + target.value;
      case 'verified': return 'v' + target.value + ' 已下载并通过验签';
      default: return '可从 GitHub 检查更新。';
    }
  });

  async function perform(action: Action, background = false) {
    if (operation.value || status.value === 'disabled') return;
    if (action === 'download' && status.value !== 'available' || action === 'install' && !ready.value) return;
    const requestId = crypto.randomUUID();
    active = requestId;
    operation.value = action;
    progress.value = null;
    error.value = '';
    const request: ProductRequest = action === 'check'
      ? { requestId, method: 'update.check', params: {} }
      : { requestId, method: action === 'download' ? 'update.download' : 'update.install',
          params: { version: target.value, confirm: true } };
    try {
      const reply = await invoke<ProductReply>('vesivo_call', { request });
      if (reply.requestId !== active) throw Error();
      if (!reply.ok) {
        if (!background || open.value) error.value = reply.error.message;
        return;
      }
      const result = reply.data as {status: Status; version?: string};
      if (!['disabled','current','available','verified'].includes(result.status)) throw Error();
      if (['available','verified'].includes(result.status) && !/^\d+\.\d+\.\d+$/.test(result.version ?? '')) throw Error();
      target.value = result.version ?? '';
      status.value = result.status;
    } catch {
      if (!background || open.value) error.value = '本机更新服务不可用，请稍后重试。';
      return;
    } finally {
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
  function show() {
    open.value = true;
    if (!offered.value) void perform('check');
  }
  function start() {
    if (!isTauri() || periodic !== undefined) return;
    periodic = setInterval(() => {
      if (automatic.value && !open.value) void perform('check', true);
    }, interval);
    void listen<Progress>('vesivo://update-progress', ({payload}) => {
      if (operation.value==='download' && payload.requestId===active) progress.value=payload;
    }).then(unlisten => { if (periodic === undefined) unlisten(); else stop=unlisten; }).catch(()=>{});
    unwatch = watch(automatic, enabled => {
      if (enabled && !open.value) void perform('check', true);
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
  return {open,status,automatic,operation,target,error,ready,offered,cancelling,percent,message,perform,cancel,show,start,dispose};
});
