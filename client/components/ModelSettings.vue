<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ModelRoutes, ApiCredentialCheckReason, ApiCredentialCheckResult, ApiCredentialCancelResult, CodexInspection, CodexInstallation } from '../../shared/ipc';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { createCodexLoginFlow } from '../codex-login';
import { apiModelDraftIdentity, canSaveCodex, codexInspectionLabel, createModelDraftGuard, hasVesivoCodexRules, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode } from '../model-state';

const client = useClientStore();
const saved = computed(() => client.snapshot?.model ?? null);
const apiConfig = computed(() => saved.value && saved.value.protocol !== 'codex-app-server' ? saved.value : null);
const codexConfig = computed(() => saved.value?.protocol === 'codex-app-server' ? saved.value : null);
const mode = ref<ModelMode>(modelMode(saved.value));
const modes = [{key:'cli',label:'CLI · API Key'},{key:'codex',label:'CLI · 官方登录'},{key:'api',label:'直接 API'}] as const;
const fields = [{key:'reply',label:'回复起草'},{key:'task',label:'任务处理'},{key:'review',label:'回复复盘'},{key:'learning',label:'定期学习'}] as const;
const routes = ref<ModelRoutes>({});
const selectedModels = computed(() => Object.fromEntries(Object.entries(routes.value)
  .filter(([,v])=>v?.trim()).map(([k,v])=>[k,v.trim()])));
const keyConfig = computed(() => modelMode(saved.value) === mode.value ? apiConfig.value : null);
const endpoint = ref(''), apiModel = ref(''), apiKey = ref('');
const credentialPending = ref(false), credentialStopping = ref(false), credentialStopRequested = ref(false);
const credentialMessage = ref<string | null>(null);
let credentialGeneration = 0, credentialClosed = false, credentialRequestId: string | null = null;
const credentialAvailable = computed(() => mode.value !== 'codex' && client.nativeAvailable && keyConfig.value?.keyConfigured === true
  && /^[a-f0-9]{64}$/.test(keyConfig.value.fingerprint));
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
const loginConsent = ref(false);
const login = createCodexLoginFlow({
  start: id => client.call('model.codex.login.start', { installationId: id, confirmIndependentLogin: true }),
  status: attemptId => client.call('model.codex.login.status', { attemptId }),
  open: attemptId => client.call('model.codex.login.open', { attemptId }),
  cancel: attemptId => client.call('model.codex.login.cancel', { attemptId }),
}, { now: () => client.now, ready: () => client.nativeAvailable && client.externalProfileReady });
const { attempt: loginAttempt, pending: loginPending, stopping: loginStopping, blocked: loginBlocked, error: loginError } = login;
const loginWaiting = computed(() => loginAttempt.value?.status === 'waiting');
const loginLabels = { waiting: '等待授权', complete: '登录成功，请获取模型', canceled: '已取消', expired: '登录已过期', failed: '登录未完成' };
const dialog = ref<'test' | 'delete' | null>(null), testConsent = ref(false), testFingerprint = ref('');
const guard = createModelDraftGuard();
let inspectingRequest: number | null = null;
const selectedInstallation = computed(() => installations.value.find(item => item.installationId === installationId.value));
const savingModel = computed(() => client.isPending('model.save') || client.isPending('model.saveCodex') || client.isPending('model.delete'));
const inspectionLabel = computed(() => codexInspectionLabel(inspection.value, client.now));
const saveCodexAllowed = computed(() => mode.value === 'codex' && client.externalProfileReady && !loginWaiting.value && !loginPending.value && !loginBlocked.value && Object.values(selectedModels.value).every(id => inspection.value?.models.some(m => m.id === id)) && canSaveCodex(inspection.value, installationId.value, codexModel.value, client.now, acceptVesivoRules.value));
const testDescription = '向默认模型发送一次固定测试文本，不附带会话或任务。';

