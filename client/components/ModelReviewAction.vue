<script setup lang="ts">
import { useRouter } from 'vue-router';
import { useClientStore } from '../stores/client';
import type { ConversationItem } from '../conversations';

const props=defineProps<{item:ConversationItem}>();
const client=useClientStore();
const router=useRouter();
function open() {
  const item=props.item, target=item.review?.recovery?.target;
  if (!target || !client.queue.all.includes(item) || client.reviewBusy(item)) return;
  if (target==='overview' || target==='settings') return router.push('/'+target);
  client.error=null;
  if (target==='connection') client.connectionOpen=true;
  else client.conversationPanel={kind:target,chatId:item.chatId};
}
</script>
<template>
  <button type="button" class="primary" :disabled="client.reviewBusy(item)" @click="open">{{item.review?.recovery?.label}}</button>
</template>
