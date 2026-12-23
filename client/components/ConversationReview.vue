<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import { useClientStore } from '../stores/client';
import { replyDirections, type ConversationItem } from '../conversations';
import ApprovalCard from './ApprovalCard.vue';
import Icon from './Icon.vue';

const props = defineProps<{item: ConversationItem; recipient: string}>();
const client = useClientStore();
const approval = computed(() => props.item.approval);
const task = computed(() => props.item.task);
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === props.item.chatId && !p.revoked));
const review = computed(() => props.item.review);
const question = computed(() => review.value?.kind === 'question');
const choices = computed(() => question.value ? replyDirections(task.value) : []);
const running = computed(() => client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const submitting = ref(false);
const draftingAllowed = computed(() => {
  const p = policy.value, chat = client.snapshot?.chats.find(c => c.chatId === props.item.chatId);
  return !!(p?.enabled && !p.readBlocked && !p.takenOver && p.actions.includes('reply')
    && chat?.selected && !chat.paused && !chat.takenOver && client.inReplyScope(chat.chatType));
});
const canDraft = computed(()=>draftingAllowed.value && !!task.value && (!!policy.value?.draftOnly || task.value.businessKey.startsWith('focus-reply:'))
  && (task.value.status==='waiting_owner' || task.value.pauseSource==='reply_declined'));
const canClose = computed(()=>task.value?.businessKey.startsWith('inbox:') || task.value?.businessKey.startsWith('focus-reply:'));
const tracking = ref(false), title = ref('');
const noteEditor = ref<HTMLTextAreaElement>();
const draftCard = ref<InstanceType<typeof ApprovalCard>>();
const addingNote = ref(!!client.decisionNotes[props.item.key]);
const editing = computed(() => draftingAllowed.value && (question.value || addingNote.value));
const editorHint = computed(() => tracking.value ? '编辑任务名' : noteEditor.value ? '补充要点'
  : draftCard.value?.simple ? '编辑草稿' : '');
defineExpose({editorHint});
function toggleNote() {
  if (editing.value) {
    delete client.decisionNotes[props.item.key];
    addingNote.value = false;
  } else {
    addingNote.value = true;
    nextTick(() => noteEditor.value?.focus());
  }
}
const titleTooLong = computed(() => new TextEncoder().encode(title.value.trim()).length > 240);
function beginTracking() {
  if (!canClose.value || !task.value || client.busy || !client.feishuReady) return;
  const incoming = task.value.incoming || approval.value?.incoming || '';
  title.value = Array.from(incoming.replace(/\s+/g,' ').trim()).slice(0,56).join('');
  tracking.value = true;
}
async function act(action:'answer'|'dismiss'|'redraft'|'takeover'|'track') {
  const t = task.value, key = props.item.key;
  if (!t || client.busy) return;
  const note = action === 'answer' ? client.decisionNotes[key]?.trim() : action === 'track' ? title.value.trim() : '';
  if (action === 'answer' && !note || action === 'track' && (!note || titleTooLong.value || !client.feishuReady)) return;
  submitting.value = action === 'answer' || action === 'redraft';
  const result = await client.call('tasks.inbox',{action,taskId:t.taskId,version:t.informationVersion??0,note});
  submitting.value = false;
  if (result) {
    delete client.decisionNotes[key];
    if (action === 'track') client.notify('已转为任务，未发送回复。');
  }
}
</script>
<template>
  <p v-if="!running" class="idle-note">{{client.snapshot?.runtime.paused?'全部活动已暂停':!client.snapshot?.agent.enabled?'处理已暂停':'请核对模型与授权'}}</p>
  <form v-if="tracking" class="draft" aria-label="转为任务" @submit.prevent="act('track')">
    <div class="editor-title"><strong><Icon name="addTask"/>转为任务</strong></div>
    <p class="vs-field-help">留在本机跟进，结束这条待处理，不发送回复。如果已有待办，将保留原任务。</p>
    <input v-model="title" class="vs-input task-title" aria-label="任务名称" placeholder="任务名称" maxlength="120" autocomplete="off" />
    <p v-if="titleTooLong" class="vs-field-help">任务名称最多 240 字节。</p>
    <div class="draft-actions">
      <button class="plain" type="button" :disabled="client.busy" @click="tracking=false">取消</button>
      <span class="spacer"></span>
      <button class="primary" type="submit" :disabled="client.busy || !client.feishuReady || !title.trim() || titleTooLong">确认转为任务</button>
    </div>
  </form>
  <div v-else-if="submitting || review?.kind==='progress'" class="done drafting" role="status">
    <Icon name="spark"/>{{submitting ? '正在提交起草请求，尚未发送。' : review?.prompt}}
  </div>
  <ApprovalCard v-else-if="approval" ref="draftCard" :key="item.key" :approval="approval" inline :recipient="recipient"
    v-model:edit="client.replyEdits[item.key]" :redraft="canDraft" :can-close="canClose"
    @redraft="act('redraft')" @dismiss="act('dismiss')" @takeover="act('takeover')" @track="beginTracking"/>
  <article v-else-if="review && task" class="draft" :class="{askbox:question || review.kind==='unknown', 'review-status':!question}">
    <div class="editor-title">
      <strong v-if="question"><Icon name="decision"/>需要你补充</strong>
      <strong v-else><Icon :name="review.kind==='owner'?'hand':'info'"/>{{review.prompt}}</strong>
      <span class="spacer"></span>
      <button v-if="canClose && review.kind!=='unknown'" class="plain" :disabled="client.busy || !client.feishuReady" @click="beginTracking"><Icon name="addTask"/>转为任务</button>
    </div>
    <p v-if="question" class="question">{{review.prompt}}</p>
    <button v-if="review.kind==='unknown'" class="btn" :disabled="client.busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:task.taskId,action:'resume'})">核对已有结果</button>
    <template v-else>
      <div v-if="editing && choices.length" class="directions" role="group" aria-label="建议方向">
        <span>建议方向</span>
        <button v-for="choice in choices" :key="choice" type="button" class="choice" :aria-pressed="client.decisionNotes[item.key]===choice" @click="client.decisionNotes[item.key]=choice">{{ choice }}</button>
      </div>
      <textarea v-if="editing" ref="noteEditor" v-model="client.decisionNotes[item.key]" aria-label="补充信息"
        :placeholder="question?'写下你的回答，青雀会据此起草回复':'写下希望回复的要点'" rows="2" maxlength="320"/>
      <div class="draft-actions">
        <button class="plain" title="结束这条待处理，由你自行回复" :disabled="client.busy" @click="act('takeover')"><Icon name="hand"/>我来处理</button>
        <button class="plain" :disabled="client.busy" @click="act('dismiss')"><Icon name="check"/>无需处理</button>
        <span class="spacer"></span>
        <button v-if="review.kind==='owner'" class="btn" title="恢复整个会话的代理回复，这条消息仍可单独处理" :disabled="client.busy || !client.canRunAgent" @click="client.call('agent.takeover',{chatId:item.chatId,takenOver:false})"><Icon name="play"/>恢复代理回复</button>
        <template v-else-if="draftingAllowed">
          <button v-if="!question" class="plain" :disabled="client.busy" :aria-expanded="editing" @click="toggleNote"><Icon :name="editing?'x':'edit'"/>{{editing?'取消补充':'补充要点'}}</button>
          <button v-if="editing" class="primary" :disabled="client.busy || !running || !client.decisionNotes[item.key]?.trim()" @click="act('answer')"><Icon name="spark"/>生成草稿</button>
          <button v-else-if="canDraft" class="primary" :disabled="client.busy || !running" @click="act('redraft')"><Icon :name="review.kind==='redraft'?'refresh':'spark'"/>{{review.kind==='redraft'?'重新起草':'起草回复'}}</button>
        </template>
      </div>
    </template>
  </article>
</template>
