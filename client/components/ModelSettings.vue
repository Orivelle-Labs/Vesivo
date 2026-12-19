<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiCredentialCheckReason, ApiCredentialCheckResult, ApiCredentialCancelResult, CodexInspection, CodexInstallation } from '../../shared/ipc';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { apiModelDraftIdentity, canSaveCodex, codexInspectionLabel, createModelDraftGuard, hasReadonlyCodexAuthentication, hasVesivoCodexRules, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode } from '../model-state';

const client = useClientStore();
const saved = computed(() => client.snapshot?.model ?? null);
const apiConfig = computed(() => saved.value?.protocol === 'openai-chat-completions' ? saved.value : null);
const codexConfig = computed(() => saved.value?.protocol === 'codex-app-server' ? saved.value : null);
const mode = ref<ModelMode>(modelMode(saved.value));
const endpoint = ref(''), apiModel = ref(''), apiKey = ref('');
const credentialPending = ref(false), credentialStopping = ref(false), credentialStopRequested = ref(false);
const credentialMessage = ref<string | null>(null);
let credentialGeneration = 0, credentialClosed = false, credentialRequestId: string | null = null;
const credentialAvailable = computed(() => mode.value === 'api' && client.nativeAvailable && apiConfig.value?.keyConfigured === true
  && /^[a-f0-9]{64}$/.test(apiConfig.value.fingerprint));
const credentialUnconfirmed = '未确认密钥可读。未发送模型请求。';
const credentialReasons: Record<ApiCredentialCheckReason, string> = {
  timeout: '密钥读取超时。未发送模型请求。',
  stopped: '已停止等待，系统可能仍在读取。未发送模型请求。',
  item_not_found: '未找到密钥，请检查模型设置。未发送模型请求。',
  user_cancelled: '已取消密钥访问。未发送模型请求。',
  interaction_not_allowed: '系统不允许访问密钥。未发送模型请求。',
  auth_failed: '系统授权失败。未发送模型请求。',
  unavailable: credentialUnconfirmed,
  configuration_changed: '模型配置已更改，请重新检查密钥。未发送模型请求。',
  job_failed: credentialUnconfirmed,
};
function credentialShape(value: unknown, keys: string[]): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const descriptors = Object.getOwnPropertyDescriptors(value);
  return Reflect.ownKeys(value).length === keys.length && keys.every(key => descriptors[key] && 'value' in descriptors[key]);
}
function decodeCredentialCheck(value: unknown): ApiCredentialCheckResult | null {
  if (credentialShape(value, ['status']) && value.status === 'readable') return { status: 'readable' };
  if (credentialShape(value, ['status', 'reason']) && value.status === 'unconfirmed' && typeof value.reason === 'string' && Object.hasOwn(credentialReasons, value.reason)) {
    return { status: 'unconfirmed', reason: value.reason as ApiCredentialCheckReason };
  }
  return null;
}
function decodeCredentialCancel(value: unknown): ApiCredentialCancelResult | null {
  return credentialShape(value, ['status']) && (value.status === 'stopping' || value.status === 'not_active') ? { status: value.status } : null;
}
async function stopCredentialCheck(feedback = true) {
  if (!credentialPending.value || credentialStopRequested.value || !credentialRequestId) return;
  credentialStopRequested.value = true; credentialStopping.value = true;
  const generation = ++credentialGeneration, checkRequestId = credentialRequestId;
  const current = () => feedback && !credentialClosed && generation === credentialGeneration;
  if (feedback) credentialMessage.value = '正在停止等待，系统可能仍在读取。';
  try {
    const result = await client.call('model.credential.cancel', { checkRequestId }, { isCurrent: current });
    if (current()) credentialMessage.value = decodeCredentialCancel(result)
      ? '已停止等待。系统可能仍在读取，后续结果将忽略。'
      : '停止等待尚未确认。系统可能仍在读取，后续结果将忽略。';
  } finally { credentialStopping.value = false; }
}
function resetCredentialCheck() {
  credentialGeneration++; credentialMessage.value = null;
  void stopCredentialCheck(false);
}
async function checkCredential() {
  if (!credentialAvailable.value || client.busy || credentialPending.value || credentialStopping.value) return;
  const modelFingerprint = apiConfig.value!.fingerprint, generation = ++credentialGeneration;
  const current = () => !credentialClosed && generation === credentialGeneration && credentialAvailable.value && apiConfig.value?.fingerprint === modelFingerprint;
  credentialPending.value = true; credentialStopRequested.value = false; credentialMessage.value = null;
  try {
    const value = await client.call('model.credential.check', { modelFingerprint, confirmLocalAccess: true }, {
      isCurrent: current, onRequestId: id => { credentialRequestId = id; },
    });
    if (!current()) return;
    const result = decodeCredentialCheck(value);
    credentialMessage.value = result?.status === 'readable'
      ? '本机密钥可读。尚未验证 API 连通性、密钥有效性或模型权限。'
      : result?.status === 'unconfirmed' ? credentialReasons[result.reason] : credentialUnconfirmed;
  } finally { credentialPending.value = false; credentialRequestId = null; }
}
watch([() => mode.value, () => apiConfig.value?.fingerprint, () => apiConfig.value?.endpoint, () => apiConfig.value?.model,
  () => apiConfig.value?.keyConfigured, () => client.nativeAvailable, () => client.snapshot?.connection.accountAlias], resetCredentialCheck, { flush: 'sync' });
