<script setup lang="ts">
import { ref, watch } from 'vue';
import type { AgentMemory, MemoryCategory } from '../../shared/agent';
import { dateLabel, withinTextLimit } from '../agent';
import { memoryOptions, category } from '../memory';
import { useClientStore } from '../stores/client';
import { useLocalPage } from '../composables/useLocalPage';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';

const client = useClientStore();
const {items,offset,total,loading,limit,load} = useLocalPage<AgentMemory>('memory.list','memories','proposalCount',4,'proposals');
const editId = ref(''), text = ref(''), editCategory = ref<MemoryCategory>('knowledge');
const chatName = (id:string) => client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
const typeLabel = (m:AgentMemory) => memoryOptions.find(o=>o.value===category(m))?.label;
function edit(m?:AgentMemory) {
  editId.value=m?.memoryId??'';
  text.value=m?.text??'';
  editCategory.value=m?category(m):'knowledge';
}
watch(items,rows=>{if(editId.value&&!rows.some(m=>m.memoryId===editId.value))edit();});
async function decide(memoryId:string,action:'confirm'|'dismiss') {
  if(client.busy||!memoryId)return;
  const changes=editId.value===memoryId?{category:editCategory.value,text:text.value.trim()}:{};
  if(await client.call('memory.manage',{memoryId,action,...changes}))edit();
}
</script>
<template>
  <section class="card review-list" aria-label="待确认记忆">
    <header class="between">
      <h3>待确认 <small>{{client.snapshot?.data.proposalCount}}</small></h3>
      <div v-if="total>limit" class="btns">
        <button class="text" :disabled="!offset||loading" @click="load(offset-limit)">上一页</button>
        <small>{{offset+1}}–{{Math.min(offset+limit,total)}} / {{total}}</small>
        <button class="text" :disabled="offset+limit>=total||loading" @click="load(offset+limit)">下一页</button>
      </div>
    </header>
    <article v-for="m in items" :key="m.memoryId" class="review-row between">
      <div class="review-note">
        <small><b>{{typeLabel(m)}}</b>{{chatName(m.chatId)}} · {{dateLabel(m.updatedAtMs)}}<span v-if="m.conflict"> · 有冲突</span></small>
        <p class="vs-preserve-text">{{m.text}}</p>
      </div>
      <div class="btns">
        <button class="text" :disabled="client.busy" @click="decide(m.memoryId,'dismiss')">忽略</button>
        <button class="text" :disabled="client.busy" @click="edit(m)">编辑</button>
        <button class="btn" :disabled="client.busy" @click="decide(m.memoryId,'confirm')">确认写入</button>
      </div>
    </article>
  </section>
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
