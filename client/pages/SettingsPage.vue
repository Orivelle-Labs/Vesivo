<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { Appearance } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import OperationsDialog from '../components/OperationsDialog.vue';
import ModelSettings from '../components/ModelSettings.vue';
import BudgetFields from '../components/BudgetFields.vue';
import ReleaseHelpDialog from '../components/ReleaseHelpDialog.vue';
import release from '../../config/release.json';
import { DEFAULT_AGENT_BUDGET } from '../../shared/agent';
import type { AgentBudget } from '../../shared/agent';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const eraseAcknowledged = ref(false);
const operationsOpen = ref(false);
const helpOpen = ref(false);
const budget = ref<AgentBudget>({ ...DEFAULT_AGENT_BUDGET });
const dialog = ref<'delete-bodies' | 'clear-config' | 'erase-all' | 'disconnect' | null>(null);
watch(() => JSON.stringify(client.snapshot?.agent.budget), () => { budget.value = { ...(client.snapshot?.agent.budget ?? DEFAULT_AGENT_BUDGET) }; }, { immediate: true });
watch(() => client.snapshot?.connection.accountAlias, () => { dialog.value = null; });
const dialogInfo = computed(() => {
  switch (dialog.value) {
    case 'delete-bodies': return { title: '删除本机正文', description: '删除消息及其在任务、草稿、模型缓存、工具结果、记忆和索引中的副本与引用。保留去重和核对记录。飞书及模型服务中的数据不受影响。' };
    case 'clear-config': return { title: '清除本地配置', description: '暂停运行，清除 Vesivo 的飞书登录、模型配置、Codex 独立环境和本机授权。保留消息、账本、已用和冻结额度。不影响其他应用登录或服务端授权。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '停止运行并永久删除 Vesivo 的登录凭据、配置、消息、授权和账本，包括待核对记录。仅保留必要的去重记录。不影响其他应用登录或服务端授权。' };
    case 'disconnect': return { title: '断开本机连接', description: '停止运行并撤销本机授权，保留数据和登录配置。飞书登录和服务端授权不变。' };
    default: return { title: '', description: '' };
  }
});

async function saveAppearance(event: Event) {
  const value = (event.target as HTMLSelectElement).value as Appearance;
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
async function saveBudget() {
  if (budget.value.activeHoursStart >= budget.value.activeHoursEnd) { client.error = '跟进结束时间须晚于开始时间。'; return; }
  const result = await client.call('agent.budget.save', { budget: { ...budget.value } });
  if (result) client.notify('已保存默认预算，仅用于新策略。');
}
function openDialog(value: typeof dialog.value) { dialog.value = value; eraseAcknowledged.value = false; }
function closeDialog(open: boolean) { if (!open) dialog.value = null; }
async function confirm() {
  let result: unknown;
  switch (dialog.value) {
    case 'delete-bodies': result = await client.call('data.deleteBodies', {}); if (result) client.notify('已删除本机正文和副本。'); break;
    case 'clear-config': result = await client.call('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' }); if (result) { client.notify('本地配置已清除，运行已暂停。'); } break;
    case 'erase-all': if (!eraseAcknowledged.value) return; result = await client.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }); if (result) { client.notify('已停止运行并清除本机数据。'); } break;
    case 'disconnect': result = await client.call('connection.disconnect', {}); if (result) client.notify('已断开连接，数据已保留。'); break;
  }
  if (result) { dialog.value = null; await client.refresh(); }
}
</script>

