<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import LearningPanel from '../components/LearningPanel.vue';
import type { AgentMemory } from '../../shared/agent';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import { useClientStore } from '../stores/client';
import { dateLabel, localDateInput, memoryReferenceOptions, withinTextLimit } from '../agent';
import { useLocalPage } from '../composables/useLocalPage';
const client = useClientStore();
const query = ref(''), editorOpen = ref(false), editingId = ref(''), text = ref(''), chatId = ref(''), kind = ref<AgentMemory['kind']>('fact');
const expires = ref(''), allowedChatIds = ref<string[]>([]), deleteId = ref(''), now = ref(Date.now());
const existingAllowedChatIds = ref<string[]>([]);
const clock = setInterval(() => { now.value = Date.now(); }, 30000); onBeforeUnmount(() => clearInterval(clock));
const { items, offset, total, loaded, loading, limit, load } = useLocalPage<AgentMemory>('memory.list', 'memories', 'memoryCount');
const memories = computed(() => items.value.filter(memory => memory.text.toLocaleLowerCase().includes(query.value.toLocaleLowerCase())));
const groups = [
  {kind:'knowledge',label:'知识',icon:'openbook'}, {kind:'experience',label:'经验',icon:'light'},
  {kind:'habit',label:'习惯',icon:'repeat'}, {kind:'style',label:'交流风格',icon:'messages'},
];
const refQuery=ref(''),detailId=ref('');
const detail=computed(()=>items.value.find(m=>m.memoryId===detailId.value));
const shortDate=(ms:number)=>new Intl.DateTimeFormat('zh-CN',{month:'long',day:'numeric'}).format(ms);
const category=(m:AgentMemory)=>m.category??(m.kind==='owner_preference'?m.source.type==='reply_review'?'experience':'habit':'knowledge');
const allowedChoices=computed(()=>referenceChats.value.filter(c=>allowedChatIds.value.includes(c.chatId)||refQuery.value.trim()&&c.name.includes(refQuery.value.trim())).slice(0,50));
function manage(m:AgentMemory,action:'confirm'|'disable'|'enable'|'global'|'chat'){
  return client.call('memory.manage',{memoryId:m.memoryId,action});
}
const editing = computed(() => items.value.find(memory => memory.memoryId === editingId.value));
const deleting = computed(() => items.value.find(memory => memory.memoryId === deleteId.value));
const referenceChats = computed(() => memoryReferenceOptions(client.selectedChats, existingAllowedChatIds.value, client.snapshot?.chats ?? []));
const sourceChats = computed(() => memoryReferenceOptions(client.selectedChats, editingId.value && chatId.value ? [chatId.value] : [], client.snapshot?.chats ?? []));
const kinds: Record<AgentMemory['kind'], string> = { owner_preference: '本人偏好或指令', fact: '事实', relationship: '关系' };
const kindOptions=(Object.keys(kinds) as AgentMemory['kind'][]).map(value=>({value,label:kinds[value]}));
function chatName(id: string) { return client.snapshot?.chats.find(chat => chat.chatId === id)?.name || `未选会话 · ${id}`; }
function groupMemories(group: string) { return memories.value.filter(memory => category(memory)===group); }
function edit(memory?: AgentMemory) {
  refQuery.value='';editingId.value = memory?.memoryId ?? ''; text.value = memory?.text ?? ''; chatId.value = memory?.chatId ?? client.selectedChats[0]?.chatId ?? '';
  kind.value = memory?.kind ?? 'fact'; allowedChatIds.value = [...(memory?.allowedChatIds ?? (chatId.value ? [chatId.value] : []))];
  existingAllowedChatIds.value = [...(memory?.allowedChatIds ?? [])];
  expires.value = memory?.expiresAtMs ? localDateInput(memory.expiresAtMs) : ''; editorOpen.value = true;
}
function clearEditor() { editorOpen.value = false; editingId.value = ''; text.value = ''; allowedChatIds.value = []; existingAllowedChatIds.value = []; expires.value = ''; deleteId.value = ''; }
watch(() => client.snapshot?.connection.accountAlias, clearEditor);
watch(() => client.snapshot?.data.bodyCount, (count, previous) => { if (typeof count === 'number' && typeof previous === 'number' && count < previous) clearEditor(); });
async function save() {
  if (!chatId.value || !text.value.trim()) return;
  if (!withinTextLimit(text.value.trim(), 2000)) { client.error = '内容过长，请精简后保存。'; return; }
  const expiresAtMs = expires.value ? new Date(expires.value).getTime() : null;
  if (expiresAtMs !== null && (!Number.isFinite(expiresAtMs) || expiresAtMs <= Date.now())) { client.error = '请选择未来的时间，或留空。'; return; }
  const result = await client.call('memory.save', { ...(editingId.value ? { memoryId: editingId.value } : {}), chatId: chatId.value, text: text.value.trim(), kind: kind.value, expiresAtMs, allowedChatIds: [...allowedChatIds.value] });
  if (result) { clearEditor(); client.notify('记忆已保存。'); await client.refresh(); }
}
async function remove() {
  if (!deleteId.value) return;
  const result = await client.call('memory.delete', { memoryId: deleteId.value });
  if (result) { deleteId.value = ''; client.notify('记忆已删除。'); await client.refresh(); }
}
</script>
<template>
  <div class="vx memory">
    <LearningPanel>
      <button class="btn primary" :disabled="!client.selectedChats.length || !client.snapshot" @click="edit()"><Icon name="plus"/>添加记忆</button>
    </LearningPanel>
    <div class="sbar"><label><Icon name="search"/><input v-model="query" type="search" aria-label="搜索记忆" :placeholder="total>limit?'搜索当前页记忆':'搜索记忆'"/></label></div>
    <div class="grid">
      <section v-for="(group,i) in groups" :key="group.kind" class="card group" :class="'color'+i">
        <header><i><Icon :name="group.icon"/></i><h3>{{group.label}}</h3><small>{{groupMemories(group.kind).length}}</small></header>
        <article v-for="m in groupMemories(group.kind)" :key="m.memoryId" class="memrow">
          <div>
            <p class="vs-preserve-text">{{m.text}}</p>
            <small>{{chatName(m.chatId)}}<b>·</b>{{shortDate(m.updatedAtMs)}}<template v-if="m.disabled||m.pending||m.scope==='global'||(m.expiresAtMs&&m.expiresAtMs<=now)"><b>·</b>{{m.disabled?'已禁用':m.expiresAtMs&&m.expiresAtMs<=now?'已过期':m.pending?(m.conflict?'冲突待核对':'待核对'):'全局'}}</template></small>
          </div>
          <button class="quietBtn" :aria-label="'查看'+group.label+'记忆'" @click="detailId=m.memoryId"><Icon name="moreh"/></button>
        </article>
        <div v-if="loaded&&!groupMemories(group.kind).length" class="quiet"><Icon :name="group.icon"/>{{query?'无匹配记忆':'暂无记忆'}}</div>
      </section>
    </div>
  </div>
  <Modal :open="!!detail" title="记忆详情" @update:open="detailId=''">
    <div v-for="m in detail?[detail]:[]" :key="m.memoryId" class="vs-memory-entry">
        <p class="vs-preserve-text">{{m.text}}</p>
        <div class="vs-memory-source"><span>{{m.disabled?'已禁用':m.pending?(m.conflict?'冲突待核对':'待核对'):m.scope==='global'?'全局':m.allowedChatIds.length>1?'项目':m.allowedChatIds.length?'会话':'仅保存'}} · {{chatName(m.chatId)}}</span></div>
        <details class="vs-field-help vs-gap-top"><summary>查看来源</summary>
          <p>{{m.trust==='owner'?'本人核对':m.source.type==='scheduled'?'定期总结':m.source.type==='reply_review'?'回复复盘':'来自会话'}} · {{dateLabel(m.updatedAtMs)}}</p>
          <p v-if="m.expiresAtMs">{{m.expiresAtMs<=now?'已过期':dateLabel(m.expiresAtMs)+' 到期'}}</p>
          <p>{{m.scope==='global'?'全局习惯与风格':m.allowedChatIds.map(chatName).join('、')}}</p>
          <p class="vs-break-anywhere">{{m.source.messageIds.join('、')}}</p>
        </details>
        <div class="vs-form-actions">
          <button class="vs-text-action" v-if="m.pending && !m.disabled" :disabled="client.busy" @click="manage(m,'confirm')">确认采用</button>
          <button class="vs-text-action" v-if="m.scope==='global'" :disabled="client.busy" @click="manage(m,'chat')">仅本会话</button>
          <button class="vs-text-action" v-else-if="m.category && ['habit','style'].includes(m.category) && !m.disabled && m.kind==='owner_preference'" :disabled="client.busy" @click="manage(m,'global')">确认全局使用</button>
          <button class="vs-text-action" :disabled="client.busy" @click="manage(m,m.disabled?'enable':'disable')">{{m.disabled?'启用':'禁用'}}</button>
          <button class="vs-text-action" :disabled="client.busy" @click="detailId='';edit(m)" >编辑</button>
          <button class="vs-text-action" :disabled="client.busy" @click="detailId='';deleteId=m.memoryId" >删除</button>
        </div>
    </div>
  </Modal>
  <div v-if="total > limit" class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="!offset || loading" @click="load(Math.max(0, offset - limit))">上一页</button><span class="vs-field-help">{{ offset + 1 }}–{{ Math.min(offset + limit, total) }} / {{ total }}</span><button class="vs-button vs-button-small" type="button" :disabled="offset + limit >= total || loading" @click="load(offset + limit)">下一页</button></div><p v-if="!loaded" class="vs-field-help">{{ loading ? '正在加载…' : !client.nativeAvailable ? '请在客户端查看记忆。' : !client.snapshot?.connection.accountAlias ? '请先连接飞书。' : '加载失败，请刷新本机状态。' }}</p>
  <Modal :open="editorOpen" :title="editingId ? '编辑记忆' : '添加记忆'" description="保存后来源记为本人。记忆不会授予操作权限。" @update:open="value => { if (!value) clearEditor() }"><form @submit.prevent="save"><div v-if="editing?.trust === 'third_party'" class="vs-inline-notice">保存后按你的修改引用。</div><div class="vs-field"><label class="vs-label" for="memory-chat">关联会话</label><ChoiceMenu id="memory-chat" v-model="chatId" :disabled="!!editingId" label="关联会话" placeholder="选择关联会话" icon="messages" search="搜索会话" :options="sourceChats.map(c=>({value:c.chatId,label:c.name+(c.selected?'':'（当前未选择）')}))"/></div><div class="vs-field"><label class="vs-label" for="memory-kind">记忆类型</label><ChoiceMenu id="memory-kind" v-model="kind" label="记忆类型" :options="kindOptions"/></div><div class="vs-field"><label class="vs-label" for="memory-text">内容</label><textarea id="memory-text" v-model="text" class="vs-input" rows="4" maxlength="2000" required></textarea></div><div class="vs-field"><span class="vs-label">项目范围 · 允许引用的会话</span><input v-model="refQuery" type="search" class="vs-input" placeholder="查找同项目会话" aria-label="查找同项目会话"><label v-for="chat in allowedChoices" :key="chat.chatId" class="vs-consent"><input v-model="allowedChatIds" type="checkbox" :value="chat.chatId"><span>{{ chat.name }}{{ chat.selected ? '' : '（已排除或不可用，可取消引用）' }}</span></label><p class="vs-field-help">只能新增未排除的会话。对外分享仍需授权。</p></div><div class="vs-field"><label class="vs-label" for="memory-expiry">到期时间（选填）</label><input id="memory-expiry" v-model="expires" class="vs-input" type="datetime-local"></div><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !chatId || !text.trim()">保存记忆</button><button class="vs-button" type="button" @click="clearEditor">取消</button></div></form></Modal>
  <Modal :open="!!deleteId" title="删除这条记忆" description="删除本机正文和索引，仅保留防止恢复的记录。已发送的内容不会撤回。" @update:open="value => { if (!value) deleteId = '' }"><p class="vs-preserve-text">{{ deleting?.text }}</p><div class="vs-form-actions"><button class="vs-button vs-danger" type="button" :disabled="client.busy || !deleting" @click="remove">删除记忆</button><button class="vs-button" type="button" @click="deleteId = ''">取消</button></div></Modal>
</template>
