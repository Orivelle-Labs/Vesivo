<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import type { AgentMemory } from '../../shared/agent';
import { dateLabel } from '../agent';
import { canUseGlobal, knowledgeMeta, memorySourceLabel, scopeLabel, verificationHelp } from '../memory';
import MemoryBody from './MemoryBody.vue';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import MemoryTypeTag from './MemoryTypeTag.vue';
import Toggle from './Toggle.vue';

const props = defineProps<{ memory: AgentMemory; ready:boolean; latestItems:()=>Promise<AgentMemory[]|undefined> }>();
const emit = defineEmits<{close: []; edit: []; remove: []}>();
const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const openRange = ref(false);
const openSources = ref(false);
const actionError = ref<string|null>(null);
const locked = computed(()=>busy.value || !props.ready);
let closed = false;
onBeforeUnmount(()=>{closed=true;});
const expired = computed(() => props.memory.expiresAtMs != null && props.memory.expiresAtMs <= client.now);
const names = computed(() => new Map(client.snapshot?.chats.map(c => [c.chatId,c.name])));
const chatNames = computed(() => props.memory.allowedChatIds.map(id => names.value.get(id) || '不可用会话').join('、'));
const sources = computed(() => props.memory.source.origins?.map(origin => {
  const label=memorySourceLabel(origin,names.value);
  return origin.updatedAtMs ? label+' · '+dateLabel(origin.updatedAtMs)+' 更新' : label;
}) ?? []);
async function manage(action: 'disable'|'enable'|'global'|'chat') {
  if (locked.value) return;
  const shown = props.memory;
  const canRetrySaved = async () => {
    const rows = await props.latestItems();
    const current = rows?.find(m=>m.memoryId===shown.memoryId);
    return !closed && props.ready && props.memory.memoryId===shown.memoryId && !!current
      && (action!=='global' && action!=='chat' || openRange.value)
      && (action==='disable' || action==='chat' || current.expiresAtMs==null || current.expiresAtMs>client.now)
      && JSON.stringify(current)===JSON.stringify(shown);
  };
  actionError.value=null;
  const result = await client.call('memory.manage', {memoryId:shown.memoryId, action}, {canRetrySaved});
  if (!closed && !result) actionError.value=client.error;
}
</script>

<template>
  <Modal open surface title="记忆详情" @update:open="emit('close')">
    <section class="memory-detail">
      <header class="dlg-title">
        <h2 aria-hidden="true">记忆详情</h2>
        <MemoryTypeTag :type="memory.category"/>
        <button aria-label="关闭" class="cross" @click="emit('close')"><Icon name="x"/></button>
      </header>
      <div v-if="memory.category==='knowledge'" class="detail-verification" :data-verification="memory.verification??'pending'">
        {{knowledgeMeta(memory)}}<small>{{verificationHelp[memory.verification??'pending']}}</small>
      </div>
      <MemoryBody class="memory-body" :memory="memory"/>
      <section class="memory-info">
        <div class="memory-setting">
          <Icon name="sparkle"/><span>启用记忆</span>
          <Toggle label="启用记忆" :model-value="!memory.disabled && memory.verification!=='invalidated'"
            :disabled="locked || memory.verification==='invalidated'" @update:model-value="manage($event?'enable':'disable')"/>
        </div>
        <div class="memory-setting">
          <Icon name="messages"/><span>使用范围</span>
          <button class="memory-range" :aria-expanded="openRange" @click="openRange=!openRange">
            {{scopeLabel(memory)}}<Icon name="down"/>
          </button>
        </div>
        <div class="memory-expand" :class="{open:openRange}" :inert="!openRange">
          <div><section v-if="openRange">
            <p v-if="memory.scope==='global'">可在全部会话中使用这条记忆。</p>
            <p v-else>{{chatNames || '暂不在任何会话中使用。'}}</p>
            <button v-if="memory.scope==='global' && memory.allowedChatIds.length" class="text" :disabled="locked" @click="manage('chat')">恢复指定范围</button>
            <button v-else-if="memory.scope!=='global' && canUseGlobal(memory.category)&&memory.kind==='owner_preference'&&!memory.disabled"
              class="text" :disabled="locked" @click="manage('global')">确认在全部会话中使用</button>
            <button v-else class="text" :disabled="locked" @click="emit('edit')">编辑使用范围</button>
          </section></div>
        </div>
        <div class="memory-setting">
          <Icon name="calendar"/><span>有效期</span>
          <b :class="{expired}">{{!memory.expiresAtMs?'长期有效':expired?'已过期':dateLabel(memory.expiresAtMs)+' 到期'}}</b>
        </div>
        <template v-if="sources.length">
          <div class="memory-setting">
            <Icon name="merge"/><span>合并来源</span>
            <button class="memory-range" aria-label="查看合并来源" :aria-expanded="openSources" @click="openSources=!openSources">
              {{sources.length}} 条记忆<Icon name="down"/>
            </button>
          </div>
          <div class="memory-expand" :class="{open:openSources}" :inert="!openSources">
            <div><section v-if="openSources">
              <p v-for="(label,index) in sources" :key="index">{{index+1}}. {{label}}</p>
            </section></div>
          </div>
        </template>
      </section>
      <p v-if="actionError && actionError===client.error" role="alert" class="vs-inline-notice">{{actionError}}</p>
      <footer>
        <button class="memory-delete" :disabled="locked" @click="emit('remove')"><Icon name="trash"/>删除</button>
        <button class="btn primary" :disabled="locked" @click="emit('edit')"><Icon name="edit"/>编辑记忆</button>
      </footer>
    </section>
  </Modal>
</template>
