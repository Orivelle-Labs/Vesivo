<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ModelRoutes, ApiCredentialCheckReason, ApiCredentialCheckResult, ApiCredentialCancelResult, MethodMap } from '../../shared/ipc';
import { DropdownMenuRoot, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem } from 'reka-ui';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import { createModelLoginFlow } from '../model-login';
import { apiAddress, apiModelDraftIdentity, createModelDraftGuard, decodeCatalog, modelName, savedModelName, modelDraftIdentity, modelMode, modelStatusLabel, type ModelMode, type ModelOption } from '../model-state';

const client = useClientStore();
const saved = computed(() => client.snapshot?.model ?? null);
const apiConfig = computed(() => saved.value && (saved.value.protocol === 'openai-responses' || saved.value.protocol === 'openai-chat-completions') ? saved.value : null);
const planConfig = computed(() => saved.value?.protocol === 'chatgpt' ? saved.value : null);
const mode = ref<ModelMode>(modelMode(saved.value));
const editing = ref(false);
const saveError = ref('');
const connectionTitle = computed(() => saved.value ? '编辑连接' : '连接模型');
const legacy = computed(() => saved.value?.protocol === 'codex-app-server' || saved.value?.protocol === 'codex-cli');
const protocols = [
  { value: 'openai-responses', label: 'Responses' }, { value: 'openai-chat-completions', label: 'Chat Completions' },
] as const;
const protocolLabel = (value: string) => protocols.find(p => p.value === value)?.label;
const addressLabel = (address: string) => address.replace(/^https:\/\//, '');
const modes = [{key:'api',label:'API Key'},{key:'chatgpt',label:'ChatGPT'}] as const;
const protocol = ref<'openai-responses'|'openai-chat-completions'>('openai-responses');
const fields = [
  {key:'name',label:'默认模型',icon:'model'}, {key:'reply',label:'回复起草',icon:'reply'},
  {key:'task',label:'任务处理',icon:'tasks'}, {key:'review',label:'回复复盘',icon:'repeat'},
  {key:'learning',label:'定期学习',icon:'openbook'},
] as const;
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
const showModels = computed(() => catalog.value.length > 0 && (mode.value === 'api' || !!catalogId.value));
const needsSelection = computed(() => showModels.value && [apiModel.value, ...Object.values(selectedModels.value)]
  .some(id => !!id && !catalog.value.some(m => m.id === id)));
const allowSave = computed(() => {
  if (!client.nativeAvailable || savingModel.value || loading.value || !source.value || !apiModel.value.trim() || loginBlocked.value || loginWaiting.value) return false;
  return showModels.value && !catalogError.value && !needsSelection.value;
});
const lastOptions = shallowRef<{value:string;label:string}[]>([]);
const options = computed(() => {
  const names = new Map<string,number>();
  return catalog.value.map(({id,name})=>{
    const cached = source.value && 'modelFingerprint' in source.value ? saved.value?.displayNames?.[id] : undefined;
    const label = modelName(id, name === id ? cached : name);
    const count = (names.get(label) ?? 0) + 1;
    names.set(label,count);
    return {value:id,label:count>1 ? label+'（'+count+'）' : label};
  });
});
const overrideOptions = computed(()=>[{value:'',label:'沿用默认模型'},...options.value]);
const savedModel = (field: Field) => field === 'name' ? saved.value?.model ?? '' : saved.value?.models?.[field] ?? '';
const changed = computed(() => !editing.value && fields.some(field => selected(field.key) !== savedModel(field.key)));
function picker(field: typeof fields[number], home = false) {
  const behindDialog = home && editing.value;
  const value = behindDialog ? savedModel(field.key) : selected(field.key);
  return {
    id: (home ? 'saved-' : 'model-') + field.key, label: field.label, modelValue: value,
    displayLabel: behindDialog ? savedModelName(saved.value,value)
      : lastOptions.value.find(item=>item.value===value)?.label ?? savedModelName(saved.value,value),
    options: behindDialog || !catalog.value.length
      ? (field.key !== 'name' && !value ? [{value:'',label:'沿用默认模型'}] : [])
      : field.key === 'name' ? options.value : overrideOptions.value,
    disabled: behindDialog || !source.value || !client.nativeAvailable || savingModel.value,
    loading: !behindDialog && loading.value,
  };
}
function selected(field: Field) { return field === 'name' ? apiModel.value : routes.value[field] ?? ''; }
function setModel(field: Field, id: string) {
  if (field === 'name') apiModel.value=id;
  else if (id) routes.value[field]=id;
  else delete routes.value[field];
}
function openedModel() {
  // A cold start has saved IDs but no list. Only a user opening the picker
  // or pressing the explicit refresh control may request one here.
  if (!editing.value && !catalog.value.length && !loading.value) void refreshModels();
}
function resetCatalog() {
  listGuard.invalidate();
  lastOptions.value=[];
  catalog.value=[]; catalogId.value=''; loading.value=false; catalogError.value=''; saveError.value='';
}
async function refreshModels() {
  const params = source.value;
  if (!params || !client.nativeAvailable || loading.value || savingModel.value) return;
  const plan = mode.value === 'chatgpt';
  if (usingSavedApi.value && !editing.value) client.rememberApiCatalog(null);
  const previousOptions = options.value.length ? options.value : lastOptions.value;
  resetCatalog();
  lastOptions.value = previousOptions;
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
    catalog.value = data.models; catalogId.value = data.catalogId;
    if (usingSavedApi.value) client.rememberApiCatalog(data.models);
  } finally { if (current()) loading.value = false; }
}
// Background refreshes can update a tested catalog, never open an untested
// form or overwrite the selected IDs, key or an in-progress test.
watch(() => client.apiCatalog, value => {
  if (value && usingSavedApi.value && !loading.value && (!editing.value || (value.tested && showModels.value))) {
    catalog.value = value.models; catalogError.value='';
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
  if(status==='complete' && editing.value && mode.value==='chatgpt') void refreshModels();
});
function loadDraft(next:ModelMode) {
  guard.invalidate(); resetCatalog(); void login.reset();
  mode.value=next; apiKey.value=''; dialog.value=null; testConsent.value=false;
  const original=next==='api'?apiConfig.value:planConfig.value;
  endpoint.value=next==='api'?apiConfig.value?.endpoint??'':'';
  protocol.value=apiConfig.value?.protocol==='openai-chat-completions'?'openai-chat-completions':'openai-responses';
  apiModel.value=original?.model??''; routes.value={...original?.models};
  if (!editing.value && usingSavedApi.value && client.apiCatalog) catalog.value=client.apiCatalog.models;
}
// Keep unsaved home selections independent of the credentials being edited.
let homeDraft: { model:string; models:ModelRoutes; planList?: { models:ModelOption[]; id:string } } | null = null;
function editConnection() {
  if (savingModel.value || editing.value) return;
  homeDraft = { model:apiModel.value, models:{...routes.value} };
  if (planConfig.value && catalogId.value) homeDraft.planList = { models:catalog.value, id:catalogId.value };
  editing.value=true;
  loadDraft(modelMode(saved.value));
  apiModel.value=homeDraft.model; routes.value={...homeDraft.models};
}
function leaveEditor(restore=false) {
  editing.value=false;
  loadDraft(modelMode(saved.value));
  if (restore && homeDraft) {
    apiModel.value=homeDraft.model; routes.value=homeDraft.models;
    if (homeDraft.planList) {
      catalog.value=homeDraft.planList.models; catalogId.value=homeDraft.planList.id;
    }
  }
  homeDraft=null;
}
function cancelEditor() {
  if (!savingModel.value) leaveEditor(true);
}
function revertChoices() {
  apiModel.value = savedModel('name'); routes.value = {...saved.value?.models};
}
function selectMode(next: ModelMode) { if(mode.value!==next) loadDraft(next); }
watch([() => modelDraftIdentity(saved.value),() => apiModelDraftIdentity(apiConfig.value),() => saved.value?.fingerprint,() => client.snapshot?.connection.accountAlias],
  ()=>leaveEditor(),{immediate:true});
onBeforeUnmount(()=>{credentialClosed=true;resetCredentialCheck();void login.dispose();guard.close();apiKey.value='';resetCatalog();listGuard.close();});
async function startLogin(newAccount=false) {
  if(mode.value!=='chatgpt'||loginWaiting.value||loginPending.value||!client.nativeAvailable) return;
  const generation=guard.begin();
  resetCatalog();
  if(newAccount){apiModel.value='';routes.value={};}
  // Starting another login invalidates the previous native catalog proof.
  if (homeDraft) delete homeDraft.planList;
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
  if (credentialClosed) return;
  if (!result) {
    if (editing.value) saveError.value = client.error || '保存失败，请重试。';
    return;
  }
  leaveEditor();
  if (tested && tested.alias === client.snapshot?.connection.accountAlias
      && tested.endpoint === apiConfig.value?.endpoint && tested.protocol === apiConfig.value.protocol
      && tested.model === apiConfig.value.model && usingSavedApi.value) {
    client.rememberApiCatalog(tested.models);
    catalog.value=tested.models;
  }
  client.notify('模型已保存，请核对会话策略。');await client.refresh();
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
  <section class="card vs-models" aria-label="模型连接">
    <div class="hero" :class="{first:!client.modelReady}">
      <img class="layers" src="../assets/model-layers.svg" alt="" draggable="false">
      <div class="title">
        <div class="tline">
          <h2>模型连接</h2>
          <span v-if="client.modelReady" class="state"><i/>已配置</span>
          <small v-else-if="saved">{{ modelStatusLabel(saved) }}</small>
        </div>
        <p v-if="legacy">旧接入已停用，请重新配置。</p>
        <p v-else-if="apiConfig">API Key<i class="sep"/><span :title="apiConfig.endpoint">{{ addressLabel(apiConfig.endpoint) }}</span><i class="sep"/>{{ protocolLabel(apiConfig.protocol) }}</p>
        <p v-else-if="planConfig">ChatGPT<i class="sep"/>浏览器授权</p>
        <p v-else>使用 API Key 或 ChatGPT 连接模型。</p>
      </div>
      <div class="push"/>
      <div class="btns">
        <button class="btn" :class="{ primary: !saved }" :disabled="savingModel || !client.snapshot" @click="editConnection">
          <Icon :name="saved ? 'edit' : 'plus'"/>{{ connectionTitle }}
        </button>
        <DropdownMenuRoot v-if="saved" :modal="false">
          <DropdownMenuTrigger class="btn square" aria-label="更多操作" title="管理已保存的连接"><Icon name="moreh"/></DropdownMenuTrigger>
          <DropdownMenuContent class="model-tools" align="end" :side-offset="6">
            <DropdownMenuItem v-if="apiConfig" as-child :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping">
              <button :disabled="!credentialAvailable || client.busy || credentialPending || credentialStopping" @click="checkCredential"><Icon name="key"/>检查本机密钥</button>
            </DropdownMenuItem>
            <DropdownMenuItem as-child :disabled="client.busy || !client.modelReady || loginBlocked">
              <button :disabled="client.busy || !client.modelReady || loginBlocked" @click="openDialog('test')"><Icon name="send"/>发送测试文本</button>
            </DropdownMenuItem>
            <DropdownMenuItem as-child :disabled="client.busy">
              <button class="danger" :disabled="client.busy" @click="openDialog('delete')"><Icon name="trash"/>删除模型配置</button>
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuRoot>
      </div>
    </div>
    <div v-if="credentialMessage || credentialPending" class="diagnostic between" role="status">
      <div>{{ credentialMessage || (credentialStopRequested ? '已请求停止等待。系统可能仍在读取，后续结果将忽略。' : '正在读取本机密钥…') }}<small>仅检查已保存的密钥，不读取输入框草稿。</small></div>
      <button v-if="credentialPending" class="text" :disabled="credentialStopRequested || credentialStopping" @click="stopCredentialCheck()">停止等待</button>
      <button v-else class="cross" aria-label="关闭提示" @click="resetCredentialCheck"><Icon name="x"/></button>
    </div>
    <div v-if="client.modelReady" class="routing">
      <div class="firstrow">
        <div class="row">
          <label for="saved-name" class="name"><span class="role-icon c0"><Icon name="model"/></span>默认模型</label>
          <ChoiceMenu v-bind="picker(fields[0],true)" icon="model" search="搜索模型" @open="openedModel" @update:model-value="setModel('name',$event)"/>
        </div>
        <div class="catalog">
          <template v-if="!editing && catalog.length"><span>{{ catalog.length }} 个可用模型</span><i/></template>
          <button class="text" :disabled="editing || !source || !client.nativeAvailable || loading || savingModel" @click="refreshModels">
            <Icon name="refresh"/>{{ loading && !editing ? '获取中…' : planConfig ? '刷新列表' : '重新测试' }}
          </button>
        </div>
      </div>
      <div class="roles">
        <div v-for="(field,i) in fields.slice(1)" :key="field.key" class="row">
          <label class="name" :for="'saved-'+field.key"><span class="role-icon" :class="'c'+(i+1)"><Icon :name="field.icon"/></span>{{ field.label }}</label>
          <ChoiceMenu v-bind="picker(field,true)" :class="{inherit:!(editing?savedModel(field.key):selected(field.key))}"
            icon="model" search="搜索模型" @open="openedModel" @update:model-value="setModel(field.key,$event)"/>
        </div>
      </div>
      <p v-if="!editing && (catalogError || needsSelection)" role="alert" class="warning">{{ catalogError || '所选模型不在当前列表中，请重新选择。' }}</p>
    </div>
    <div v-if="client.modelReady && changed" class="changes between">
      <small><Icon name="info"/>{{ !catalog.length && !loading ? '请先刷新模型列表' : '保存不会调用模型' }}</small>
      <div class="btns">
        <button class="text" :disabled="savingModel" @click="revertChoices">取消</button>
        <button class="btn primary" :disabled="client.busy || !allowSave" @click="saveApi">保存修改</button>
      </div>
    </div>
  </section>

  <Modal surface :open="editing" :title="connectionTitle" @update:open="!$event && cancelEditor()">
    <form class="settings-dialog" autocomplete="off" @submit.prevent="saveApi">
      <header class="dlg-title">
        <h2 aria-hidden="true">{{ connectionTitle }}</h2>
        <button type="button" class="cross" aria-label="关闭" :disabled="savingModel" @click="cancelEditor"><Icon name="x"/></button>
      </header>
      <div class="inside">
        <div v-if="showModels" class="assign">
          <div class="summary">
            <b>{{ mode==='api' ? 'API Key' : 'ChatGPT' }}</b>
            <span>{{ mode==='api' ? addressLabel(base)+' · '+protocolLabel(protocol) : 'ChatGPT 账号已授权' }}</span>
          </div>
          <div class="between">
            <p class="ok" role="status"><Icon name="verified"/>{{ mode==='api' ? '测试通过' : '授权成功' }} · {{ catalog.length }} 个可用模型</p>
            <button type="button" class="text" :disabled="savingModel" @click="resetCatalog">修改连接</button>
          </div>
          <div class="formgrid">
            <div v-for="field in fields" :key="field.key" class="field">
              <label :for="'model-'+field.key">{{ field.label }}</label>
              <ChoiceMenu v-bind="picker(field)" :class="{inherit:!selected(field.key)}" icon="model" search="搜索模型"
                placeholder="选择模型" @update:model-value="setModel(field.key,$event)"/>
            </div>
          </div>
          <p v-if="needsSelection" class="warning">所选模型不在当前列表中，请重新选择。</p>
        </div>
        <template v-else>
          <div class="tabs" role="group" aria-label="连接方式">
            <button v-for="item in modes" :key="item.key" class="tab" type="button" :aria-pressed="mode===item.key"
              :disabled="savingModel || loginStopping" @click="selectMode(item.key)">
              <Icon :name="item.key==='api'?'key':'messages'"/>{{ item.label }}
            </button>
          </div>
          <div v-if="mode==='api'" class="inputs">
            <div class="field">
              <label for="model-endpoint">服务地址</label>
              <div class="input"><Icon name="globe"/>
                <input id="model-endpoint" v-model="endpoint" type="url" placeholder="https://api.example.com/v1"
                  required spellcheck="false" :disabled="savingModel" @keydown.enter.prevent>
              </div>
            </div>
            <div class="field">
              <label for="model-protocol">接口协议</label>
              <ChoiceMenu id="model-protocol" v-model="protocol" label="接口协议" icon="sliders" :disabled="savingModel" :options="protocols"/>
            </div>
            <div class="field">
              <label for="model-key">API Key</label>
              <div class="input"><Icon name="lock"/>
                <input id="model-key" v-model="apiKey" type="password" :placeholder="reuse ? '留空沿用已保存的密钥' : '输入 API Key'"
                  autocomplete="new-password" autocapitalize="off" spellcheck="false" :disabled="savingModel" @keydown.enter.prevent>
              </div>
            </div>
          </div>
          <div v-else class="auth">
            <div class="portal" aria-hidden="true">
              <div class="orbits"/>
              <span class="browser-window">
                <i class="strip"><i/><i/><i/></i><Icon :name="loginWaiting?'clock':'shieldcheck'"/>
                <b class="little"><Icon :name="loginWaiting?'clock':'external'"/></b>
              </span>
              <Icon class="twinkle" name="spark"/>
            </div>
            <h3 role="status">{{ loginAttempt ? loginLabels[loginAttempt.status] : planConfig?.ready ? '已连接 ChatGPT' : '连接 ChatGPT' }}</h3>
            <p v-if="loginWaiting && loginAttempt">请在浏览器完成授权，{{ dateLabel(loginAttempt.expiresAtMs) }} 到期。</p>
            <p v-else-if="loginAttempt?.reason">{{ loginAttempt.reason }}</p>
            <p v-else-if="loginAttempt?.status==='complete' || planConfig?.ready">使用已授权的 ChatGPT 账号。</p>
            <p v-else>在浏览器中授权 Vesivo 使用你的 ChatGPT 套餐。</p>
            <button v-if="!loginWaiting && (planConfig || loginAttempt?.status==='complete')" type="button" class="text"
              :disabled="loginPending || loginStopping || loginBlocked || savingModel || loading" @click="startLogin(true)">更换账号</button>
          </div>
        </template>
        <p v-if="catalogError || loginError || saveError" role="alert" class="warning">{{ catalogError || loginError || saveError }}</p>
      </div>
      <div class="actions">
        <small v-if="showModels">保存不会调用模型</small><div class="push"/>
        <button type="button" class="btn" :disabled="savingModel || loginStopping" @click="cancelEditor">{{ loginWaiting ? '取消登录' : '取消' }}</button>
        <button v-if="showModels" type="submit" class="btn primary" :disabled="client.busy || !allowSave">保存连接</button>
        <button v-else-if="mode==='api'" type="button" class="btn primary" :disabled="!source || loading || !client.nativeAvailable || savingModel" @click="refreshModels">{{ loading ? '测试中…' : '测试连接' }}</button>
        <button v-else-if="loginWaiting" type="button" class="btn primary" :disabled="loginPending || !loginAttempt?.canOpen" @click="login.open()">重新打开浏览器</button>
        <button v-else-if="loginAttempt?.status==='complete'" type="button" class="btn primary" :disabled="loading || !source || !client.nativeAvailable" @click="refreshModels">{{ loading ? '获取中…' : '获取模型' }}</button>
        <button v-else type="button" class="btn primary" :disabled="!client.nativeAvailable || loginPending || loginStopping || loginBlocked || savingModel" @click="startLogin()">{{ planConfig ? '重新登录' : '登录 ChatGPT' }}</button>
      </div>
    </form>
  </Modal>

  <Modal surface :open="dialog !== null" :title="dialog === 'test' ? '发送测试文本' : '删除模型配置'" @update:open="closeDialog">
    <div class="settings-dialog">
      <header class="dlg-title">
        <h2 aria-hidden="true">{{ dialog === 'test' ? '发送测试文本' : '删除模型配置' }}</h2>
        <button class="cross" aria-label="关闭" @click="closeDialog(false)"><Icon name="x"/></button>
      </header>
      <div class="inside">
        <p>{{ dialog === 'test' ? testDescription : '删除模型配置和本机模型凭据，保留任务与操作记录。' }}</p>
        <template v-if="dialog === 'test'">
          <div class="summary"><b>{{ savedModelName(saved) }}</b><span>{{ apiConfig?.endpoint ?? 'ChatGPT' }}</span></div>
          <label class="agree"><input v-model="testConsent" type="checkbox">{{ planConfig ? '同意测试一次，可能消耗套餐额度。' : '同意测试一次，并承担可能产生的 API 费用。' }}</label>
        </template>
      </div>
      <div class="actions">
        <button class="btn" @click="closeDialog(false)">取消</button>
        <button class="btn" :class="dialog === 'test' ? 'primary' : 'danger fill'" :disabled="client.busy || (dialog === 'test' && (!testConsent || !client.modelReady || testFingerprint !== saved?.fingerprint))" @click="confirmDialog">{{ dialog === 'test' ? '发送测试' : '删除配置' }}</button>
      </div>
    </div>
  </Modal>
</template>
