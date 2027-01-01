<script setup lang="ts">
import Icon from './Icon.vue';

defineProps<{handledChatId?:string; name?:string; chosen:boolean; busy:boolean}>();
const emit=defineEmits<{open:[]; close:[]}>();
</script>

<template>
  <div v-if="handledChatId" class="vc-swipe" :data-swipe-key="handledChatId">
    <button type="button" class="row" data-swipe-handle aria-keyshortcuts="ArrowLeft"
      :class="{chosen}" :aria-pressed="chosen" @click="emit('open')"><slot/></button>
    <button type="button" data-swipe-action :aria-label="name?'关闭会话「'+name+'」':'关闭此会话'"
      title="从已处理列表移除，保留消息和处理记录" :disabled="busy" @click="emit('close')">
      <Icon name="x"/><span>关闭</span><span class="release">松开关闭</span>
    </button>
  </div>
  <button v-else type="button" class="row" :class="{chosen}" :aria-pressed="chosen" @click="emit('open')"><slot/></button>
</template>
