<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CodexInspection, CodexInstallation } from '../../shared/ipc';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { apiModelDraftIdentity, canSaveCodex, codexInspectionLabel, createModelDraftGuard, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode } from '../model-state';

const client = useClientStore();
const saved = computed(() => client.snapshot?.model ?? null);
const apiConfig = computed(() => saved.value?.protocol === 'openai-chat-completions' ? saved.value : null);
const codexConfig = computed(() => saved.value?.protocol === 'codex-app-server' ? saved.value : null);
const mode = ref<ModelMode>(modelMode(saved.value));
const endpoint = ref(''), apiModel = ref(''), apiKey = ref('');
const installations = shallowRef<CodexInstallation[]>([]), inspection = shallowRef<CodexInspection | null>(null);
const installationId = ref(''), codexModel = ref(''), detected = ref(false), inspectConsent = ref(false);
const acceptLocalInstructions = ref(false);
const dialog = ref<'test' | 'delete' | null>(null), testConsent = ref(false), testFingerprint = ref('');
const guard = createModelDraftGuard();
let inspectingRequest: number | null = null;
const selectedInstallation = computed(() => installations.value.find(item => item.installationId === installationId.value));
const savingModel = computed(() => client.isPending('model.save') || client.isPending('model.saveCodex') || client.isPending('model.delete'));
const inspectionLabel = computed(() => codexInspectionLabel(inspection.value, client.now));
const saveCodexAllowed = computed(() => mode.value === 'codex' && canSaveCodex(inspection.value, installationId.value, codexModel.value, client.now, acceptLocalInstructions.value));
const testDescription = computed(() => saved.value?.protocol === 'codex-app-server'
  ? '将通过已保存的本机 Codex 发送一次固定最小文本，可能占用订阅额度。必要内容仍发送到其连接的服务；本次不附加联系人、消息、资料或任务。'
  : '将向已保存的 API 端点发送一次固定最小文本，可能产生费用。本次不附加联系人、消息、资料或任务。');

function clearInspection() { inspection.value = null; codexModel.value = ''; inspectConsent.value = false; acceptLocalInstructions.value = false; }
function selectMode(next: ModelMode) {
  if (mode.value === next) return;
  guard.invalidate(); mode.value = next; apiKey.value = ''; clearInspection();
  installations.value = []; installationId.value = ''; detected.value = false; dialog.value = null; testConsent.value = false;
}
function selectInstallation(event: Event) {
  guard.invalidate(); installationId.value = (event.target as HTMLSelectElement).value; clearInspection();
}
watch(() => modelDraftIdentity(saved.value), () => {
  guard.invalidate(); mode.value = modelMode(saved.value); apiKey.value = ''; clearInspection();
  installations.value = []; installationId.value = ''; detected.value = false; dialog.value = null; testConsent.value = false;
}, { immediate: true });
watch(() => apiModelDraftIdentity(apiConfig.value), () => {
  if (apiConfig.value) { endpoint.value = apiConfig.value.endpoint; apiModel.value = apiConfig.value.model; }
}, { immediate: true });
watch(() => saved.value?.fingerprint, () => {
  apiKey.value = ''; dialog.value = null; testConsent.value = false;
  // An explicit inspection may invalidate the saved identity while returning a new proof.
  // Keep that new proof for review; never save it automatically.
  if (inspectingRequest === null) clearInspection();
});
watch(() => client.snapshot?.connection.accountAlias, () => { guard.invalidate(); apiKey.value = ''; clearInspection(); dialog.value = null; testConsent.value = false; });
onBeforeUnmount(() => { guard.close(); apiKey.value = ''; clearInspection(); installations.value = []; });