<template>
  <div class="vs-page-heading"><h1>设置</h1></div>
  <div class="vs-settings-grid"><div>
    <ModelSettings />
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-head"><h2 class="vs-settings-title">代理与预算</h2><span class="vs-chip" :class="{ neutral: !client.snapshot?.autonomousEnabled }">{{ client.runtimeLabel }}</span></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>启用自主代理</strong><p>按会话策略执行，发送消息前逐条确认。</p></div><Toggle :model-value="client.snapshot?.agent.enabled ?? false" label="启用自主代理" :disabled="!client.snapshot || client.busy || (!client.snapshot.agent.enabled && !client.canRunAgent)" @update:model-value="client.call('agent.configure', { enabled: $event })" /></div><p class="vs-field-help">模型会收到必要的上下文。暂停或接管后，代理停止新操作。</p></div><form class="vs-detail-block" @submit.prevent="saveBudget"><strong class="vs-settings-title">默认预算（仅新策略）</strong><BudgetFields v-model="budget" prefix="settings-budget" :protocol="client.snapshot?.model?.protocol" :disabled="!client.snapshot || client.busy" /><div class="vs-form-actions"><button class="vs-button" type="submit" :disabled="!client.snapshot || client.busy">保存默认预算</button><RouterLink to="/conversations" class="vs-text-action" @click="client.conversationPanel={kind:'global'}">全局规则<Icon name="chevron" /></RouterLink></div></form></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-block"><div class="vs-row-title"><div><strong>外观</strong></div><select class="vs-input vs-appearance-select" aria-label="外观" :value="client.snapshot?.preferences.appearance ?? 'system'" :disabled="!client.snapshot || client.busy" @change="saveAppearance"><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option></select></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>默认显示代回复标识</strong><p>可按会话调整。</p></div><Toggle :model-value="client.snapshot?.preferences.defaultMarker ?? false" label="默认显示代回复标识" :disabled="!client.snapshot || client.busy" @update:model-value="client.call('preferences.save', { appearance: client.snapshot?.preferences.appearance ?? 'system', defaultMarker: $event })" /></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>人工接管</strong><p>接管后，代理停止该会话的新操作。</p></div><RouterLink to="/conversations" class="vs-button">查看会话</RouterLink></div></div></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-head"><h2 class="vs-settings-title">本机数据</h2></div><div class="vs-detail-block"><div class="vs-data-counts"><div><strong>{{ client.snapshot?.data.messageCount ?? '—' }}</strong><span>消息记录</span></div><div><strong>{{ client.snapshot?.data.bodyCount ?? '—' }}</strong><span>保存正文</span></div><div><strong>{{ client.snapshot?.data.operationCount ?? '—' }}</strong><span>操作账本</span></div><div><strong>{{ client.snapshot?.data.unknownCount ?? '—' }}</strong><span>待核对结果</span></div></div><p class="vs-field-help">卸载应用会保留本机数据和凭据。清除数据不会撤回已发内容。</p><div class="vs-form-actions"><RouterLink to="/conversations" class="vs-button">查看本机消息</RouterLink><button class="vs-button" type="button" :disabled="!client.snapshot" @click="operationsOpen = true">查看操作账本</button><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('delete-bodies')"><Icon name="trash" />删除本机正文</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>清除本地配置</strong><p>暂停运行，保留消息和账本。</p></div><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('clear-config')">清除配置</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>彻底清除本机数据</strong><p>消息、配置和账本将永久删除。</p></div><button class="vs-button vs-danger" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('erase-all')">彻底清除</button></div></div></section>
  </div><aside><section class="vs-summary-panel"><div class="vs-summary-top"><Icon name="plug" /><span>平台连接</span></div><div class="vs-connection-detail vs-settings-connection"><span class="vs-platform-symbol"><Icon name="send" /></span><span>飞书<small>{{ client.feishuReady ? client.snapshot?.connection.displayName || '已连接' : client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.feishuReady }"></span></div><button class="vs-button" type="button" @click="client.connectionOpen = true">管理连接</button><div class="vs-mini-divider"></div><div class="vs-pair"><span>未排除会话</span><span>{{ client.selectedChats.length }} 个</span></div><div class="vs-form-actions"><button class="vs-text-action" type="button" :disabled="!client.snapshot || client.isPending('connection.disconnect')" @click="openDialog('disconnect')">断开本机连接</button></div></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="monitor" /><span>后台运行</span></div><p>关窗后在菜单栏运行，休眠时暂停。</p><div class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="!client.nativeAvailable" @click="client.call('app.quit', {})">退出 Vesivo</button></div><button class="vs-text-action vs-gap-top" type="button" :disabled="client.isPending('snapshot') || !client.nativeAvailable" @click="client.refresh()"><Icon name="refresh" />刷新本机状态</button></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="info" /><span>关于 Vesivo</span></div><div class="vs-pair"><span>版本</span><span>{{ release.version }} · build {{ release.buildNumber }}</span></div><div class="vs-pair"><span>系统要求</span><span>Apple Silicon · macOS {{ release.minimumSystemVersion }}+</span></div><p v-if="release.distribution === 'self-signed-dmg'">自签名，未经 Apple 公证。</p><p>手动升级前请暂停、退出并备份。</p><button class="vs-text-action vs-gap-top" type="button" @click="helpOpen = true">使用与恢复<Icon name="chevron" /></button></section></aside></div>
  <ReleaseHelpDialog :open="helpOpen" @update:open="helpOpen = $event" />
  <OperationsDialog :open="operationsOpen" @update:open="operationsOpen = $event" />
  <Modal :open="dialog !== null" :title="dialogInfo.title" :description="dialogInfo.description" @update:open="closeDialog"><template v-if="dialog === 'erase-all'"><div v-if="client.snapshot?.data.unknownCount" class="vs-inline-notice">{{ client.snapshot.data.unknownCount }} 条待核对结果将失去本机记录，远端操作不会撤销。</div><label class="vs-consent vs-gap-top"><input v-model="eraseAcknowledged" type="checkbox"><span>我了解本机数据和账本无法恢复。</span></label></template><div class="vs-form-actions"><button class="vs-button vs-danger" type="button" :disabled="client.busy || (dialog === 'erase-all' && !eraseAcknowledged)" @click="confirm">确认执行</button><button class="vs-button" type="button" @click="dialog = null">取消</button></div></Modal>
</template>
