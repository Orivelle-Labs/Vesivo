<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiCredentialCheckReason, ApiCredentialCheckResult, ApiCredentialCancelResult, CodexInspection, CodexInstallation } from '../../shared/ipc';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { createCodexLoginFlow } from '../codex-login';
import { apiModelDraftIdentity, canSaveCodex, codexInspectionLabel, createModelDraftGuard, hasVesivoCodexRules, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode } from '../model-state';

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
const credentialUnconfirmed = '本次本机密钥读取未确认。未发送模型请求。';
const credentialReasons: Record<ApiCredentialCheckReason, string> = {
  timeout: '本次密钥读取未在期限内完成，原因尚未确认。未发送模型请求。',
  stopped: '本次已停止等待密钥读取；这不表示底层系统调用已经结束。未发送模型请求。',
  item_not_found: '未找到已保存的模型密钥，请核对模型设置。未发送模型请求。',
  user_cancelled: '本次系统访问已取消，未确认密钥可读。未发送模型请求。',
  interaction_not_allowed: '系统未允许本次密钥访问，未确认密钥可读。未发送模型请求。',
  auth_failed: '本次系统授权未通过，未确认密钥可读。未发送模型请求。',
  unavailable: credentialUnconfirmed,
  configuration_changed: '已保存的模型配置已变化，本次读取未确认。未发送模型请求。',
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
  if (feedback) credentialMessage.value = '正在请求停止等待；这不表示底层系统调用已经结束。';
  try {
    const result = await client.call('model.credential.cancel', { checkRequestId }, { isCurrent: current });
    if (current()) credentialMessage.value = decodeCredentialCancel(result)
      ? '停止等待请求已处理，不再使用本次后续读取结果；这不表示底层系统调用已经结束。'
      : '停止等待尚未确认，不再使用本次后续读取结果；底层系统调用可能仍在结束。';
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
      ? '本次已读取已保存密钥；尚未验证 API 连通、密钥有效性或模型权限。'
      : result?.status === 'unconfirmed' ? credentialReasons[result.reason] : credentialUnconfirmed;
  } finally { credentialPending.value = false; credentialRequestId = null; }
}
watch([() => mode.value, () => apiConfig.value?.fingerprint, () => apiConfig.value?.endpoint, () => apiConfig.value?.model,
  () => apiConfig.value?.keyConfigured, () => client.nativeAvailable, () => client.snapshot?.connection.accountAlias], resetCredentialCheck, { flush: 'sync' });
const installations = shallowRef<CodexInstallation[]>([]), inspection = shallowRef<CodexInspection | null>(null);
const installationId = ref(''), codexModel = ref(''), detected = ref(false), inspectConsent = ref(false);
const acceptVesivoRules = ref(false);
const loginConsent = ref(false);
const login = createCodexLoginFlow({
  start: id => client.call('model.codex.login.start', { installationId: id, confirmIndependentLogin: true }),
  status: attemptId => client.call('model.codex.login.status', { attemptId }),
  open: attemptId => client.call('model.codex.login.open', { attemptId }),
  cancel: attemptId => client.call('model.codex.login.cancel', { attemptId }),
}, { now: () => client.now, ready: () => client.nativeAvailable && client.externalProfileReady });
const { attempt: loginAttempt, pending: loginPending, stopping: loginStopping, blocked: loginBlocked, error: loginError } = login;
const loginWaiting = computed(() => loginAttempt.value?.status === 'waiting');
const loginLabels = { waiting: '等待完成独立官方认证', complete: '独立登录已完成，请继续核对模型与规则', canceled: '本次独立登录已停止', expired: '本次独立登录已过期，请主动重新开始', failed: '独立登录未完成，请查看原因' };
const dialog = ref<'test' | 'delete' | null>(null), testConsent = ref(false), testFingerprint = ref('');
const guard = createModelDraftGuard();
let inspectingRequest: number | null = null;
const selectedInstallation = computed(() => installations.value.find(item => item.installationId === installationId.value));
const savingModel = computed(() => client.isPending('model.save') || client.isPending('model.saveCodex') || client.isPending('model.delete'));
const inspectionLabel = computed(() => codexInspectionLabel(inspection.value, client.now));
const saveCodexAllowed = computed(() => mode.value === 'codex' && client.externalProfileReady && !loginWaiting.value && !loginPending.value && !loginBlocked.value && canSaveCodex(inspection.value, installationId.value, codexModel.value, client.now, acceptVesivoRules.value));
const testDescription = computed(() => saved.value?.protocol === 'codex-app-server'
  ? '将通过 Vesivo 已保存的 Codex 独立接入发送一次固定最小文本，可能占用订阅额度。必要内容仍发送到其连接的服务；本次不附加联系人、消息、资料或任务。'
  : '将向已保存的 API 端点发送一次固定最小文本，可能产生费用。本次不附加联系人、消息、资料或任务。');

