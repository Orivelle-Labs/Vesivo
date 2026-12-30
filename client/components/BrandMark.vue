<script setup lang="ts">
import { useBrandMotion, type BrandMotionOptions } from '../composables/useBrandMotion';

const props = defineProps<BrandMotionOptions>();
const mark = useBrandMotion(props);
</script>

<template>
  <div ref="mark" class="vs-brand-mark" aria-hidden="true">
    <img class="vs-brand-symbol" src="../assets/vesivo-mark.svg" alt="" draggable="false" />
    <svg viewBox="0 0 320 320" fill="#0b4a80"><path /></svg>
  </div>
</template>

<style scoped>
.vs-brand-mark {position:relative;display:flex;flex:none}
img,svg {width:100%;height:100%;pointer-events:none}
img {object-fit:contain}
svg {display:none;position:absolute;inset:0}
[data-motion] img {opacity:0}
[data-motion] svg {display:block}
</style>
