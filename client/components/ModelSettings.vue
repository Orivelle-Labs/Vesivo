<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ModelRoutes, ApiCredentialCheckReason, ApiCredentialCheckResult, ApiCredentialCancelResult, MethodMap } from '../../shared/ipc';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { createModelLoginFlow } from '../model-login';
import { apiAddress, apiModelDraftIdentity, createModelDraftGuard, decodeCatalog, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode, type ModelOption } from '../model-state';

const client = useClientStore();
const saved = computed(() => client.snapshot?.model ?? null);
const apiConfig = computed(() => saved.value && saved.value.protocol !== 'codex-app-server' && saved.value.protocol !== 'chatgpt' ? saved.value : null);
const planConfig = computed(() => saved.value?.protocol === 'chatgpt' ? saved.value : null);
const mode = ref<ModelMode>(modelMode(saved.value));
const modes = [{key:'api',label:'API Key'},{key:'chatgpt',label:'ChatGPT'}] as const;
const protocol = ref<'openai-responses'|'openai-chat-completions'>('openai-responses');
const fields = [{key:'name',label:'默认模型'},{key:'reply',label:'回复起草'},{key:'task',label:'任务处理'},{key:'review',label:'回复复盘'},{key:'learning',label:'定期学习'}] as const;
type Field = (typeof fields)[number]['key'];
const endpoint = ref(''), apiModel = ref(''), apiKey = ref('');
const routes = ref<ModelRoutes>({});
const selectedModels = computed(() => Object.fromEntries(Object.entries(routes.value)
  .filter(([,v])=>v?.trim()).map(([k,v])=>[k,v.trim()])));
