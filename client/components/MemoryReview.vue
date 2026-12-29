<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { AgentMemory, MemoryCategory } from '../../shared/agent';
import { withinTextLimit } from '../agent';
import { memoryOptions, chatScope, copyScope, proposalScope, scopeParams, knowledgeChanges, knowledgeDraft,
  knowledgeMeta, relationHint, verificationHelp } from '../memory';
import KnowledgeFields from './KnowledgeFields.vue';
import MemoryBody from './MemoryBody.vue';
import MemoryScopePicker from './MemoryScopePicker.vue';
import { useClientStore } from '../stores/client';
import { sourceDate, useMemorySource } from '../composables/useMemorySource';
import ConversationAvatar from './ConversationAvatar.vue';
import MemoryExchange from './MemoryExchange.vue';
import MemoryTypeTag from './MemoryTypeTag.vue';
import Icon from './Icon.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';

const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const props=defineProps<{
  items: AgentMemory[];
  ready: boolean;
  latestProposals: () => Promise<AgentMemory[] | undefined>;
}>();
const emit=defineEmits<{close:[]}>();
const index=ref(0);
const current=computed(()=>props.items[index.value]);
let closed=false;
onBeforeUnmount(()=>{closed=true;});
const editId = ref(''), text = ref(''), editCategory = ref<MemoryCategory>('knowledge');
const knowledge=ref(knowledgeDraft());
const original = ref('');
const editChanged = computed(() => !!editId.value && original.value !== JSON.stringify(current.value));
const canDecide = computed(() => props.ready && !busy.value && !editChanged.value);
const scope = ref(chatScope('')), editScope = ref(chatScope(''));
const { chat, title, messages, preview, time, missing, unavailableCount, sourceOpen } = useMemorySource(current);
function edit(m?:AgentMemory) {
  editScope.value = copyScope(scope.value);
  original.value=m ? JSON.stringify(m) : '';
  editId.value=m?.memoryId??'';
  text.value=m?.text??'';
  editCategory.value=m?.category??'knowledge';
  knowledge.value=knowledgeDraft(m);
}
watch(()=>props.items,(rows,previous)=>{
  const same=rows.findIndex(m=>m.memoryId===previous[index.value]?.memoryId);
  index.value=same>=0?same:Math.max(0,Math.min(index.value,rows.length-1));
});
watch(current, (row, previous) => {
  const changed = row?.memoryId !== previous?.memoryId;
  if (changed || row?.chatId !== previous?.chatId || JSON.stringify(row?.allowedChatIds) !== JSON.stringify(previous?.allowedChatIds)) {
    scope.value = row ? proposalScope(row) : chatScope('');
  }
  if (changed) edit();
}, { immediate:true });
async function decide(memoryId:string,action:'confirm'|'dismiss') {
  if(!canDecide.value || !memoryId || current.value?.memoryId !== memoryId) return;
  if (action === 'dismiss') {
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
  const changes = () => editId.value===memoryId
    ? {category:editCategory.value, text:text.value.trim(), ...scopeParams(editScope.value),
      ...knowledgeChanges(editCategory.value,knowledge.value,text.value)}
    : scopeParams(scope.value);
  const review = () => JSON.stringify([current.value, editId.value, changes()]);
  const shown = review();
  const canRetryConfirm = () => !closed && props.ready && current.value?.pending === true
    && !current.value.disabled && !editChanged.value && review() === shown;
  if(await client.call('memory.manage',{memoryId,action,...changes()},{canRetryConfirm}))edit();
}
</script>
<template>
  <article v-if="current" class="proposed" aria-label="待确认记忆">
    <div class="between context">
      <button class="source" :aria-disabled="!messages.length || undefined" :title="messages.length?'查看对话片段':undefined"
        @click="sourceOpen=!!messages.length">
        <ConversationAvatar :seed="current.chatId" :group="chat?.chatType==='group'" :size="25"/>
        <b>{{title}}</b><i>·</i><time>{{time ? sourceDate(time) : sourceDate(current.updatedAtMs)+' 总结'}}</time>
      </button>
      <strong v-if="current.conflict && !current.relatedMemory">有冲突</strong>
      <div v-if="items.length>1" class="pages">
        <button aria-label="上一条" :disabled="index===0||busy" @click="index--"><Icon name="back"/></button>
        {{index+1}} / {{items.length}}
        <button aria-label="下一条" :disabled="index+1===items.length||busy" @click="index++"><Icon name="right"/></button>
      </div>
    </div>
    <div :key="current.memoryId" class="content" aria-live="polite">
      <div class="summarytitle">
        <b><MemoryTypeTag :type="current.category"/></b>
        <span v-if="current.category==='knowledge'" :data-verification="current.verification??'pending'"
          :title="verificationHelp[current.verification??'pending']">{{knowledgeMeta(current)}}</span>
      </div>
      <MemoryBody class="learning-note" :memory="current"/>
      <p v-if="current.relatedMemory" class="knowledge-relation">{{relationHint(current.relatedMemory)}}</p>
      <button v-if="messages.length" class="excerpt" aria-label="查看对话片段" @click="sourceOpen=true">
        <MemoryExchange :messages="preview"/>
      </button>
      <div v-else class="missing">{{missing}}</div>
    </div>
    <div v-if="messages.length || unavailableCount" class="evidence-links">
      <button v-if="messages.length" class="peek" @click="sourceOpen=true"><template v-if="current.category==='knowledge'">查看 {{messages.length}} 条依据</template><template v-else>查看对话</template><Icon name="right"/></button>
      <small v-if="unavailableCount">{{unavailableCount}} 条暂不可用</small>
    </div>
    <div class="btns">
      <MemoryScopePicker :key="current.memoryId" v-model="scope" compact :chat-id="current.chatId" :category="current.category"/>
      <button class="text" :disabled="!canDecide" @click="decide(current.memoryId,'dismiss')">忽略</button>
      <button class="text" :disabled="!canDecide" @click="edit(current)">编辑</button>
      <button class="btn primary" :disabled="!canDecide" @click="decide(current.memoryId,'confirm')">确认写入</button>
    </div>
  </article>
  <button v-if="current" class="text return-list" @click="emit('close')"><Icon name="back"/>返回记忆</button>
  <!-- Keep the evidence and edit dialogs above both memory columns, including
       when the other card owns the later stacking context. -->
  <Teleport defer to="#vesivo-ui">
    <Modal v-if="current && messages.length" v-model:open="sourceOpen" title="相关依据" surface>
      <header class="dlg-title">
        <h2 aria-hidden="true">相关依据 · {{messages.length}} 条</h2>
        <button class="cross" aria-label="关闭" @click="sourceOpen=false"><Icon name="x"/></button>
      </header>
      <div class="memory-source-dialog">
        <div class="who">
          <ConversationAvatar :seed="current.chatId" :group="chat?.chatType==='group'" :size="30"/>
          <b>{{title}}</b>
        </div>
        <MemoryExchange :messages="messages" expanded/>
        <p v-if="unavailableCount" class="knowledge-relation">另有 {{unavailableCount}} 条依据暂不可用。</p>
        <small>总结于 {{sourceDate(current.updatedAtMs,true)}}</small>
      </div>
    </Modal>
    <Modal v-if="current" :open="!!editId" title="编辑建议" @update:open="edit()">
      <form @submit.prevent="decide(editId,'confirm')">
        <div class="vs-field">
          <label for="review-kind" class="vs-label">记忆类型</label>
          <ChoiceMenu id="review-kind" v-model="editCategory" label="记忆类型" :options="memoryOptions"/>
        </div>
        <div class="vs-field">
          <label for="review-text" class="vs-label">内容</label>
          <textarea id="review-text" v-model="text" class="vs-input" rows="4" required maxlength="2000"/>
        </div>
        <KnowledgeFields v-if="editCategory==='knowledge'" v-model="knowledge" :text="text" :disabled="busy"/>
        <p v-if="current.relatedMemory" class="knowledge-relation">{{relationHint(current.relatedMemory)}}</p>
        <div class="vs-field">
          <span class="vs-label">应用范围</span>
          <MemoryScopePicker v-model="editScope" :chat-id="current.chatId" :category="editCategory"/>
        </div>
        <p v-if="editChanged" class="vs-inline-notice" role="alert">这条建议已更新，请取消编辑并重新核对。</p>
        <p v-else-if="!withinTextLimit(text.trim(),2000)" class="vs-inline-notice">内容过长，请精简。</p>
        <p v-else-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
        <div class="vs-form-actions">
          <button type="button" class="vs-button" @click="edit()">取消</button>
          <button type="submit" class="vs-button vs-primary" :disabled="!canDecide||!text.trim()||!withinTextLimit(text.trim(),2000)">确认写入</button>
        </div>
      </form>
    </Modal>
  </Teleport>
</template>
