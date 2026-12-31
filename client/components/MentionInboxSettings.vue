<script setup lang="ts">
import { computed, ref } from 'vue';
import type { MentionInbox } from '../../shared/ipc';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
import Icon from './Icon.vue';
import Toggle from './Toggle.vue';

const emit=defineEmits<{authorize:[]}>();
const client=useClientStore();
const opened=ref(false);
const inbox = computed(()=>client.snapshot?.runtime.mentionInbox);
const labels:Record<MentionInbox['status'],string> = {
  off:'已关闭', needs_authorization:'待授权', paused:'已暂停', empty:'暂无群聊',
  ready:'已开启', collecting:'检查中', error:'检查失败',
};
const status = computed(()=>inbox.value ? labels[inbox.value.status] : '暂不可用');
const live = computed(()=>inbox.value?.status==='ready' || inbox.value?.status==='collecting');
const scope = computed(()=>{
  const names = new Map(client.selectedChats.map(c=>[c.chatId,c.name]));
  return inbox.value?.chatIds.map(id=>names.get(id)).filter(Boolean).join('、') || '暂无符合条件的群聊';
});
const checked = computed(()=>{
  const at = inbox.value?.lastCheckMs;
  if (at) return client.now>=at && client.now-at<60000 ? '刚刚' : dateLabel(at);
  return !inbox.value?.enabled ? '已暂停' : !inbox.value.granted ? '等待授权' : '尚未检查';
});
function toggle(enabled:boolean) {
  if (!inbox.value || enabled===inbox.value.enabled || client.busyFor('controls')) return;
  void client.call('reading.mentions',{enabled});
}
</script>

<template>
  <button class="line" type="button" :aria-label="'@我专项收信，'+status" :aria-expanded="opened" @click="opened=!opened">
    <Icon name="messageText"/>@我专项收信<em :class="{live}">{{status}}</em><Icon :name="opened?'down':'right'"/>
  </button>
  <section v-if="opened" class="mention-menu" aria-label="专项收信设置">
    <div><strong>开启专项收信</strong>
      <Toggle label="开启专项收信" :model-value="!!inbox?.enabled" :disabled="!inbox || !client.feishuReady || client.busyFor('controls')" @update:model-value="toggle"/>
    </div>
    <p v-if="!inbox">未能读取专项收信状态。</p>
    <template v-else>
      <p v-if="!inbox.enabled">开启后，每分钟在下列群聊查找新发的 @我，包括沉寂超过 7 天的旧话题。关闭不影响本机搜索。</p>
      <p v-else-if="!inbox.granted">需要飞书「搜索消息」权限。授权前仍按原有方式收信。</p>
      <p v-else-if="inbox.status==='paused'">专项检查已暂停。已收录的消息仍可在本群搜索。</p>
      <p v-else-if="inbox.status==='empty'">请核对话题群的自动收信范围和读取授权。</p>
      <p v-else-if="inbox.status==='error'" role="alert">{{inbox.error || '最近一次检查未完成，请核对飞书连接。'}}</p>
      <p v-else>每分钟查找新发的 @我，包含沉寂超过 7 天的旧话题。只补收直接提到你的消息，已收到的消息不会重复显示。</p>
      <div><span>适用群聊</span><b class="mention-scope">{{scope}}</b></div>
      <div><span>飞书「搜索消息」权限</span><b :class="{live:inbox.granted}">{{inbox.granted?'已授权':'未授权'}}</b></div>
      <button v-if="!inbox.granted" class="text" :disabled="client.busy" @click="emit('authorize')">授权搜索消息<Icon name="external"/></button>
      <div><span>最近检查</span><b :title="inbox.lastCheckMs?dateLabel(inbox.lastCheckMs):undefined">{{checked}}</b></div>
    </template>
  </section>
</template>

<style scoped>
#vesivo-ui .vx .account .live {color:var(--good)}
.mention-menu {padding:13px 15px;background:var(--soft);border-radius:10px;font-size:12.5px}
.mention-menu>div {display:flex;align-items:baseline;justify-content:space-between;gap:10px;margin-top:12px}
.mention-menu>div:first-child {align-items:center;margin:0 0 8px;font-size:13px}
.mention-menu p,.mention-menu>div>span {color:var(--muted);line-height:1.65}
.mention-menu>div>span {flex:none}
.mention-menu .mention-scope {overflow-wrap:anywhere;text-align:right;max-height:5em;overflow:auto}
.mention-menu .text {margin-left:-5px}
</style>
