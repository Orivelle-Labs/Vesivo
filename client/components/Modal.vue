<script setup lang="ts">
import { DialogRoot, DialogContent, DialogDescription, DialogOverlay, DialogTitle, DialogClose } from 'reka-ui';
import Icon from './Icon.vue';
defineProps<{ open: boolean; title: string; description?: string; wide?: boolean }>();
defineEmits<{ 'update:open': [value: boolean] }>();
</script>
<template>
  <DialogRoot :open="open" @update:open="$emit('update:open', $event)">
    <DialogOverlay class="vs-overlay vs-reka-overlay" />
    <DialogContent class="vs-dialog vs-reka-dialog" :class="{ 'vs-dialog-wide': wide }">
      <DialogClose class="vs-dialog-close" aria-label="关闭"><Icon name="x" /></DialogClose>
      <slot name="beforeTitle" />
      <DialogTitle as="h2" class="vs-modal-title">{{ title }}</DialogTitle>
      <DialogDescription v-if="description" class="vs-modal-description">{{ description }}</DialogDescription>
      <slot />
    </DialogContent>
  </DialogRoot>
</template>
