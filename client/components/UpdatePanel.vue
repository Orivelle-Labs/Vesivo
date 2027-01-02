<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Modal from './Modal.vue';
import Toggle from './Toggle.vue';
import { useClientStore } from '../stores/client';
import { useUpdates } from '../stores/updates';

const client = useClientStore();
const updates = useUpdates();
const downloading = computed(() => updates.operation === 'download');
const reviewing = ref('');
// A scheduled recheck supersedes the version the user was about to confirm.
watch(() => updates.operation, () => { reviewing.value = ''; }, { flush: 'sync' });
function openNotes() {
  if (reviewing.value && reviewing.value === updates.target) void updates.perform('openNotes');
}
const status = computed(() => {
  if (updates.operation === 'check') return { icon: 'spin', text: '正在检查更新…' };
  if (updates.operation === 'openNotes') return { icon: 'spin', text: '正在打开官方升级说明…' };
  if (updates.waitingForIdle) return { icon: 'spin', text: '正在等待当前活动结束，随后自动安装…' };
  if (updates.operation === 'install') return { icon: 'spin', text: '正在安装 v' + updates.target + '…' };
  if (downloading.value) {
    if (updates.cancelling) return { icon: 'spin', text: '正在取消下载…' };
    if (updates.percent === 100) return { icon: 'spin', text: '正在验证 v' + updates.target + '…' };
    return { icon: 'download', text: '正在下载 v' + updates.target };
  }
  if (updates.error) {
    const version = updates.offered ? 'v' + updates.target + ' · ' : '';
    return { icon: 'error', text: version + updates.error };
  }
  switch (updates.status) {
    case 'current': return { icon: 'check', text: '已是最新版本' };
    case 'verified': return { icon: 'check', text: 'v' + updates.target + ' 已就绪' };
    case 'available': return { icon: 'arrow', text: '发现新版本 v' + updates.target };
    case 'major': return { icon: 'info', text: '发现新主版本 v' + updates.target + '，不会自动下载或安装。' };
    case 'disabled': return { icon: 'info', text: client.isWindows
      ? 'Windows 工程版暂未开放在线更新。' : '请使用 DMG 手动升级' };
    default: return { icon: 'info', text: '尚未检查更新' };
  }
});

async function saveAutomatic(automaticUpdates: boolean) {
  const prefs = client.snapshot?.preferences;
  if (!prefs || client.busyFor('preferences') || updates.operation === 'install') return;
  await client.call('preferences.save', {
    appearance: prefs.appearance, defaultMarker: prefs.defaultMarker, automaticUpdates,
  });
}
</script>

<template>
  <section id="software-updates" class="card vs-updates" tabindex="-1" aria-labelledby="updates-title">
    <header>
      <div class="update-title">
        <h3 id="updates-title">软件更新</h3>
        <span>当前版本 {{ updates.version }}</span>
      </div>
      <div v-if="updates.status !== 'disabled'" class="update-auto">
        <label for="auto-updates">自动检查并下载</label>
        <Toggle id="auto-updates" label="自动检查并下载" :model-value="updates.automatic"
          :disabled="!client.snapshot || client.busyFor('preferences') || updates.operation === 'install'"
          @update:model-value="saveAutomatic" />
      </div>
    </header>
    <div class="update-detail">
      <div class="update-status" role="status" :class="status.icon">
        <span class="update-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24">
            <path v-if="status.icon === 'download'" d="M12 3v12m-5-5 5 5 5-5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"/>
            <path v-else-if="status.icon === 'spin'" d="M20 12a8 8 0 1 1-8-8"/>
            <template v-else>
              <circle cx="12" cy="12" r="9"/>
              <path v-if="status.icon === 'check'" d="m7.7 12.2 2.9 2.9 5.8-6.1"/>
              <path v-else-if="status.icon === 'arrow'" d="M12 17V7m-4.5 4.5L12 7l4.5 4.5"/>
              <path v-else-if="status.icon === 'error'" d="M12 7v6m0 4h.01"/>
              <path v-else d="M12 11v5m0-9h.01"/>
            </template>
          </svg>
        </span>
        {{ status.text }}
      </div>
      <template v-if="downloading">
        <div class="update-meter">
          <div class="update-track" role="progressbar" aria-label="下载进度"
            aria-valuemin="0" aria-valuemax="100" :aria-valuenow="updates.percent">
            <div :class="{ indeterminate: updates.percent === undefined }"
              :style="updates.percent !== undefined ? { width: updates.percent + '%' } : undefined" />
          </div>
          <span>{{ updates.progressLabel }}</span>
        </div>
        <button type="button" class="btn" :disabled="updates.cancelling || updates.percent === 100"
          @click="updates.cancel()">取消下载</button>
      </template>
      <button v-else-if="updates.operation" type="button" class="btn" disabled>
        {{ updates.operation === 'check' ? '检查中' : updates.operation === 'openNotes' ? '打开中' : updates.waitingForIdle ? '等待中' : '安装中' }}
      </button>
      <div v-else-if="updates.status === 'major'" class="btns">
        <button type="button" class="text" @click="updates.perform('check')">重新检查</button>
        <button type="button" class="btn primary" aria-haspopup="dialog" @click="reviewing = updates.target">查看升级说明</button>
      </div>
      <div v-else-if="updates.offered" class="btns">
        <button v-if="updates.error" type="button" class="text" @click="updates.perform('check')">重新检查</button>
        <button v-if="updates.ready" type="button" class="btn primary"
          @click="updates.perform('install')">安装并重启</button>
        <button v-else type="button" class="btn primary" @click="updates.perform('download')">下载更新</button>
      </div>
      <button v-else-if="updates.status !== 'disabled'" type="button" class="btn"
        @click="updates.perform('check')">检查更新</button>
    </div>
  </section>
  <Modal v-if="reviewing" open :title="'查看 v' + reviewing + ' 的升级说明？'"
    description="将在浏览器中打开 Vesivo 的 GitHub 官方发布页。升级前请核对过渡版本和数据备份要求。青雀不会下载或安装此版本。"
    @update:open="reviewing = ''">
    <div class="vs-form-actions">
      <button type="button" class="vs-button" @click="reviewing = ''">取消</button>
      <button type="button" class="vs-button vs-primary" @click="openNotes">打开官方说明</button>
    </div>
  </Modal>
</template>
