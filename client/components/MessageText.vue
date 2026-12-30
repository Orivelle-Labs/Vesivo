<script setup lang="ts">
import { computed } from 'vue';
import { messageRuns } from '../message-text';
import TopicMark from './TopicMark.vue';

const props = defineProps<{text:string; preview?:boolean; singleLine?:boolean; mentionedMe?:boolean; mentionsAll?:boolean; query?:string}>();
const runs = computed(() => messageRuns(props.text,props.preview,props.singleLine));
</script>

<template>
  <b v-if="mentionsAll && !text.includes('@所有人')" class="at">@所有人 </b><b
    v-else-if="mentionedMe && !mentionsAll && !text.includes('@我')" class="at">@我 </b><component
    v-for="(run, index) in runs" :key="index" :is="run.bold ? 'strong' : 'span'"
    class="message-run" :class="{at:run.mention,italic:run.italic,underline:run.underline,strike:run.strike}"
  ><TopicMark v-if="query" :text="run.text" :query="query"/><template v-else>{{run.text}}</template></component>
</template>

<style scoped>
strong.message-run {font-weight:700}
.message-run.italic {font-style:italic}
.message-run.underline {text-decoration:underline}
.message-run.strike {text-decoration:line-through}
.message-run.underline.strike {text-decoration:underline line-through}
</style>
