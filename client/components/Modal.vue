<script setup lang="ts">
import { DialogRoot, DialogContent, DialogDescription, DialogOverlay, DialogTitle, DialogClose } from 'reka-ui';
import Icon from './Icon.vue';
import { macDragRegion } from '../platform';
defineProps<{ open: boolean; title: string; description?: string; wide?: boolean; manager?: boolean; surface?: boolean }>();
defineEmits<{ 'update:open': [value: boolean] }>();
</script>
<template>
  <DialogRoot :open="open" @update:open="$emit('update:open', $event)">
    <DialogOverlay class="vs-overlay vs-reka-overlay" :class="{ 'vx-overlay':surface }" />
    <DialogContent @escape-key-down="e=>{if((e.target as HTMLElement)?.closest?.('.vs-choice-popup'))e.preventDefault()}" class="vs-dialog vs-reka-dialog" :class="{ 'vs-dialog-wide': wide, 'vs-manager': manager, 'vx vx-modal':surface }">
      <DialogClose v-if="!surface" class="vs-dialog-close" aria-label="关闭"><Icon name="x" /></DialogClose>
      <slot name="beforeTitle" />
      <DialogTitle as="h2" class="vs-modal-title" :class="{'sr-only':surface}" :data-tauri-drag-region="surface ? undefined : macDragRegion">{{ title }}</DialogTitle>
      <DialogDescription v-if="description" class="vs-modal-description">{{ description }}</DialogDescription>
      <slot />
    </DialogContent>
  </DialogRoot>
</template>
