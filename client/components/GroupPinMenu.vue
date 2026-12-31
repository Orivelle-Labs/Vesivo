<script setup lang="ts">
import { computed } from 'vue';
import { DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuPortal,
  DropdownMenuRoot, DropdownMenuSeparator, DropdownMenuTrigger } from 'reka-ui';
import type { Chat, MethodMap } from '../../shared/ipc';
import { useClientStore } from '../stores/client';
import { editableContact } from '../communication';
import { pinExpiry, pinnedGroup } from '../conversations';
import Icon from './Icon.vue';

const props=defineProps<{chat:Chat; busy:boolean}>();
const client=useClientStore();
const available=computed(()=>props.chat.chatType==='group' && editableContact(props.chat,client.now)
  && client.ownedFeishuProfile && client.snapshot?.connection.identityState==='verified');
const pinned=computed(()=>pinnedGroup(props.chat,client.now));
const until=computed(()=>pinExpiry(props.chat));
const durations=[{hours:2,label:'2 小时'},{hours:24,label:'24 小时'},{hours:168,label:'7 天'}] as const;

async function setPin(hours:MethodMap['chats.pin']['hours']) {
  if (props.busy || !available.value) return;
  const {chatId}=props.chat;
  const session=client.snapshot?.connection.sessionId;
  if (await client.call('chats.pin',{chatId,hours}) && session===client.snapshot?.connection.sessionId)
    client.notify(hours ? '已临时置顶，到期后自动移出。' : '已取消置顶。');
}
</script>

<template>
  <DropdownMenuRoot v-if="available" :modal="false">
    <DropdownMenuTrigger class="plain vc-pin" :class="{pinned}" :disabled="busy"
      :aria-label="pinned?'已置顶':'临时置顶'" :title="pinned?until:'临时置顶 · 只在本机显示，不添加关注'">
      <Icon name="pin"/><span>{{pinned?'已置顶':'临时置顶'}}</span>
    </DropdownMenuTrigger>
    <DropdownMenuPortal to="#vesivo-ui">
      <DropdownMenuContent class="vc-pin-menu" align="end" :side-offset="6" :collision-padding="10" hide-when-detached>
        <DropdownMenuLabel class="vc-pin-caption">{{pinned?until:'仅在本机置顶，不添加关注'}}</DropdownMenuLabel>
        <DropdownMenuItem v-for="item of durations" :key="item.hours" :disabled="busy" @select="setPin(item.hours)">
          <Icon name="clock"/>{{pinned?'重新置顶 ':'置顶 '}}{{item.label}}
        </DropdownMenuItem>
        <template v-if="pinned">
          <DropdownMenuSeparator/>
          <DropdownMenuItem :disabled="busy" @select="setPin(0)"><Icon name="x"/>取消置顶</DropdownMenuItem>
        </template>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>
