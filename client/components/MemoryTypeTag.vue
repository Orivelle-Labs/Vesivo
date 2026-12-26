<script setup lang="ts">
import type { MemoryCategory } from '../../shared/agent';
import { memoryTypes } from '../memory';
import Icon from './Icon.vue';
defineProps<{ type: MemoryCategory }>();
</script>

<template>
  <span class="memory-tag" :data-memory-type="type">
    <Icon :name="memoryTypes[type].icon"/>{{ memoryTypes[type].label }}
  </span>
</template>
