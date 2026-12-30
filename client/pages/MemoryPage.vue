<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, defineAsyncComponent, nextTick, ref, shallowRef, watch } from 'vue';
import LearningPanel from '../components/LearningPanel.vue';
import CommunicationSuggestions from '../components/CommunicationSuggestions.vue';
import MemoryScopePicker from '../components/MemoryScopePicker.vue';
import { availableMemoryChats, memorySections, memoryOptions, chatScope, copyScope, scopeParams, scopeLabel,
  knowledgeChanges, knowledgeDraft, knowledgeMeta } from '../memory';
import KnowledgeFields from '../components/KnowledgeFields.vue';
import MemoryBody from '../components/MemoryBody.vue';
import type { AgentMemory, MemoryCategory } from '../../shared/agent';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import { useClientStore } from '../stores/client';
import { localDateInput, withinTextLimit } from '../agent';
import { useLocalPage } from '../composables/useLocalPage';
const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const query = ref(''), editorOpen = ref(false), editingId = ref(''), text = ref(''), chatId = ref(''), editCategory = ref<MemoryCategory>('knowledge');
const expires = ref(''), scope = ref(chatScope('')), detailId = ref('');
const knowledge = ref(knowledgeDraft());
const MemoryDetail = defineAsyncComponent({
  loader: () => import('../components/MemoryDetail.vue'),
  onError(_error, _retry, fail) {
    if (detailId.value) {
      detailId.value = '';
      client.notify('无法加载记忆详情，请重新打开记忆页。');
    }
    fail();
  },
});
const sourceChats = computed(() => availableMemoryChats(client.selectedChats, client.now));
const { items, loaded, loading, latestItems } = useLocalPage<AgentMemory>('memory.list','memories','memoryCount',100);
const { items: proposals, loaded: reviewsLoaded, loading: reviewsLoading, latestItems: latestProposals } = useLocalPage<AgentMemory>('memory.list','memories','proposalCount',100,'proposals');
const expanded = ref<MemoryCategory>(), reviewing = ref<MemoryCategory>();
const grid = ref<HTMLElement>();
const scrollTops = new WeakMap<HTMLElement, number>();
const MemoryReview = defineAsyncComponent({
  loader: () => import('../components/MemoryReview.vue'),
  onError(_error, _retry, fail) {
    if (reviewing.value) {
      reviewing.value = undefined;
      client.notify('无法加载待确认记忆，请重新打开记忆页。');
    }
    fail();
  },
});
const chatNames = computed(()=>new Map(client.snapshot?.chats.map(c=>[c.chatId,c.name])));
const sections = computed(() => memorySections(items.value, proposals.value, query.value, chatNames.value));
watch([sections,reviewsLoaded],()=>{
  if(reviewsLoaded.value&&!sections.value.some(g=>g.value===reviewing.value&&g.pending.length)) reviewing.value=undefined;
});
watch(query,()=>{expanded.value=reviewing.value=undefined;});
function waitForMotion(element:Element | null) {
  return Promise.allSettled(element?.getAnimations().map(animation => animation.finished) ?? []);
}
watch(expanded, async (category, previous, cleanup) => {
  const area = grid.value;
  if (!area) return;
  const lists = area.querySelectorAll<HTMLElement>('.saved-notes');
  const card = area.querySelector<HTMLElement>(`[data-memory-type="${category ?? previous}"]`);
  if (!card) return;
  let cancelled = false;
  cleanup(() => { cancelled = true; card.style.removeProperty('--note-width'); });
  if (category) {
    lists.forEach(list => scrollTops.set(list, list.scrollTop));
    // Lay out the text at its final width so it doesn't rewrap on each frame.
    const text = card.querySelector('.memrow>div');
    if (text) {
      const width = text.getBoundingClientRect().width + area.getBoundingClientRect().width - card.getBoundingClientRect().width;
      card.style.setProperty('--note-width', width + 'px');
    }
  }
  await nextTick();
  if (cancelled) return;
  // Growing the viewport can clamp either list's scroll offset near its end.
  const restore = () => lists.forEach(list => { list.scrollTop = scrollTops.get(list) ?? 0; });
  if (!category) restore();
  await waitForMotion(card);
  if (cancelled) return;
  card.style.removeProperty('--note-width');
  if (!category) {
    // A container breakpoint can start one last row-height transition late
    // in the collapse. All rows in a column share the same minimum height.
    await Promise.all(Array.from(lists, list => waitForMotion(list.firstElementChild)));
    if (!cancelled) restore();
  }
});
function expand(id:MemoryCategory) {
  expanded.value=expanded.value===id?undefined:id;
  reviewing.value=undefined;
}
const detail = computed(() => items.value.find(m=>m.memoryId===detailId.value));
const deleting = shallowRef<AgentMemory>();
const editing = shallowRef<AgentMemory>();
const ready = computed(()=>loaded.value && !loading.value);
const editChanged = computed(()=>!!editing.value && ready.value
  && !sameRecord(items.value.find(m=>m.memoryId===editing.value?.memoryId),editing.value));
