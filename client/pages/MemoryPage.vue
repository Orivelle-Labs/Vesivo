<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { AgentMemory } from '../../shared/agent';
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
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
const groups = [{ kind: 'owner_preference', label: '偏好', icon: 'brain' }, { kind: 'facts', label: '事实与关系', icon: 'document' }];
const editing = computed(() => items.value.find(memory => memory.memoryId === editingId.value));
const deleting = computed(() => items.value.find(memory => memory.memoryId === deleteId.value));
const referenceChats = computed(() => memoryReferenceOptions(client.selectedChats, existingAllowedChatIds.value, client.snapshot?.chats ?? []));
const sourceChats = computed(() => memoryReferenceOptions(client.selectedChats, editingId.value && chatId.value ? [chatId.value] : [], client.snapshot?.chats ?? []));
const kinds: Record<AgentMemory['kind'], string> = { owner_preference: '本人偏好或指令', fact: '事实', relationship: '关系' };
function chatName(id: string) { return client.snapshot?.chats.find(chat => chat.chatId === id)?.name || `未选会话 · ${id}`; }
function groupMemories(group: string) { return memories.value.filter(memory => group === 'owner_preference' ? memory.kind === 'owner_preference' : memory.kind !== 'owner_preference'); }
function edit(memory?: AgentMemory) {
  editingId.value = memory?.memoryId ?? ''; text.value = memory?.text ?? ''; chatId.value = memory?.chatId ?? client.selectedChats[0]?.chatId ?? '';
  kind.value = memory?.kind ?? 'fact'; allowedChatIds.value = [...(memory?.allowedChatIds ?? (chatId.value ? [chatId.value] : []))];
  existingAllowedChatIds.value = [...(memory?.allowedChatIds ?? [])];
  expires.value = memory?.expiresAtMs ? localDateInput(memory.expiresAtMs) : ''; editorOpen.value = true;
}
function clearEditor() { editorOpen.value = false; editingId.value = ''; text.value = ''; allowedChatIds.value = []; existingAllowedChatIds.value = []; expires.value = ''; deleteId.value = ''; }
watch(() => client.snapshot?.connection.accountAlias, clearEditor);
watch(() => client.snapshot?.data.bodyCount, (count, previous) => { if (typeof count === 'number' && typeof previous === 'number' && count < previous) clearEditor(); });
async function save() {
  if (!chatId.value || !text.value.trim()) return;
  if (!withinTextLimit(text.value.trim(), 2000)) { client.error = '记忆内容较长，请缩短到必要事实或偏好后保存。'; return; }
  const expiresAtMs = expires.value ? new Date(expires.value).getTime() : null;
  if (expiresAtMs !== null && (!Number.isFinite(expiresAtMs) || expiresAtMs <= Date.now())) { client.error = '请填写未来的记忆到期时间，或留空。'; return; }
  const result = await client.call('memory.save', { ...(editingId.value ? { memoryId: editingId.value } : {}), chatId: chatId.value, text: text.value.trim(), kind: kind.value, expiresAtMs, allowedChatIds: [...allowedChatIds.value] });
  if (result) { clearEditor(); client.notify('记忆已保存，引用仍受来源和适用范围约束。'); await client.refresh(); }
}
async function remove() {
  if (!deleteId.value) return;
  const result = await client.call('memory.delete', { memoryId: deleteId.value });
  if (result) { deleteId.value = ''; client.notify('这条记忆已删除，重建索引不会恢复它。'); await client.refresh(); }
}
</script>
<template>
  <div class="vs-page-heading"><div><h1>记忆</h1><p>记住重要的事，也始终由你掌握。</p></div><button class="vs-button vs-primary" type="button" :disabled="!client.selectedChats.length || !client.snapshot" @click="edit()"><Icon name="plus" />添加记忆</button></div>
  <label class="vs-search vs-memory-search"><Icon name="search" /><input v-model="query" aria-label="搜索当前页本机记忆" placeholder="搜索当前页记忆"></label>
  <div class="vs-memory-grid"><section v-for="group in groups" :key="group.kind" class="vs-memory-card"><div class="vs-memory-card-top"><span><Icon :name="group.icon" />{{ group.label }}</span><span class="vs-chip neutral">{{ groupMemories(group.kind).length }} 条</span></div><article v-for="memory in groupMemories(group.kind)" :key="memory.memoryId" class="vs-memory-entry"><p class="vs-preserve-text">{{ memory.text }}</p><div class="vs-memory-source"><Icon name="messages" /><span>{{ memory.trust === 'owner' ? '本人在客户端保存' : '第三方会话信息' }} · {{ chatName(memory.chatId) }}</span></div><p class="vs-field-help">{{ dateLabel(memory.updatedAtMs) }} · {{ memory.expiresAtMs && memory.expiresAtMs <= now ? '已过期，停止引用' : memory.expiresAtMs ? `${dateLabel(memory.expiresAtMs)} 到期` : '未设到期时间' }}</p><p class="vs-field-help">可用于 {{ memory.allowedChatIds.length ? memory.allowedChatIds.map(chatName).join('、') : '当前不允许任务引用' }}</p><details class="vs-field-help vs-gap-top"><summary>查看来源与适用范围</summary><p>{{ kinds[memory.kind] }} · {{ memory.trust === 'owner' ? '本人明确保存' : '仅保留为第三方信息，不作为本人偏好或授权' }}</p><p class="vs-break-anywhere">{{ memory.source.messageIds.length ? `来源消息：${memory.source.messageIds.join('、')}` : '来源：客户端保存' }}</p><RouterLink v-if="memory.source.taskId" :to="{ path: '/tasks', query: { task: memory.source.taskId } }" class="vs-inline-link">查看关联任务<Icon name="chevron" /></RouterLink></details><div class="vs-form-actions"><button class="vs-text-action" type="button" :disabled="client.busy" @click="edit(memory)">修正与限制引用</button><button class="vs-text-action" type="button" :disabled="client.busy" @click="deleteId = memory.memoryId"><Icon name="trash" />删除</button></div></article><EmptyState v-if="loaded && !groupMemories(group.kind).length" :icon="group.icon" :title="query ? '没有匹配的记忆' : group.kind === 'owner_preference' ? '尚无长期偏好' : '尚无长期事实'" detail="相关记忆会带有来源、时间和适用范围。你可以随时修正、限制引用或删除。" compact /></section></div>
  <div v-if="total > limit" class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="!offset || loading" @click="load(Math.max(0, offset - limit))">上一页</button><span class="vs-field-help">{{ offset + 1 }}–{{ Math.min(offset + limit, total) }} / {{ total }} · 搜索作用于当前页</span><button class="vs-button vs-button-small" type="button" :disabled="offset + limit >= total || loading" @click="load(offset + limit)">下一页</button></div><p v-if="!loaded" class="vs-field-help">{{ loading ? '正在读取本机记忆…' : !client.nativeAvailable ? '连接原生服务后可查看本机记忆。' : !client.snapshot?.connection.accountAlias ? '连接本人账号后可查看该账号的本机记忆。' : '本机记忆尚未读取，请重新读取状态。' }}</p>
  <div class="vs-empty-note"><Icon name="shield" />记忆保存在本机。任务引用的必要内容可能发送到你已允许的模型服务；记忆不能扩大动作权限或跨会话披露资料。</div>
  <Modal :open="editorOpen" :title="editingId ? '修正与限制记忆' : '添加本机记忆'" description="本人通过客户端保存的内容会记录为本人来源。事实、偏好和关系均不能代替动作授权。" @update:open="value => { if (!value) clearEditor() }"><form @submit.prevent="save"><div v-if="editing?.trust === 'third_party'" class="vs-inline-notice">原记录来自第三方内容。此次修正是你在客户端明确保存，来源会如实更新。</div><div class="vs-field"><label class="vs-label" for="memory-chat">关联会话</label><select id="memory-chat" v-model="chatId" class="vs-input" :disabled="!!editingId" required><option value="" disabled>选择关联会话</option><option v-for="chat in sourceChats" :key="chat.chatId" :value="chat.chatId">{{ chat.name }}{{ chat.selected ? '' : '（当前未选择）' }}</option></select></div><div class="vs-field"><label class="vs-label" for="memory-kind">记忆类型</label><select id="memory-kind" v-model="kind" class="vs-input"><option v-for="(label, value) in kinds" :key="value" :value="value">{{ label }}</option></select></div><div class="vs-field"><label class="vs-label" for="memory-text">内容</label><textarea id="memory-text" v-model="text" class="vs-input" rows="4" maxlength="2000" required></textarea></div><div class="vs-field"><span class="vs-label">允许任务在哪些会话中引用</span><label v-for="chat in referenceChats" :key="chat.chatId" class="vs-consent"><input v-model="allowedChatIds" type="checkbox" :value="chat.chatId"><span>{{ chat.name }}{{ chat.selected ? '' : '（当前未选择，可取消引用）' }}</span></label><p class="vs-field-help">取消勾选可收窄既有引用。新增引用仍需有效会话选择，资料披露仍需当前动作策略允许。</p></div><div class="vs-field"><label class="vs-label" for="memory-expiry">到期时间（可留空）</label><input id="memory-expiry" v-model="expires" class="vs-input" type="datetime-local"></div><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || !chatId || !text.trim()">保存记忆</button><button class="vs-button" type="button" @click="clearEditor">取消</button></div></form></Modal>
  <Modal :open="!!deleteId" title="删除这条记忆" description="删除本机记忆正文与检索条目，保留防止重建恢复的最少记录。已经发送到外部服务的内容不会因此自动撤回。" @update:open="value => { if (!value) deleteId = '' }"><p class="vs-preserve-text">{{ deleting?.text }}</p><div class="vs-form-actions"><button class="vs-button vs-danger" type="button" :disabled="client.busy || !deleting" @click="remove">删除记忆</button><button class="vs-button" type="button" @click="deleteId = ''">取消</button></div></Modal>
</template>
