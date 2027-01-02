<script setup lang="ts">
import Icon from './Icon.vue';

defineProps<{ index:number; count:number; busy:boolean; subject?:string }>();
defineEmits<{ select:[index:number] }>();
</script>

<template>
  <div>
    <button type="button" :aria-label="'上一条' + (subject ?? '')" :disabled="busy || index===0" @click="$emit('select', index-1)"><Icon name="back"/></button>
    {{index+1}} / {{count}}
    <button type="button" :aria-label="'下一条' + (subject ?? '')" :disabled="busy || index===count-1" @click="$emit('select', index+1)"><Icon name="right"/></button>
  </div>
</template>
