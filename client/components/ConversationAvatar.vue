<script setup lang="ts">
import { computed } from 'vue';
const props = defineProps<{ seed: string; group?: boolean; size?: number }>();
// Stable local illustrations, with no additional contact or photo requests.
const variant = computed(() => Array.from(props.seed).reduce((n, c) => (n * 31 + c.codePointAt(0)!) >>> 0, 0));
const palettes = [
 ['#d2e2f0','#273648','#466b94',0,1],['#f5dbc8','#513a39','#f8f0e4',1,0],
 ['#d8e4d8','#30373d','#627766',2,0],['#e7dfef','#463c49','#a098b8',3,0],
 ['#f2dfc4','#403429','#6a87ae',2,1],['#e1e9f5','#273349','#4b668a',4,0],
 ['#ebdfd4','#3a3230','#c78d78',0,0],['#d9ece6','#39433b','#629d8b',1,1],
 ['#efead0','#333b3c','#86999e',2,0],['#f2dccd','#503938','#ac6556',4,0]
] as const;

const face = computed(() => {
  const [bg, h, shirt, hair, gl] = palettes[variant.value % palettes.length];
  const skin = hair === 0 || hair === 2 ? '#edb58d' : '#ffd1ac';
  const front = ['M14 30Q11 19 18 14C17 11 30 5 37 10Q49 8 49 27L45 31 43 21Q39 24 25 20L20 26 18 32Z',
    'M13 35Q8 9 32 8Q56 9 49 35L45 32Q45 24 35 18Q30 25 18 27L17 34Z',
    'M15 32Q7 22 17 15L14 11 21 12Q29 3 39 11Q53 12 48 32L45 33 43 21Q28 23 21 21L18 32Z',
    'M14 32Q8 9 31 10Q54 8 49 34L44 27 40 20 39 26 20 25 19 33Z',
    'M13 37C8 24 14 6 34 8Q56 11 49 40Q47 27 37 18Q31 24 20 27L17 39Z'][hair];
  return { bg, h, shirt, hair, gl, skin, front };
});
</script>
<template>
  <span class="vc-avatar" :class="{ 'is-group':group }" :style="{ '--a': (size || 40) + 'px' }" aria-hidden="true">
    <svg viewBox="0 0 64 64">
      <template v-if="group">
        <g v-if="variant % 5 === 0"><rect width="64" height="64" fill="#355d82"/><rect x="13" y="12" width="18" height="19" rx="9" fill="#ffcd91"/><path d="M34 12h9a9.5 9.5 0 1 1-9 9.5Z" fill="#f3f6f9"/><path d="M13 34h18v18h-2a16 16 0 0 1-16-16Z" fill="#98c6e9"/><rect x="34" y="34" width="18" height="18" rx="4" fill="#8bcebd"/></g>
        <g v-if="variant % 5 === 1"><rect width="64" height="64" fill="#dae9e8"/><path fill="#538f8f" d="m11 23 21-11 21 11-21 12Z"/><path fill="#266774" d="M11 27 30 38v15L11 42Z"/><path fill="#87b7a5" d="m34 38 19-11v15L34 53Z"/><path stroke="#e1f3ee" d="m22 17 21 12" stroke-width="3"/></g>
        <g v-if="variant % 5 === 2"><rect width="64" height="64" fill="#f6e3d5"/><g fill="#d78151"><ellipse rx="8" ry="20" cx="32" cy="32"/><ellipse rx="8" ry="20" cx="32" cy="32" transform="rotate(60 32 32)"/><ellipse rx="8" ry="20" cx="32" cy="32" transform="rotate(-60 32 32)"/></g><circle cx="32" cy="32" r="6" fill="#fcdeb0"/></g>
        <g v-if="variant % 5 === 3"><rect width="64" height="64" fill="#dfe7ec"/><circle cx="43" cy="20" r="8" fill="#edb46d"/><path d="m4 49 20-31 9 14 5-6 22 23Z" fill="#538178"/><path d="m22 49 16-23 22 23Z" fill="#7aa69e"/></g>
        <g v-if="variant % 5 === 4"><rect width="64" height="64" fill="#ebe5f4"/><path fill="#8979a7" d="M11 15q14 0 19 6v29q-6-6-19-6ZM53 15q-14 0-19 6v29q6-6 19-6Z"/></g>
      </template>
      <g v-else>
      <rect width="64" height="64" :fill="face.bg"/><g v-if="face.hair === 1 || face.hair === 4"><path :fill="face.h" d="M13 26Q11 34 10 49Q35 61 54 49L50 23Z"/></g>
           <g v-if="face.hair === 3"><circle cx="33" cy="11" r="9" :fill="face.h"/><path :fill="face.h" d="M14 26Q14 47 24 48H40Q50 45 49 26Z"/></g>
      <path :fill="face.shirt" d="M6 67Q8 51 25 49H39Q56 51 58 67"/> <path :fill="face.skin" d="M26 39H38V50Q32 59 26 50Z"/><path d="M26 45L38 43V47Q32 51 26 49" fill="#d7886c"/>
      <ellipse :fill="face.skin" cx="17" cy="33" rx="4" ry="5"/><ellipse :fill="face.skin" cx="47" cy="33" rx="4" ry="5"/><path :fill="face.skin" d="M17 28Q16 12 32 12Q49 12 47 30Q46 46 32 47Q17 46 17 28Z"/>
      <path :d="face.front" :fill="face.h"/><path d="M23 28q2-1 5 0m8 0q2-1 5 0" fill="none" :stroke="face.h" stroke-width="1.3" stroke-linecap="round"/>
      <g fill="#332e30"><ellipse cx="25.5" cy="32" rx="1.3" ry="1.65"/><ellipse cx="38.5" cy="32" rx="1.3" ry="1.65"/></g>
      <g fill="#e08573" opacity=".42"><ellipse cx="23" cy="36" rx="3" ry="1.5"/><ellipse cx="41" cy="36" rx="3" ry="1.5"/></g>
      <path d="M29 39Q32 41.8 35.5 39" stroke="#964f47" stroke-width="1.3" fill="none" stroke-linecap="round"/>
      <g v-if="face.gl"><g stroke="#243542" stroke-width="1.6" fill="none"><circle cx="25" cy="32" r="5.6"/><circle cx="39" cy="32" r="5.6"/><path d="M31 32h2M19 31l-3-1M45 31l3-1"/></g></g>
      <g v-if="face.hair === 0"><path fill="#fff" d="m25 49 7 4 7-4-7 14Z"/></g>
      </g>
    </svg>
  </span>
</template>
