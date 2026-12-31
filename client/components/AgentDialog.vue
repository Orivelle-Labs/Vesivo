<script setup lang="ts">
import { savedModelName } from '../model-state';
import { needsGlobalModelReview } from '../conversations';
import { replyGrantIssue } from '../external-state';
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, reactive, watch } from 'vue';
import type { ReplySettings } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import Modal from './Modal.vue';
import Toggle from './Toggle.vue';

const client = useClientStore();
const busy = computed(() => client.busyFor('controls'));
const mode = client.conversationPanel?.kind;
const settings = reactive<ReplySettings>({ ...client.replies });
const askOnBroadcast = computed(() => settings.scope!=='direct' && settings.delivery==='auto' && client.snapshot?.agent.broadcastNeedsDecision);
const needsPermissions = computed(() => settings.cloudDocuments && !client.snapshot?.agent.replySettings.cloudDocuments
  && !client.snapshot?.connection.scopeGranted?.some(scope => ['docx:document:readonly', 'docx:document'].includes(scope)));
const grant = client.globalRead;
const model = client.snapshot?.model;
const renew = mode === 'review-model';
const bind = mode === 'drafts' || renew;
const reviewChat = client.conversationPanel?.chatId;
const reviewContext = computed(() => {
  const s=client.snapshot;
  if (!renew || !s?.agent.enabled || s.runtime.paused || s.runtime.sleeping
      || !needsGlobalModelReview(s,client.now) || !grant?.automatic || grant.grantId!==s.agent.defaultPolicy?.readGrantId) return '';
  const p=reviewChat && s.agent.policies.find(p=>p.chatId===reviewChat);
  if (reviewChat && (!p || !p.inherited || p.revoked || p.readBlocked || !p.enabled
      || p.templateId!==s.agent.defaultPolicy.policyId || p.templateVersion!==s.agent.defaultPolicy.version)) return '';
  return JSON.stringify([s.connection.sessionId,s.model?.fingerprint,s.agent.defaultPolicy.policyId,
    s.agent.defaultPolicy.version,client.globalRead?.grantId,client.globalRead?.revision,s.agent.replySettings,
    s.agent.broadcastNeedsDecision,p && p.version]);
});
const openedContext=reviewContext.value;
const stale=computed(()=>renew && (!openedContext || reviewContext.value!==openedContext));
const legacy = grant && !grant.automatic;
const autoReplyIssue = computed(() => settings.delivery === 'auto' && client.feishuReady ? replyGrantIssue(client.snapshot) : null);
// Editing cloud reading alone must remain possible even if a previous grant expired.
const autoChangeBlocked = computed(() => !!autoReplyIssue.value
  && (settings.delivery !== client.replies.delivery || settings.scope !== client.replies.scope));