const guard = createModelDraftGuard();
const savingModel = computed(() => client.isPending('model.save') || client.isPending('model.saveChatGPT') || client.isPending('model.delete'));
const dialog = ref<'test' | 'delete' | null>(null), testConsent = ref(false), testFingerprint = ref('');
const testDescription = '向默认模型发送一次固定测试文本，不附带会话或任务。';
const credentialPending = ref(false), credentialStopping = ref(false), credentialStopRequested = ref(false);
const credentialMessage = ref<string | null>(null);
let credentialGeneration = 0, credentialClosed = false, credentialRequestId: string | null = null;
const credentialAvailable = computed(() => mode.value !== 'chatgpt' && client.nativeAvailable && apiConfig.value?.keyConfigured === true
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

const login = createModelLoginFlow({
  start: choice => client.call('model.login.start', { confirmIndependentLogin: true, newAccount: choice === 'new' }),
  status: attemptId => client.call('model.login.status', { attemptId }),
  open: attemptId => client.call('model.login.open', { attemptId }),
  cancel: attemptId => client.call('model.login.cancel', { attemptId }),
}, { now: () => client.now, ready: () => client.nativeAvailable });
const { attempt: loginAttempt, pending: loginPending, stopping: loginStopping, blocked: loginBlocked, error: loginError } = login;
const loginWaiting = computed(() => loginAttempt.value?.status === 'waiting');
const loginLabels = { waiting:'等待浏览器授权', complete:'已授权', canceled:'已取消', expired:'登录已过期', failed:'授权未完成' };
const listGuard = createModelDraftGuard();
const catalog = shallowRef<ModelOption[]>([]);
const catalogId = ref(''), loading = ref(false), catalogError = ref('');
const opened = ref<Field|null>(null), query = ref(''), cursor = ref(0), above = ref(false);
const base = computed(() => {
  const address = endpoint.value.trim();
  // A previously saved custom root is an exact binding, including its path.
  if (apiConfig.value && address === apiConfig.value.endpoint) return address;
  return apiAddress(address);
});
const reuse = computed(() => !!apiConfig.value?.keyConfigured && base.value === apiConfig.value.endpoint);
const source = computed<MethodMap['model.list']|null>(() => {
  if (mode.value === 'chatgpt') {
    if (loginAttempt.value?.status === 'complete') return { attemptId: loginAttempt.value.attemptId };
    return planConfig.value && !loginWaiting.value ? {modelFingerprint:planConfig.value.fingerprint} : null;
  }
  if (!base.value) return null;
  if (apiKey.value.trim()) return {endpoint:base.value,apiKey:apiKey.value.trim()};
  return reuse.value ? {endpoint:base.value,modelFingerprint:apiConfig.value!.fingerprint} : null;
});
const usingSavedApi = computed(() => mode.value === 'api' && reuse.value && !apiKey.value.trim()
  && protocol.value === apiConfig.value?.protocol);
const showModels = computed(() => mode.value === 'api' ? catalog.value.length > 0 : !!source.value);
const allowSave = computed(() => {
  if (!client.nativeAvailable || savingModel.value || loading.value || !source.value || !apiModel.value.trim() || loginBlocked.value || loginWaiting.value) return false;
  if (catalogError.value || (mode.value === 'chatgpt' && !catalogId.value)) return false;
  if (!catalog.value.length) return false;
  return [apiModel.value, ...Object.values(selectedModels.value)].every(id => catalog.value.some(m => m.id === id));
});
const options = computed(() => {
  const text = query.value.trim().toLowerCase();
  const found = catalog.value.filter(m => (m.name+' '+m.id).toLowerCase().includes(text));
  return opened.value !== 'name' && !text ? [{id:'',name:'沿用默认模型'}, ...found] : found;
});
function selected(field: Field) { return field === 'name' ? apiModel.value : routes.value[field] ?? ''; }
function display(field: Field) {
  const id = selected(field);
  return catalog.value.find(m => m.id === id)?.name ?? id;
}
function setModel(field: Field, id: string) {
  if (field === 'name') apiModel.value=id;
  else if (id) routes.value[field]=id;
  else delete routes.value[field];
}
function choose(field: Field, id: string) { setModel(field,id); opened.value=null; query.value=''; }
function expand(field: Field, event: Event) {
  if (opened.value === field || !source.value || !showModels.value) return;
  opened.value=field; query.value=''; cursor.value=0;
  const box=(event.target as HTMLInputElement).getBoundingClientRect();
  above.value=box.bottom+230>window.innerHeight && box.top>240;
  if (mode.value === 'chatgpt' && !catalog.value.length && !loading.value) void refreshModels();
}
function typeModel(field: Field, event: Event) {
  const value=(event.target as HTMLInputElement).value;
  expand(field,event); query.value=value; cursor.value=0;
}
function navigate(field: Field, event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === 'Escape') { opened.value=null; return; }
  if (!['ArrowDown','ArrowUp','Enter'].includes(event.key)) return;
  event.preventDefault();
  if (opened.value !== field) { expand(field,event); return; }
  const items=options.value;
  if (loading.value || !items.length) return;
  if (event.key === 'Enter') { const option=items[cursor.value]; if(option) choose(field,option.id); return; }
  cursor.value=(cursor.value+(event.key==='ArrowDown'?1:-1)+items.length)%items.length;
  document.getElementById('model-option-'+cursor.value)?.scrollIntoView({block:'nearest'});
}
function resetCatalog() {
  listGuard.invalidate();
  catalog.value=[]; catalogId.value=''; loading.value=false; catalogError.value=''; opened.value=null;
}
async function refreshModels() {
  const params = source.value;
  if (!params || !client.nativeAvailable || loading.value || savingModel.value) return;
  const plan = mode.value === 'chatgpt';
  if (usingSavedApi.value) client.rememberApiCatalog(null);
  resetCatalog();
  const generation = listGuard.begin(), current = () => listGuard.accepts(generation);
  loading.value = true;
  try {
    const reply = await client.call('model.list', params, {
      isCurrent: current, onListError: message => { if (current()) catalogError.value = message; },
    });
    if (!current()) return;
    const data = decodeCatalog(reply, plan);
    if (!data || !data.models.length) {
      catalogError.value ||= data?.manual ? '服务未提供可用模型，请检查地址或权限。' : '未获取到模型，请重试。';
      return;
    }
    catalog.value = data.models; catalogId.value = data.catalogId; cursor.value = 0;
    if (usingSavedApi.value) client.rememberApiCatalog(data.models);
  } finally { if (current()) loading.value = false; }
}
// Background refreshes can update a tested catalog, never open an untested
// form or overwrite the selected IDs, key or an in-progress test.
watch(() => client.apiCatalog, value => {
  if (value?.tested && usingSavedApi.value && !loading.value && showModels.value) {
    catalog.value = value.models; cursor.value = 0;
  }
});
watch(endpoint,(value,previous) => {
  resetCatalog();
  if (previous.trim() && apiAddress(previous)!==apiAddress(value)) {
    apiKey.value=''; apiModel.value=''; routes.value={};
  }
  if (value.trim().endsWith('/chat/completions')) protocol.value='openai-chat-completions';
  if (value.trim().endsWith('/responses')) protocol.value='openai-responses';
}, {flush:'sync'});
watch([apiKey,protocol],resetCatalog,{flush:'sync'});
watch(() => loginAttempt.value?.status,status => {
  if(status==='complete' && mode.value==='chatgpt') void refreshModels();
});
function loadDraft(next:ModelMode) {
  guard.invalidate(); resetCatalog(); void login.reset();
  mode.value=next; apiKey.value=''; dialog.value=null; testConsent.value=false;
  const original=next===modelMode(saved.value)?saved.value:null;
  endpoint.value=next==='api'?apiConfig.value?.endpoint??'':'';
  protocol.value=apiConfig.value?.protocol==='openai-chat-completions'?'openai-chat-completions':'openai-responses';
  apiModel.value=original?.model??''; routes.value={...original?.models};
  if (usingSavedApi.value && client.apiCatalog?.tested) catalog.value=client.apiCatalog.models;
}
function selectMode(next: ModelMode) { if(mode.value!==next) loadDraft(next); }
watch([() => modelDraftIdentity(saved.value),() => apiModelDraftIdentity(apiConfig.value),() => saved.value?.fingerprint,() => client.snapshot?.connection.accountAlias],
  ()=>loadDraft(modelMode(saved.value)),{immediate:true});
