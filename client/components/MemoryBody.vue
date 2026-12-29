<script setup lang="ts">
import { computed } from 'vue';
import type { AgentMemory } from '../../shared/agent';

const props=defineProps<{memory:AgentMemory}>();
const title=computed(()=>{
  if (props.memory.category!=='knowledge'||!props.memory.knowledgeType) return;
  // Only split structured headings. Older four-line cases and manual
  // free-form notes keep their original labels and line breaks.
  const match=props.memory.text.match(/^(?:问题|排查|规则|流程|决策|事实)　([^\n]+)\n+(?!适用条件　)([\s\S]+)$/);
  return match && {subject:match[1],body:match[2]};
});
</script>

<template>
  <p class="vs-preserve-text"><template v-if="title"><span class="knowledge-subject">{{title.subject}}</span>{{title.body}}</template><template v-else>{{memory.text}}</template></p>
</template>
