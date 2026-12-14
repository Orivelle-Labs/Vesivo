<script setup lang="ts">
import Icon from './Icon.vue';
defineProps<{ icon?: string; title: string; detail?: string; compact?: boolean }>();
</script>
<template><div class="vs-empty-state" :class="{ compact }"><span class="vs-empty-icon"><Icon :name="icon ?? 'waypoints'" /></span><strong>{{ title }}</strong><p v-if="detail">{{ detail }}</p><slot /></div></template>