onBeforeUnmount(()=>{credentialClosed=true;resetCredentialCheck();void login.dispose();guard.close();apiKey.value='';resetCatalog();listGuard.close();});
async function startLogin(newAccount=false) {
  if(mode.value!=='chatgpt'||loginWaiting.value||loginPending.value||!client.nativeAvailable) return;
  const generation=guard.begin();
  resetCatalog();
  if(newAccount){apiModel.value='';routes.value={};}
  await login.start(newAccount?'new':'current');
  if(guard.accepts(generation)&&loginWaiting.value) await login.open();
}
async function saveApi() {
  if(!allowSave.value||client.busy) return;
  resetCredentialCheck();
  const tested = mode.value === 'api' ? { endpoint:base.value, protocol:protocol.value, models:catalog.value,
    model:apiModel.value.trim(), alias:client.snapshot?.connection.accountAlias } : null;
  const result=mode.value==='api'
    ? await client.call('model.save',{protocol:protocol.value, models:selectedModels.value, endpoint:base.value,model:apiModel.value.trim(),...(apiKey.value.trim()?{apiKey:apiKey.value.trim()}:{})})
    : await client.call('model.saveChatGPT',{catalogId:catalogId.value,models:selectedModels.value,model:apiModel.value});
  if (!result) return;
  apiKey.value='';
  if (tested && !credentialClosed && tested.alias === client.snapshot?.connection.accountAlias
      && tested.endpoint === apiConfig.value?.endpoint && tested.protocol === apiConfig.value.protocol
      && tested.model === apiConfig.value.model && usingSavedApi.value) {
    client.rememberApiCatalog(tested.models);
    catalog.value=tested.models;
  }
  client.notify('已保存，请核对策略。');await client.refresh();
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
    if (result) { guard.invalidate(); apiKey.value = ''; endpoint.value = ''; apiModel.value = ''; resetCatalog(); dialog.value = null; client.notify('已删除模型配置和本机凭据。'); await client.refresh(); }
  }
}
</script>

