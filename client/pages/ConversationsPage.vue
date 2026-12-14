<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { MessageView, ReadGrant, MethodMap } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import EmptyState from '../components/EmptyState.vue';
import PolicyDialog from '../components/PolicyDialog.vue';
import { actionLabels, tokenUsageLabels } from '../agent';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const query = ref('');
const activeId = ref('');
const selectedChat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === activeId.value) ?? null);
const selectedPolicy = computed(() => client.snapshot?.agent.policies.find(policy => policy.chatId === activeId.value && !policy.revoked));
const policyOpen = ref(false);
const selectedActionSummary = computed(() => selectedPolicy.value?.actions.map(action => actionLabels[action]).join('、') || '未选择操作');
const policyStatus = computed(() => {
  const p = selectedPolicy.value;
  if (!p) return '未设置策略';
  if (p.takenOver || selectedChat.value?.takenOver) return '本人已接管';
  if (p.expiresAtMs <= now.value) return '策略已到期';
  if (p.modelFingerprint !== client.snapshot?.model?.fingerprint) return '模型已更换，请重新审阅';
  if (!p.enabled) return '策略未启用';
  if (selectedChat.value?.paused || client.snapshot?.runtime.paused) return '活动已暂停';
  return '策略已保存';
});
const visibleChats = computed(() => (client.snapshot?.chats ?? []).filter(chat => chat.name.toLocaleLowerCase().includes(query.value.toLocaleLowerCase())));
const discoveryOpen = ref(false);
const discoveryType = ref<'p2p' | 'group'>('p2p');
const pages = ref<Record<'p2p' | 'group', { started: boolean; hasMore: boolean; token: string | null }>>({
  p2p: { started: false, hasMore: true, token: null }, group: { started: false, hasMore: true, token: null },
});
const draftActions = ref<Record<string, boolean>>({});
const draftExpiry = ref('');
const expiryInput = ref<HTMLInputElement | null>(null);
let expiryEdited = false;
let expiryEditGeneration = 0;
const localMessages = ref<MessageView[]>([]);
const messageTotal = ref(0);
const messageOffset = ref(0);
const messagesLoaded = ref(false);
let accountGeneration = 0;
let messageGeneration = 0;
const grantOpen = ref(false);
const grantChatIds = ref<string[]>([]);
const earliest = ref('');
const expires = ref('');
const maxWindows = ref(2);
const maxMessages = ref(100);
const maxRequests = ref(4);
const intervalSeconds = ref(30);
const grantReviewed = ref(false);
const now = ref(Date.now());
const expiredUnselected = computed(() => {
  const chat = selectedChat.value;
  return !!chat && !chat.selected && typeof chat.expiresAtMs === 'number' && chat.expiresAtMs <= now.value;
});
const clock = setInterval(() => { now.value = Date.now(); }, 30_000);
onBeforeUnmount(() => clearInterval(clock));
const eligibleGrantChats = computed(() => client.selectedChats.filter(chat => client.feishuReady && chat.selectable && !chat.paused
  && chat.decision === 'allowed' && chat.actions.read_context && (!chat.expiresAtMs || chat.expiresAtMs > now.value)));
const actions = [{ key: 'read_context', label: '允许有限读取消息' }];
function toLocalInput(time: number) { return new Date(time - new Date(time).getTimezoneOffset() * 60_000).toISOString().slice(0, 16); }
function syncExpiry() { draftExpiry.value = selectedChat.value?.expiresAtMs ? toLocalInput(selectedChat.value.expiresAtMs) : ''; }
function captureExpiryInput(input = expiryInput.value, edited = false) {
  if (!input) return;
  if (edited || input.value !== draftExpiry.value || input.validity.badInput) {
    draftExpiry.value = input.value;
    expiryEdited = true;
    expiryEditGeneration++;
  }
}
function editExpiry(event: Event) { captureExpiryInput(event.currentTarget as HTMLInputElement, true); }
function formatTime(time: number) { return new Date(time).toLocaleString('zh-CN', { hour12: false }); }
function chatName(chatId: string) { return client.snapshot?.chats.find(chat => chat.chatId === chatId)?.name || '已授权会话'; }
watch([() => selectedChat.value?.chatId, () => selectedChat.value?.permissionRevision], ([chatId], [previousChatId]) => {
  messageGeneration++;
  draftActions.value = { ...(selectedChat.value?.actions ?? {}) };
  if (chatId !== previousChatId) { expiryEdited = false; expiryEditGeneration++; }
  else captureExpiryInput();
  // Toggle replies may update permissionRevision while this field is being edited.
  if (!expiryEdited) syncExpiry();
  localMessages.value = []; messagesLoaded.value = false; messageOffset.value = 0; messageTotal.value = 0;
});
watch(() => client.snapshot?.connection.accountAlias, () => {
  accountGeneration++; messageGeneration++;
  activeId.value = '';
  pages.value = { p2p: { started: false, hasMore: true, token: null }, group: { started: false, hasMore: true, token: null } };
  localMessages.value = []; messagesLoaded.value = false; grantOpen.value = false; policyOpen.value = false;
});
watch(() => client.snapshot?.data.bodyCount, (count, previous) => {
  if (typeof count === 'number' && typeof previous === 'number' && count < previous) {
    messageGeneration++;
    localMessages.value = []; messagesLoaded.value = false; messageOffset.value = 0; messageTotal.value = 0;
  }
});

