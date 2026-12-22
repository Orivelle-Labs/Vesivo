<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { AgentMemory, MemoryCategory } from '../../shared/agent';
import { dateLabel, withinTextLimit } from '../agent';
import { memoryOptions, category } from '../memory';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';

const client = useClientStore();
const props=defineProps<{
  items: AgentMemory[];
  latestProposals: () => Promise<AgentMemory[] | undefined>;
}>();
const emit=defineEmits<{close:[]}>();
const index=ref(0);
const current=computed(()=>props.items[index.value]);
let closed=false;
onBeforeUnmount(()=>{closed=true;});
const editId = ref(''), text = ref(''), editCategory = ref<MemoryCategory>('knowledge');
const chatName = (id:string) => client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
function edit(m?:AgentMemory) {
  editId.value=m?.memoryId??'';
  text.value=m?.text??'';
  editCategory.value=m?category(m):'knowledge';
}
watch(()=>props.items,(rows,previous)=>{
  const same=rows.findIndex(m=>m.memoryId===previous[index.value]?.memoryId);
  index.value=same>=0?same:Math.max(0,Math.min(index.value,rows.length-1));
  if(editId.value&&!rows.some(m=>m.memoryId===editId.value))edit();
});
async function decide(memoryId:string,action:'confirm'|'dismiss') {
  if(client.busy||!memoryId)return;
  if (action === 'dismiss') {
    if (current.value?.memoryId !== memoryId) return;
    // New observations can change the sources without changing the ID or text.
    const shown = JSON.stringify(current.value);
    const canRetryDismiss = async () => {
      const rows = await props.latestProposals();
      const fresh = rows?.find(m => m.memoryId === memoryId);
      return !closed && current.value?.memoryId === memoryId && fresh?.pending === true
        && !fresh.disabled && JSON.stringify(fresh) === shown;
    };
    await client.call('memory.manage', { memoryId, action }, { canRetryDismiss });
    return;
  }
  const changes=editId.value===memoryId?{category:editCategory.value,text:text.value.trim()}:{};
  if(await client.call('memory.manage',{memoryId,action,...changes}))edit();
}
</script>
<template>
  <article v-if="current" class="proposed" aria-label="待确认记忆">
    <div class="between">
      <small>{{chatName(current.chatId)}} · {{dateLabel(current.updatedAtMs)}}</small>
      <strong v-if="current.conflict">有冲突</strong>
      <div v-if="items.length>1" class="pages">
        <button aria-label="上一条" :disabled="index===0||client.busy" @click="index--"><Icon name="back"/></button>
        {{index+1}} / {{items.length}}
        <button aria-label="下一条" :disabled="index+1===items.length||client.busy" @click="index++"><Icon name="right"/></button>
      </div>
    </div>
    <p :key="current.memoryId" class="vs-preserve-text" aria-live="polite">{{current.text}}</p>
    <div class="btns">
      <button class="text return-list" @click="emit('close')"><Icon name="back"/>返回记忆</button>
      <button class="text" :disabled="client.busy" @click="decide(current.memoryId,'dismiss')">忽略</button>
      <button class="text" :disabled="client.busy" @click="edit(current)">编辑</button>
      <button class="btn primary" :disabled="client.busy" @click="decide(current.memoryId,'confirm')">确认写入</button>
    </div>
  </article>
  <Modal :open="!!editId" title="编辑建议" @update:open="edit()">
    <form @submit.prevent="decide(editId,'confirm')">
      <div class="vs-field">
        <label for="review-kind" class="vs-label">记忆类型</label>
        <ChoiceMenu id="review-kind" v-model="editCategory" label="记忆类型" :options="memoryOptions"/>
      </div>
      <div class="vs-field">
        <label for="review-text" class="vs-label">内容</label>
        <textarea id="review-text" v-model="text" class="vs-input" rows="4" required maxlength="2000"/>
      </div>
      <p v-if="!withinTextLimit(text.trim(),2000)" class="vs-inline-notice">内容过长，请精简。</p>
      <p v-else-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
      <div class="vs-form-actions">
        <button type="button" class="vs-button" @click="edit()">取消</button>
        <button type="submit" class="vs-button vs-primary" :disabled="client.busy||!text.trim()||!withinTextLimit(text.trim(),2000)">确认写入</button>
      </div>
    </form>
  </Modal>
</template>
