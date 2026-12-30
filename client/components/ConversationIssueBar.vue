<script setup lang="ts">
import { computed } from 'vue';
import type { Chat, MessageView } from '../../shared/ipc';
import { sender, timeLabel } from '../conversation-history';
import { issueThread, reviewLabel, threadName, turnSize, type ConversationItem } from '../conversations';
import ChoiceMenu from './ChoiceMenu.vue';
import Icon from './Icon.vue';
import MessageText from './MessageText.vue';

const props = defineProps<{
  items: ConversationItem[];
  current: ConversationItem;
  chat: Chat;
  history: MessageView[];
  busy: boolean;
}>();
const emit = defineEmits<{select:[key:string]}>();
const multiple = computed(()=>props.items.length>1);
const index = computed(()=>props.items.findIndex(item=>item.key===props.current.key));
const sources = computed(()=>new Map(props.history.map(m=>[m.messageId,m])));

function describe(item:ConversationItem) {
  const draft = item.approval ?? item.heldDraft;
  const id = String(draft?.arguments.parentMessageId ?? item.task?.source.messageIds.at(-1) ?? '');
  const message = sources.value.get(id);
  const activity = id && props.chat.activity?.messageId===id ? props.chat.activity : undefined;
  const author = message ? sender(message,props.chat)
    : props.chat.chatType==='p2p' ? props.chat.name : activity?.senderName;
  const time = timeLabel(message?.createTimeMs ?? activity?.atMs ?? item.time,true);
  const count = turnSize(item.task);
  const thread = issueThread(item) || message?.threadId;
  const topic = thread ? threadName(thread,message?.threadId===thread ? message.threadTitle : undefined) : '';
  return [topic,author,time,count>1 ? count+' 条消息' : ''].filter(Boolean).join(' · ');
}
const options = computed(()=>props.items.map(item=>({
  value:item.key,
  label:item.task?.incoming || item.summary,
  detail:[describe(item),reviewLabel(item)].filter(Boolean).join(' · '),
})));
function select(key?:string) {
  if (key && !props.busy && props.items.some(item=>item.key===key)) emit('select',key);
}
</script>

<template>
  <div class="issue-bar">
    <ChoiceMenu v-if="multiple" class="issue-picker" label="切换待处理事项"
      :model-value="current.key" :options="options" :disabled="busy"
      :popup="{minWidth:316,rowHeight:63,align:'start',preferAbove:true}" @update:model-value="select">
      <template #trigger>
        <Icon name="stack"/><span>待处理</span><span class="issue-number">{{index+1}}<i>/</i>{{items.length}}</span>
      </template>
      <template #option="{option,index:position}">
        <span class="issue-order">{{position+1}}</span>
        <span class="issue-copy">
          <span class="ellipsis"><MessageText :text="option.label" preview single-line/></span>
          <small class="ellipsis">{{option.detail}}</small>
        </span>
      </template>
    </ChoiceMenu>
    <span class="issue-source ellipsis" aria-live="polite">{{describe(current)}}</span>
    <div v-if="multiple" class="issue-steps">
      <button type="button" class="icon" aria-label="上一项" title="上一项" :disabled="busy || index<=0"
        @click="select(items[index-1]?.key)"><Icon name="back"/></button>
      <button type="button" class="icon" aria-label="下一项" title="下一项" :disabled="busy || index<0 || index>=items.length-1"
        @click="select(items[index+1]?.key)"><Icon name="right"/></button>
    </div>
  </div>
</template>
