<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, ref, watch } from 'vue';
import type { Appearance, CloseBehavior } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import ModelSettings from '../components/ModelSettings.vue';
import UpdatePanel from '../components/UpdatePanel.vue';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const eraseAcknowledged = ref(false);
const cleanupBlocked = computed(() => client.isWindows && !client.externalProfileReady);
const unavailable = (id: string | null) => cleanupBlocked.value && (id === 'clear-config' || id === 'erase-all');
const repairHint = '飞书专用服务未就绪。清除配置或彻底清除前，请先修复 Vesivo 安装并重新打开应用。';
const dialog = ref<'manage' | 'delete-bodies' | 'clear-config' | 'erase-all' | null>(null);
watch(() => client.snapshot?.connection.accountAlias, () => { dialog.value = null; });
const counts = [
  ['messageCount','消息记录'], ['bodyCount','保存正文'], ['operationCount','发送记录'], ['unknownCount','待核对结果'],
] as const;
const compact = new Intl.NumberFormat('zh-CN',{notation:'compact',maximumFractionDigits:1});
function countLabel(count?: number) {
  if (count === undefined) return '—';
  return count >= 1_000_000 ? compact.format(count) : count.toLocaleString('zh-CN');
}
const dataActions = [
  { id: 'delete-bodies', title: '删除本机正文', detail: '保留收信统计、去重和核对记录。', label: '删除正文' },
  { id: 'clear-config', title: '清除本地配置', detail: '暂停运行，保留消息和操作记录。', label: '清除配置' },
  { id: 'erase-all', title: '彻底清除本机数据', detail: '永久删除消息、配置和操作记录。', label: '彻底清除' },
] as const;
const dialogInfo = computed(() => {
  switch (dialog.value) {
    case 'manage': return { title: '管理数据', description: '' };
    case 'delete-bodies': return { title: '删除本机正文', description: '删除消息及其在任务、草稿、模型缓存、工具结果、记忆和索引中的副本与引用。保留收信统计、去重和核对记录。飞书及模型服务中的数据不受影响。' };
    case 'clear-config': return { title: '清除本地配置', description: '暂停运行，清除 Vesivo 的飞书登录、模型凭据、旧版隔离目录和本机授权。保留消息、操作记录和用量记录。不影响其他应用登录或服务端授权。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '停止运行并永久删除 Vesivo 的登录凭据、配置、消息、授权、诊断日志和操作记录，包括待核对记录。仅保留必要的去重记录。不影响其他应用登录或服务端授权。' };
    default: return { title: '', description: '' };
  }
});

async function saveAppearance(value: Appearance) {
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
async function saveCloseBehavior(closeBehavior: CloseBehavior) {
  const prefs = client.snapshot?.preferences;
  if (prefs) await client.call('preferences.save', { appearance: prefs.appearance, defaultMarker: prefs.defaultMarker, closeBehavior });
}
function openDialog(value: typeof dialog.value) { dialog.value = value; eraseAcknowledged.value = false; }
function closeDialog(open: boolean) { if (!open) dialog.value = null; }
async function confirm() {
  if (unavailable(dialog.value)) return;
  let result: unknown;
  switch (dialog.value) {
    case 'delete-bodies': result = await client.call('data.deleteBodies', {}); if (result) client.notify('已删除本机正文和副本。'); break;
    case 'clear-config': result = await client.call('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' }); if (result) { client.notify('本地配置已清除，运行已暂停。'); } break;
    case 'erase-all': if (!eraseAcknowledged.value) return; result = await client.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }); if (result) { client.notify('已停止运行并清除本机数据。'); } break;
  }
  if (result) { dialog.value = null; await client.refresh(); }
}
</script>

