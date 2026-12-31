<script setup lang="ts">
import CloudSources from './CloudSources.vue';
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import type { ReplyEdit } from '../conversations';
import type { AgentApproval } from '../../shared/agent';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import MessageText from './MessageText.vue';
import { useClientStore } from '../stores/client';
import { approvalFields, dateLabel, legacyReplyFooter, replyBody, toolLabels } from '../agent';
import { replyGrantIssue } from '../external-state';
const props = defineProps<{ approval: AgentApproval; inline?: boolean; inCard?: boolean; taskView?: boolean; edit?: ReplyEdit; recipient?: string; topicName?:string; messageCount?:number; redraft?: boolean; canClose?:boolean; assisted?:boolean }>();
const emit = defineEmits<{ 'update:edit': [edit: ReplyEdit]; redraft: []; dismiss: []; takeover: []; track: [] }>();
const client = useClientStore();
const busy = computed(() => client.busyFor('chat', props.approval));
const open = ref(false), reviewed = ref(false), now = ref(Date.now());
const editing = ref(false), declining = ref(false), buffer = ref('');
const isReply = computed(() => props.approval.toolName === 'messages_reply');
const threadId = computed(() => isReply.value && typeof props.approval.arguments.threadId==='string' ? props.approval.arguments.threadId : '');
// Reactions may only be confirmed alongside their bound conversation turn.
const isReaction = computed(() => props.approval.toolName === 'messages_react');
function replyBodyError(text: string) {
  if (!text.trim()) return '请填写回复正文。';
  if (text.includes(legacyReplyFooter)) return '请移除正文中的代回复标识。';
  // String iteration counts Unicode code points.
  let count = 0;
  for (const _ of text) {
    if (++count > 4000) return '回复正文最多 4000 个字符。';
  }
  return '';
}
const original = computed(() => replyBody(props.approval.arguments.text));
const body = ref(props.edit?.body ?? original.value), learn = ref(props.edit?.learn ?? true);
// The edit buffer belongs to this login and approval. Keep the alternate
// version and unfinished directions together when the user switches chats.
const revising = ref(props.edit?.instruction !== undefined), submitting = ref(false), instruction = ref(props.edit?.instruction ?? '');
const redo = ref<ReplyEdit['redo']>(props.edit?.redo);
// The new card can mount before the explicit recheck returns its bound edit.
watch(() => props.edit, (edit, previous) => {
  if (props.inline && edit && !previous && !revising.value && body.value === original.value) {
    body.value = edit.body;
    learn.value = edit.learn;
    redo.value = edit.redo;
    instruction.value = edit.instruction ?? '';
    revising.value = edit.instruction !== undefined;
  }
}, {once:true});
const edited = computed(() => isReply.value && body.value !== original.value);
const bodyError = computed(() => isReply.value ? replyBodyError(body.value) : '');
const invalid = computed(() => !!bodyError.value);
const instructionEditor = ref<HTMLTextAreaElement>();
const rewriteButton = ref<HTMLButtonElement>();
const tooLong = computed(() => new TextEncoder().encode(instruction.value.trim()).length > 1000);
function show() {
  if (isReaction.value || busy.value || revising.value || submitting.value) return;
  if (!props.inline && !props.taskView) body.value = original.value;
  if (!props.inline && !props.taskView) learn.value = true;
  reviewed.value = false; open.value = true;
}
watch([body,learn,redo,revising,instruction], () => {
  reviewed.value = false;
  if (props.inline || props.taskView) emit('update:edit', {
    body:body.value, learn:learn.value,
    ...(redo.value ? {redo:redo.value} : {}),
    ...(revising.value ? {instruction:instruction.value} : {}),
  });
}, { flush: 'sync' });
const clock = setInterval(() => { now.value = Date.now(); }, 1000);
onBeforeUnmount(() => clearInterval(clock));
const chatName = (id: string) => client.snapshot?.chats.find(chat => chat.chatId === id)?.name || '未识别会话';
const fields = computed(() => approvalFields(props.approval, chatName, client.snapshot?.agent.policies.find(policy => policy.policyId === props.approval.policyId && policy.version === props.approval.policyVersion)?.documentSources));
const current = computed(() => client.snapshot?.agent.approvals.find(a => a.approvalId === props.approval.approvalId));
const canDecide = computed(() => current.value?.status === 'pending' && current.value.expiresAtMs > now.value && current.value.digest === props.approval.digest && current.value.policyVersion === props.approval.policyVersion);
const task = computed(() => client.snapshot?.agent.tasks.find(task => task.taskId === props.approval.taskId));
const source = computed(() => task.value?.source);
const imageCount = computed(() => isReply.value ? task.value?.imageSources?.length ?? 0 : 0);
watch([() => props.approval.approvalId, () => props.approval.digest, () => props.approval.policyVersion, () => props.approval.chatId], () => { open.value = false; reviewed.value = false; body.value = ''; });
watch(() => client.snapshot?.connection.accountAlias, () => { open.value = false; reviewed.value = false; });
const enabled = computed(() => client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const sendIssue = computed(() => enabled.value && isReply.value ? replyGrantIssue(client.snapshot) : null);
const canApprove = computed(() => enabled.value && !sendIssue.value);
const canRewrite = computed(() => !!props.redraft && props.inline && isReply.value && enabled.value
  && canDecide.value && !busy.value && !submitting.value && !invalid.value && !open.value);
const readyToRewrite = computed(() => canRewrite.value && revising.value && !!instruction.value.trim() && !tooLong.value);
function resetRewrite() {
  instruction.value = '';
  revising.value = false;
}
watch([() => props.approval.approvalId, () => props.approval.digest, () => props.approval.policyVersion,
  () => props.approval.chatId, () => client.snapshot?.connection.accountAlias, () => client.snapshot?.connection.sessionId], () => {
  resetRewrite();
  redo.value = undefined;
});
function startRewrite() {
  if (!canRewrite.value) return;
  reviewed.value = false;
  revising.value = true;
  nextTick(() => instructionEditor.value?.focus());
}
function cancelRewrite() {
  if (submitting.value) return;
  resetRewrite();
  nextTick(() => rewriteButton.value?.focus());
}
async function submitRewrite() {
  if (!readyToRewrite.value) return;
  const approvalId = props.approval.approvalId;
  submitting.value = true;
  try {
    const result = await client.call('approvals.decide', {
      approvalId, decision:'rewrite', replyText:body.value, instruction:instruction.value.trim(),
    });
    if (result && props.approval.approvalId === approvalId) resetRewrite();
  } finally {
    submitting.value = false;
  }
}
function rewriteKey(event:KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    cancelRewrite();
  } else if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    void submitRewrite();
  }
}
function restoreDraft() {
  if (!props.approval.previousDraft || !canDecide.value || busy.value || submitting.value) return;
  const target = redo.value ?? {body:replyBody(props.approval.previousDraft), learn:false};
  redo.value = redo.value ? undefined : {body:body.value,learn:learn.value};
  learn.value = target.learn;
  body.value = target.body;
}
const simple = computed(() => props.inline && isReply.value && !(props.approval.arguments.sourceDocumentIds as string[] | undefined)?.length && props.approval.reason === '请核对并确认这条回复。');
const recipientName = computed(()=>chatName(String(props.approval.arguments.chatId || props.approval.chatId))
  + (threadId.value ? ' · 话题 '+(props.topicName || threadId.value) : ''));
