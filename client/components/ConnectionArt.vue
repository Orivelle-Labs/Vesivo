<script setup lang="ts">
import Icon from './Icon.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import plane from '../assets/connection-plane.svg';
defineProps<{state:'start'|'wait'|'confirm'|'restore'}>();
</script>
<template>
 <div class="horizon" aria-hidden="true">
 <svg class="vista" viewBox="0 0 460 158" preserveAspectRatio="none">
   <path d="M0 78 31 58l17 9 33-16 33 26 17-3 40 23 57-4 47 2 49-31 32 2 39-23 26 11 19-14 23-9v125H0Z" fill="currentColor" opacity=".055"/>
   <path d="M0 50 23 66l18 3 25 11 15 1 21-4 20 6 13 6 18 1 54 15 58-2 60-12 14-7 19 1 18-14 18-1 13-10 20 3 33-15v110H0Z" fill="currentColor" opacity=".08"/>
   <path d="M0 76Q21 74 68 95l23-1 50 12q31 9 79 9t99-11l39-9 39-11 43-2 20-7v83H0Z" fill="currentColor" opacity=".12"/>
   <path fill="currentColor" opacity=".097" d="M0 81q10 0 20 6l5-1 9 2 25 9 17 3 12 7 14 3 32 4 30 6H0ZM460 71l-13 2-10 3-10 3-8 5-8 2-14 6-11 2-37 13-11 2-15 4-23 1-35 6h195Z"/>
   <path fill="currentColor" opacity=".24" d="M0 107q21-1 44 3l21 5 22 3-87 1Zm460-10-25 1-56 13-28 6 109-2Z"/>
   <path fill="none" stroke="currentColor" stroke-width=".94" stroke-linecap="round" opacity=".56" d="M76 58q4-2 8 1 1-4 6-5m-28 14q3-2 7 0 1-3 4-4m21-13q2-2 6-1 1-3 4-4"/>
   <circle cx="364" cy="52" r="14" fill="#f4c488" opacity=".8"/><path d="M337 54q13-2 20-1l9-1 31 2z" fill="#fff" opacity=".7"/>
   <path d="M59 123h45m8 0h22m8 0h77m27 0h68m11 0h33m31-3h21m-270 9h24m16-1h4m14 1h32m24-1h19m43 1h56" stroke="currentColor" opacity=".22" stroke-linecap="round"/>
 </svg>
 <div v-if="state==='confirm'" class="portrait"><ConversationAvatar seed="owner" :size="72"/><span><img :src="plane" alt="" class="plane"/></span></div>
 <div v-else-if="state==='wait'" class="auth-window"><div class="screen"><i/><i/><i/><div><img :src="plane" alt="" class="plane"/></div></div><span><Icon name="clock"/></span></div>
 <div v-else class="bridge"><div class="tile"><img src="../assets/vesivo-mark.svg" alt="" class="mark"/></div>
  <div class="dots"><b/><b/><b/></div><div class="tile"><img :src="plane" alt="" class="plane"/></div></div>
 </div>
</template>
