<script setup lang="ts">
import { macDragRegion } from '../platform';
import Icon from './Icon.vue';

// Surface modals already have an accessible DialogTitle. This is the visible
// heading and macOS drag region. Each parent owns dismissal and busy state.
defineProps<{ title:string; disabled?:boolean; closeLabel?:string }>();
defineEmits<{ close:[] }>();
</script>

<template>
  <header class="dlg-title" :data-tauri-drag-region="macDragRegion">
    <h2 aria-hidden="true">{{ title }}</h2>
    <slot />
    <button type="button" class="cross" :aria-label="closeLabel ?? '关闭'" :disabled="disabled" @click="$emit('close')"><Icon name="x"/></button>
  </header>
</template>