function clearInspection() { inspection.value = null; codexModel.value = ''; inspectConsent.value = false; acceptVesivoRules.value = false; }
function selectMode(next: ModelMode) {
  if (mode.value === next) return;
  void login.reset(); loginConsent.value = false;
  routes.value = next === modelMode(saved.value) ? {...saved.value?.models} : {};
  endpoint.value = next === modelMode(saved.value) ? apiConfig.value?.endpoint ?? '' : '';
  apiModel.value = next === modelMode(saved.value) ? apiConfig.value?.model ?? '' : '';
  guard.invalidate(); mode.value = next; apiKey.value = ''; clearInspection();
  installations.value = []; installationId.value = ''; detected.value = false; dialog.value = null; testConsent.value = false;
}
function selectInstallation(event: Event) {
  void login.reset(); loginConsent.value = false;
  guard.invalidate(); installationId.value = (event.target as HTMLSelectElement).value; clearInspection();
}
watch(() => modelDraftIdentity(saved.value), () => {
  void login.reset(); loginConsent.value = false;
  routes.value = {...saved.value?.models};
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
  const selected = selectedInstallation.value.installationId, request = guard.begin();
  clearInspection(); loginConsent.value = false;
  await login.start(selected);
  if (guard.accepts(request) && mode.value === 'codex' && installationId.value === selected && loginWaiting.value) {
    await login.open();
  }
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
    if (value.profile !== 'vesivo-cli-oauth-v1') { client.error = '请先独立登录。'; return; }
    if (!value.models.every(item => typeof item?.id === 'string' && typeof item?.name === 'string') || !['chatgpt', 'api_key', 'signed_out'].includes(value.authState) || typeof value.compatible !== 'boolean' || typeof value.expiresAtMs !== 'number') { client.error = 'CLI 返回格式无效。'; return; }
    if (!Array.isArray(value.instructionSources) || (value.instructionSources.length > 0 && !hasVesivoCodexRules(value.instructionSources))) { client.error = '本次核对未取得受支持的 Vesivo 独立规则，请重新核对后保存。'; return; }
    inspection.value = value;
    codexModel.value = value.models.find(item => item.id === codexConfig.value?.model)?.id ?? value.models.find(item => item.isDefault)?.id ?? value.models[0]?.id ?? '';
    await client.refresh();
  } finally { if (inspectingRequest === request) inspectingRequest = null; }
}
async function saveApi() {
  if (mode.value === 'codex') return;
  resetCredentialCheck();
  const result = await client.call('model.save', { protocol: mode.value === 'cli' ? 'codex-cli' : 'openai-chat-completions', models: selectedModels.value, endpoint: endpoint.value.trim(), model: apiModel.value.trim(), ...(apiKey.value ? { apiKey: apiKey.value } : {}) });
  apiKey.value = '';
  if (result) { client.notify('模型已保存，请重新核对策略。'); await client.refresh(); }
}
async function saveCodex() {
  const proof = inspection.value;
  if (!saveCodexAllowed.value || !proof?.inspectionId) return;
  const previous = codexConfig.value?.fingerprint;
  const result = await client.call('model.saveCodex', { inspectionId: proof.inspectionId, model: codexModel.value, acceptLocalInstructions: true, models: selectedModels.value });
  if (result) {
    clearInspection();
    await client.refresh();
    client.notify(previous && previous === codexConfig.value?.fingerprint ? '已核对，原策略不变。' : '模型已保存，请重新核对策略。');
  }
}
function openDialog(next: 'test' | 'delete') { if (next === 'delete') resetCredentialCheck(); dialog.value = next; testConsent.value = false; testFingerprint.value = saved.value?.fingerprint ?? ''; }
function closeDialog(open: boolean) { if (!open) { guard.invalidate(); dialog.value = null; testConsent.value = false; } }
async function confirmDialog() {
  if (dialog.value === 'test') {
    if (!testConsent.value || !client.modelReady || loginWaiting.value || loginPending.value || loginBlocked.value || testFingerprint.value !== saved.value?.fingerprint) return;
    const fingerprint = testFingerprint.value, request = guard.begin();
    const result = await client.call('model.test', { confirmCost: true }, { isCurrent: () => guard.accepts(request) && fingerprint === saved.value?.fingerprint && dialog.value === 'test' });
    if (!guard.accepts(request) || fingerprint !== saved.value?.fingerprint || dialog.value !== 'test') return;
    if (result && typeof result === 'object' && 'status' in result && result.status === 'success') client.notify('测试通过，尚未验证工具调用。');
    if (result) { dialog.value = null; await client.refresh(); }
  } else if (dialog.value === 'delete') {
    resetCredentialCheck();
    await login.reset(); if (login.blocked.value) return;
    const result = await client.call('model.delete', {});
    if (result) { guard.invalidate(); apiKey.value = ''; endpoint.value = ''; apiModel.value = ''; clearInspection(); dialog.value = null; client.notify('已删除模型配置和密钥，保留独立登录。'); await client.refresh(); }
  }
}
</script>