<template>
  <section class="vs-panel vs-models">
    <div class="vs-detail-head"><h2 class="vs-settings-title">模型连接</h2><span class="vs-chip" :class="{ neutral: !client.modelReady }">{{ modelStatusLabel(saved) }}</span></div>
    <div class="vs-detail-block">
      <div class="vs-tabs" aria-label="模型接入方式">
        <button v-for="item in modes" :key="item.key" class="vs-tab" :class="{ 'is-active': mode === item.key }" type="button"
          :aria-pressed="mode === item.key" :disabled="savingModel || loginStopping" @click="selectMode(item.key)">{{item.label}}</button>
      </div>
      <p v-if="saved?.protocol === 'codex-app-server' || saved?.protocol === 'codex-cli'" class="vs-inline-notice">旧接入已停用，请重新配置。</p>
      <p v-else-if="saved" class="vs-field-help vs-break-anywhere">当前使用 {{saved.protocol==='chatgpt' ? 'ChatGPT' : 'API Key'}} · {{saved.model}}</p>
      <form autocomplete="off" @submit.prevent="saveApi">
        <template v-if="mode === 'api'">
          <div class="vs-api-row">
            <div class="vs-field"><label class="vs-label" for="model-endpoint">服务地址</label>
              <input id="model-endpoint" v-model="endpoint" class="vs-input" type="url" placeholder="https://api.example.com/v1" required spellcheck="false" :disabled="savingModel" @keydown.enter.prevent></div>
            <div class="vs-field"><label class="vs-label" for="model-protocol">接口</label>
              <select id="model-protocol" v-model="protocol" class="vs-input" :disabled="savingModel"><option value="openai-responses">Responses</option><option value="openai-chat-completions">Chat Completions</option></select></div>
          </div>
          <div class="vs-field">
            <label class="vs-label" for="model-key">API Key</label>
            <div class="vs-api-test">
              <input id="model-key" v-model="apiKey" class="vs-input" type="password" :placeholder="reuse ? '留空沿用已保存的密钥' : '输入 API Key'" autocomplete="new-password" autocapitalize="off" spellcheck="false" :disabled="savingModel" @keydown.enter.prevent>
              <button type="button" class="vs-button" :class="{'vs-primary': !showModels}" :disabled="!source || loading || !client.nativeAvailable || savingModel" @click="refreshModels">{{ loading ? '测试中…' : showModels ? '重新测试' : '测试连接' }}</button>
            </div>
            <p v-if="catalogError" role="alert" class="vs-inline-notice">{{catalogError}}</p>
          </div>
        </template>
        <template v-else>
          <div class="vs-form-actions">
            <button v-if="!loginWaiting" type="button" class="vs-button" :disabled="!client.nativeAvailable || loginPending || loginStopping || loginBlocked || savingModel" @click="startLogin()">{{planConfig || loginAttempt?.status === 'complete' ?'重新登录':'登录 ChatGPT'}}</button>
            <button v-if="planConfig && !loginWaiting" type="button" class="vs-text-action" :disabled="loginPending || loginStopping || savingModel" @click="startLogin(true)">更换账号</button>
            <template v-if="loginWaiting">
              <button type="button" class="vs-button" :disabled="loginPending || !loginAttempt?.canOpen" @click="login.open()">重新打开浏览器</button>
              <button type="button" class="vs-text-action" :disabled="loginStopping" @click="login.cancel()">取消登录</button>
            </template>
            <span v-if="loginAttempt" role="status">{{ loginAttempt.reason || loginLabels[loginAttempt.status] }}</span>
          </div>
          <p v-if="loginError" class="vs-inline-notice">{{loginError}}</p>
          <p v-else-if="loginWaiting && loginAttempt" class="vs-field-help">请在浏览器完成授权，{{ dateLabel(loginAttempt.expiresAtMs) }} 到期。</p>
          <p v-else-if="!planConfig && !loginAttempt" class="vs-field-help">在浏览器授权 Vesivo 使用 ChatGPT 套餐。</p>
        </template>
        <template v-if="showModels">
          <div class="vs-model-bar">
            <span role="status">{{ mode === 'api' ? '测试通过 · ' + catalog.length + ' 个模型' : loading ? '正在获取模型…' : catalogError || (catalog.length ? '可用模型 · '+catalog.length : '可用模型') }}</span>
            <button v-if="mode === 'chatgpt'" class="vs-text-action" type="button" :disabled="!source || loading || !client.nativeAvailable || savingModel" @click="refreshModels"><Icon name="refresh" />刷新</button>
          </div>
          <div class="vs-two-columns vs-model-grid">
            <div v-for="field in fields" :key="field.key" class="vs-field">
              <label class="vs-label" :for="'model-'+field.key">{{field.label}}</label>
              <div class="vs-picker">
                <input :id="'model-'+field.key" class="vs-input" type="text" spellcheck="false" autocomplete="off"
                  role="combobox" :aria-expanded="opened===field.key" :aria-controls="opened===field.key ? 'model-list' : undefined"
                  :aria-activedescendant="opened===field.key && options[cursor] ? 'model-option-'+cursor : undefined" aria-autocomplete="list"
                  :value="opened===field.key ? query : display(field.key)" :disabled="!source || savingModel"
                  :placeholder="opened===field.key ? '搜索模型' : field.key!=='name' ? '沿用默认模型' : '选择模型'"
                  @focus="expand(field.key,$event)" @click="expand(field.key,$event)" @input="typeModel(field.key,$event)" @keydown="navigate(field.key,$event)" @blur="opened=null">
                <Icon name="chevron" />
                <div v-if="opened===field.key" id="model-list" class="vs-model-options" role="listbox" :aria-label="field.label" :class="{above}" @mousedown.prevent>
                  <div v-if="loading || !options.length" class="vs-model-empty">{{loading?'获取中…':'没有匹配的模型'}}</div>
                  <template v-else>
                    <button v-for="(option,index) in options" :id="'model-option-'+index" :key="option.id" type="button" role="option" tabindex="-1"
                      :aria-selected="selected(field.key)===option.id" :class="{active:index===cursor}" @mouseenter="cursor=index" @click="choose(field.key,option.id)">
                      <span>{{option.name}}</span><small v-if="option.id && option.name!==option.id">{{option.id}}</small>
                    </button>
                  </template>
                </div>
              </div>
            </div>
          </div>
          <p v-if="catalog.length && !loading && apiModel && !allowSave && !savingModel" class="vs-field-help">所选模型不在当前列表中，请重新选择。</p>
          <div class="vs-form-actions">
            <button class="vs-button vs-primary" type="submit" :disabled="client.busy || !allowSave">{{mode==='api'?'保存 API 配置':'保存模型'}}</button>
          </div>
          <p class="vs-field-help">保存不调用模型。处理时会发送必要内容，可能消耗额度。</p>
        </template>
      </form>
      <details v-if="saved" class="vs-model-tools">
        <summary>管理已保存的连接</summary>
        <div class="vs-form-actions">
          <button v-if="mode==='api' && apiConfig" type="button" class="vs-button" :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping" @click="checkCredential">检查本机密钥</button>
          <button v-if="credentialPending" type="button" class="vs-button" :disabled="credentialStopRequested || credentialStopping" @click="stopCredentialCheck()">停止等待</button>
          <button type="button" class="vs-button" :disabled="client.busy || !client.modelReady || loginWaiting || loginPending || loginBlocked" @click="openDialog('test')">发送测试文本</button>
          <button type="button" class="vs-button vs-ghost" :disabled="client.busy" @click="openDialog('delete')">删除模型配置</button>
        </div>
        <p v-if="credentialAvailable" class="vs-field-help">密钥检查不读取输入框草稿，不请求模型。</p>
        <p v-if="credentialMessage || credentialPending" class="vs-inline-notice" role="status">{{ credentialMessage || (credentialStopRequested ? '已请求停止等待。系统可能仍在读取，后续结果将忽略。' : '正在读取本机密钥…') }}</p>
      </details>
    </div>
  </section>
  <Modal :open="dialog !== null" :title="dialog === 'test' ? '测试已保存的连接' : '删除模型配置'" :description="dialog === 'test' ? testDescription : '删除模型配置和本机模型凭据，保留任务与账本。'" @update:open="closeDialog">
    <template v-if="dialog === 'test'"><div class="vs-document-preview"><Icon name="plug" /><span><strong>{{ client.modelLabel }}</strong><small class="vs-break-anywhere">{{ saved?.protocol === 'codex-app-server' ? '' : saved?.endpoint }}</small></span></div><label class="vs-consent vs-gap-top"><input v-model="testConsent" type="checkbox"><span>{{ saved?.protocol === 'chatgpt' ? '同意测试一次，可能消耗套餐额度。' : '同意测试一次，并承担可能产生的 API 费用。' }}</span></label></template>
    <div class="vs-form-actions"><button class="vs-button" :class="dialog === 'test' ? 'vs-primary' : 'vs-danger'" type="button" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送测试' : '删除全部模型配置' }}</button><button class="vs-button" type="button" @click="closeDialog(false)">取消</button></div>
  </Modal>
</template>
