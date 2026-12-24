<script setup lang="ts">
import { savedModelName } from '../model-state';
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, reactive, ref, watch } from 'vue';
import type { ReplySettings } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import Modal from './Modal.vue';

const client = useClientStore();
const mode = client.conversationPanel?.kind;
const settings = reactive<ReplySettings>({ ...client.replies });
const askOnBroadcast = computed(() => settings.scope!=='direct' && settings.delivery==='auto' && client.snapshot?.agent.broadcastNeedsDecision);
const grant = client.globalRead;
const model = client.snapshot?.model;
const bind = mode === 'drafts';
const extraction = client.snapshot?.agent.taskExtraction;
const wasExtracting = !!extraction && extraction.modelFingerprint === model?.fingerprint && extraction.grantId === grant?.grantId;
const extractTasks = ref(wasExtracting);
const canExtract = computed(() => {
  const policy = client.snapshot?.agent.defaultPolicy;
  return !!(model && client.modelReady && grant?.automatic && grant.decision === 'allowed' &&
    policy?.enabled && policy.draftOnly && policy.modelConsent && policy.readGrantId === grant.grantId &&
    policy.modelFingerprint === model.fingerprint && client.globalRead?.grantId === grant.grantId &&
    client.snapshot?.model?.fingerprint === model.fingerprint);
});
const legacy = grant && !grant.automatic;
const action = computed(() => bind ? grant ? '开启自主代理' : '开启收信和起草' : '开启收信');
const description = computed(() => {
  if (legacy) return '当前按需读取。请先在飞书账号中撤销原读取许可。';
  const collect = grant ? '' : '持续收集未排除的私聊和普通群新消息。';
  if (!bind) return collect;
  return collect + '将相关文字、图片和必要上下文交给 ' + savedModelName(model,model?.models?.reply) +
    ' 起草。' + (settings.delivery === 'auto' ? '新消息将按回复范围自动发送。' : '发送前逐条确认。');
});
client.error = null;
function close() { client.conversationPanel = null; }
watch([() => client.globalRead?.grantId, () => client.snapshot?.model?.fingerprint], () => {
  close();
});
async function save() {
  if (client.busy || !client.feishuReady) return;
  const changed = extractTasks.value !== wasExtracting;
  if (changed && extractTasks.value && (!canExtract.value || !grant || !model)) return;
  const result = await client.call('agent.replies', {
    ...settings,
    ...(changed ? {taskExtraction: extractTasks.value && grant && model
      ? {grantId: grant.grantId, modelFingerprint: model.fingerprint, confirm: true as const}
      : false as const} : {}),
  });
  if (result) { close(); client.notify('自主代理设置已保存。'); }
}
async function start() {
  if (legacy || client.busy || !client.feishuReady || (bind && (!model || !client.canRunAgent))) return;
  const result = grant && bind && model
    ? await client.call('agent.drafts', { confirm:true, grantId:grant.grantId, modelFingerprint:model.fingerprint })
    : await client.call('reading.inbox', { confirm:true, drafts:bind, modelFingerprint:bind && model ? model.fingerprint : null });
  if (result) {
    close();
    client.notify(bind ? '自主代理已开启。' : '已开启持续收信。');
  }
}
</script>
<template>
  <Modal v-if="mode==='agent'" :open="true" title="自主代理" @update:open="close">
    <form class="vo-agent" @submit.prevent="save">
      <div class="vo-preference"><label for="reply-scope">回复范围</label>
        <ChoiceMenu id="reply-scope" v-model="settings.scope" label="回复范围" icon="messages" :options="[{value:'both',label:'私聊和群内 @我'},{value:'direct',label:'仅私聊'},{value:'mentioned',label:'仅群内 @我'}]"/>
      </div>
      <div class="vo-preference"><label for="reply-delivery">发送方式</label>
        <ChoiceMenu id="reply-delivery" v-model="settings.delivery" label="发送方式" icon="send" :options="[{value:'review',label:'逐条确认'},{value:'auto',label:'自动发送'}]"/>
      </div>
      <p v-if="askOnBroadcast" class="vs-field-help">群里直接 @你时自动回复。@所有人的消息会留在「待处理」，由你决定是否交给青雀。</p>
      <p v-else-if="settings.scope!=='direct'" class="vs-field-help">群内 @我 包括 @所有人。仅提到昵称不会触发回复。</p>
      <p v-if="settings.delivery==='auto' && !askOnBroadcast" class="vs-field-help">自动回复范围内的新消息，包括图片。已有草稿仍需确认。</p>
      <label class="vs-consent vs-gap-top">
        <input v-model="extractTasks" type="checkbox" :disabled="!canExtract && !wasExtracting">
        <span>从我的发言中识别待办</span>
      </label>
      <p v-if="canExtract || wasExtracting" class="vs-field-help">在持续收信的会话中，青雀会将你的新发言、同一会话的相关消息和待办标题交给「{{ savedModelName(model, model?.models?.task) }}」判断。只创建本机待办，接管后仍可识别。</p>
      <p v-else class="vs-field-help">开启持续收信并授权自主代理后可用。</p>
      <p v-if="extractTasks && client.snapshot?.agent.taskExtraction?.warning" class="vs-inline-notice" role="status">{{ client.snapshot.agent.taskExtraction.warning }}</p>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
      <div class="vs-form-actions">
        <button class="vs-button" type="button" @click="close">取消</button>
        <button class="vs-button vs-primary" type="submit" :disabled="client.busy || !client.feishuReady">{{settings.delivery==='auto' && client.replies.delivery!=='auto' ? '保存并启用自动发送' : '保存'}}</button>
      </div>
    </form>
  </Modal>
  <Modal v-else :open="true" :title="bind ? '开启自主代理' : '自动收信'" :description="description" @update:open="close">
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
    <div class="vs-form-actions">
      <button v-if="legacy" class="vs-button" @click="close(); client.connectionOpen=true">飞书账号</button>
      <button v-else class="vs-button vs-primary" :disabled="client.busy || !client.feishuReady || (bind && !client.canRunAgent)" @click="start">{{ action }}</button>
    </div>
  </Modal>
</template>
