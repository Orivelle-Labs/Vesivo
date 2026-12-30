<script setup lang="ts">
import type { Chat } from '../../shared/ipc';
import { contactSummary } from '../communication';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';

const props=defineProps<{chat:Chat;disabled:boolean}>();
const client=useClientStore();
function edit() {
  if (!props.disabled && client.canEditCommunication(props.chat))
    client.conversationPanel={kind:'directory',chatId:props.chat.chatId,section:'communication'};
}
</script>

<template>
  <div v-if="client.canEditCommunication(chat)" class="delegate-communication">
    <Icon name="messageText"/><span>{{contactSummary(chat)}}</span>
    <button class="textbtn" type="button" :disabled="disabled" @click="edit">沟通偏好<Icon name="right"/></button>
  </div>
</template>