const needsReactionGrant = computed(() => settings.delivery === 'auto' && client.missingFeishuPermissions?.reactions);
const reactionHint = '在飞书账号补充表情回应权限后，才能自动发送。';
const reactionConsent = '表情回应始终等你确认。';
const extractionNotice = '青雀会从你的新发言中识别本机待办和你参与的群聊事项，并核对相关回复和进展。分析计入任务模型用量。';
const action = computed(() => renew ? '确认并继续' : bind ? grant ? '开启自主代理' : '开启收信和起草' : '开启收信');
const description = computed(() => {
  if (legacy) return '当前按需读取。请先在飞书账号中撤销原读取许可。';
  if (renew) return '仅更新跟随全局策略的会话。单独设置的会话不受影响。';
  const collect = grant ? '' : '持续收集未排除的私聊、普通群和话题群新消息。';
  if (!bind) return collect;
  return collect + '将消息、图片和你的表情回应等必要上下文交给 ' + savedModelName(model,model?.models?.reply) +
    ' 判断是否需要你决定或补充事实。起草后会再调用模型核对回复。' + (settings.delivery === 'auto'
      ? (autoReplyIssue.value || (needsReactionGrant.value ? reactionHint : '文字回复将按范围自动发送。')) + reactionConsent
      : '文字回复和表情回应都需逐条确认。') + extractionNotice;
});
client.error = null;
function close() { client.conversationPanel = null; }
watch([() => client.globalRead?.grantId, () => client.snapshot?.model?.fingerprint], () => {
  close();
});
async function save() {
  if (busy.value || !client.feishuReady || autoChangeBlocked.value) return;
  const configure = needsPermissions.value;
  const changed = !!settings.cloudDocuments !== !!client.snapshot?.agent.replySettings.cloudDocuments;
  const result = await client.call('agent.replies', {
    scope: settings.scope, delivery: settings.delivery,
    ...(changed ? { cloudDocuments: !!settings.cloudDocuments } : {}),
  });
  if (result) {
    close();
    client.notify('自主代理设置已保存。');
    if (configure) client.openDocumentPermissions();
  }
}
async function start() {
  if (stale.value || legacy || busy.value || !client.feishuReady || (bind && (!model || !client.canRunAgent))) return;
  const result = grant && bind && model
    ? await client.call('agent.drafts', { confirm:true, grantId:grant.grantId, modelFingerprint:model.fingerprint })
    : await client.call('reading.inbox', { confirm:true, drafts:bind, modelFingerprint:bind && model ? model.fingerprint : null });
  if (result) {
    close();
    client.notify(renew ? '已确认全局模型授权。' : bind ? '自主代理已开启。' : '已开启持续收信。');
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
      <p v-if="settings.delivery==='auto'" class="vs-field-help">
        <template v-if="autoReplyIssue || needsReactionGrant || askOnBroadcast">{{autoReplyIssue}}{{needsReactionGrant ? reactionHint : ''}}{{reactionConsent}}</template>
        <template v-else>自动回复范围内的新消息，包括图片。已有草稿和表情回应仍需确认。</template>
        需要你表态或补充事实时会先问你。你回答后，草稿仍需你确认。
      </p>
      <p class="vs-field-help">委托的首条消息和新增联系对象都要由你确认。{{ settings.delivery==='auto' ? '已确认范围内的常规追问可自动发送。待审草稿仍需确认。' : '后续追问也将逐条确认。' }}</p>
      <div class="vo-cloud-option vx">
        <label for="cloud-documents">自动阅读云文档</label>
        <Toggle id="cloud-documents" label="自动阅读云文档" aria-describedby="cloud-help"
          :model-value="!!settings.cloudDocuments" @update:model-value="settings.cloudDocuments=$event"
          :disabled="busy || (!model?.fingerprint && !settings.cloudDocuments)"/>
      </div>
      <p id="cloud-help" class="vs-field-help">
        <template v-if="!model?.fingerprint">请先连接模型。</template>
        <template v-else>
          开启后，青雀会从符合条件的新消息中识别飞书云文档链接，按权限读取内容并进行分析。<template v-if="settings.cloudDocuments && settings.delivery==='auto'">涉及这些文档的回复仍需你确认。</template>
        </template>
      </p>
      <p v-if="client.snapshot?.agent.taskExtraction?.warning" class="vs-inline-notice" role="status">{{ client.snapshot.agent.taskExtraction.warning }}</p>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
      <div class="vs-form-actions">
        <button class="vs-button" type="button" @click="close">取消</button>
        <button class="vs-button vs-primary" type="submit" :disabled="busy || !client.feishuReady || autoChangeBlocked">{{settings.delivery==='auto' && client.replies.delivery!=='auto' ? '保存并启用自动发送' : needsPermissions ? '保存并选择权限' : '保存'}}</button>
      </div>
    </form>
  </Modal>
  <Modal v-else :open="true" :title="renew ? '确认全局模型授权' : bind ? '开启自主代理' : '自动收信'" :description="description" @update:open="close">
    <p v-if="stale" class="vs-inline-notice" role="alert">当前授权或会话设置已变化，请关闭后重新核对。</p>
    <template v-else-if="renew">
      <p class="vs-break-anywhere"><strong>{{client.modelLabel}}</strong>
        <span v-if="model?.protocol==='openai-responses'" class="vs-field-help"> · {{model.endpoint}}</span>
      </p>
      <p class="vs-field-help">允许将必要的消息、图片、表情回应和相关记忆交给上述模型，用于判断、起草和复核回复。{{extractionNotice}}</p>
      <p class="vs-field-help"><strong>之前因模型授权暂停的来信会重新处理，发送前仍需你确认。</strong>
        {{settings.delivery==='auto' ? (autoReplyIssue || (needsReactionGrant ? reactionHint : '后续新来信按原范围自动发送文字回复。')) + reactionConsent : '后续回复和表情回应仍需逐条确认。'}}
      </p>
    </template>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
    <div class="vs-form-actions">
      <button v-if="renew" type="button" class="vs-button" :disabled="busy" @click="close">取消</button>
      <button v-if="legacy" class="vs-button" @click="close(); client.connectionOpen=true">飞书账号</button>
      <button v-else class="vs-button vs-primary" :disabled="stale || busy || !client.feishuReady || (bind && !client.canRunAgent)" @click="start">{{ action }}</button>
    </div>
  </Modal>
</template>
