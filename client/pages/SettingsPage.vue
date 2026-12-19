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
    case 'delete-bodies': return { title: '删除本机消息正文', description: '删除消息、任务计划与草稿、模型上下文缓存、工具结果、记忆与检索索引中的相关正文和引用。去重记录、游标、UUID、操作状态和必要摘要保留，防止重放。不删除飞书或模型服务已存的数据。' };
    case 'clear-config': return { title: '清除本地配置', description: '先暂停并等待活动停止，清除 Vesivo 自己的飞书登录与配置、模型设置、独立 Codex 登录和本地许可。消息、游标、必要账本、已用额度与未知冻结保留。不操作宿主程序凭据，不代表官方服务端授权已撤销。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '先停止运行，再清除 Vesivo 自有登录、凭据、配置、消息、去重、游标、许可和运行数据。此操作不可恢复，unknown 核对依据也会删除。仅保留防止重复执行的最小记录，不保留消息正文。不操作宿主凭据，也不撤销官方服务端授权。' };
    case 'disconnect': return { title: '断开本机连接', description: '停止当前活动并撤销 Vesivo 本地许可，保留已保存数据与本应用自有登录配置。不操作宿主程序，也不等于飞书服务端退出或撤权。' };
    default: return { title: '', description: '' };
  }
});

async function saveAppearance(event: Event) {
  const value = (event.target as HTMLSelectElement).value as Appearance;
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
async function saveBudget() {
  if (budget.value.activeHoursStart >= budget.value.activeHoursEnd) { client.error = '跟进时段的结束小时须晚于起始小时。'; return; }
  const result = await client.call('agent.budget.save', { budget: { ...budget.value } });
  if (result) client.notify('默认预算已保存，后续新策略会使用它。现有委托仍保留原范围与已用额度。');
}
function openDialog(value: typeof dialog.value) { dialog.value = value; eraseAcknowledged.value = false; }
function closeDialog(open: boolean) { if (!open) dialog.value = null; }
async function confirm() {
  let result: unknown;
  switch (dialog.value) {
    case 'delete-bodies': result = await client.call('data.deleteBodies', {}); if (result) client.notify('本机相关正文与副本已清除，必要去重、游标和操作状态保留。'); break;
    case 'clear-config': result = await client.call('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' }); if (result) { client.notify('本地配置已清除，运行已暂停。'); } break;
    case 'erase-all': if (!eraseAcknowledged.value) return; result = await client.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }); if (result) { client.notify('Vesivo 本机数据已彻底清除，运行已停止。'); } break;
    case 'disconnect': result = await client.call('connection.disconnect', {}); if (result) client.notify('本机连接已断开，已保存的数据继续保留。'); break;
  }
  if (result) { dialog.value = null; await client.refresh(); }
}
</script>