const bufferError = computed(() => replyBodyError(buffer.value));
function saveDraft() {
  if (bufferError.value || !canDecide.value || busy.value) return;
  body.value = buffer.value; editing.value = false;
}
function decline() { declining.value = true; }
defineExpose({simple,show,decline,enabled,canDecide,canApprove});
async function decide(decision: 'approve' | 'reject', direct = false) {
  if (isReaction.value || busy.value || revising.value || submitting.value) return;
  if (decision === 'approve' && !canApprove.value) return;
  if (direct && simple.value && !open.value) reviewed.value = true;
  if (!canDecide.value || (decision === 'approve' && (!reviewed.value || invalid.value))) return;
  const result = await client.call('approvals.decide', { approvalId: props.approval.approvalId, decision, ...(edited.value && decision === 'approve' ? {replyText: body.value, review:learn.value} : {}) });
  if (result) { declining.value = false; open.value = false; reviewed.value = false; client.notify(isReply.value ? (decision === 'approve' ? '已确认，正在核对结果。' : '本次不发送。') : decision === 'approve' ? '已批准本次操作，执行前会再核对。' : '已拒绝本次操作。'); await client.refresh(); }
}
</script>
<template>
  <p v-if="isReaction" class="vs-field-help">请在「会话」中核对表情回应。</p>
  <template v-else-if="taskView && isReply">
    <div class="quote-head">
      <h3>准备以你的身份发送</h3>
      <button type="button" class="textbtn" :disabled="!canDecide || busy" @click="buffer=body;editing=true"><Icon name="edit"/>编辑草稿</button>
    </div>
    <CloudSources :documents="task?.cloudDocuments"/>
    <div class="agent-draft"><b>发到 {{recipientName}}</b><p>{{body}}</p></div>
    <p v-if="canDecide && sendIssue && !open" class="vs-inline-notice" role="status">{{sendIssue}}</p>
    <Modal :open="editing" title="编辑草稿" :description="'收件会话为「'+recipientName+'」。保存后还需确认才能发送。'" @update:open="editing=$event">
      <form class="vt-form" @submit.prevent="saveDraft">
        <label class="vs-field">消息正文<textarea class="vs-input" rows="5" v-model="buffer" /></label>
        <p v-if="bufferError" role="alert">{{ bufferError }}</p>
        <div class="vs-form-actions">
          <button type="button" class="vs-button" @click="editing=false">取消</button>
          <button type="submit" class="vs-button vs-primary" :disabled="!!bufferError || !canDecide || busy">保存草稿</button>
        </div>
      </form>
    </Modal>
    <Modal :open="declining" title="不发送这条消息？" description="这次发送将停止，任务会暂停，原会话不受影响。" @update:open="declining=$event">
      <p class="vt-confirm">{{body}}</p>
      <p v-if="client.error" role="alert">{{client.error}}</p>
      <div class="vs-form-actions">
        <button type="button" class="vs-button" @click="declining=false">返回</button>
        <button type="button" class="vs-button vs-primary" :disabled="busy || !canDecide" @click="decide('reject')">确认不发送</button>
      </div>
    </Modal>
  </template>
  <article v-else-if="inline && isReply" class="draft" :class="{revising}">
    <div class="editor-title">
      <button class="review-link" aria-label="审阅回复" title="审阅回复" :disabled="revising" @click="show"><strong><Icon name="spark"/>回复草稿</strong></button>
      <small v-if="threadId || !inCard || imageCount" class="ellipsis" :title="threadId ? (topicName ? topicName+' · ' : '')+threadId : undefined">
        <template v-if="threadId">回复到话题「{{topicName || threadId}}」</template>
        <template v-else-if="!inCard">{{ recipient || chatName(approval.chatId) }}<template v-if="messageCount && messageCount>1"> · 合并回复 {{ messageCount }} 条消息</template></template>
        <template v-if="imageCount">{{inCard && !threadId?'':' · '}}起草参考 {{ imageCount }} 张图片</template>
      </small>
      <span class="spacer"></span>
      <button v-if="canClose && !revising" type="button" class="plain" :disabled="busy || !client.feishuReady || !canDecide" @click="emit('track')"><Icon name="addTask"/>转为任务</button>
      <button v-if="redraft && !revising" class="plain" :disabled="busy || !enabled || !canDecide" @click="emit('redraft')"><Icon name="refresh"/>重新起草</button>
    </div>
    <textarea v-if="simple" aria-label="回复草稿" rows="3" v-model="body" :disabled="!canDecide || busy"/>
    <p v-else class="vs-preserve-text vc-review">{{ body }}</p>
    <p v-if="assisted" class="assisted-hint">确认发送后，这件事仍会保留在「待处理」。</p>
    <p v-if="invalid" class="vs-field-help">{{ bodyError }}</p>
    <p v-if="canDecide && sendIssue && !open && !revising" class="vs-field-help" role="status">{{sendIssue}}</p>
    <div v-if="!revising && approval.previousDraft" class="revision-result" role="status">
      <span>{{redo ? '已恢复原稿' : '已按要求改写'}}</span>
      <button class="plain" type="button" :disabled="busy || !canDecide" @click="restoreDraft">{{redo ? '恢复改写稿' : '恢复原稿'}}</button>
    </div>
    <p v-else-if="!revising && approval.rewriteFailed" role="status" class="vs-field-help">改写未完成，已恢复原稿。你可以继续编辑或重试。</p>
    <label v-if="simple && edited && !revising" class="vs-consent"><input v-model="learn" type="checkbox">核验后复盘修改稿</label>
    <form v-if="revising" class="revision-form" aria-label="按要求改写" @submit.prevent="submitRewrite">
      <label>
        <span>修改要求</span>
        <textarea ref="instructionEditor" v-model="instruction" rows="2" aria-label="修改要求" autocomplete="off"
          placeholder="例如，补充我下周安排复测，或说明这句话指的是谁" :disabled="busy || submitting || !canDecide" @keydown.stop="rewriteKey"/>
      </label>
      <div class="draft-actions">
        <span v-if="tooLong" role="alert">修改要求最多 1000 字节</span>
        <span v-else role="status">{{submitting ? '正在提交改写要求…' : '仅改写草稿，发送前仍需确认'}}</span>
        <span class="spacer"></span>
        <button type="button" class="plain" :disabled="submitting" @click="cancelRewrite">取消</button>
        <button type="submit" class="primary" :disabled="!readyToRewrite"><Icon name="spark"/>生成改写</button>
      </div>
    </form>
    <div v-else class="draft-actions">
      <button v-if="canClose" class="plain" type="button" :title="assisted?'放弃草稿，保留在待处理':'本轮由你自行回复，不影响后续来信'" :disabled="busy || !canDecide" @click="emit('takeover')"><Icon name="hand"/>{{assisted?'由我处理':'这次我回复'}}</button>
      <button v-if="canClose" class="plain" type="button" title="结束本轮处理，不发消息" :disabled="busy || !canDecide" @click="emit('dismiss')">{{assisted?'无需处理':'无需回复'}}</button>
      <button v-if="!canClose" class="plain" type="button" :disabled="busy || !canDecide" @click="decide('reject')">放弃草稿</button>
      <span class="spacer"></span>
      <button v-if="redraft" ref="rewriteButton" class="plain rewrite-action" type="button" :disabled="!canRewrite" @click="startRewrite"><Icon name="edit"/>按要求改写</button>
      <button v-if="simple && !open" class="primary" type="button" :disabled="busy || !canApprove || invalid || !canDecide" @click="decide('approve',true)"><Icon name="plane"/>确认发送</button>
      <button v-else-if="!simple" class="primary" @click="show">核对详情</button>
    </div>
  </article>
  <article v-else class="vs-attention">
    <span class="vs-attention-icon"><Icon name="shield" /></span>
    <div class="vs-flex-copy">
      <h3>{{ isReply ? '待确认回复' : toolLabels[approval.toolName] || '待审批操作' }}</h3>
      <p>{{ chatName(approval.chatId) }} · 截止 {{ dateLabel(approval.expiresAtMs) }}</p>
      <button class="vs-button vs-primary" type="button" @click="show">{{ isReply ? '审阅回复' : '查看详情' }}<Icon name="chevron" /></button>
    </div>
  </article>
  <Modal v-if="!isReaction" :open="open" :title="isReply ? '确认发送' : '审阅本次操作'" wide @update:open="open = $event">
    <CloudSources v-if="isReply" :documents="task?.cloudDocuments"/>
    <dl class="vs-review-fields">
      <template v-for="field in fields" :key="field.label">
        <template v-if="field.label === '最终发送正文' && approval.incoming">
          <dt>{{messageCount && messageCount>1 ? '最后一条来信（共 '+messageCount+' 条）':'对方消息'}}</dt><dd class="vs-preserve-text"><MessageText :text="approval.incoming" preview/></dd>
          <template v-if="imageCount"><dt>起草参考</dt><dd>已向模型提供 {{ imageCount }} 张图片，仅发送下方文字。</dd></template>
        </template>
        <dt>{{ field.label }}</dt>
        <dd v-if="isReply && field.label === '最终发送正文'">
          <textarea v-model="body" aria-label="最终发送正文" class="vs-input" rows="5" :disabled="!canDecide || busy" />
          <p v-if="invalid" class="vs-field-help">{{ bodyError }}</p>
        </dd>
        <dd v-else :class="{ 'vs-preserve-text': field.multiline }"><template v-if="field.label==='目标话题' && topicName">{{topicName}} · </template>{{ field.value || '未提供' }}</dd>
      </template>
      <dt v-if="!isReply">任务来源</dt><dd v-if="!isReply">{{ source?.type === 'owner_gui' ? '本人创建或确认' : '会话消息，待本人确认承诺' }}</dd>
      <template v-if="!isReply || approval.reason !== '请核对并确认这条回复。'"><dt>操作原因</dt><dd>{{ approval.reason }}</dd></template><dt>批准期限</dt><dd>{{ dateLabel(approval.expiresAtMs) }}</dd>
    </dl>
    <div v-if="approval.toolName === 'calendar_create'" class="vs-inline-notice">参会人可能收到通知。日程创建后仍需对方接受邀请。</div>
    <p v-if="!canDecide" class="vs-inline-notice">审批已失效，请查看最新任务状态。</p>
    <p v-else-if="sendIssue && client.error !== sendIssue" class="vs-inline-notice" role="status">{{sendIssue}}</p>
    <label v-if="edited" class="vs-consent vs-gap-top"><input v-model="learn" type="checkbox" :disabled="!canDecide || busy"><span>核验后用模型复盘修改稿，仅限本会话。</span></label>
    <label class="vs-consent vs-gap-top"><input v-model="reviewed" type="checkbox" :disabled="!canDecide || busy || invalid"><span>{{ isReply ? '我已核对收件人、正文和引用。' : '我已核对目标、内容、来源和对外影响。' }}</span></label>
    <p v-if="client.error" role="alert" class="vs-inline-notice">{{ client.error }}</p>
    <div class="vs-form-actions">
      <button class="vs-button vs-primary" type="button" :disabled="!canDecide || !reviewed || invalid || busy || !canApprove" @click="decide('approve')">{{ isReply ? '确认发送' : '批准这一次' }}</button>
      <button class="vs-button" type="button" :title="isReply && canClose?'保留本轮来信，移除草稿':undefined" :disabled="!canDecide || busy" @click="decide('reject')">{{ isReply ? canClose?'仅放弃草稿':'不发送' : '拒绝这一次' }}</button>
      <button class="vs-button vs-ghost" type="button" @click="open = false">稍后决定</button>
    </div>
  </Modal>
</template>