const installations = shallowRef<CodexInstallation[]>([]), inspection = shallowRef<CodexInspection | null>(null);
const installationId = ref(''), codexModel = ref(''), detected = ref(false), inspectConsent = ref(false);
const acceptVesivoRules = ref(false);
const dialog = ref<'test' | 'delete' | null>(null), testConsent = ref(false), testFingerprint = ref('');
const guard = createModelDraftGuard();
let inspectingRequest: number | null = null;
const selectedInstallation = computed(() => installations.value.find(item => item.installationId === installationId.value));
const savingModel = computed(() => client.isPending('model.save') || client.isPending('model.saveCodex') || client.isPending('model.delete'));
const inspectionLabel = computed(() => codexInspectionLabel(inspection.value, client.now));
const saveCodexAllowed = computed(() => mode.value === 'codex' && client.externalProfileReady && canSaveCodex(inspection.value, installationId.value, codexModel.value, client.now, acceptVesivoRules.value));
const testDescription = '仅向已保存的服务发送一次固定测试文本，不附带联系人、消息、资料或任务。';

function clearInspection() { inspection.value = null; codexModel.value = ''; inspectConsent.value = false; acceptVesivoRules.value = false; }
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
watch(() => client.snapshot?.connection.accountAlias, () => {  guard.invalidate(); apiKey.value = ''; clearInspection(); dialog.value = null; testConsent.value = false; });
watch(() => client.externalProfileReady, ready => { if (!ready) {  guard.invalidate(); clearInspection(); } });
onBeforeUnmount(() => { credentialClosed = true; resetCredentialCheck(); guard.close(); apiKey.value = ''; clearInspection(); installations.value = []; });