async function detectCodex() {
  if (mode.value !== 'codex') return;
  const request = guard.begin(); clearInspection(); detected.value = false;
  const result = await client.call('model.codex.detect', {}, { isCurrent: () => guard.accepts(request) && mode.value === 'codex' });
  if (!guard.accepts(request) || mode.value !== 'codex') return;
  if (!result || typeof result !== 'object' || !('installations' in result) || !Array.isArray(result.installations)) return;
  const found = result.installations;
  if (!found.every(item => item && typeof item === 'object' && typeof item.installationId === 'string' && typeof item.displayName === 'string' && typeof item.executablePath === 'string')) { client.error = '程序检测返回了无法识别的结果。'; return; }
  installations.value = found as CodexInstallation[]; detected.value = true;
  installationId.value = found.find(item => item.installationId === codexConfig.value?.installationId)?.installationId ?? found[0]?.installationId ?? '';
  await client.refresh();
}
async function inspectCodex() {
  if (mode.value !== 'codex' || !inspectConsent.value || !selectedInstallation.value) return;
  const selected = selectedInstallation.value.installationId, request = guard.begin();
  inspectingRequest = request; inspection.value = null; codexModel.value = ''; acceptLocalInstructions.value = false;
  try {
    const result = await client.call('model.codex.inspect', { installationId: selected, confirmLocalAccess: true }, { isCurrent: () => guard.accepts(request) && mode.value === 'codex' && installationId.value === selected });
    if (!guard.accepts(request) || mode.value !== 'codex' || installationId.value !== selected) return;
    inspectConsent.value = false;
    if (!result || typeof result !== 'object' || !('installationId' in result) || result.installationId !== selected || !('models' in result) || !Array.isArray(result.models)) return;
    const value = result as CodexInspection;
    if (!value.models.every(item => typeof item?.id === 'string' && typeof item?.name === 'string') || !['chatgpt', 'api_key', 'signed_out'].includes(value.authState) || typeof value.compatible !== 'boolean' || typeof value.expiresAtMs !== 'number' || !Array.isArray(value.instructionSources) || !value.instructionSources.every(source => typeof source?.path === 'string' && typeof source?.sha256 === 'string' && /^[a-f0-9]{64}$/i.test(source.sha256))) { client.error = '本机 Codex 核对结果格式无效。'; return; }
    inspection.value = value;
    codexModel.value = value.models.find(item => item.id === codexConfig.value?.model)?.id ?? value.models.find(item => item.isDefault)?.id ?? value.models[0]?.id ?? '';
    await client.refresh();
  } finally { if (inspectingRequest === request) inspectingRequest = null; }
}
async function saveApi() {
  if (mode.value !== 'api') return;
  const result = await client.call('model.save', { protocol: 'openai-chat-completions', endpoint: endpoint.value.trim(), model: apiModel.value.trim(), ...(apiKey.value ? { apiKey: apiKey.value } : {}) });
  apiKey.value = '';
  if (result) { client.notify('API 接入已保存。保存不会推理；依赖旧接入或模型的策略需重新审阅。'); await client.refresh(); }
}
async function saveCodex() {
  const proof = inspection.value;
  if (!saveCodexAllowed.value || !proof?.inspectionId) return;
  const result = await client.call('model.saveCodex', { inspectionId: proof.inspectionId, model: codexModel.value, acceptLocalInstructions: true });
  if (result) { client.notify('本机 Codex 接入已保存。保存不会推理；旧策略需重新审阅。'); clearInspection(); await client.refresh(); }
}
function openDialog(next: 'test' | 'delete') { dialog.value = next; testConsent.value = false; testFingerprint.value = saved.value?.fingerprint ?? ''; }
function closeDialog(open: boolean) { if (!open) { guard.invalidate(); dialog.value = null; testConsent.value = false; } }
async function confirmDialog() {
  if (dialog.value === 'test') {
    if (!testConsent.value || !client.modelReady || testFingerprint.value !== saved.value?.fingerprint) return;
    const fingerprint = testFingerprint.value, request = guard.begin();
    const result = await client.call('model.test', { confirmCost: true }, { isCurrent: () => guard.accepts(request) && fingerprint === saved.value?.fingerprint && dialog.value === 'test' });
    if (!guard.accepts(request) || fingerprint !== saved.value?.fingerprint || dialog.value !== 'test') return;
    if (result && typeof result === 'object' && 'status' in result && result.status === 'success') client.notify('固定最小请求测试通过。此结果不替代代理工具闭环或真实业务场景验收。');
    if (result) { dialog.value = null; await client.refresh(); }
  } else if (dialog.value === 'delete') {
    const result = await client.call('model.delete', {});
    if (result) { guard.invalidate(); apiKey.value = ''; endpoint.value = ''; apiModel.value = ''; clearInspection(); dialog.value = null; client.notify('Vesivo 的模型设置与专用 API 密钥已删除。Codex 现有登录保留。'); await client.refresh(); }
  }
}
</script>

