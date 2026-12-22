<script setup lang="ts">
import { computed, ref } from 'vue';
import type { AgentMemory } from '../../shared/agent';
import { dateLabel } from '../agent';
import { canUseGlobal, category, groups, scopeLabel } from '../memory';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import Toggle from './Toggle.vue';

const props = defineProps<{ memory: AgentMemory }>();
const emit = defineEmits<{close: []; edit: []; remove: []}>();
const client = useClientStore();
const openRange = ref(false);
const groupIndex = computed(() => groups.findIndex(group => group.kind === category(props.memory)));
const group = computed(() => groups[groupIndex.value]);
const expired = computed(() => props.memory.expiresAtMs != null && props.memory.expiresAtMs <= client.now);
const chatNames = computed(() => {
  const names = new Map(client.snapshot?.chats.map(c => [c.chatId,c.name]));
  return props.memory.allowedChatIds.map(id => names.get(id) || '不可用会话').join('、');
});
function manage(action: 'disable'|'enable'|'global'|'chat') {
  if (!client.busy) return client.call('memory.manage', {memoryId:props.memory.memoryId, action});
}
</script>

<template>
  <Modal open surface title="记忆详情" @update:open="emit('close')">
    <section class="memory-detail" :class="'color'+groupIndex">
      <header class="dlg-title">
        <h2 aria-hidden="true">记忆详情</h2>
        <span class="memory-tag"><Icon :name="group.icon"/>{{group.label}}</span>
        <button aria-label="关闭" class="cross" @click="emit('close')"><Icon name="x"/></button>
      </header>
      <p class="memory-body vs-preserve-text">{{memory.text}}</p>
      <section class="memory-info">
        <div class="memory-setting">
          <Icon name="sparkle"/><span>启用记忆</span>
          <Toggle label="启用记忆" :model-value="!memory.disabled" :disabled="client.busy" @update:model-value="manage($event?'enable':'disable')"/>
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
            <button v-if="memory.scope==='global' && memory.allowedChatIds.length" class="text" :disabled="client.busy" @click="manage('chat')">恢复指定范围</button>
            <button v-else-if="memory.scope!=='global' && canUseGlobal(memory.category)&&memory.kind==='owner_preference'&&!memory.disabled"
              class="text" :disabled="client.busy" @click="manage('global')">确认在全部会话中使用</button>
            <button v-else class="text" :disabled="client.busy" @click="emit('edit')">编辑使用范围</button>
          </section></div>
        </div>
        <div class="memory-setting">
          <Icon name="calendar"/><span>有效期</span>
          <b :class="{expired}">{{!memory.expiresAtMs?'长期有效':expired?'已过期':dateLabel(memory.expiresAtMs)+' 到期'}}</b>
        </div>
      </section>
      <footer>
        <button class="memory-delete" :disabled="client.busy" @click="emit('remove')"><Icon name="trash"/>删除</button>
        <button class="btn primary" :disabled="client.busy" @click="emit('edit')"><Icon name="edit"/>编辑记忆</button>
      </footer>
    </section>
  </Modal>
</template>
