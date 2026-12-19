<script setup lang="ts">
import { iconNodes } from '../icons';
defineProps<{ name: string }>();
</script>
<template><svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><component :is="node[0]" v-for="(node, i) in iconNodes[name] ?? iconNodes.info" :key="i" v-bind="node[1]" /></svg></template>