function clearInspection() { inspection.value = null; codexModel.value = ''; inspectConsent.value = false; acceptVesivoRules.value = false; }
function selectMode(next: ModelMode) {
  if (mode.value === next) return;
  void login.reset(); loginConsent.value = false;
  guard.invalidate(); mode.value = next; apiKey.value = ''; clearInspection();
  installations.value = []; installationId.value = ''; detected.value = false; dialog.value = null; testConsent.value = false;
}
function selectInstallation(event: Event) {
  void login.reset(); loginConsent.value = false;
  guard.invalidate(); installationId.value = (event.target as HTMLSelectElement).value; clearInspection();
}
watch(() => modelDraftIdentity(saved.value), () => {
  void login.reset(); loginConsent.value = false;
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
watch(() => client.snapshot?.connection.accountAlias, () => { void login.reset(); loginConsent.value = false; guard.invalidate(); apiKey.value = ''; clearInspection(); dialog.value = null; testConsent.value = false; });
watch(() => client.externalProfileReady, ready => { if (!ready) { void login.reset(); loginConsent.value = false; guard.invalidate(); clearInspection(); } });
onBeforeUnmount(() => { credentialClosed = true; resetCredentialCheck(); void login.dispose(); guard.close(); apiKey.value = ''; clearInspection(); installations.value = []; });

async function startLogin() {
  if (!loginConsent.value || !selectedInstallation.value || !client.externalProfileReady) return;
  guard.invalidate(); clearInspection(); loginConsent.value = false;
  await login.start(selectedInstallation.value.installationId);
}

async function detectCodex() {
  if (mode.value !== 'codex' || loginWaiting.value || loginPending.value) return;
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
  if (mode.value !== 'codex' || !inspectConsent.value || !selectedInstallation.value || !client.externalProfileReady || loginWaiting.value || loginPending.value || loginBlocked.value) return;
  const selected = selectedInstallation.value.installationId, request = guard.begin();
  inspectingRequest = request; inspection.value = null; codexModel.value = ''; acceptVesivoRules.value = false;
  try {
    const result = await client.call('model.codex.inspect', { installationId: selected, confirmLocalAccess: true }, { isCurrent: () => guard.accepts(request) && mode.value === 'codex' && installationId.value === selected });
    if (!guard.accepts(request) || mode.value !== 'codex' || installationId.value !== selected) return;
    inspectConsent.value = false;
    if (!result || typeof result !== 'object' || !('installationId' in result) || result.installationId !== selected || !('models' in result) || !Array.isArray(result.models)) return;
    const value = result as CodexInspection;
    if (value.profile !== 'vesivo-owned-v1') { client.error = '请先为 Vesivo 独立登录，旧共享接入不能直接保存或使用。'; return; }
    if (!value.models.every(item => typeof item?.id === 'string' && typeof item?.name === 'string') || !['chatgpt', 'api_key', 'signed_out'].includes(value.authState) || typeof value.compatible !== 'boolean' || typeof value.expiresAtMs !== 'number') { client.error = '本机 Codex 核对结果格式无效。'; return; }
    if (!Array.isArray(value.instructionSources) || (value.instructionSources.length > 0 && !hasVesivoCodexRules(value.instructionSources))) { client.error = '本次核对未取得受支持的 Vesivo 独立规则，请重新核对后保存。'; return; }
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
  if (result) { client.notify('API 接入已保存。保存不会推理；依赖旧接入或模型的策略需重新审阅。'); await client.refresh(); }
}
async function saveCodex() {
  const proof = inspection.value;
  if (!saveCodexAllowed.value || !proof?.inspectionId) return;
  const result = await client.call('model.saveCodex', { inspectionId: proof.inspectionId, model: codexModel.value, acceptLocalInstructions: true });
  if (result) { client.notify('Vesivo 的 Codex 独立接入与规则已保存。保存不会推理；旧策略需重新审阅。'); clearInspection(); await client.refresh(); }
}
function openDialog(next: 'test' | 'delete') { if (next === 'delete') resetCredentialCheck(); dialog.value = next; testConsent.value = false; testFingerprint.value = saved.value?.fingerprint ?? ''; }
function closeDialog(open: boolean) { if (!open) { guard.invalidate(); dialog.value = null; testConsent.value = false; } }
async function confirmDialog() {
  if (dialog.value === 'test') {
    if (!testConsent.value || !client.modelReady || loginWaiting.value || loginPending.value || loginBlocked.value || testFingerprint.value !== saved.value?.fingerprint) return;
    const fingerprint = testFingerprint.value, request = guard.begin();
    const result = await client.call('model.test', { confirmCost: true }, { isCurrent: () => guard.accepts(request) && fingerprint === saved.value?.fingerprint && dialog.value === 'test' });
    if (!guard.accepts(request) || fingerprint !== saved.value?.fingerprint || dialog.value !== 'test') return;
    if (result && typeof result === 'object' && 'status' in result && result.status === 'success') client.notify('固定最小请求测试通过。此结果不替代代理工具闭环或真实业务场景验收。');
    if (result) { dialog.value = null; await client.refresh(); }
  } else if (dialog.value === 'delete') {
    resetCredentialCheck();
    await login.reset(); if (login.blocked.value) return;
    const result = await client.call('model.delete', {});
    if (result) { guard.invalidate(); apiKey.value = ''; endpoint.value = ''; apiModel.value = ''; clearInspection(); dialog.value = null; client.notify('Vesivo 模型设置与专用 API 密钥已删除；Vesivo 自有 Codex 登录保留，宿主登录未操作。'); await client.refresh(); }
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
        <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.nativeAvailable || !endpoint.trim() || !apiModel.trim() || (!apiKey && !apiConfig?.keyConfigured && !codexConfig)">保存 API 配置</button><button class="vs-button" type="button" :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping" @click="checkCredential">检查已保存密钥读取</button><button v-if="credentialPending" class="vs-button" type="button" :disabled="credentialStopRequested || credentialStopping" @click="stopCredentialCheck()">停止等待</button></div>
        <p class="vs-field-help">点击核对仅在本机读取当前已保存的 API 密钥，不读取输入框草稿，不发送模型请求。系统可能提示访问授权，选择可能被系统记住，请本人核对后决定。本次读取不证明 API 连通或服务权限。</p>
        <p v-if="credentialMessage || credentialPending" class="vs-inline-notice" role="status">{{ credentialMessage || (credentialStopRequested ? '已请求停止等待，不再使用本次后续读取结果；底层系统调用可能仍在结束。' : '正在核对本机密钥读取…') }}</p>
      </form>
      <div v-else>
        <div class="vs-inline-notice">Vesivo 仅使用自己管理的 Codex 登录、配置与独立规则，不读取、复制或迁入宿主 ChatGPT/Codex 的登录、配置或 AGENTS 指令。必要上下文仍会发送到服务，不代表离线或免费。</div>
        <p v-if="!client.externalProfileReady" class="vs-inline-notice">独立运行保护尚未就绪，当前不能启动 Codex 或登录。静态程序检测不会启动 SDK，也不表示接入已通过验证。</p>
        <p v-if="codexConfig" class="vs-field-help vs-break-anywhere">曾保存的程序：{{ codexConfig.executablePath }}<br>{{ codexConfig.version }} · {{ client.modelReady ? 'Vesivo 独立登录与规则已核对' : '需核对 Vesivo 自己的独立接入后重新保存' }}</p>
        <p v-if="codexConfig && codexConfig.profile !== 'vesivo-owned-v1'" class="vs-inline-notice">旧共享接入已停用，任务、已用额度和未知冻结仍保留。请为 Vesivo 独立登录；不会读取或迁移旧共享登录、配置和指令。</p>
        <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.nativeAvailable || loginWaiting || loginPending" @click="detectCodex"><Icon name="search" />{{ client.isPending('model.codex.detect') ? '正在检测程序…' : '检测本机程序' }}</button></div>
        <p class="vs-field-help">检测只检查已知安装的二进制。专用登录和核对均需下面的单独同意；Vesivo 不会在此安装或升级程序。</p>
        <p v-if="detected && !installations.length" class="vs-inline-notice">未找到受支持的已知安装。请先准备兼容程序，再重新检测。</p>
        <template v-if="installations.length">
          <div class="vs-field"><label class="vs-label" for="codex-installation">本机 Codex 程序</label><select id="codex-installation" class="vs-input" :value="installationId" :disabled="client.busy || loginWaiting || loginPending" @change="selectInstallation"><option v-for="item in installations" :key="item.installationId" :value="item.installationId">{{ item.displayName }}</option></select><p class="vs-field-help vs-break-anywhere">{{ selectedInstallation?.executablePath }}</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="loginConsent" type="checkbox" :disabled="client.busy || !client.externalProfileReady || loginWaiting || loginBlocked"><span>允许本次为 Vesivo 启动专用登录进程，并在独立官方认证窗口中登录。该窗口不沿用普通浏览器 Cookie，不自动回退系统浏览器；不支持的认证跳转会停止。登录不会推理，也不导入宿主凭据。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.externalProfileReady || !loginConsent || !selectedInstallation || loginWaiting || loginPending || loginStopping || loginBlocked" @click="startLogin">为 Vesivo 独立登录</button></div>
          <div v-if="loginAttempt" class="vs-field vs-gap-top"><strong>{{ loginLabels[loginAttempt.status] }}</strong><p class="vs-field-help">本次登录 {{ dateLabel(loginAttempt.expiresAtMs) }} 到期。登录完成不等于接入就绪，也不会自动保存或推理。</p><p v-if="loginAttempt.reason" class="vs-field-help">{{ loginAttempt.reason }}</p><div v-if="loginWaiting" class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || loginPending || !client.externalProfileReady || !loginAttempt.canOpen || loginAttempt.expiresAtMs <= client.now" @click="login.open()">打开独立认证窗口</button><button class="vs-button" type="button" :disabled="client.busy || loginPending || !client.externalProfileReady" @click="login.refresh()">核对本次登录状态</button><button class="vs-button" type="button" :disabled="loginStopping" @click="login.cancel()">取消本次独立登录</button></div></div>
          <p v-if="loginError" class="vs-inline-notice">{{ loginError }}</p>
          <label class="vs-consent vs-gap-top"><input v-model="inspectConsent" type="checkbox" :disabled="client.busy || !client.externalProfileReady || loginWaiting || loginPending || loginBlocked"><span>允许核对 Vesivo 自有范围内的 ChatGPT 登录、必要配置、模型元数据与随应用发布的独立规则，并进行必要续期。不读取宿主配置或全局/项目 AGENTS；本次不发送消息、资料或任务，不发起推理。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.externalProfileReady || !inspectConsent || !selectedInstallation || loginWaiting || loginPending || loginBlocked" @click="inspectCodex">{{ client.isPending('model.codex.inspect') ? '正在核对独立接入…' : '核对独立登录、模型与规则' }}</button></div>
        </template>
        <p class="vs-field-help vs-gap-top">{{ inspectionLabel }}</p>
        <p v-if="inspection?.reason" class="vs-inline-notice">{{ inspection.reason }}</p>
        <p v-if="inspection?.authState === 'signed_out'" class="vs-field-help">请使用上面的 Vesivo 独立登录，不要在宿主程序登录后尝试共享恢复。</p>
        <template v-if="inspection?.profile === 'vesivo-owned-v1' && inspection.authState === 'chatgpt' && inspection.compatible && inspection.models.length && hasVesivoCodexRules(inspection.instructionSources)">
          <div class="vs-field"><label class="vs-label" for="codex-model">本次核对可用的模型</label><select id="codex-model" v-model="codexModel" class="vs-input" :disabled="client.busy"><option v-for="item in inspection.models" :key="item.id" :value="item.id">{{ item.name }}</option></select><p class="vs-field-help">{{ inspection.version }} · 核对结果 {{ dateLabel(inspection.expiresAtMs) }} 到期。模型只能从本次核对返回的列表选择。</p></div>
          <div class="vs-field"><strong class="vs-label">Vesivo 独立规则</strong><div v-for="source in inspection.instructionSources" :key="source.path" class="vs-field-help vs-break-anywhere"><span>规则版本：{{ source.path.split(':').at(-1) }}</span><br><span>来源 ID：{{ source.path }}</span><br><span>SHA-256：{{ source.sha256 }}</span></div><p class="vs-field-help">来源 ID 和摘要由原生可信来源提供。规则影响推理，但不能扩大本人批准的会话、工具、资料和预算权限。</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="acceptVesivoRules" type="checkbox" :disabled="client.busy"><span>我已核对上述独立规则的来源、版本和摘要，同意本次接入使用它们，并理解规则不构成动作授权。</span></label>
          <div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !saveCodexAllowed" @click="saveCodex">保存 Codex 独立接入</button></div>
        </template>
        <p class="vs-field-help vs-gap-top">取消只停止本次专用登录流程，不注销宿主登录或撤销官方账号授权。登录完成后仍需核对并明确保存；重启、独立 profile、模型、程序、主体或规则改变后需重新核对，旧预算和冻结不重置。</p>
      </div>
      <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.modelReady || loginWaiting || loginPending || loginBlocked" @click="openDialog('test')">测试已保存的接入</button><button class="vs-button vs-ghost" type="button" :disabled="client.busy || !saved" @click="openDialog('delete')">删除模型配置</button></div>
    </div>
  </section>
  <Modal :open="dialog !== null" :title="dialog === 'test' ? '测试已保存的模型接入' : '删除 Vesivo 模型配置'" :description="dialog === 'test' ? testDescription : '删除 Vesivo 保存的模型设置、推理临时上下文及专用 API 密钥，包括非活动 API 模式。Vesivo 自有 Codex 登录保留，不操作宿主登录；任务与账本保留。'" @update:open="closeDialog">
    <template v-if="dialog === 'test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.modelLabel }}</strong><small class="vs-break-anywhere">{{ saved?.protocol === 'codex-app-server' ? saved.executablePath : saved?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="testConsent" type="checkbox"><span>{{ saved?.protocol === 'codex-app-server' ? '允许通过上述 Codex 接入发送一次固定最小请求，并接受其可能占用的订阅额度。' : '允许向上述端点发送一次固定最小请求，并接受该服务可能收取的费用。' }}</span></label></template>
    <div class="vs-form-actions"><button class="vs-button" :class="dialog === 'test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送一次最小测试' : '删除全部模型配置' }}</button><button class="vs-button" type="button" @click="closeDialog(false)">取消</button></div>
  </Modal>
</template>
