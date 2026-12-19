<script setup lang="ts">
import Modal from './Modal.vue';
import Toggle from './Toggle.vue';
import { useUpdates } from '../stores/updates';
import { useClientStore } from '../stores/client';

defineProps<{version: string}>();
const updates = useUpdates();
const client = useClientStore();

async function saveAutomatic(automaticUpdates: boolean) {
  const prefs = client.snapshot?.preferences;
  if (!prefs || client.busy || updates.operation) return;
  const saved = await client.call('preferences.save', {
    appearance:prefs.appearance, defaultMarker:prefs.defaultMarker, automaticUpdates,
  });
  if (!saved) updates.error = '无法保存更新偏好，请重试。';
}
</script>

<template>
  <Modal :open="updates.open" title="软件更新" :description="'当前版本 · ' + version"
    @update:open="value => { if (updates.operation !== 'install') updates.open = value; }">
    <div class="vu-summary" role="status" :class="{ 'vu-error': updates.error }">{{ updates.message }}</div>
    <progress v-if="updates.operation === 'download'" max="100" :value="updates.percent" aria-label="更新包下载进度" />
    <p v-if="updates.ready">安装前请保存未提交的编辑。Vesivo 将在空闲时备份本机数据库，安装更新并重新启动。</p>
    <p v-else-if="updates.offered">更新包来自 Vesivo 的 GitHub 发布页。下载后会校验版本和签名，安装前需本人确认。</p>
    <div class="vu-automatic" v-if="updates.status !== 'disabled'">
      <span>自动检查并下载更新</span>
      <Toggle label="自动检查并下载更新" :model-value="updates.automatic"
        :disabled="!client.snapshot || client.busy || !!updates.operation" @update:model-value="saveAutomatic"/>
    </div>
    <div class="vs-form-actions">
      <button v-if="updates.operation === 'download'" class="vs-button vs-ghost" :disabled="updates.cancelling"
        type="button" @click="updates.cancel()">取消下载</button>
      <button v-else-if="updates.ready" class="vs-button" :disabled="!!updates.operation || client.busy"
        type="button" @click="updates.perform('install')">安装并重启</button>
      <button v-else-if="updates.offered" class="vs-button" :disabled="!!updates.operation"
        type="button" @click="updates.perform('download')">下载 v{{ updates.target }}</button>
      <button v-if="updates.status !== 'disabled' && !updates.operation" class="vs-button vs-ghost"
        type="button" @click="updates.perform('check')">检查更新</button>
      <button v-if="updates.operation !== 'install'" class="vs-text-action" type="button"
        @click="updates.open = false">{{ updates.offered ? '稍后再说' : '关闭' }}</button>
    </div>
  </Modal>
</template>
<style scoped>
.vu-summary {font-size:15px;font-weight:550;margin:20px 0 8px}
.vu-automatic {display:flex;align-items:center;justify-content:space-between;gap:16px;margin:18px 0;font-size:13px}
.vu-error {color:var(--vs-amber)}
progress {width:100%;height:7px;margin:7px 0 12px;accent-color:var(--vs-blue)}
</style>