async function detectCodex() {
  if (mode.value !== 'codex') return;
  const request = guard.begin(); clearInspection(); detected.value = false;
  const result = await client.call('model.codex.detect', {}, { isCurrent: () => guard.accepts(request) && mode.value === 'codex' });
  if (!guard.accepts(request) || mode.value !== 'codex') return;
  if (!result || typeof result !== 'object' || !('installations' in result) || !Array.isArray(result.installations)) return;
  const found = result.installations;
  if (!found.every(item => item && typeof item === 'object' && typeof item.installationId === 'string' && typeof item.displayName === 'string' && typeof item.executablePath === 'string')) { client.error = '无法识别检测结果。'; return; }
  installations.value = found as CodexInstallation[]; detected.value = true;
  installationId.value = found.find(item => item.installationId === codexConfig.value?.installationId)?.installationId ?? found[0]?.installationId ?? '';
  await client.refresh();
}
async function inspectCodex() {
  if (mode.value !== 'codex' || !inspectConsent.value || !selectedInstallation.value || !client.externalProfileReady) return;
  const selected = selectedInstallation.value.installationId, request = guard.begin();
  inspectingRequest = request; inspection.value = null; codexModel.value = ''; acceptVesivoRules.value = false;
  try {
    const result = await client.call('model.codex.inspect', { installationId: selected, confirmLocalAccess: true }, { isCurrent: () => guard.accepts(request) && mode.value === 'codex' && installationId.value === selected });
    if (!guard.accepts(request) || mode.value !== 'codex' || installationId.value !== selected) return;
    inspectConsent.value = false;
    if (!result || typeof result !== 'object' || !('installationId' in result) || result.installationId !== selected || !('models' in result) || !Array.isArray(result.models)) return;
    const value = result as CodexInspection;
    if (value.profile !== 'vesivo-isolated-local-auth-v1' || !hasReadonlyCodexAuthentication(value.authenticationSource)) { client.error = '请重新核对本机鉴权后再保存。'; return; }
    if (!value.models.every(item => typeof item?.id === 'string' && typeof item?.name === 'string') || !['chatgpt', 'api_key', 'signed_out'].includes(value.authState) || typeof value.compatible !== 'boolean' || typeof value.expiresAtMs !== 'number') { client.error = '本机 Codex 核对结果格式无效。'; return; }
    if (!Array.isArray(value.instructionSources) || (value.instructionSources.length > 0 && !hasVesivoCodexRules(value.instructionSources))) { client.error = '未取得有效的独立规则，请重新核对。'; return; }
    inspection.value = value;
    codexModel.value = value.models.find(item => item.id === codexConfig.value?.model)?.id ?? value.models.find(item => item.isDefault)?.id ?? value.models[0]?.id ?? '';
    await client.refresh();
  } finally { if (inspectingRequest === request) inspectingRequest = null; }
}
async function saveApi() {
  if (mode.value !== 'api') return;
  resetCredentialCheck();
  const result = await client.call('model.save', { protocol: 'openai-chat-completions', endpoint: endpoint.value.trim(), model: apiModel.value.trim(), ...(apiKey.value ? { apiKey: apiKey.value } : {}) });
  apiKey.value = '';
  if (result) { client.notify('API 配置已保存，请重新审阅旧策略。'); await client.refresh(); }
}
async function saveCodex() {
  const proof = inspection.value;
  if (!saveCodexAllowed.value || !proof?.inspectionId) return;
  const previous = codexConfig.value?.fingerprint;
  const result = await client.call('model.saveCodex', { inspectionId: proof.inspectionId, model: codexModel.value, acceptLocalInstructions: true });
  if (result) {
    clearInspection();
    await client.refresh();
    client.notify(previous && previous === codexConfig.value?.fingerprint
      ? 'Codex 已核对，原策略不变。'
      : 'Codex 已保存，请重新审阅旧策略。');
  }
}
function openDialog(next: 'test' | 'delete') { if (next === 'delete') resetCredentialCheck(); dialog.value = next; testConsent.value = false; testFingerprint.value = saved.value?.fingerprint ?? ''; }
function closeDialog(open: boolean) { if (!open) { guard.invalidate(); dialog.value = null; testConsent.value = false; } }
async function confirmDialog() {
  if (dialog.value === 'test') {
    if (!testConsent.value || !client.modelReady || testFingerprint.value !== saved.value?.fingerprint) return;
    const fingerprint = testFingerprint.value, request = guard.begin();
    const result = await client.call('model.test', { confirmCost: true }, { isCurrent: () => guard.accepts(request) && fingerprint === saved.value?.fingerprint && dialog.value === 'test' });
    if (!guard.accepts(request) || fingerprint !== saved.value?.fingerprint || dialog.value !== 'test') return;
    if (result && typeof result === 'object' && 'status' in result && result.status === 'success') client.notify('测试请求成功，尚未验证工具调用。');
    if (result) { dialog.value = null; await client.refresh(); }
  } else if (dialog.value === 'delete') {
    resetCredentialCheck();

    const result = await client.call('model.delete', {});
    if (result) { guard.invalidate(); apiKey.value = ''; endpoint.value = ''; apiModel.value = ''; clearInspection(); dialog.value = null; client.notify('已删除模型配置和 API 密钥，Codex 登录不变。'); await client.refresh(); }
  }
}
</script>

