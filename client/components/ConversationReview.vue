<script setup lang="ts">
import { computed } from 'vue';
import { useClientStore } from '../stores/client';
import { decisionChoices, decisionPrompt, type ConversationItem } from '../conversations';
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
async function act(action:'answer'|'dismiss'|'redraft') {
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
    v-model:edit="client.replyEdits[item.key]" :redraft="!!task && (!!policy?.draftOnly || task.businessKey.startsWith('focus-reply:'))" @redraft="act('redraft')"/>
  <article v-else-if="decision" class="draft askbox">
    <div class="editor-title"><strong><Icon name="decision"/>待你决定</strong></div>
    <p class="question">{{decisionPrompt(decision)}}</p>
    <button v-if="decision.status==='unknown'" class="btn" :disabled="client.busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:decision.taskId,action:'resume'})">核对已有结果</button>
    <template v-else>
      <button v-for="choice in choices" :key="choice" class="choice" :aria-pressed="client.decisionNotes[item.key]===choice" @click="client.decisionNotes[item.key]=choice">{{ choice }}</button>
      <textarea v-model="client.decisionNotes[item.key]" aria-label="补充信息" placeholder="补充你的决定或回复要点" rows="2" maxlength="320"/>
      <div class="draft-actions">
        <button class="plain" :disabled="client.busy" @click="client.call('agent.takeover',{chatId:item.chatId,takenOver:true})"><Icon name="hand"/>我来处理</button>
        <button class="plain" :disabled="client.busy" @click="act('dismiss')"><Icon name="x"/>忽略</button>
        <span class="spacer"></span>
        <button class="primary" :disabled="client.busy || !running || !client.decisionNotes[item.key]?.trim()" @click="act('answer')"><Icon name="spark"/>生成草稿</button>
      </div>
    </template>
  </article>
</template>
