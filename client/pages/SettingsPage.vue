<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { Appearance } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import OperationsDialog from '../components/OperationsDialog.vue';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const endpoint = ref('');
const model = ref('');
const apiKey = ref('');
const consent = ref(false);
const eraseAcknowledged = ref(false);
const operationsOpen = ref(false);
const dialog = ref<'model-test' | 'model-delete' | 'delete-bodies' | 'clear-config' | 'erase-all' | 'disconnect' | null>(null);
watch(() => client.snapshot?.model, config => { endpoint.value = config?.endpoint ?? ''; model.value = config?.model ?? ''; }, { immediate: true });
onBeforeUnmount(() => { apiKey.value = ''; });
const dialogInfo = computed(() => {
  switch (dialog.value) {
    case 'model-test': return { title: '测试已保存的模型连接', description: '将向你选择的模型端点发起一次固定的最小请求，可能产生费用。不会附加联系人、聊天正文或任务。' };
    case 'model-delete': return { title: '删除模型配置', description: '删除 Vesivo 保存的模型地址、模型名称及专用钥匙串中的 API Key。不影响消息与本地许可。' };
    case 'delete-bodies': return { title: '删除本机消息正文', description: '删除本机已保存的消息正文。去重记录、游标、UUID、操作状态和必要关联 ID 保留，防止旧消息或 unknown 操作被重放。不删除飞书上的消息。' };
    case 'clear-config': return { title: '清除本地配置', description: '先暂停运行，清除 Vesivo 的本地连接状态、模型配置、会话选择与许可。保留消息、游标、必要操作账本及可复用的内部 CLI 配置引用。不会执行飞书 logout/revoke，也不会清理官方组件的共享凭据。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '先停止运行，再清除本机消息、去重、游标、许可、运行数据、配置与模型密钥。此操作不可恢复，unknown 的核对依据也会删除。仅保留防止重复执行的最小记录，不保留消息正文。官方飞书共享凭据不会被注销或撤销。' };
    case 'disconnect': return { title: '断开本机连接', description: '停止当前读取并撤销 Vesivo 本地许可，保留已保存数据。此操作不等于飞书服务端 logout/revoke，不会删除官方组件的共享凭据。' };
    default: return { title: '', description: '' };
  }
});

async function saveModel() {
  const result = await client.call('model.save', { protocol: 'openai-chat-completions', endpoint: endpoint.value.trim(),
    model: model.value.trim(), ...(apiKey.value ? { apiKey: apiKey.value } : {}) });
  if (result) { apiKey.value = ''; client.notify('模型配置已保存。保存配置不会自动发起推理。'); await client.refresh(); }
}
async function saveAppearance(event: Event) {
  const value = (event.target as HTMLSelectElement).value as Appearance;
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
function openDialog(value: typeof dialog.value) { dialog.value = value; consent.value = false; eraseAcknowledged.value = false; }
function closeDialog(open: boolean) { if (!open) dialog.value = null; }
async function confirm() {
  let result: unknown;
  switch (dialog.value) {
    case 'model-test': {
      if (!consent.value) return;
      result = await client.call('model.test', { confirmCost: true });
      if (result && typeof result === 'object' && 'status' in result && result.status === 'success') client.notify('连接测试成功：固定最小请求通过 OpenAI Chat Completions 协议返回。');
      else if (result) client.notify('测试已结束，请查看当前模型连接状态。');
      break;
    }
    case 'model-delete': result = await client.call('model.delete', {}); if (result) { apiKey.value = ''; endpoint.value = ''; model.value = ''; client.notify('模型配置与专用密钥已删除。'); } break;
    case 'delete-bodies': result = await client.call('data.deleteBodies', {}); if (result) client.notify('消息正文已删除，必要去重、游标和操作记录保留。'); break;
    case 'clear-config': result = await client.call('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' }); if (result) { apiKey.value = ''; client.notify('本地配置已清除，运行已暂停。'); } break;
    case 'erase-all': if (!eraseAcknowledged.value) return; result = await client.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }); if (result) { apiKey.value = ''; client.notify('Vesivo 本机数据已彻底清除，运行已停止。'); } break;
    case 'disconnect': result = await client.call('connection.disconnect', {}); if (result) client.notify('本机连接已断开，已保存的数据继续保留。'); break;
  }
  if (result) { dialog.value = null; await client.refresh(); }
}
</script>