<template>
  <section class="vs-panel">
    <div class="vs-detail-head"><h2 class="vs-settings-title">模型连接</h2><span class="vs-chip" :class="{ neutral: !client.modelReady }">{{ modelStatusLabel(saved) }}</span></div>
    <div class="vs-detail-block">
      <div class="vs-tabs" aria-label="模型接入方式"><button class="vs-tab" :class="{ 'is-active': mode === 'api' }" type="button" :aria-pressed="mode === 'api'" :disabled="savingModel" @click="selectMode('api')">API</button><button class="vs-tab" :class="{ 'is-active': mode === 'codex' }" type="button" :aria-pressed="mode === 'codex'" :disabled="savingModel" @click="selectMode('codex')">本机 Codex</button></div>
      <p v-if="saved" class="vs-field-help">已保存 {{ client.modelLabel }}。更换后需重新审阅策略。</p>
      <form v-if="mode === 'api'" autocomplete="off" @submit.prevent="saveApi">
        <div class="vs-field"><label class="vs-label" for="model-protocol">接口协议</label><select id="model-protocol" class="vs-input" disabled><option>OpenAI Chat Completions 兼容接口</option></select><p class="vs-field-help">模型需支持工具调用。</p></div>
        <div class="vs-field"><label class="vs-label" for="model-endpoint">API 地址</label><input id="model-endpoint" v-model="endpoint" class="vs-input" type="url" placeholder="https://你的服务地址/v1" required spellcheck="false"></div>
        <div class="vs-field"><label class="vs-label" for="model-key">API Key</label><input id="model-key" v-model="apiKey" class="vs-input" type="password" :placeholder="apiConfig?.keyConfigured ? '留空沿用同一地址的密钥' : '输入 API Key'" autocomplete="new-password" autocapitalize="off" spellcheck="false"><p class="vs-field-help">{{ apiConfig?.keyConfigured ? `已保存 ${apiConfig.keyHint || '••••'}，不显示完整密钥。` : '密钥保存在专用钥匙串。同一地址已有密钥时可留空。' }}</p></div>
        <div class="vs-field"><label class="vs-label" for="model-name">模型</label><input id="model-name" v-model="apiModel" class="vs-input" required spellcheck="false" placeholder="模型 ID"></div>
        <div class="vs-inline-notice">保存时不调用 API。执行任务时会发送必要内容，可能产生费用。</div>
        <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.nativeAvailable || !endpoint.trim() || !apiModel.trim() || (!apiKey && !apiConfig?.keyConfigured && !codexConfig)">保存 API 配置</button><button class="vs-button" type="button" :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping" @click="checkCredential">检查本机密钥</button><button v-if="credentialPending" class="vs-button" type="button" :disabled="credentialStopRequested || credentialStopping" @click="stopCredentialCheck()">停止等待</button></div>
        <p v-if="credentialAvailable" class="vs-field-help">只检查已保存的密钥，不读取输入框草稿，不请求模型。系统可能提示并记住授权选择。</p>
        <p v-if="credentialMessage || credentialPending" class="vs-inline-notice" role="status">{{ credentialMessage || (credentialStopRequested ? '已请求停止等待。系统可能仍在读取，后续结果将忽略。' : '正在读取本机密钥…') }}</p>
      </form>
      <div v-else>
        <div class="vs-inline-notice">Vesivo 只读使用本机 Codex 鉴权，独立管理配置和指令。必要内容会发给服务端，可能消耗订阅额度。</div>
        <p v-if="!client.externalProfileReady" class="vs-inline-notice">独立环境未就绪。目前只能检测程序，无法启动 Codex 或核对鉴权。</p>
        <p v-if="codexConfig" class="vs-field-help vs-break-anywhere">已保存 {{ codexConfig.executablePath }}<br>{{ codexConfig.version }} · {{ client.modelReady ? '本机鉴权与独立规则已核对' : '请重新核对并保存' }}</p>
        <p v-if="codexConfig && codexConfig.profile !== 'vesivo-isolated-local-auth-v1'" class="vs-inline-notice">旧 Codex 接入需重新核对。任务、已用和冻结额度保留。</p>
        <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.nativeAvailable" @click="detectCodex"><Icon name="search" />{{ client.isPending('model.codex.detect') ? '正在检测程序…' : '检测本机程序' }}</button></div>
        <p class="vs-field-help">检测不会安装或升级程序，读取鉴权需另行同意。</p>
        <p v-if="detected && !installations.length" class="vs-inline-notice">未找到兼容的 Codex，请安装后重试。</p>
        <template v-if="installations.length">
          <div class="vs-field"><label class="vs-label" for="codex-installation">本机 Codex 程序</label><select id="codex-installation" class="vs-input" :value="installationId" :disabled="client.busy" @change="selectInstallation"><option v-for="item in installations" :key="item.installationId" :value="item.installationId">{{ item.displayName }}</option></select><p class="vs-field-help vs-break-anywhere">{{ selectedInstallation?.executablePath }}</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="inspectConsent" type="checkbox" :disabled="client.busy || !client.externalProfileReady"><span>允许本次只读核对账号、模型和 Vesivo 独立规则。不修改或续期本机登录，不发送业务内容或发起推理。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.externalProfileReady || !inspectConsent || !selectedInstallation" @click="inspectCodex">{{ client.isPending('model.codex.inspect') ? '正在核对本机鉴权…' : '核对本机鉴权、模型与规则' }}</button></div>
        </template>
        <p v-if="inspection" class="vs-field-help vs-gap-top">{{ inspectionLabel }}</p>
        <p v-if="inspection?.reason" class="vs-inline-notice">{{ inspection.reason }}</p>
        <p v-if="inspection?.authState === 'signed_out'" class="vs-field-help">请先在 Codex 或 ChatGPT 登录或续期，再重新核对。</p>
        <template v-if="inspection?.profile === 'vesivo-isolated-local-auth-v1' && inspection.authState === 'chatgpt' && hasReadonlyCodexAuthentication(inspection.authenticationSource) && inspection.compatible && inspection.models.length && hasVesivoCodexRules(inspection.instructionSources)">
          <div class="vs-field"><label class="vs-label" for="codex-model">可用模型</label><select id="codex-model" v-model="codexModel" class="vs-input" :disabled="client.busy"><option v-for="item in inspection.models" :key="item.id" :value="item.id">{{ item.name }}</option></select><p class="vs-field-help">{{ inspection.version }} · 核对结果 {{ dateLabel(inspection.expiresAtMs) }} 到期。</p></div>
          <div class="vs-field"><strong class="vs-label">Vesivo 独立规则</strong><div v-for="source in inspection.instructionSources" :key="source.path" class="vs-field-help vs-break-anywhere"><span>规则版本：{{ source.path.split(':').at(-1) }}</span><br><span>来源 ID：{{ source.path }}</span><br><span>SHA-256：{{ source.sha256 }}</span></div><p class="vs-field-help">规则影响推理，不能扩大授权或预算。</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="acceptVesivoRules" type="checkbox" :disabled="client.busy"><span>我已核对来源、版本和摘要，同意使用上述独立规则。</span></label>
          <div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !saveCodexAllowed" @click="saveCodex">保存 Codex 独立接入</button></div>
        </template>
        <details class="vs-storage-details"><summary>登录与重新核对</summary><p>访问令牌只在原生服务和独立 SDK 的内存中使用，不代为续期。重启或更改账号、模型、程序、配置或规则后需重新核对，已用和冻结额度保留。</p></details>
      </div>
      <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.modelReady" @click="openDialog('test')">测试连接</button><button class="vs-button vs-ghost" type="button" :disabled="client.busy || !saved" @click="openDialog('delete')">删除模型配置</button></div>
    </div>
  </section>
  <Modal :open="dialog !== null" :title="dialog === 'test' ? '测试已保存的连接' : '删除 Vesivo 模型配置'" :description="dialog === 'test' ? testDescription : '删除所有模型配置、临时上下文和 API 密钥，包括未启用的配置。保留本机 Codex 登录、任务和账本。'" @update:open="closeDialog">
    <template v-if="dialog === 'test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.modelLabel }}</strong><small class="vs-break-anywhere">{{ saved?.protocol === 'codex-app-server' ? saved.executablePath : saved?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="testConsent" type="checkbox"><span>{{ saved?.protocol === 'codex-app-server' ? '同意测试一次，可能消耗 Codex 订阅额度。' : '同意测试一次，并承担可能产生的 API 费用。' }}</span></label></template>
    <div class="vs-form-actions"><button class="vs-button" :class="dialog === 'test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送测试' : '删除全部模型配置' }}</button><button class="vs-button" type="button" @click="closeDialog(false)">取消</button></div>
  </Modal>
</template>
