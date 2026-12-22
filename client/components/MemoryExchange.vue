<script setup lang="ts">
import type { QuotedMessage } from '../composables/useMemorySource';
defineProps<{messages: QuotedMessage[]}>();
</script>
<template>
  <span class="memory-exchange">
    <template v-for="(message,i) in messages" :key="i">
      <b>{{message.sender}}</b>
      <span>{{message.text}}{{message.truncated?'…':''}}</span>
    </template>
  </span>
</template>