let editorSession=0;
const deleteError = ref('');
const removing = computed(() => client.isPending('memory.delete'));
const currentRecord = computed(() => deleting.value && items.value.find(m=>m.memoryId===deleting.value?.memoryId));
const deleteChanged = computed(() => !!deleting.value && loaded.value && !loading.value
  && !sameRecord(currentRecord.value, deleting.value));
function sameRecord(current: AgentMemory | undefined, shown: AgentMemory) {
  return !!current && JSON.stringify(current) === JSON.stringify(shown);
}
const shortDate = new Intl.DateTimeFormat('zh-CN',{month:'long',day:'numeric'}).format;
function status(m: AgentMemory) {
  if (m.disabled) return '已禁用';
  if (m.expiresAtMs != null && m.expiresAtMs <= client.now) return '已过期';
  return scopeLabel(m);
}
function edit(memory?: AgentMemory) {
  if (memory && !ready.value) return;
  editorSession++;
  editing.value=memory;
  detailId.value = '';
  editingId.value = memory?.memoryId ?? '';
  text.value = memory?.text ?? '';
  chatId.value = memory?.chatId ?? sourceChats.value[0]?.chatId ?? '';
  editCategory.value = memory?.category ?? expanded.value ?? 'knowledge';
  knowledge.value = knowledgeDraft(memory);
  scope.value = memory ? copyScope(memory) : chatScope(chatId.value);
  expires.value = memory?.expiresAtMs ? localDateInput(memory.expiresAtMs) : '';
  editorOpen.value = true;
}
function changeChat(id: string) {
  chatId.value = id;
  scope.value = chatScope(id);
}
function clearEditor() {
  editorSession++;
  editing.value=undefined;
  knowledge.value=knowledgeDraft();
  editorOpen.value = false;
  editingId.value = text.value = chatId.value = expires.value = '';
  deleting.value = undefined;
  scope.value = chatScope('');
}
watch([()=>client.snapshot?.connection.accountAlias,()=>client.snapshot?.connection.sessionId,()=>client.snapshot?.connection.identityState], ()=>{
  clearEditor(); detailId.value=query.value=''; expanded.value=reviewing.value=undefined;
});
watch(() => client.snapshot?.data.bodyCount, (count, previous) => { if (typeof count === 'number' && typeof previous === 'number' && count < previous) clearEditor(); });
async function save() {
  if (!chatId.value || !text.value.trim() || busy.value || (editing.value && (!ready.value || editChanged.value))) return;
  if (!withinTextLimit(text.value.trim(), 2000)) { client.error = '内容过长，请精简后保存。'; return; }
  const expiresAtMs = expires.value ? new Date(expires.value).getTime() : null;
  if (expiresAtMs !== null && (!Number.isFinite(expiresAtMs) || expiresAtMs <= Date.now())) { client.error = '请选择未来的时间，或留空。'; return; }
  const draft = () => JSON.stringify([editorSession,editingId.value,chatId.value,text.value,editCategory.value,expires.value,scope.value,knowledge.value]);
  const submitted=draft();
  const stillEditing = () => editorOpen.value && draft()===submitted && (!editing.value || ready.value && !editChanged.value);
  const result = await client.call('memory.save', { ...(editingId.value ? { memoryId: editingId.value } : {}), chatId: chatId.value,
    text:text.value.trim(),category:editCategory.value,expiresAtMs,...scopeParams(scope.value),
    ...knowledgeChanges(editCategory.value,knowledge.value,text.value) }, {stillEditing});
  if (result && editorOpen.value && draft()===submitted) { clearEditor(); client.notify('记忆已保存。'); }
}
function confirmRemoval() {
  if (!detail.value || busy.value || !ready.value) return;
  // Keep the exact record shown for confirmation. A later edit may reuse
  // the same ID, timestamp and text while changing its scope or sources.
  deleting.value = detail.value;
  detailId.value = '';
  deleteError.value = '';
}
async function remove() {
  const shown = deleting.value;
  if (!shown || busy.value || !loaded.value || loading.value || deleteChanged.value) return;
  deleteError.value = '';
  const canRetryDelete = async () => {
    const rows = await latestItems();
    return deleting.value === shown && sameRecord(rows?.find(m=>m.memoryId===shown.memoryId), shown);
  };
  const result = await client.call('memory.delete', { memoryId: shown.memoryId }, {
    canRetryDelete, onMemoryError: message => { if (deleting.value===shown) deleteError.value = message; }
  });
  if (result && deleting.value===shown) {
    deleting.value = undefined;
    client.notify('记忆已删除。');
  }
}
</script>
<template>
  <div class="vx memory">
    <LearningPanel :memories="items" :ready="ready" :collapsed="!!expanded">
      <button class="btn primary" :disabled="!sourceChats.length" @click="edit()"><Icon name="plus"/>添加记忆</button>
    </LearningPanel>
    <div class="sbar"><label><Icon name="search"/><input v-model="query" type="search" aria-label="搜索记忆" placeholder="搜索记忆"/></label></div>
    <p v-if="!loaded || !reviewsLoaded" class="vs-field-help" role="status">{{ loading||reviewsLoading ? '正在加载…' : !client.nativeAvailable ? '请在客户端查看记忆。' : !client.snapshot?.connection.accountAlias ? '请先连接飞书。' : '加载失败，请刷新本机状态。' }}</p>
    <div ref="grid" class="grid" :class="{single:expanded}" @keydown.esc="expanded && !reviewing && expand(expanded)">
      <section v-for="group in sections" :key="group.value" :inert="!!expanded && expanded!==group.value"
        class="card group" :class="{expanded:expanded===group.value}" :data-memory-type="group.value" :aria-label="group.label">
        <header>
          <i><Icon :name="group.icon"/></i><h3>{{group.label}}</h3><small :aria-label="'已保存 '+group.total+' 条'">{{group.total}}</small>
          <button v-if="group.pending.length" class="review-toggle" :aria-expanded="reviewing===group.value"
            :aria-label="group.label+'待确认 '+group.pending.length" @click="reviewing=reviewing===group.value?undefined:group.value">
            <Icon name="clock"/>待确认<b>{{group.pending.length}}</b>
          </button>
          <CommunicationSuggestions v-if="group.value==='preference' && client.snapshot?.communicationAvailable"/>
        </header>
        <MemoryReview v-if="reviewing===group.value&&group.pending.length" :items="group.pending"
          :ready="reviewsLoaded && !reviewsLoading" :latest-proposals="latestProposals" @close="reviewing=undefined"/>
        <div v-show="reviewing!==group.value" :key="query" class="saved-notes" :id="'saved-'+group.value" tabindex="0" :aria-label="group.label+'记忆'">
          <article v-for="m in group.saved" :key="m.memoryId" class="memrow" @click="detailId=m.memoryId">
            <div>
              <MemoryBody :memory="m"/>
              <small><template v-if="m.category==='knowledge'"><span :data-verification="m.verification??'pending'">{{knowledgeMeta(m)}}</span><b>·</b></template>{{status(m)}}<b>·</b>{{shortDate(m.updatedAtMs)}}更新</small>
            </div>
            <button class="quietBtn" :aria-label="'查看'+group.label+'记忆详情'"><Icon name="moreh"/></button>
          </article>
          <div v-if="loaded&&!group.saved.length" class="quiet"><Icon :name="group.icon"/>{{query.trim()?'无匹配记忆':'暂无记忆'}}</div>
        </div>
        <button v-if="group.saved.length>2||expanded===group.value" v-show="reviewing!==group.value"
          class="text expand" :aria-expanded="expanded===group.value" :aria-controls="'saved-'+group.value" @click="expand(group.value)">
          <template v-if="expanded===group.value"><Icon name="back"/>收起</template>
          <template v-else>展开<Icon name="right"/></template>
        </button>
      </section>
    </div>
  </div>
  <MemoryDetail v-if="detail" :key="detail.memoryId" :memory="detail" :ready="ready" :latest-items="latestItems" @close="detailId=''" @edit="edit(detail)"
    @remove="confirmRemoval"/>
  <Modal :open="editorOpen" :title="editingId ? '编辑记忆' : '添加记忆'" @update:open="value => { if (!value) clearEditor() }">
    <form @submit.prevent="save">
      <div v-if="!editingId" class="vs-field">
        <label class="vs-label" for="memory-chat">关联会话</label>
        <ChoiceMenu id="memory-chat" :model-value="chatId" label="关联会话" placeholder="选择关联会话"
          icon="messages" search="搜索会话" :options="sourceChats.map(c=>({value:c.chatId,label:c.name}))"
          @update:model-value="changeChat"/>
      </div>
      <div class="vs-field">
        <label class="vs-label" for="memory-kind">记忆类型</label>
        <ChoiceMenu id="memory-kind" v-model="editCategory" label="记忆类型" :options="memoryOptions"/>
      </div>
      <div class="vs-field">
        <label class="vs-label" for="memory-text">内容</label>
        <textarea id="memory-text" v-model="text" class="vs-input" rows="4" maxlength="2000" required/>
      </div>
      <KnowledgeFields v-if="editCategory==='knowledge'" v-model="knowledge" :text="text" :disabled="busy"/>
      <div class="vs-field">
        <span class="vs-label">应用范围</span>
        <MemoryScopePicker v-model="scope" :chat-id="chatId" :category="editCategory"/>
      </div>
      <div class="vs-field">
        <label class="vs-label" for="memory-expiry">到期时间（选填）</label>
        <input id="memory-expiry" v-model="expires" class="vs-input" type="datetime-local">
      </div>
      <p v-if="editChanged" class="vs-inline-notice" role="alert">这条记忆已更新或删除，请重新打开核对。当前草稿已保留。</p>
      <p v-else-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
      <div class="vs-form-actions">
        <button class="vs-button vs-primary" type="submit" :disabled="busy || !chatId || !text.trim() || !!editing && (!ready || editChanged)">保存记忆</button>
        <button class="vs-button" type="button" @click="clearEditor">取消</button>
      </div>
    </form>
  </Modal>
  <Modal :open="!!deleting" title="删除这条记忆" description="删除本机正文和索引，仅保留防止恢复的记录。已发送的内容不会撤回。"
    @update:open="value => { if (!value && !removing) deleting = undefined }">
    <p v-if="!deleteChanged" class="vs-preserve-text">{{ deleting?.text }}</p>
    <p v-if="!removing && deleteChanged" class="vs-inline-notice" role="alert">{{ currentRecord ? '这条记忆已更新，请重新查看后再删除。' : '这条记忆已不在列表中。' }}</p>
    <p v-else-if="!removing && deleteError" class="vs-inline-notice" role="alert">{{ deleteError }}</p>
    <p v-else-if="!removing && !loaded && !loading" class="vs-inline-notice" role="alert">未能核对记忆，请刷新后再试。</p>
    <div class="vs-form-actions">
      <button v-if="!deleteChanged || removing" class="vs-button vs-danger" type="button" :disabled="busy || !loaded || loading" @click="remove">{{ removing ? '正在删除…' : '删除记忆' }}</button>
      <button v-else-if="currentRecord" class="vs-button vs-primary" type="button" @click="detailId=currentRecord.memoryId; deleting=undefined">查看最新记忆</button>
      <button class="vs-button" type="button" :disabled="removing" @click="deleting=undefined">取消</button>
    </div>
  </Modal>
</template>