<template>
  <div class="vs-page-heading"><div><h1>设置</h1><p>连接、模型和本机数据，始终由你掌握。</p></div></div>
  <div class="vs-settings-grid"><div>
    <section class="vs-panel"><div class="vs-detail-head"><div><h2 class="vs-settings-title">模型连接</h2><p class="vs-field-help">使用你自己的 API 地址、密钥和模型。</p></div><span class="vs-chip" :class="{ neutral: !client.snapshot?.model?.keyConfigured }">{{ client.snapshot?.model?.keyConfigured ? '已配置' : '尚未配置' }}</span></div><form class="vs-detail-block" autocomplete="off" @submit.prevent="saveModel"><div class="vs-field vs-first-field"><label class="vs-label" for="model-protocol">接口协议</label><select id="model-protocol" class="vs-input" disabled><option>OpenAI Chat Completions 兼容接口</option></select><p class="vs-field-help">当前支持这条明确协议路径。不同厂商的其他协议需要独立接入。</p></div><div class="vs-field"><label class="vs-label" for="model-endpoint">API 地址</label><input id="model-endpoint" v-model="endpoint" class="vs-input" type="url" placeholder="https://你的服务地址/v1" required spellcheck="false"><p class="vs-field-help">填写 API 基础地址。本地测试可使用回环地址；密钥请填写在独立字段中。</p></div><div class="vs-field"><label class="vs-label" for="model-key">API Key</label><input id="model-key" v-model="apiKey" class="vs-input" type="password" :placeholder="client.snapshot?.model?.keyConfigured ? '已安全保存；留空保留当前密钥' : '输入你的 API Key'" autocomplete="new-password" autocapitalize="off" spellcheck="false"><p class="vs-field-help">{{ client.snapshot?.model?.keyConfigured ? `已配置 ${client.snapshot.model.keyHint || '••••'}。原密钥不会回读到界面。` : '密钥通过原生服务保存在专用系统钥匙串中。' }}</p></div><div class="vs-field"><label class="vs-label" for="model-name">模型</label><input id="model-name" v-model="model" class="vs-input" placeholder="填写服务支持的模型 ID" required spellcheck="false"></div><div class="vs-inline-notice">使用远程模型时，请求所需内容会发送到你选择的服务。当前保存配置不会自动推理；连接测试仅发送固定的最小文本，不附加聊天内容。</div><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.nativeAvailable || (!apiKey && !client.snapshot?.model?.keyConfigured)">保存配置</button><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot?.model?.keyConfigured" @click="openDialog('model-test')">测试连接</button><button class="vs-button vs-ghost" type="button" :disabled="client.busy || !client.snapshot?.model" @click="openDialog('model-delete')">删除配置</button></div></form></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-block"><div class="vs-row-title"><div><strong>外观</strong><p>沿用灰白、石墨与墨蓝。</p></div><select class="vs-input vs-appearance-select" aria-label="外观" :value="client.snapshot?.preferences.appearance ?? 'system'" :disabled="!client.snapshot || client.busy" @change="saveAppearance"><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option></select></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>默认显示代回复标识</strong><p>未来自动回复时使用，可以在每个会话中单独调整。</p></div><Toggle :model-value="client.snapshot?.preferences.defaultMarker ?? false" label="默认显示代回复标识" :disabled="!client.snapshot || client.busy" @update:model-value="client.call('preferences.save', { appearance: client.snapshot?.preferences.appearance ?? 'system', defaultMarker: $event })" /></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>本人发言时自动接管</strong><p>人工接管识别将在第三阶段实现。</p></div><Toggle :model-value="false" label="本人发言时自动接管尚未开放" disabled /></div></div></section>
    <section class="vs-panel vs-gap-panel"><div class="vs-detail-head"><h2 class="vs-settings-title">本机数据</h2><span class="vs-chip neutral">仅保存在这台 Mac</span></div><div class="vs-detail-block"><div class="vs-data-counts"><div><strong>{{ client.snapshot?.data.messageCount ?? '—' }}</strong><span>消息记录</span></div><div><strong>{{ client.snapshot?.data.bodyCount ?? '—' }}</strong><span>保存正文</span></div><div><strong>{{ client.snapshot?.data.operationCount ?? '—' }}</strong><span>操作账本</span></div><div><strong>{{ client.snapshot?.data.unknownCount ?? '—' }}</strong><span>待核对结果</span></div></div><p class="vs-field-help">常规删除正文会保留必要的去重、游标、UUID 和操作状态，避免重放。消息不会被自动上传；第三阶段任务和记忆当前为空。</p><div class="vs-form-actions"><RouterLink to="/conversations" class="vs-button">查看本机消息</RouterLink><button class="vs-button" type="button" :disabled="!client.snapshot" @click="operationsOpen = true">查看操作账本</button><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('delete-bodies')"><Icon name="trash" />删除消息正文</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>清除本地配置</strong><p>暂停运行、清除本地连接和许可，保留必要消息与账本。</p></div><button class="vs-button" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('clear-config')">清除配置</button></div></div><div class="vs-detail-block"><div class="vs-row-title"><div><strong>彻底清除本机数据</strong><p>包括消息、配置、游标与账本；不可恢复。</p></div><button class="vs-button vs-danger" type="button" :disabled="client.busy || !client.snapshot" @click="openDialog('erase-all')">彻底清除</button></div></div></section>
  </div><aside><section class="vs-summary-panel"><div class="vs-summary-top"><Icon name="plug" /><span>平台连接</span></div><div class="vs-connection-detail vs-settings-connection"><span class="vs-platform-symbol"><Icon name="send" /></span><span>飞书<small>{{ client.snapshot?.connection.displayName || '本人账号连接' }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.connection.readReady }"></span></div><button class="vs-button" type="button" @click="client.connectionOpen = true">管理连接</button><div class="vs-mini-divider"></div><div class="vs-pair"><span>授权会话</span><span>{{ client.selectedChats.length }} 个</span></div><div class="vs-pair"><span>连接状态</span><span>{{ client.connectionLabel }}</span></div><div class="vs-form-actions"><button class="vs-text-action" type="button" :disabled="!client.snapshot || client.isPending('connection.disconnect')" @click="openDialog('disconnect')">断开本机连接</button></div></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="monitor" /><span>后台运行</span></div><p>关闭窗口后留在菜单栏。Mac 唤醒且 Vesivo 运行时工作，休眠期间暂停。恢复仍遵守原许可、期限和剩余额度。</p><div class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="!client.nativeAvailable" @click="client.call('app.quit', {})">退出 Vesivo</button></div></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="shield" /><span>当前能力</span></div><p>客户端基础 · 受控只读。自主决策、真实发送、长期记忆与会议邀请均未启用。</p><button class="vs-text-action vs-gap-top" type="button" :disabled="client.isPending('snapshot') || !client.nativeAvailable" @click="client.refresh()"><Icon name="refresh" />重新读取本机状态</button></section></aside></div>
  <OperationsDialog :open="operationsOpen" @update:open="operationsOpen = $event" />
  <Modal :open="dialog !== null" :title="dialogInfo.title" :description="dialogInfo.description" @update:open="closeDialog"><template v-if="dialog === 'model-test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.snapshot?.model?.model }}</strong><small class="vs-break-anywhere">{{ client.snapshot?.model?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="consent" type="checkbox"><span>允许向上述端点发送一次最小测试请求，并接受该服务可能收取的费用。</span></label></template><template v-if="dialog === 'erase-all'"><div v-if="client.snapshot?.data.unknownCount" class="vs-inline-notice">当前有 {{ client.snapshot.data.unknownCount }} 条结果待核对。彻底清除会删除它们的本地核对依据，不表示远端操作已被撤销。</div><label class="vs-consent vs-gap-top"><input v-model="eraseAcknowledged" type="checkbox"><span>我理解这会删除本机账本与数据，且不可恢复。</span></label></template><div class="vs-form-actions"><button class="vs-button" :class="dialog === 'model-test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'model-test' && !consent) || (dialog === 'erase-all' && !eraseAcknowledged)" @click="confirm">{{ dialog === 'model-test' ? '发送一次测试请求' : '确认执行' }}</button><button class="vs-button" type="button" @click="dialog = null">取消</button></div></Modal>
</template>
