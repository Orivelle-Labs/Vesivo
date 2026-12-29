<script setup lang="ts">
import { computed } from 'vue';
const props = defineProps<{ text:string; query?:string }>();
// Search is literal. Render text nodes even when a match contains markup.
const parts = computed(()=>{
  const query = props.query?.trim();
  if (!query) return [props.text];
  const escaped = query.replace(/[.*+?^${}()|[\]\\]/g,'\\$&');
  return props.text.split(new RegExp('('+escaped+')','giu'));
});
</script>
<template><template v-for="(part,i) in parts" :key="i"><mark v-if="i%2">{{part}}</mark><template v-else>{{part}}</template></template></template>
