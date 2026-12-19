<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { Appearance } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import OperationsDialog from '../components/OperationsDialog.vue';
import ModelSettings from '../components/ModelSettings.vue';
import { useClientStore } from '../stores/client';

import { useUpdates } from '../stores/updates';

const updates = useUpdates();
const client = useClientStore();
const eraseAcknowledged = ref(false);
const operationsOpen = ref(false);
const dialog = ref<'manage' | 'delete-bodies' | 'clear-config' | 'erase-all' | null>(null);
watch(() => client.snapshot?.connection.accountAlias, () => { dialog.value = null; });
const counts = [
  ['messageCount','消息记录'], ['bodyCount','保存正文'], ['operationCount','操作账本'], ['unknownCount','待核对结果'],
] as const;
const compact = new Intl.NumberFormat('zh-CN',{notation:'compact',maximumFractionDigits:1});
function countLabel(count?: number) {
  if (count === undefined) return '—';
  return count >= 1_000_000 ? compact.format(count) : count.toLocaleString('zh-CN');
}
const dataActions = [
  { id: 'delete-bodies', title: '删除本机正文', detail: '保留去重和核对记录。', label: '删除正文' },
  { id: 'clear-config', title: '清除本地配置', detail: '暂停运行，保留消息和账本。', label: '清除配置' },
  { id: 'erase-all', title: '彻底清除本机数据', detail: '永久删除消息、配置和账本。', label: '彻底清除' },
] as const;
const dialogInfo = computed(() => {
  switch (dialog.value) {
    case 'manage': return { title: '管理数据', description: '' };
    case 'delete-bodies': return { title: '删除本机正文', description: '删除消息及其在任务、草稿、模型缓存、工具结果、记忆和索引中的副本与引用。保留去重和核对记录。飞书及模型服务中的数据不受影响。' };
    case 'clear-config': return { title: '清除本地配置', description: '暂停运行，清除 Vesivo 的飞书登录、模型凭据、旧版隔离目录和本机授权。保留消息、账本、用量记录。不影响其他应用登录或服务端授权。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '停止运行并永久删除 Vesivo 的登录凭据、配置、消息、授权和账本，包括待核对记录。仅保留必要的去重记录。不影响其他应用登录或服务端授权。' };
    default: return { title: '', description: '' };
  }
});

async function saveAppearance(value: Appearance) {
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
function openDialog(value: typeof dialog.value) { dialog.value = value; eraseAcknowledged.value = false; }
function closeDialog(open: boolean) { if (!open) dialog.value = null; }
async function confirm() {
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
    <div class="head" data-tauri-drag-region><h1 data-tauri-drag-region>设置</h1>
      <button type="button" class="text" @click="updates.show()">
        {{ updates.ready ? '安装更新' : updates.offered ? '新版本 v'+updates.target : '检查更新' }}<Icon name="chevron"/>
      </button>
    </div>
    <ModelSettings />
    <div class="lowerrow">
      <section class="card lower">
        <header><h3>通用</h3></header>
        <div class="pref">
          <span class="name"><Icon name="monitor"/>外观</span>
          <ChoiceMenu label="外观" :model-value="client.snapshot?.preferences.appearance ?? 'system'"
            :disabled="!client.snapshot || client.busy"
            :options="[{value:'system',label:'跟随系统'},{value:'light',label:'浅色'},{value:'dark',label:'深色'}]"
            @update:model-value="saveAppearance" />
        </div>
        <div class="pref">
          <span class="name"><Icon name="tag"/>默认显示代回复标识</span>
          <Toggle :model-value="client.snapshot?.preferences.defaultMarker ?? false" label="默认显示代回复标识"
            :disabled="!client.snapshot || client.busy"
            @update:model-value="client.call('preferences.save', { appearance: client.snapshot?.preferences.appearance ?? 'system', defaultMarker: $event })"/>
        </div>
        <div class="pref">
          <span class="name"><Icon name="takeover"/>人工接管</span>
          <RouterLink to="/conversations" class="text">查看会话<Icon name="chevron"/></RouterLink>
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
        <div class="pref paths">
          <RouterLink to="/conversations" class="text"><Icon name="messages"/>查看消息</RouterLink><i/>
          <button class="text" :disabled="!client.snapshot" @click="operationsOpen = true"><Icon name="note"/>操作账本</button>
        </div>
      </section>
    </div>
  </div>
  <OperationsDialog :open="operationsOpen" @update:open="operationsOpen = $event" />
  <Modal surface :open="dialog !== null" :title="dialogInfo.title" @update:open="closeDialog">
    <div class="settings-dialog data-dialog">
      <header class="dlg-title">
        <h2 aria-hidden="true">{{ dialogInfo.title }}</h2>
        <button class="cross" aria-label="关闭" @click="closeDialog(false)"><Icon name="x"/></button>
      </header>
      <div v-if="dialog === 'manage'" class="inside risk">
        <div v-for="action in dataActions" :key="action.id" class="op">
          <div><b>{{ action.title }}</b><p>{{ action.detail }}</p></div>
          <button class="btn" :class="{danger: action.id === 'erase-all'}"
            :disabled="client.busy || !client.snapshot" @click="openDialog(action.id)">{{ action.label }}</button>
        </div>
      </div>
      <template v-else>
        <div class="inside">
          <p>{{ dialogInfo.description }}</p>
          <template v-if="dialog === 'erase-all'">
            <p v-if="client.snapshot?.data.unknownCount" class="warning">{{ client.snapshot.data.unknownCount }} 条待核对结果将失去本机记录，远端操作不会撤销。</p>
            <label class="agree"><input v-model="eraseAcknowledged" type="checkbox">我了解本机数据和账本无法恢复。</label>
          </template>
        </div>
        <div class="actions">
          <button class="btn" @click="openDialog('manage')">取消</button>
          <button class="btn danger fill" :disabled="client.busy || !client.snapshot || (dialog === 'erase-all' && !eraseAcknowledged)" @click="confirm">确认执行</button>
        </div>
      </template>
    </div>
  </Modal>
</template>