async function discover() {
  const type = discoveryType.value;
  const alias = client.snapshot?.connection.accountAlias;
  const generation = accountGeneration;
  const page = pages.value[type];
  const result = await client.call('chats.discover', { chatType: type, ...(page.token ? { pageToken: page.token } : {}) });
  if (generation !== accountGeneration || alias !== client.snapshot?.connection.accountAlias) return;
  if (result && typeof result === 'object' && 'page' in result) {
    const p = result.page as { hasMore: boolean; nextPageToken: string | null };
    pages.value[type] = { started: true, hasMore: p.hasMore, token: p.nextPageToken };
  }
}
async function updateChat(overrides: Partial<Omit<MethodMap['chats.update'], 'chatId'>> = {}) {
  const chat = selectedChat.value;
  if (!chat || !chat.selectable) return;
  // Preserve the control's draft before an immediate toggle reply; only saveActions submits it.
  captureExpiryInput();
  const decision = overrides.decision ?? (chat.decision === 'expired' ? 'revoked' : chat.decision);
  const result = await client.call('chats.update', { chatId: chat.chatId, selected: chat.selected,
    paused: chat.paused, marker: chat.marker, actions: chat.actions, expiresAtMs: chat.expiresAtMs,
    ...overrides, decision });
  if (result) client.notify('会话设置已保存。');
  return result;
}
async function saveActions() {
  client.notice = null;
  const refollow = expiredUnselected.value;
  if (!selectedChat.value?.selected && !refollow) return;
  captureExpiryInput();
  if (expiryInput.value?.validity.badInput) { client.error = refollow ? '请完整填写未来到期时间。' : '请完整填写到期时间，或清空。'; return; }
  const expiry = draftExpiry.value ? new Date(draftExpiry.value).getTime() : null;
  if (refollow && expiry === null) { client.error = '重新关注须填写未来到期时间。'; return; }
  if (expiry !== null && (!Number.isFinite(expiry) || expiry <= Date.now())) { client.error = '到期时间须晚于现在。'; return; }
  const chatId = selectedChat.value?.chatId, alias = client.snapshot?.connection.accountAlias, generation = expiryEditGeneration;
  const result = await updateChat({ actions: draftActions.value, expiresAtMs: expiry, decision: 'allowed', ...(refollow ? { selected: true, paused: true } : {}) });
  if (result && chatId === selectedChat.value?.chatId && alias === client.snapshot?.connection.accountAlias && generation === expiryEditGeneration) {
    expiryEdited = false;
    syncExpiry();
  }
}
function openGrant() {
  const time = Date.now();
  grantChatIds.value = selectedChat.value && eligibleGrantChats.value.some(chat => chat.chatId === selectedChat.value?.chatId)
    ? [selectedChat.value.chatId] : eligibleGrantChats.value.map(chat => chat.chatId);
  earliest.value = toLocalInput(time - 24 * 60 * 60_000);
  expires.value = toLocalInput(time + 30 * 60_000);
  maxWindows.value = 2; maxMessages.value = 100; maxRequests.value = 4; intervalSeconds.value = 30;
  grantReviewed.value = false; grantOpen.value = true;
}
async function grant() {
  if (!grantReviewed.value || !grantChatIds.value.length) return;
  const start = Math.floor(new Date(earliest.value).getTime() / 1000);
  const end = new Date(expires.value).getTime();
  if (!Number.isSafeInteger(start) || start <= 0 || start >= Math.floor(Date.now() / 1000) || !Number.isFinite(end) || end <= Date.now()) {
    client.error = '起点须早于现在，到期时间须晚于现在。'; return;
  }
  const result = await client.call('reading.grant', { chatIds: [...grantChatIds.value], earliestReadSec: start,
    expiresAtMs: end, maxWindowsPerChat: maxWindows.value, maxMessagesPerWindow: maxMessages.value,
    maxRequestsPerWindow: maxRequests.value, minIntervalMs: intervalSeconds.value * 1000 });
  if (result) { grantOpen.value = false; client.notify('读取许可已保存。'); }
}
function activeGrant(grant: ReadGrant) { return grant.decision === 'allowed' && grant.expiresAtMs > now.value; }
async function readWindow(grant: ReadGrant, chatId: string) {
  const result = await client.call('reading.run', { grantId: grant.grantId, chatId });
  if (result) client.notify('本次读取已结束。');
}
async function loadMessages(offset = 0) {
  const chatId = selectedChat.value?.chatId;
  if (!chatId) return;
  const alias = client.snapshot?.connection.accountAlias;
  const generation = ++messageGeneration;
  const result = await client.call('data.messages', { chatId, offset, limit: 30 });
  if (generation !== messageGeneration || alias !== client.snapshot?.connection.accountAlias || selectedChat.value?.chatId !== chatId) return;
  if (result && typeof result === 'object' && 'messages' in result && Array.isArray(result.messages)) {
    localMessages.value = result.messages as MessageView[];
    messageTotal.value = 'total' in result && typeof result.total === 'number' ? result.total : localMessages.value.length;
    messageOffset.value = offset; messagesLoaded.value = true;
  }
}
const sourceLabels: Record<string, string> = { peer: '对方', self_unattributed: '本人消息 · 来源待核对', agent_echo: '代理发送 · 已核对', system: '系统事件' };
</script>

