<script setup lang="ts">
import { sourceDate, type QuotedMessage } from '../composables/useMemorySource';
defineProps<{messages: QuotedMessage[]; expanded?:boolean}>();
</script>
<template>
  <ol v-if="expanded" class="memory-evidence">
    <li v-for="(message,i) in messages" :key="i">
      <div>
        <b>{{message.sender}}</b>
        <span v-if="message.role">{{message.role}}</span>
        <span v-if="message.kind==='image' && message.role!=='图片'">图片</span>
        <span v-if="message.kind==='task' && !message.role">任务记录</span>
        <time v-if="message.createTimeMs">{{sourceDate(message.createTimeMs)}}</time>
      </div>
      <p>{{message.text}}<small v-if="message.truncated">…（原文已截短）</small></p>
      <small v-if="message.kind==='image' && message.imageCount">原消息含 {{message.imageCount}} 张图片，请回飞书核对</small>
    </li>
  </ol>
  <span v-else class="memory-exchange">
    <template v-for="(message,i) in messages" :key="i">
      <b>{{message.sender}}</b>
      <span>{{message.text}}{{message.truncated?'…':''}}</span>
    </template>
  </span>
</template>
