<script setup lang="ts">
import { computed, ref } from 'vue';
import { useClientStore } from '../stores/client';
import { decisionPrompt, progressLabel, replyDirections, type ConversationItem } from '../conversations';
import ApprovalCard from './ApprovalCard.vue';
import Icon from './Icon.vue';

const props = defineProps<{item: ConversationItem; recipient: string}>();
const client = useClientStore();
const approval = computed(() => props.item.approval);
const task = computed(() => props.item.task);
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === props.item.chatId && !p.revoked));
const decision = computed(() => !approval.value && task.value);
const choices = computed(() => replyDirections(task.value));
const running = computed(() => client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const submitting = ref(false);
const processing = computed(() => task.value && progressLabel(task.value) ? decisionPrompt(task.value) : '');
const canRedraft = computed(()=>!!task.value && (!!policy.value?.draftOnly || task.value.businessKey.startsWith('focus-reply:'))
  && (task.value.status==='waiting_owner' || task.value.pauseSource==='reply_declined'));
const canClose = computed(()=>task.value?.businessKey.startsWith('inbox:') || task.value?.businessKey.startsWith('focus-reply:'));
const tracking = ref(false), title = ref('');
defineExpose({tracking});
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
  <div v-else-if="submitting || processing" class="done drafting" role="status">
    <Icon name="spark"/>{{submitting ? '正在提交起草请求，尚未发送。' : processing}}
  </div>
  <ApprovalCard v-else-if="approval" :key="item.key" :approval="approval" inline :recipient="recipient"
    v-model:edit="client.replyEdits[item.key]" :redraft="canRedraft" :can-close="canClose"
    @redraft="act('redraft')" @dismiss="act('dismiss')" @takeover="act('takeover')" @track="beginTracking"/>
  <article v-else-if="decision" class="draft askbox">
    <div class="editor-title">
      <strong><Icon name="decision"/>待你决定</strong>
      <span class="spacer"></span>
      <button v-if="canClose && decision.status!=='unknown'" class="plain" :disabled="client.busy || !client.feishuReady" @click="beginTracking"><Icon name="addTask"/>转为任务</button>
    </div>
    <p class="question">{{decisionPrompt(decision)}}</p>
    <button v-if="decision.status==='unknown'" class="btn" :disabled="client.busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:decision.taskId,action:'resume'})">核对已有结果</button>
    <template v-else>
      <button v-if="policy?.takenOver" class="btn" :disabled="client.busy || !running" @click="client.call('agent.takeover',{chatId:item.chatId,takenOver:false})">恢复代理回复</button>
      <div v-if="choices.length" class="directions" role="group" aria-label="建议方向">
        <span>建议方向</span>
        <button v-for="choice in choices" :key="choice" type="button" class="choice" :aria-pressed="client.decisionNotes[item.key]===choice" @click="client.decisionNotes[item.key]=choice">{{ choice }}</button>
      </div>
      <textarea v-model="client.decisionNotes[item.key]" aria-label="补充信息" :placeholder="choices.length?'选择上方建议后可以修改，也可以直接写回复要点':'补充你的决定或回复要点'" rows="2" maxlength="320"/>
      <div class="draft-actions">
        <button class="plain" :disabled="client.busy" @click="act('takeover')"><Icon name="hand"/>我来处理</button>
        <button class="plain" :disabled="client.busy" @click="act('dismiss')"><Icon name="check"/>无需处理</button>
        <span class="spacer"></span>
        <button v-if="canRedraft && !client.decisionNotes[item.key]?.trim() && !decision.question" class="primary" :disabled="client.busy || !running || policy?.takenOver" @click="act('redraft')"><Icon name="refresh"/>重新起草</button>
        <button v-else class="primary" :disabled="client.busy || !running || policy?.takenOver || !client.decisionNotes[item.key]?.trim()" @click="act('answer')"><Icon name="spark"/>生成草稿</button>
      </div>
    </template>
  </article>
</template>
