<script setup lang="ts">
import { computed } from 'vue';
import { useClientStore } from '../stores/client';
import { decisionChoices, decisionPrompt, imageProgress, type ConversationItem } from '../conversations';
import ApprovalCard from './ApprovalCard.vue';
import Icon from './Icon.vue';

const props = defineProps<{item: ConversationItem; recipient: string}>();
const emit = defineEmits<{handled:[]}>();
const client = useClientStore();
const approval = computed(() => props.item.approval);
const task = computed(() => props.item.task);
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === props.item.chatId && !p.revoked));
const decision = computed(() => !approval.value && task.value);
const choices = computed(() => decisionChoices(task.value?.incoming));
const running = computed(() => client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const processing = computed(()=>task.value?.status==='queued' || task.value?.status==='running');
const canRedraft = computed(()=>!!task.value && (!!policy.value?.draftOnly || task.value.businessKey.startsWith('focus-reply:'))
  && (task.value.status==='waiting_owner' || task.value.pauseSource==='reply_declined'));
const canClose = computed(()=>task.value?.businessKey.startsWith('inbox:') || task.value?.businessKey.startsWith('focus-reply:'));
async function act(action:'answer'|'dismiss'|'redraft'|'takeover') {
  const t = task.value, key = props.item.key;
  if (!t || client.busy) return;
  const note = action === 'answer' ? client.decisionNotes[key]?.trim() : '';
  if (action === 'answer' && !note) return;
  if (await client.call('tasks.inbox',{action,taskId:t.taskId,version:t.informationVersion??0,note})) {
    delete client.decisionNotes[key];
    emit('handled');
  }
}
</script>
<template>
  <p v-if="!running" class="idle-note">{{client.snapshot?.runtime.paused?'全部活动已暂停':!client.snapshot?.agent.enabled?'处理已暂停':'请核对模型与授权'}}</p>
  <ApprovalCard v-if="approval" :key="item.key" :approval="approval" inline :recipient="recipient"
    v-model:edit="client.replyEdits[item.key]" :redraft="canRedraft" :can-close="canClose"
    @redraft="act('redraft')" @dismiss="act('dismiss')" @takeover="act('takeover')"/>
  <div v-else-if="processing" class="done" role="status"><Icon name="spark"/>{{imageProgress(task) || '正在处理，来信会保留到处理完成。'}}</div>
  <article v-else-if="decision" class="draft askbox">
    <div class="editor-title"><strong><Icon name="decision"/>待你决定</strong></div>
    <p class="question">{{decisionPrompt(decision)}}</p>
    <button v-if="decision.status==='unknown'" class="btn" :disabled="client.busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:decision.taskId,action:'resume'})">核对已有结果</button>
    <template v-else>
      <button v-if="policy?.takenOver" class="btn" :disabled="client.busy || !running" @click="client.call('agent.takeover',{chatId:item.chatId,takenOver:false})">继续此会话</button>
      <button v-for="choice in choices" :key="choice" class="choice" :aria-pressed="client.decisionNotes[item.key]===choice" @click="client.decisionNotes[item.key]=choice">{{ choice }}</button>
      <textarea v-model="client.decisionNotes[item.key]" aria-label="补充信息" placeholder="补充你的决定或回复要点" rows="2" maxlength="320"/>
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