<template>
  <div class="vs-page-heading"><h1>会话与授权</h1><button class="vs-button vs-primary" type="button" :disabled="!client.feishuReady" @click="discoveryOpen = true"><Icon name="plus" />选择会话</button></div>
  <div class="vs-split">
    <section class="vs-panel"><div class="vs-list-tools"><label class="vs-search"><Icon name="search" /><input v-model="query" aria-label="搜索已加载的联系人或群聊" placeholder="搜索联系人或群聊"></label></div><div class="vs-choice-list"><template v-for="type in ['p2p', 'group']" :key="type"><div class="vs-list-label">{{ type === 'p2p' ? '联系人' : '群聊' }}</div><button v-for="chat in visibleChats.filter(chat => chat.chatType === type)" :key="chat.chatId" class="vs-chat-choice" :class="{ 'is-selected': chat.chatId === activeId }" type="button" :aria-pressed="chat.chatId === activeId" @click="activeId = chat.chatId"><span class="vs-avatar" :class="{ blue: chat.chatType === 'group' }">{{ (chat.name || '会话').slice(0, 1) }}</span><span>{{ chat.name || '未命名会话' }}<small>{{ !chat.selectable ? '暂不支持' : chat.selected ? (chat.takenOver ? '本人已接管' : chat.paused ? '已选择 · 已暂停' : '已选择') : '未选择' }}</small></span><span v-if="chat.selected" class="vs-dot" :class="{ 'is-inactive': chat.paused }"></span></button></template></div><EmptyState v-if="!visibleChats.length" icon="messages" :title="query ? '没有匹配的会话' : '暂无会话'" :detail="query ? '仅搜索已加载的会话。' : client.feishuReady ? '点击「选择会话」加载列表。' : undefined" compact /><div class="vs-list-footer">已选 {{ client.selectedChats.length }} 个会话</div></section>
    <section v-if="selectedChat" class="vs-panel"><div class="vs-detail-head"><div class="vs-contact-info"><span class="vs-avatar">{{ (selectedChat.name || '会话').slice(0, 1) }}</span><span><h2>{{ selectedChat.name || '未命名会话' }}</h2><p>飞书 · {{ selectedChat.chatType === 'p2p' ? '私聊' : '群聊' }}</p></span></div><span class="vs-chip" :class="{ neutral: !selectedChat.selected || selectedChat.paused }">{{ selectedChat.selected ? (selectedChat.paused ? '已暂停' : '已选择') : '未选择' }}</span></div>
      <div v-if="!selectedChat.selectable" class="vs-detail-block"><div class="vs-inline-notice">{{ selectedChat.unsupportedReason || '仅支持个人私聊和普通群。' }}</div></div>
      <template v-else>
        <div class="vs-detail-block"><div class="vs-row-title"><div><strong>关注这个会话</strong><p>读取消息需另行批准。</p></div><Toggle :model-value="selectedChat.selected" label="关注这个会话" :disabled="client.busy || expiredUnselected" @update:model-value="updateChat({ selected: $event, decision: $event ? 'allowed' : 'revoked' })" /></div><div v-if="selectedChat.selected" class="vs-row-title vs-gap-top"><div><strong>暂停这个会话</strong><p>暂停后会中断当前读取。</p></div><Toggle :model-value="selectedChat.paused" label="暂停这个会话" :disabled="client.isPending('chats.update')" @update:model-value="updateChat({ paused: $event })" /></div><p v-if="expiredUnselected" class="vs-field-help">关注已到期，请设置新期限。重新关注后仍暂停，读取和自动执行需另行批准。</p><div class="vs-permission-grid"><label v-for="action in actions" :key="action.key" class="vs-permission"><input v-model="draftActions[action.key]" type="checkbox" :disabled="(!selectedChat.selected && !expiredUnselected) || client.busy"><span>{{ action.label }}</span></label><div class="vs-permission is-locked"><Icon name="lock" />变更资料权限需确认</div><div class="vs-permission is-locked"><Icon name="lock" />扩大授权范围需确认</div></div><div class="vs-field"><label class="vs-label" for="action-expiry">{{ expiredUnselected ? '新到期时间（必填）' : '关注到期时间（选填）' }}</label><input id="action-expiry" ref="expiryInput" v-model="draftExpiry" @input="editExpiry" @change="editExpiry" class="vs-input" type="datetime-local" :disabled="!selectedChat.selected && !expiredUnselected"></div><div class="vs-form-actions"><button class="vs-button" type="button" :disabled="(!selectedChat.selected && !expiredUnselected) || client.busy" @click="saveActions">{{ expiredUnselected ? '保存并关注' : '保存读取设置与期限' }}</button><button class="vs-button vs-ghost" type="button" :disabled="client.isPending('chats.update')" @click="updateChat({ selected: false, decision: 'denied' })">拒绝此会话</button><button class="vs-button vs-ghost" type="button" :disabled="client.isPending('chats.update')" @click="updateChat({ selected: false, decision: 'revoked' })">撤销本地许可</button></div></div>
        <div class="vs-detail-block"><div class="vs-row-title"><div><strong>显示代回复标识</strong><p>在回复末尾添加「由 Vesivo 代为回复」。</p></div><Toggle :model-value="selectedChat.marker" label="显示代回复标识" :disabled="client.busy" @update:model-value="updateChat({ marker: $event })" /></div></div>
        <div class="vs-detail-block"><div class="vs-section-heading"><h2>自动执行策略</h2><button class="vs-text-action" type="button" :disabled="!selectedChat.selected || client.busy" @click="policyOpen = true">{{ selectedPolicy ? '审阅与调整' : '设置策略' }}<Icon name="chevron" /></button></div><span class="vs-chip neutral">{{ policyStatus }}</span><template v-if="selectedPolicy"><p class="vs-field-help">有效至 {{ formatTime(selectedPolicy.expiresAtMs) }}</p><p class="vs-field-help">{{ selectedActionSummary }}</p><div class="vs-usage-line"><span>模型回合 {{ selectedPolicy.usage.modelCalls }}/{{ selectedPolicy.budget.maxModelCalls }}</span><span>工具 {{ selectedPolicy.usage.toolCalls }}/{{ selectedPolicy.budget.maxToolCalls }}</span><span v-for="label in tokenUsageLabels(selectedPolicy.usage, selectedPolicy.budget.maxTokens)" :key="label">{{ label }}</span><span>外部动作 {{ selectedPolicy.usage.writes }}/{{ selectedPolicy.budget.maxWrites }}</span></div><div class="vs-form-actions"><button class="vs-button vs-ghost" type="button" :disabled="client.isPending('agent.policy.revoke')" @click="client.call('agent.policy.revoke', { policyId: selectedPolicy.policyId })">撤销自动策略</button></div></template><p v-else class="vs-field-help">先批准读取，再设置允许的操作和预算。</p></div>
        <div class="vs-detail-block"><div class="vs-section-heading"><h2>有限读取许可</h2><button class="vs-text-action" type="button" :disabled="!eligibleGrantChats.length || client.busy" @click="openGrant">批准读取范围<Icon name="plus" /></button></div><details class="vs-field-help"><summary>读取范围和计次规则</summary><p>历史消息仅作参考，不会触发回复。分页只计消息请求和应用重试，不含身份核对和组件内部请求。失败、取消、重启或唤醒均不重置额度。</p></details><div v-for="grant in (client.snapshot?.readGrants ?? []).filter(g => g.chatIds.includes(selectedChat!.chatId))" :key="grant.grantId" class="vs-grant-card"><div class="vs-row-title"><strong>{{ activeGrant(grant) ? '已批准读取' : '已结束或撤销' }}</strong><button class="vs-text-action" type="button" :disabled="!activeGrant(grant) || client.isPending('reading.revoke')" @click="client.call('reading.revoke', { grantId: grant.grantId })">撤销</button></div><p>起点 {{ formatTime(grant.earliestReadSec * 1000) }}<br>到期 {{ formatTime(grant.expiresAtMs) }}</p><p>每会话限读 {{ grant.maxWindowsPerChat }} 次 · 每次最多 {{ grant.maxMessagesPerWindow }} 条、{{ grant.maxRequestsPerWindow }} 次分页请求 · 间隔至少 {{ grant.minIntervalMs / 1000 }} 秒</p><div v-for="usage in grant.usage.filter(item => item.chatId === selectedChat!.chatId)" :key="usage.chatId" class="vs-grant-usage"><span>已用 {{ usage.windowsUsed }}/{{ grant.maxWindowsPerChat }} 次 · 分页请求 {{ usage.requestsUsed }} 次</span><button class="vs-button vs-button-small" type="button" :disabled="!client.feishuReady || !activeGrant(grant) || usage.windowsUsed >= grant.maxWindowsPerChat || client.snapshot?.runtime.paused || selectedChat.paused || client.isPending('reading.run')" @click="readWindow(grant, usage.chatId)">读取一次</button></div></div><EmptyState v-if="!(client.snapshot?.readGrants ?? []).some(g => g.chatIds.includes(selectedChat!.chatId))" icon="shield" title="尚未批准读取" compact /></div>
        <div class="vs-detail-block"><div class="vs-section-heading"><h2>本机消息</h2><button class="vs-text-action" type="button" :disabled="client.isPending('data.messages')" @click="loadMessages()">查看消息<Icon name="chevron" /></button></div><div v-if="messagesLoaded && localMessages.length" class="vs-chat-preview"><article v-for="message in localMessages" :key="message.messageId" class="vs-message" :class="{ outgoing: ['agent_echo', 'self_unattributed'].includes(message.source) }"><div class="vs-message-name">{{ sourceLabels[message.source] || '消息' }} · {{ formatTime(message.createTimeMs) }}</div><div class="vs-message-bubble">{{ message.text ?? (message.bodyDeleted ? '正文已删除' : `仅保存 ${message.msgType} 元数据`) }}</div><div class="vs-message-provenance">{{ message.baseline ? '历史消息 · 仅供参考' : message.eligibleForReply ? '新消息 · 回复需授权' : '不自动回复' }}</div></article></div><EmptyState v-else-if="messagesLoaded" icon="messages" title="暂无本机消息" compact /><p v-else class="vs-field-help">仅查看本机记录，不从飞书读取。</p><div v-if="messagesLoaded && messageTotal > 30" class="vs-form-actions"><button class="vs-button vs-button-small" :disabled="messageOffset === 0 || client.busy" type="button" @click="loadMessages(Math.max(0, messageOffset - 30))">上一页</button><span class="vs-field-help">{{ messageOffset + 1 }}–{{ Math.min(messageOffset + 30, messageTotal) }} / {{ messageTotal }}</span><button class="vs-button vs-button-small" :disabled="messageOffset + 30 >= messageTotal || client.busy" type="button" @click="loadMessages(messageOffset + 30)">下一页</button></div></div>
      </template>
      <div class="vs-detail-footer"><span class="vs-field-help"><Icon name="hand" />本人消息来源不明时，代理会暂停。</span><button class="vs-button" type="button" :disabled="!selectedChat.selected || client.isPending('agent.takeover') || ((selectedChat.takenOver || selectedPolicy?.takenOver) && !client.canRunAgent)" @click="client.call('agent.takeover', { chatId: selectedChat.chatId, takenOver: !(selectedChat.takenOver || selectedPolicy?.takenOver) })"><Icon :name="selectedChat.takenOver || selectedPolicy?.takenOver ? 'play' : 'hand'" />{{ selectedChat.takenOver || selectedPolicy?.takenOver ? '继续交给代理' : '我来处理' }}</button></div>
    </section>
    <section v-else class="vs-panel"><EmptyState icon="messages" :title="client.feishuReady ? '选择会话查看授权' : '连接飞书后可选择会话'"><button v-if="!client.feishuReady" class="vs-button vs-primary" type="button" @click="client.connectionOpen = true">连接飞书</button></EmptyState></section>
  </div>

  <PolicyDialog :open="policyOpen" :chat-id="activeId" @update:open="policyOpen = $event" />

  <Modal :open="discoveryOpen" title="选择会话" description="仅加载会话列表，不读取消息或启用代理。" @update:open="discoveryOpen = $event"><div class="vs-tabs vs-gap-top"><button class="vs-tab" :class="{ 'is-active': discoveryType === 'p2p' }" type="button" @click="discoveryType = 'p2p'">联系人</button><button class="vs-tab" :class="{ 'is-active': discoveryType === 'group' }" type="button" @click="discoveryType = 'group'">普通群</button></div><p class="vs-field-help">仅支持个人私聊和普通群。授权绑定账号和会话 ID。</p><div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !pages[discoveryType].hasMore" @click="discover">{{ client.isPending('chats.discover') ? '正在加载…' : pages[discoveryType].started ? '加载下一页' : '加载列表' }}</button><button class="vs-button" type="button" @click="discoveryOpen = false">返回列表</button></div><p v-if="pages[discoveryType].started && !pages[discoveryType].hasMore" class="vs-field-help">已加载完毕，部分飞书会话可能未列出。</p></Modal>

  <Modal :open="grantOpen" title="批准读取范围" description="仅允许读取所选会话，不能发送、回复或下载附件。" wide @update:open="grantOpen = $event"><form @submit.prevent="grant"><div class="vs-field"><span class="vs-label">会话</span><label v-for="chat in eligibleGrantChats" :key="chat.chatId" class="vs-consent"><input v-model="grantChatIds" type="checkbox" :value="chat.chatId"><span>{{ chat.name || '未命名会话' }}</span></label></div><div class="vs-two-columns"><div class="vs-field"><label class="vs-label" for="read-earliest">最早消息时间</label><input id="read-earliest" v-model="earliest" class="vs-input" type="datetime-local" required></div><div class="vs-field"><label class="vs-label" for="read-expires">许可到期时间</label><input id="read-expires" v-model="expires" class="vs-input" type="datetime-local" required></div><div class="vs-field"><label class="vs-label" for="read-windows">每个会话的读取次数上限</label><input id="read-windows" v-model.number="maxWindows" class="vs-input" type="number" min="1" max="100" step="1" required></div><div class="vs-field"><label class="vs-label" for="read-messages">每次最多读取条数</label><input id="read-messages" v-model.number="maxMessages" class="vs-input" type="number" min="1" max="1000" step="1" required></div><div class="vs-field"><label class="vs-label" for="read-requests">每次读取的分页请求上限（含重试）</label><input id="read-requests" v-model.number="maxRequests" class="vs-input" type="number" min="1" max="100" step="1" required></div><div class="vs-field"><label class="vs-label" for="read-interval">同一会话最短间隔（秒）</label><input id="read-interval" v-model.number="intervalSeconds" class="vs-input" type="number" min="1" max="86400" step="1" required></div></div><div class="vs-inline-notice">{{ grantChatIds.map(chatName).join('、') || '尚未选择会话' }} · 每个会话共 {{ maxWindows }} 次，每次最多 {{ maxMessages }} 条、{{ maxRequests }} 次分页请求。<br>应用重试计入分页额度，身份核对及组件内部请求除外。失败或取消不退还次数。首次读取的历史消息不会触发回复。</div><label class="vs-consent vs-gap-top"><input v-model="grantReviewed" type="checkbox"><span>我已核对会话、时间范围和读取上限。</span></label><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="!grantReviewed || !grantChatIds.length || client.busy">保存许可，不立即读取</button><button class="vs-button" type="button" @click="grantOpen = false">取消</button></div></form></Modal>
</template>