<template>
  <div class="vs-page-heading"><div><h1>设置</h1><p>连接、模型和本机数据，始终由你掌握。</p></div></div>
  <div class="vs-settings-grid"><div>
    <ModelSettings />
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-head"><h2 class="vs-settings-title">代理与预算</h2><span class="vs-chip" :class="{ neutral: !client.snapshot?.autonomousEnabled }">{{ client.runtimeLabel }}</span></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>启用自主代理</strong><p>只使用本人已审阅的当前策略，不从旧动作设置继承委托。</p></div><Toggle :model-value="client.snapshot?.agent.enabled ?? false" label="启用自主代理" :disabled="!client.snapshot || client.busy || (!client.snapshot.agent.enabled && !client.canRunAgent)" @update:model-value="client.call('agent.configure', { enabled: $event })" /></div><p class="vs-field-help">必要上下文会发送到你选择的模型服务。本机 Codex 也不代表离线推理。每个会话分别批准模型传输、资料披露与外部动作。全局暂停和会话接管优先于策略启用状态。</p></div><form class="vs-detail-block" @submit.prevent="saveBudget"><strong class="vs-settings-title">新策略的默认预算</strong><BudgetFields v-model="budget" prefix="settings-budget" :protocol="client.snapshot?.model?.protocol" :disabled="!client.snapshot || client.busy" /><div class="vs-form-actions"><button class="vs-button" type="submit" :disabled="!client.snapshot || client.busy">保存默认预算</button><RouterLink to="/conversations" class="vs-text-action">审阅各会话的实际范围<Icon name="chevron" /></RouterLink></div></form></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-block"><div class="vs-row-title"><div><strong>外观</strong><p>沿用灰白、石墨与墨蓝。</p></div><select class="vs-input vs-appearance-select" aria-label="外观" :value="client.snapshot?.preferences.appearance ?? 'system'" :disabled="!client.snapshot || client.busy" @change="saveAppearance"><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option></select></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>默认显示代回复标识</strong><p>获准自动回复时使用，可以在每个会话中单独调整。</p></div><Toggle :model-value="client.snapshot?.preferences.defaultMarker ?? false" label="默认显示代回复标识" :disabled="!client.snapshot || client.busy" @update:model-value="client.call('preferences.save', { appearance: client.snapshot?.preferences.appearance ?? 'system', defaultMarker: $event })" /></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>人工接管</strong><p>在会话页选择「我来处理」，立即停止该会话的新动作。未知自身消息会保守暂停，等待你确认是否继续交给代理。</p></div><RouterLink to="/conversations" class="vs-button">管理接管</RouterLink></div></div></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-head"><h2 class="vs-settings-title">本机数据</h2><span class="vs-chip neutral">仅保存在这台 Mac</span></div><div class="vs-detail-block"><div class="vs-data-counts"><div><strong>{{ client.snapshot?.data.messageCount ?? '—' }}</strong><span>消息记录</span></div><div><strong>{{ client.snapshot?.data.bodyCount ?? '—' }}</strong><span>保存正文</span></div><div><strong>{{ client.snapshot?.data.operationCount ?? '—' }}</strong><span>操作账本</span></div><div><strong>{{ client.snapshot?.data.unknownCount ?? '—' }}</strong><span>待核对结果</span></div></div><p class="vs-field-help">删除正文同时覆盖任务计划、草稿、工具结果、模型上下文缓存、记忆和索引中的相关副本。必要摘要、去重、游标、UUID 和状态保留，防止旧消息或未知动作重放。已发送到外部服务的内容不会自动撤回。默认数据位置：~/Library/Application Support/Vesivo；移除应用会保留数据和凭据。</p><div class="vs-form-actions"><RouterLink to="/conversations" class="vs-button">查看本机消息</RouterLink><button class="vs-button" type="button" :disabled="!client.snapshot" @click="operationsOpen = true">查看操作账本</button><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('delete-bodies')"><Icon name="trash" />删除本机正文</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>清除本地配置</strong><p>暂停运行、清除本地连接和许可，保留必要消息与账本。</p></div><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('clear-config')">清除配置</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>彻底清除本机数据</strong><p>包括消息、配置、游标与账本；不可恢复。</p></div><button class="vs-button vs-danger" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('erase-all')">彻底清除</button></div></div></section>
  </div><aside><section class="vs-summary-panel"><div class="vs-summary-top"><Icon name="plug" /><span>平台连接</span></div><div class="vs-connection-detail vs-settings-connection"><span class="vs-platform-symbol"><Icon name="send" /></span><span>飞书<small>{{ client.feishuReady ? client.snapshot?.connection.displayName || 'Vesivo 本人连接' : client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.feishuReady }"></span></div><button class="vs-button" type="button" @click="client.connectionOpen = true">管理连接</button><div class="vs-mini-divider"></div><div class="vs-pair"><span>授权会话</span><span>{{ client.selectedChats.length }} 个</span></div><div class="vs-pair"><span>连接状态</span><span>{{ client.connectionLabel }}</span></div><div class="vs-form-actions"><button class="vs-text-action" type="button" :disabled="!client.snapshot || client.isPending('connection.disconnect')" @click="openDialog('disconnect')">断开本机连接</button></div></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="monitor" /><span>后台运行</span></div><p>关闭窗口后留在菜单栏。Mac 唤醒且 Vesivo 运行时工作，休眠期间暂停。恢复仍遵守原许可、期限和剩余额度。</p><div class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="!client.nativeAvailable" @click="client.call('app.quit', {})">退出 Vesivo</button></div></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="shield" /><span>当前能力</span></div><p>代理默认关闭。启用后，仅在已审阅的会话、动作、资料、日历和预算范围内推进；信息不足、越界或结果未知时停下。</p><button class="vs-text-action vs-gap-top" type="button" :disabled="client.isPending('snapshot') || !client.nativeAvailable" @click="client.refresh()"><Icon name="refresh" />重新读取本机状态</button></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="info" /><span>关于 Vesivo</span></div><p>连接你的数字世界。</p><div class="vs-pair"><span>版本</span><span>{{ release.version }} · build {{ release.buildNumber }}</span></div><div class="vs-pair"><span>系统声明</span><span>Apple Silicon · macOS {{ release.minimumSystemVersion }}+</span></div><p v-if="release.distribution === 'self-signed-dmg'">自签名分发，未经过 Apple 公证。首次打开可能需要你对这一个应用批准。</p><p>通过 DMG 手动覆盖升级。先暂停并退出应用，保留数据备份，再替换应用。</p><button class="vs-text-action vs-gap-top" type="button" @click="helpOpen = true">使用与恢复<Icon name="chevron" /></button></section></aside></div>
  <ReleaseHelpDialog :open="helpOpen" @update:open="helpOpen = $event" />
  <OperationsDialog :open="operationsOpen" @update:open="operationsOpen = $event" />
  <Modal :open="dialog !== null" :title="dialogInfo.title" :description="dialogInfo.description" @update:open="closeDialog"><template v-if="dialog === 'erase-all'"><div v-if="client.snapshot?.data.unknownCount" class="vs-inline-notice">当前有 {{ client.snapshot.data.unknownCount }} 条结果待核对。彻底清除会删除它们的本地核对依据，不表示远端操作已被撤销。</div><label class="vs-consent vs-gap-top"><input v-model="eraseAcknowledged" type="checkbox"><span>我理解这会删除本机账本与数据，且不可恢复。</span></label></template><div class="vs-form-actions"><button class="vs-button vs-danger" type="button" :disabled="client.busy || (dialog === 'erase-all' && !eraseAcknowledged)" @click="confirm">确认执行</button><button class="vs-button" type="button" @click="dialog = null">取消</button></div></Modal>
</template>
