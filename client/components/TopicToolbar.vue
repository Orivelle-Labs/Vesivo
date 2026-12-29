<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { MentionInbox } from '../../shared/ipc';
import type { TopicDirectory } from '../composables/useTopicDirectory';
import { useClientStore } from '../stores/client';
import { chatKind } from '../conversations';
import { dateLabel } from '../agent';
import Icon from './Icon.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import Toggle from './Toggle.vue';

const props = defineProps<{directory:TopicDirectory; busy:boolean}>();
const d = props.directory;
const client = useClientStore();
const groups = computed(()=>d.groups.map(c=>({value:c.chatId,label:c.name,detail:chatKind(c)})));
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
const settings = ref<HTMLElement>(), trigger = ref<HTMLButtonElement>(), opened = ref(false);
function outside(e:Event) { if (!settings.value?.contains(e.target as Node)) opened.value=false; }
function detach() {
  document.removeEventListener('pointerdown',outside,true);
  document.removeEventListener('focusin',outside,true);
}
watch(opened,open=>{
  if (!open) return detach();
  document.addEventListener('pointerdown',outside,true);
  document.addEventListener('focusin',outside,true);
});
onBeforeUnmount(detach);
function dismiss() { opened.value=false; trigger.value?.focus(); }
function authorize() {
  if (client.busy || !inbox.value || inbox.value.granted) return;
  dismiss();
  client.showSearchPermission=true;
  client.connectionOpen=true;
}
function toggle(enabled:boolean) {
  if (!inbox.value || enabled===inbox.value.enabled || client.busyFor('controls')) return;
  void client.call('reading.mentions',{enabled});
}
</script>

<template>
  <header :class="d.chat?'topic-toolbar':'topic-compact'" data-tauri-drag-region>
    <template v-if="d.chat">
    <button class="plain manage to-chats" :disabled="busy" @click="d.close"><Icon name="back"/>会话列表</button>
    <button v-if="d.detail" class="plain manage to-index" :disabled="busy" @click="d.detail=false"><Icon name="back"/>本群话题</button>
    <i class="topic-divider"/>
    <ChoiceMenu class="topic-groups" :title="d.chat.name" :model-value="d.chat.chatId" label="切换群聊" :options="groups" :disabled="busy"
      :popup="{minWidth:320,rowHeight:48,align:'start'}" :search="groups.length>6?'搜索群聊':undefined"
      @open="opened=false" @update:model-value="d.open($event)">
      <template #trigger>
        <ConversationAvatar :seed="d.chat.chatId" group :size="36"/><strong class="ellipsis">{{d.chat.name}}</strong><span class="tag">{{chatKind(d.chat)}}</span>
      </template>
      <template #option="{option}">
        <ConversationAvatar :seed="option.value" group :size="30"/><b class="ellipsis" :title="option.label">{{option.label}}</b><span class="tag">{{option.detail}}</span>
      </template>
    </ChoiceMenu>
    </template>
    <div ref="settings" class="topic-mentions" @keydown.esc.stop.prevent="dismiss">
      <button ref="trigger" class="plain" :aria-label="'@我专项收信，'+status" :aria-expanded="opened" @click="opened=!opened">
        <i :class="{live}"/>@我专项收信<b :class="{live}">{{status}}</b><Icon name="down"/>
      </button>
      <section v-if="opened" class="mention-menu" aria-label="专项收信设置">
        <div><strong>@我专项收信</strong>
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
          <div><span>收信范围</span><b class="mention-scope">{{scope}}</b></div>
          <div><span>飞书「搜索消息」权限</span><b :class="{live:inbox.granted}">{{inbox.granted?'已授权':'未授权'}}</b></div>
          <button v-if="!inbox.granted" class="plain manage" :disabled="client.busy" @click="authorize">授权搜索消息<Icon name="external"/></button>
          <div><span>最近检查</span><b :title="inbox.lastCheckMs?dateLabel(inbox.lastCheckMs):undefined">{{checked}}</b></div>
        </template>
        <footer v-if="d.chat"><button class="plain manage" :disabled="busy" @click="dismiss(); d.find('','at')">查看本群 @我<Icon name="right"/></button></footer>
      </section>
    </div>
  </header>
</template>