<template>
  <section class="vs-panel">
    <div class="vs-detail-head"><div><h2 class="vs-settings-title">模型连接</h2><p class="vs-field-help">选择 API，或连接这台 Mac 上的 Codex。</p></div><span class="vs-chip" :class="{ neutral: !client.modelReady }">{{ modelStatusLabel(saved) }}</span></div>
    <div class="vs-detail-block">
      <div class="vs-tabs" aria-label="模型接入方式"><button class="vs-tab" :class="{ 'is-active': mode === 'api' }" type="button" :aria-pressed="mode === 'api'" :disabled="savingModel" @click="selectMode('api')">API</button><button class="vs-tab" :class="{ 'is-active': mode === 'codex' }" type="button" :aria-pressed="mode === 'codex'" :disabled="savingModel" @click="selectMode('codex')">本机 Codex</button></div>
      <p class="vs-field-help">当前保存：{{ client.modelLabel }}。切换页签只编辑设置；保存后旧策略需要重新审阅。</p>
      <form v-if="mode === 'api'" autocomplete="off" @submit.prevent="saveApi">
        <div class="vs-field"><label class="vs-label" for="model-protocol">接口协议</label><select id="model-protocol" class="vs-input" disabled><option>OpenAI Chat Completions 兼容接口</option></select><p class="vs-field-help">代理需要所选模型支持工具调用。固定最小测试不代表完整代理能力已验证。</p></div>
        <div class="vs-field"><label class="vs-label" for="model-endpoint">API 地址</label><input id="model-endpoint" v-model="endpoint" class="vs-input" type="url" placeholder="https://你的服务地址/v1" required spellcheck="false"><p class="vs-field-help">填写 API 基础地址。本地服务可使用回环地址。</p></div>
        <div class="vs-field"><label class="vs-label" for="model-key">API Key</label><input id="model-key" v-model="apiKey" class="vs-input" type="password" :placeholder="apiConfig?.keyConfigured ? '已安全保存；留空保留同源密钥' : '输入 API Key，或复用此前保存的同源密钥'" autocomplete="new-password" autocapitalize="off" spellcheck="false"><p class="vs-field-help">{{ apiConfig?.keyConfigured ? `已配置 ${apiConfig.keyHint || '••••'}。原密钥不会回读到界面。` : '密钥由原生服务保存在专用系统钥匙串。若此前已保存同一地址的密钥，可留空复用；否则请填写。' }}</p></div>
        <div class="vs-field"><label class="vs-label" for="model-name">模型</label><input id="model-name" v-model="apiModel" class="vs-input" required spellcheck="false" placeholder="填写服务支持的模型 ID"></div>
        <div class="vs-inline-notice">任务所需的必要内容会发送到你选择的服务。保存配置不会自动推理；API 请求可能产生费用。</div>
        <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.nativeAvailable || !endpoint.trim() || !apiModel.trim() || (!apiKey && !apiConfig?.keyConfigured && !codexConfig)">保存 API 配置</button></div>
      </form>
      <div v-else>
        <div class="vs-inline-notice">本机 Codex 是接入方式，不代表离线推理。必要内容仍会发送到其连接的服务，订阅额度和可用模型由服务决定。</div>
        <p v-if="codexConfig" class="vs-field-help vs-break-anywhere">已保存的程序：{{ codexConfig.executablePath }}<br>{{ codexConfig.version }} · {{ codexConfig.ready ? '既有登录已核对' : '需重新核对程序、配置与既有登录，再保存以恢复就绪' }}</p>
        <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.nativeAvailable" @click="detectCodex"><Icon name="search" />{{ client.isPending('model.codex.detect') ? '正在检测程序…' : '检测本机程序' }}</button></div>
        <p class="vs-field-help">检测只检查已知安装位置的文件。启动 Codex、读取既有登录和必要续期由下面的单独核对动作批准。</p>
        <p v-if="detected && !installations.length" class="vs-inline-notice">未找到受支持的已知安装。请先准备 Codex，再重新检测；Vesivo 不会在此安装或升级软件。</p>
        <template v-if="installations.length">
          <div class="vs-field"><label class="vs-label" for="codex-installation">本机 Codex 程序</label><select id="codex-installation" class="vs-input" :value="installationId" :disabled="client.busy" @change="selectInstallation"><option v-for="item in installations" :key="item.installationId" :value="item.installationId">{{ item.displayName }}</option></select><p class="vs-field-help vs-break-anywhere">{{ selectedInstallation?.executablePath }}</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="inspectConsent" type="checkbox" :disabled="client.busy"><span>允许本次启动专属 Codex 进程，读取已有登录、本机配置与全局指令，并进行必要凭据续期与模型元数据查询。本机接入的必要上下文仍会发送到其连接的服务；此次核对不发送消息、资料或任务，不发起推理。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !inspectConsent || !selectedInstallation" @click="inspectCodex">{{ client.isPending('model.codex.inspect') ? '正在核对既有登录…' : '核对既有登录与模型' }}</button></div>
        </template>
        <p class="vs-field-help vs-gap-top">{{ inspectionLabel }}</p>
        <p v-if="inspection?.reason" class="vs-inline-notice">{{ inspection.reason }}</p>
        <p v-if="inspection?.authState === 'signed_out'" class="vs-field-help">请本人在 Codex 中完成 ChatGPT 登录后重新核对。</p>
        <template v-if="inspection?.authState === 'chatgpt' && inspection.compatible && inspection.models.length">
          <div class="vs-field"><label class="vs-label" for="codex-model">本次核对可用的模型</label><select id="codex-model" v-model="codexModel" class="vs-input" :disabled="client.busy"><option v-for="item in inspection.models" :key="item.id" :value="item.id">{{ item.name }}</option></select><p class="vs-field-help">{{ inspection.version }} · 核对结果 {{ dateLabel(inspection.expiresAtMs) }} 到期。模型只能从本次核对返回的列表选择。</p></div>
          <div class="vs-field"><strong class="vs-label">本次核对的全局指令来源</strong><div v-for="source in inspection.instructionSources" :key="source.path" class="vs-field-help vs-break-anywhere"><span>{{ source.path }}</span><br><span>摘要 {{ source.sha256 }}</span></div><p v-if="!inspection.instructionSources.length" class="vs-field-help">本次未列出全局指令文件。</p><p class="vs-field-help">全局指令属于你明确接受的推理配置，会影响模型输出；Vesivo 的会话、工具、资料与预算权限仍由本人的客户端策略决定。</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="acceptLocalInstructions" type="checkbox" :disabled="client.busy"><span>我已核对上述来源，允许本次列出的本机全局指令影响推理，并理解它们不构成 Vesivo 动作授权。</span></label>
          <div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !saveCodexAllowed" @click="saveCodex">保存本机 Codex 接入</button></div>
        </template>
        <p class="vs-field-help vs-gap-top">保存不推理。接入方式、模型、程序内容或登录主体改变后，旧策略需重新审阅；应用重启后需重新核对就绪状态。</p>
      </div>
      <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.modelReady" @click="openDialog('test')">测试已保存的接入</button><button class="vs-button vs-ghost" type="button" :disabled="client.busy || !saved" @click="openDialog('delete')">删除模型配置</button></div>
    </div>
  </section>
  <Modal :open="dialog !== null" :title="dialog === 'test' ? '测试已保存的模型接入' : '删除 Vesivo 模型配置'" :description="dialog === 'test' ? testDescription : '删除 Vesivo 保存的所有模型设置及专用 API 密钥，包括非活动 API 模式的密钥。Codex 现有登录保留；已经保存的任务与操作账本保留。'" @update:open="closeDialog">
    <template v-if="dialog === 'test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.modelLabel }}</strong><small class="vs-break-anywhere">{{ saved?.protocol === 'codex-app-server' ? saved.executablePath : saved?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="testConsent" type="checkbox"><span>{{ saved?.protocol === 'codex-app-server' ? '允许通过上述 Codex 接入发送一次固定最小请求，并接受其可能占用的订阅额度。' : '允许向上述端点发送一次固定最小请求，并接受该服务可能收取的费用。' }}</span></label></template>
    <div class="vs-form-actions"><button class="vs-button" :class="dialog === 'test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送一次最小测试' : '删除全部模型配置' }}</button><button class="vs-button" type="button" @click="closeDialog(false)">取消</button></div>
  </Modal>
</template>
