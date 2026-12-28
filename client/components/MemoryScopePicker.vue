<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { MemoryCategory } from '../../shared/agent';
import { memoryReferenceOptions } from '../agent';
import { availableMemoryChats, canUseGlobal, copyScope, scopeLabel, type MemoryScope } from '../memory';
import { useClientStore } from '../stores/client';
import ConversationAvatar from './ConversationAvatar.vue';
import Modal from './Modal.vue';
import Icon from './Icon.vue';

const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const props = defineProps<{
  modelValue: MemoryScope;
  chatId: string;
  category: MemoryCategory;
  compact?: boolean;
}>();
const emit = defineEmits<{ 'update:modelValue': [scope: MemoryScope] }>();
const open = ref(false), query = ref('');
const mode = ref<'one'|'some'|'global'|'none'>('one');
const ids = ref<string[]>([]);
const limit = 50;
const shown = ref(limit);
const label = computed(() => scopeLabel(props.modelValue, props.chatId));
const chats = computed(() => new Map(client.snapshot?.chats.map(chat => [chat.chatId, chat])));
const canShare = computed(() => canUseGlobal(props.category));
const options = computed(() => [
  {id:'one', text:'仅此会话', description:chats.value.get(props.chatId)?.name || '当前会话', icon:'messages'},
  {id:'some', text:'指定会话', description:'选择可以引用这条记忆的会话', icon:'waypoints'},
  ...(canShare.value ? [{id:'global' as const, text:'全部会话', description:'在所有会话中使用这条'+(props.category==='style'?'交流风格':'习惯'), icon:'globe'}] : []),
  {id:'none', text:'仅保存', description:'保留在记忆页，暂不用于回复', icon:'book'},
] as const);
const choices = computed(() => {
  // Existing references stay visible for removal even after a chat is excluded.
  const term = query.value.trim().toLocaleLowerCase();
  const selected = availableMemoryChats(client.selectedChats, client.now);
  return memoryReferenceOptions(selected, ids.value, client.snapshot?.chats ?? [])
    .filter(c => !term || c.name.toLocaleLowerCase().includes(term));
});
watch(query, () => { shown.value = limit; });
watch(() => props.chatId, () => { open.value = false; });
watch(canShare, allowed => {
  if (!allowed && props.modelValue.scope === 'global') emit('update:modelValue', {...copyScope(props.modelValue), scope:'chat'});
});

function pick() {
  const saved = props.modelValue.allowedChatIds;
  mode.value = props.modelValue.scope === 'global' ? 'global'
    : !saved.length ? 'none' : saved.length === 1 && saved[0] === props.chatId ? 'one' : 'some';
  ids.value = [...saved];
  query.value = '';
  shown.value = limit;
  open.value = true;
}
function apply() {
  if ((mode.value === 'some' && !ids.value.length) || (mode.value === 'global' && !canShare.value)) return;
  emit('update:modelValue', {
    scope:mode.value === 'global' ? 'global' : 'chat',
    allowedChatIds:mode.value === 'global' ? [...props.modelValue.allowedChatIds]
      : mode.value === 'some' ? [...ids.value] : mode.value === 'one' ? [props.chatId] : [],
  });
  open.value = false;
}
</script>

<template>
  <button type="button" class="memory-scope" :class="{mini:compact}" :disabled="busy"
    aria-haspopup="dialog" :aria-label="'应用范围，'+label" @click="pick">
    <Icon :name="modelValue.scope==='global'?'globe':modelValue.allowedChatIds.length?'messages':'book'"/>
    <span>{{label}}</span><Icon name="down"/>
  </button>
  <!-- The editor is a transformed scroll container. Keep the picker outside its clipping and focus area. -->
  <Teleport defer to="#vesivo-ui">
    <Modal surface v-model:open="open" title="应用范围">
      <section class="scope-dialog">
        <header class="dlg-title">
          <h2 aria-hidden="true">应用范围</h2>
          <button class="cross" aria-label="关闭" type="button" @click="open=false"><Icon name="x"/></button>
        </header>
        <section class="scope-options">
          <div v-for="op in options" :key="op.id" class="scope-option" :class="{chosen:mode===op.id}">
            <button type="button" class="scope-select" @click="mode=op.id" :aria-pressed="op.id===mode">
              <Icon :name="op.icon"/>
              <span>
                <b>{{op.text}}</b>
                <small>{{op.id==='some'&&mode==='some'?'已选 '+ids.length+' 个会话':op.description}}</small>
              </span>
              <i/>
            </button>
            <div v-if="op.id==='some'&&mode==='some'" class="scope-chats">
              <label class="scope-search">
                <Icon name="search"/>
                <input v-model="query" placeholder="搜索会话" aria-label="搜索会话" @keydown.enter.prevent/>
              </label>
              <div class="scope-choices">
                <label v-for="c in choices.slice(0,shown)" :key="c.chatId">
                  <ConversationAvatar :seed="c.chatId" :group="chats.get(c.chatId)?.chatType==='group'" :size="22"/>
                  <span>{{c.name}}{{c.selected?'':'（不可用，可取消）'}}</span>
                  <input type="checkbox" v-model="ids" :value="c.chatId" :disabled="!ids.includes(c.chatId)&&ids.length>=limit"/>
                </label>
                <p v-if="!choices.length">没有匹配的会话</p>
                <button v-else-if="choices.length>shown" type="button" class="text" @click="shown+=limit">显示更多会话</button>
              </div>
              <p v-if="ids.length>=limit" class="vs-field-help" role="status">最多选择 {{limit}} 个会话</p>
            </div>
          </div>
        </section>
        <footer>
          <button class="btn" type="button" @click="open=false">取消</button>
          <button class="btn primary" type="button" :disabled="mode==='some'&&!ids.length" @click="apply">确定</button>
        </footer>
      </section>
    </Modal>
  </Teleport>
</template>