<template>
  <section class="vs-panel">
    <div class="vs-detail-head"><h2 class="vs-settings-title">模型连接</h2><span class="vs-chip" :class="{ neutral: !client.modelReady }">{{ modelStatusLabel(saved) }}</span></div>
    <div class="vs-detail-block">
      <div class="vs-tabs" aria-label="模型接入方式">
        <button v-for="item in modes" :key="item.key" class="vs-tab" :class="{ 'is-active': mode === item.key }" type="button"
          :aria-pressed="mode === item.key" :disabled="savingModel || loginStopping" @click="selectMode(item.key)">{{item.label}}</button>
      </div>
      <p v-if="saved" class="vs-field-help">已保存 {{ client.modelLabel }}。更换后需重新审阅策略。</p>
      <form v-if="mode !== 'codex'" autocomplete="off" @submit.prevent="saveApi">
        <p class="vs-field-help">{{mode === 'cli' ? '服务需支持 Responses API。' : '需支持 Chat Completions 和工具调用。'}}</p>
        <div class="vs-field"><label class="vs-label" for="model-endpoint">服务地址</label><input id="model-endpoint" v-model="endpoint" class="vs-input" type="url" placeholder="https://你的服务地址/v1" required spellcheck="false"></div>
        <div class="vs-field"><label class="vs-label" for="model-key">API Key</label><input id="model-key" v-model="apiKey" class="vs-input" type="password" :placeholder="keyConfig?.keyConfigured ? '留空沿用同一地址的密钥' : '输入 API Key'" autocomplete="new-password" autocapitalize="off" spellcheck="false"><p class="vs-field-help">{{ keyConfig?.keyConfigured ? `已保存 ${keyConfig.keyHint || '••••'}，不显示完整密钥。` : '密钥保存在专用钥匙串。' }}</p></div>
        <div class="vs-field"><label class="vs-label" for="model-name">默认模型</label><input id="model-name" v-model="apiModel" class="vs-input" required spellcheck="false" placeholder="模型 ID"></div>
        <p class="vs-field-help vs-gap-top">各功能可单独选模型。</p>
        <div class="vs-two-columns">
          <div v-for="field in fields" :key="field.key" class="vs-field">
            <label class="vs-label" :for="'model-' + field.key">{{ field.label }}</label>
            <input :id="'model-' + field.key" v-model.trim="routes[field.key]" class="vs-input" spellcheck="false" :placeholder="apiModel.trim() || '沿用默认模型'">
          </div>
        </div>
        <div class="vs-inline-notice">保存不调用模型。处理时会发送必要内容，可能产生费用。</div>
        <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.nativeAvailable || !endpoint.trim() || !apiModel.trim() || (!apiKey && !keyConfig?.keyConfigured)">{{ mode === 'cli' ? '保存 CLI 配置' : '保存 API 配置' }}</button><button class="vs-button" type="button" :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping" @click="checkCredential">检查本机密钥</button><button v-if="credentialPending" class="vs-button" type="button" :disabled="credentialStopRequested || credentialStopping" @click="stopCredentialCheck()">停止等待</button></div>
        <p v-if="credentialAvailable" class="vs-field-help">只检查已保存的密钥，不读取输入框草稿，不请求模型。系统可能提示并记住授权选择。</p>
        <p v-if="credentialMessage || credentialPending" class="vs-inline-notice" role="status">{{ credentialMessage || (credentialStopRequested ? '已请求停止等待。系统可能仍在读取，后续结果将忽略。' : '正在读取本机密钥…') }}</p>
      </form>
      <div v-else>
        <p class="vs-field-help">通过 Codex CLI 登录 ChatGPT，凭据仅供 Vesivo 使用。</p>
        <p v-if="!client.externalProfileReady" class="vs-inline-notice">独立环境未就绪。</p>
        <p v-if="codexConfig && codexConfig.profile !== 'vesivo-cli-oauth-v1'" class="vs-inline-notice">旧接入已停用，请重新登录。</p>
        <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.nativeAvailable || loginWaiting || loginPending" @click="detectCodex"><Icon name="search" />{{ client.isPending('model.codex.detect') ? '正在查找…' : '查找 Codex CLI' }}</button></div>
        <p class="vs-field-help">仅查找 CLI 程序。</p>
        <p v-if="detected && !installations.length" class="vs-inline-notice">未找到兼容的 Codex CLI。</p>
        <template v-if="installations.length">
          <div class="vs-field"><label class="vs-label" for="codex-installation">Codex CLI</label><select id="codex-installation" class="vs-input" :value="installationId" :disabled="client.busy || loginWaiting || loginPending" @change="selectInstallation"><option v-for="item in installations" :key="item.installationId" :value="item.installationId">{{ item.displayName }}</option></select><p class="vs-field-help vs-break-anywhere">{{ selectedInstallation?.executablePath }}</p></div>
          <label class="vs-consent vs-gap-top"><input v-model="loginConsent" type="checkbox" :disabled="client.busy || !client.externalProfileReady || loginWaiting || loginBlocked"><span>允许打开独立授权窗口。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.externalProfileReady || !loginConsent || !selectedInstallation || loginWaiting || loginPending || loginStopping || loginBlocked" @click="startLogin">登录 ChatGPT</button></div>
          <div v-if="loginAttempt" class="vs-field vs-gap-top"><strong>{{ loginLabels[loginAttempt.status] }}</strong><p v-if="loginWaiting" class="vs-field-help">本次登录 {{ dateLabel(loginAttempt.expiresAtMs) }} 到期。</p><p v-if="loginAttempt.reason" class="vs-field-help">{{ loginAttempt.reason }}</p><div v-if="loginWaiting" class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || loginPending || !client.externalProfileReady || !loginAttempt.canOpen || loginAttempt.expiresAtMs <= client.now" @click="login.open()">重新打开授权窗口</button><button class="vs-button" type="button" :disabled="client.busy || loginPending || !client.externalProfileReady" @click="login.refresh()">刷新状态</button><button class="vs-button" type="button" :disabled="loginStopping" @click="login.cancel()">取消登录</button></div></div>
          <p v-if="loginError" class="vs-inline-notice">{{ loginError }}</p>
          <label class="vs-consent vs-gap-top"><input v-model="inspectConsent" type="checkbox" :disabled="client.busy || !client.externalProfileReady || loginWaiting || loginPending || loginBlocked"><span>允许核对独立登录、模型与规则。</span></label>
          <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.externalProfileReady || !inspectConsent || !selectedInstallation || loginWaiting || loginPending || loginBlocked" @click="inspectCodex">{{ client.isPending('model.codex.inspect') ? '正在核对独立接入…' : '获取模型' }}</button></div>
        </template>
        <p v-if="inspectionLabel" class="vs-field-help vs-gap-top">{{ inspectionLabel }}</p>
        <p v-if="inspection?.reason" class="vs-inline-notice">{{ inspection.reason }}</p>
        <template v-if="inspection?.profile === 'vesivo-cli-oauth-v1' && inspection.authState === 'chatgpt' && inspection.compatible && inspection.models.length && hasVesivoCodexRules(inspection.instructionSources)">
          <div class="vs-field"><label class="vs-label" for="codex-model">默认模型</label><select id="codex-model" v-model="codexModel" class="vs-input" :disabled="client.busy"><option v-for="item in inspection.models" :key="item.id" :value="item.id">{{ item.name }}</option></select><p class="vs-field-help">{{ inspection.version }} · 核对结果 {{ dateLabel(inspection.expiresAtMs) }} 到期。</p></div>
          <p class="vs-field-help vs-gap-top">各功能可单独选模型。</p>
          <div class="vs-two-columns">
            <div v-for="field in fields" :key="field.key" class="vs-field">
              <label class="vs-label" :for="'model-' + field.key">{{ field.label }}</label>
              <select :id="'model-' + field.key" class="vs-input" v-model="routes[field.key]">
                <option :value="undefined">沿用默认模型</option>
                <option v-for="item in inspection.models" :key="item.id" :value="item.id">{{item.name}}</option>
              </select>
            </div>
          </div>
          <details class="vs-field"><summary class="vs-label">Vesivo 独立规则</summary><div v-for="source in inspection.instructionSources" :key="source.path" class="vs-field-help vs-break-anywhere"><span>规则版本：{{ source.path.split(':').at(-1) }}</span><br><span>来源 ID：{{ source.path }}</span><br><span>SHA-256：{{ source.sha256 }}</span></div></details>
          <label class="vs-consent vs-gap-top"><input v-model="acceptVesivoRules" type="checkbox" :disabled="client.busy"><span>同意使用 Vesivo 独立规则。</span></label>
          <div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !saveCodexAllowed" @click="saveCodex">保存 CLI 配置</button></div>
        </template>
        <p class="vs-field-help vs-gap-top">重启后需重新核对并保存。</p>
      </div>
      <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || !client.modelReady || loginWaiting || loginPending || loginBlocked" @click="openDialog('test')">测试已保存的接入</button><button class="vs-button vs-ghost" type="button" :disabled="client.busy || !saved" @click="openDialog('delete')">删除模型配置</button></div>
    </div>
  </section>
  <Modal :open="dialog !== null" :title="dialog === 'test' ? '测试已保存的连接' : '删除 Vesivo 模型配置'" :description="dialog === 'test' ? testDescription : '删除所有模型配置、临时上下文和 API 密钥，包括未启用的配置。保留独立登录、任务和账本。'" @update:open="closeDialog">
    <template v-if="dialog === 'test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.modelLabel }}</strong><small class="vs-break-anywhere">{{ saved?.protocol === 'codex-app-server' ? saved.executablePath : saved?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="testConsent" type="checkbox"><span>{{ saved?.protocol === 'codex-app-server' ? '同意测试一次，可能消耗 Codex 订阅额度。' : '同意测试一次，并承担可能产生的 API 费用。' }}</span></label></template>
    <div class="vs-form-actions"><button class="vs-button" :class="dialog === 'test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送测试' : '删除全部模型配置' }}</button><button class="vs-button" type="button" @click="closeDialog(false)">取消</button></div>
  </Modal>
</template>