<template>
  <div class="vs-settings vx">
    <div class="head" data-tauri-drag-region>
      <h1 data-tauri-drag-region>设置</h1>
      <button class="btn diagnostics-entry" :disabled="!client.snapshot" @click="client.diagnostics={}"><Icon name="activity"/>诊断日志</button>
    </div>
    <ModelSettings />
    <div class="lowerrow">
      <section class="card lower">
        <header><h3>通用</h3></header>
        <div class="pref">
          <span class="name"><Icon name="monitor"/>外观</span>
          <ChoiceMenu label="外观" :model-value="client.snapshot?.preferences.appearance ?? 'system'"
            :disabled="!client.snapshot || client.busyFor('preferences')"
            :options="[{value:'system',label:'跟随系统'},{value:'light',label:'浅色'},{value:'dark',label:'深色'}]"
            @update:model-value="saveAppearance" />
        </div>
        <div class="pref">
          <span class="name"><Icon name="mini"/>关闭窗口时</span>
          <ChoiceMenu label="关闭窗口时" :model-value="client.snapshot?.preferences.closeBehavior ?? 'keep_running'"
            :disabled="!client.snapshot || client.busyFor('preferences')"
            :options="[{value:'keep_running',label:client.isWindows?'收起到系统托盘':'收起到菜单栏'},{value:'quit',label:'退出 Vesivo'}]"
            @update:model-value="saveCloseBehavior" />
        </div>
        <div class="pref">
          <span class="name"><Icon name="tag"/>显示代回复标识</span>
          <Toggle :model-value="client.snapshot?.preferences.defaultMarker ?? false" label="显示代回复标识"
            :disabled="!client.snapshot || client.busyFor('preferences')"
            @update:model-value="client.call('preferences.save', { appearance: client.snapshot?.preferences.appearance ?? 'system', defaultMarker: $event })"/>
        </div>
      </section>
      <section class="card lower">
        <header>
          <h3>数据</h3>
          <button class="text" :disabled="!client.snapshot" @click="openDialog('manage')">管理数据<Icon name="chevron"/></button>
        </header>
        <div class="stats">
          <div v-for="[key,label] in counts" :key="key" class="number">
            <strong :title="client.snapshot?.data[key]?.toLocaleString('zh-CN')">{{ countLabel(client.snapshot?.data[key]) }}</strong><span>{{ label }}</span>
          </div>
        </div>
      </section>
    </div>
    <UpdatePanel />
  </div>
  <Modal surface :open="dialog !== null" :title="dialogInfo.title" @update:open="closeDialog">
    <div class="settings-dialog data-dialog">
      <header class="dlg-title">
        <h2 aria-hidden="true">{{ dialogInfo.title }}</h2>
        <button class="cross" aria-label="关闭" @click="closeDialog(false)"><Icon name="x"/></button>
      </header>
      <div v-if="dialog === 'manage'" class="inside risk">
        <p>本机聊天记录保留 7 天。学习、待处理事项或未完成任务仍需使用的消息，会在处理结束后自动清理。</p>
        <p v-if="cleanupBlocked" class="warning" role="status">{{repairHint}}</p>
        <div v-for="action in dataActions" :key="action.id" class="op">
          <div><b>{{ action.title }}</b><p>{{ action.detail }}</p></div>
          <button class="btn" :class="{danger: action.id === 'erase-all'}"
            :disabled="client.busy || !client.snapshot || unavailable(action.id)" @click="openDialog(action.id)">{{ action.label }}</button>
        </div>
      </div>
      <template v-else>
        <div class="inside">
          <p>{{ dialogInfo.description }}</p>
          <p v-if="unavailable(dialog)" class="warning" role="status">{{repairHint}}</p>
          <template v-if="dialog === 'erase-all'">
            <p v-if="client.snapshot?.data.unknownCount" class="warning">{{ client.snapshot.data.unknownCount }} 条待核对结果将失去本机记录，远端操作不会撤销。</p>
            <label class="agree"><input v-model="eraseAcknowledged" type="checkbox">我了解本机数据和操作记录无法恢复。</label>
          </template>
        </div>
        <div class="actions">
          <button class="btn" @click="openDialog('manage')">取消</button>
          <button class="btn danger fill" :disabled="client.busy || !client.snapshot || unavailable(dialog) || (dialog === 'erase-all' && !eraseAcknowledged)" @click="confirm">确认执行</button>
        </div>
      </template>
    </div>
  </Modal>
</template>
