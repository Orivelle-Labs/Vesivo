<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { Chat, MessageView, ReadGrant, MethodMap } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import EmptyState from '../components/EmptyState.vue';
import PolicyDialog from '../components/PolicyDialog.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import { actionLabels, tokenUsageLabels } from '../agent';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const query = ref('');
const activeId = ref('');
const pendingReplies = computed(() => client.pendingApprovals.filter(a => a.toolName === 'messages_reply'));
const chatReplies = computed(() => pendingReplies.value.filter(a => a.chatId === activeId.value));
const pendingChatIds = computed(() => new Set(pendingReplies.value.map(a => a.chatId)));
const selectedChat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === activeId.value) ?? null);
const globalPolicyOpen = ref(false);
const globalPolicy = computed(() => client.snapshot?.agent.defaultPolicy);
const globalGrant = computed(() => client.snapshot?.readGrants.find(g => g.scope === 'global' && g.decision !== 'revoked'));
const inboxOpen = ref(false);
const drafts = ref(false);
const inboxConfirmed = ref(false);
const inboxOn = computed(() => globalGrant.value?.automatic && activeGrant(globalGrant.value));
const inboxState = computed(() => client.snapshot?.runtime.inbox);
const inboxStatus = computed(() => {
  if (!client.feishuReady) return '请恢复飞书登录';
  if (client.snapshot?.runtime.paused || client.snapshot?.runtime.sleeping) return '收信已暂停';
  if (inboxState.value?.error) return inboxState.value.error;
  return inboxState.value?.lastReadMs ? '最近检查 ' + formatTime(inboxState.value.lastReadMs) : '正在检查新消息…';
});
watch([() => client.snapshot?.connection.accountAlias, () => client.snapshot?.model?.fingerprint, inboxOpen], () => {
  drafts.value = false; inboxConfirmed.value = false;
}, { flush: 'sync' });
watch(drafts, () => { inboxConfirmed.value = false; }, { flush: 'sync' });
async function startInbox() {
  if (!inboxConfirmed.value || !client.feishuReady || (drafts.value && !client.canRunAgent)) return;
  const result = await client.call('reading.inbox', { confirm: true, drafts: drafts.value,
    modelFingerprint: drafts.value ? client.snapshot?.model?.fingerprint ?? null : null });
  if (result) { inboxOpen.value = false; if (!client.snapshot?.runtime.paused) client.notify('已开启收集。'); }
}
const chatPolicy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === activeId.value));
const selectedPolicy = computed(() => chatPolicy.value?.revoked ? null : chatPolicy.value);
const localPolicy = computed(() => !!chatPolicy.value && !chatPolicy.value.inherited);
const localRead = computed(() => selectedChat.value?.readMode !== 'inherit');
const readCount = computed(() => client.selectedChats.filter(c => c.readMode === 'inherit').length);
const customIds = computed(() => new Set(client.snapshot?.agent.policies.filter(p => !p.inherited).map(p => p.chatId)));
const custom = (c: Chat) => c.selected && (c.readMode && c.readMode !== 'inherit' || customIds.value.has(c.chatId));
const activeGrants = computed(() => (client.snapshot?.readGrants ?? []).filter(g => g.chatIds.includes(activeId.value) && activeGrant(g)));
const legacyPermission = computed(() => !selectedChat.value?.readMode || selectedChat.value.expiresAtMs != null);
const globalStatus = computed(() => {
  const p = globalPolicy.value;
  if (!p) return '未设置';
  if (p.expiresAtMs <= now.value) return '已到期';
  if (p.modelFingerprint !== client.snapshot?.model?.fingerprint) return '模型已变更，请重新审阅';
  if (!p.enabled || !p.modelConsent) return '已停用';
  if (client.snapshot?.runtime.paused) return '全部停止';
  if (!client.snapshot?.agent.enabled) return inboxOn.value && client.feishuReady ? '已暂停 · 仍收集消息' : '处理已暂停';
  if (!globalGrant.value || !activeGrant(globalGrant.value)) return '仅限单独获准读取的会话';
  return '有效至 ' + formatTime(p.expiresAtMs);
});
const policyOpen = ref(false);
const selectedActionSummary = computed(() => selectedPolicy.value?.actions.map(action => actionLabels[action]).join('、') || '未选择操作');
const policyStatus = computed(() => {
  const p = selectedPolicy.value;
  if (!p) return '未设置策略';
  if (p.takenOver || selectedChat.value?.takenOver) return p.autoUntil ? '本人回复后暂缓起草' : '我来处理';
  if (p.expiresAtMs <= now.value) return '策略已到期';
  if (p.modelFingerprint !== client.snapshot?.model?.fingerprint) return '模型已更换，请重新审阅';
  if (!p.enabled || !p.modelConsent) return '策略未启用';
  if (selectedChat.value?.paused || client.snapshot?.runtime.paused) return '活动已暂停';
  if (p.readBlocked || !activeGrants.value.some(g => g.grantId === p.readGrantId)) return '等待读取权限';
  if (!client.snapshot?.agent.enabled) return '代理未启用';
  return '策略已保存';
});
const category = ref<'new' | 'p2p' | 'group' | 'excluded' | 'custom'>('new');
const excluded = (chat: Chat) => chat.selectable && !chat.selected;
const chats = computed(() => client.snapshot?.chats ?? []);
const filters = computed(() => ([
  { key: 'new', label: '新动态', count: client.newChats.length },
  { key: 'p2p', label: '联系人', count: chats.value.filter(c => c.chatType === 'p2p' && c.selectable).length },
  { key: 'group', label: '群聊', count: chats.value.filter(c => c.chatType === 'group' && c.selectable).length },
  { key: 'excluded', label: '已排除', count: chats.value.filter(excluded).length },
  { key: 'custom', label: '单独设置', count: chats.value.filter(custom).length },
] as const));
const limit = ref(30);
watch([category, query], () => { limit.value = 30; });
const showingRecent = computed(() => category.value === 'new' && !query.value.trim()
  && !client.newChats.length && !!client.recentChats.length);
const matching = computed(() => {
  const match = query.value.trim().toLocaleLowerCase();
  if (showingRecent.value) return client.recentChats;
  if (category.value === 'new' && !match) return [...client.newChats].sort((a,b) => b.activity!.atMs - a.activity!.atMs);
  return chats.value.filter(c => c.selectable && c.name.toLocaleLowerCase().includes(match)
    && (category.value === 'new' || (category.value === 'excluded' ? excluded(c) : category.value === 'custom' ? custom(c) : c.chatType === category.value)));
});
const groups = computed(() => {
  const found = matching.value.slice(0,limit.value);
  return [
    { title: '联系人', rows: found.filter(c => c.chatType === 'p2p') },
    { title: '群聊', rows: found.filter(c => c.chatType === 'group') },
  ].filter(section => section.rows.length);
});
function chatStatus(chat: Chat) {
  if (!chat.selectable) return '暂不支持';
  if (excluded(chat)) return '已排除';
  if (chat.decision === 'expired') return '许可已到期';
  if (chat.takenOver) return '本人已接管';
  return chat.paused ? '已暂停' : custom(chat) ? '单独设置' : '未排除';
}
watch([groups, category, query], () => {
  if (!groups.value.some(group => group.rows.some(c => c.chatId === activeId.value))) activeId.value = '';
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
let messageGeneration = 0;
const grantOpen = ref(false);
const grantTarget = ref<Chat | null>(null);
const grantTitle = computed(() => grantTarget.value ? '单独读取 · ' + grantTarget.value.name : '收集范围');
const earliest = ref('');
const expires = ref('');
const maxWindows = ref(2);
const maxMessages = ref(100);
const maxRequests = ref(4);
const intervalSeconds = ref(30);
const grantReviewed = ref(false);
const now = ref(Date.now());
const needsRenewal = (chat: Chat) => !chat.selected && typeof chat.expiresAtMs === 'number' && chat.expiresAtMs <= now.value;
const expiredUnselected = computed(() => !!selectedChat.value && needsRenewal(selectedChat.value));
const clock = setInterval(() => { now.value = Date.now(); }, 30_000);
onBeforeUnmount(() => clearInterval(clock));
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
  messageGeneration++;
  activeId.value = '';
  category.value = 'new'; query.value = '';
  localMessages.value = []; messagesLoaded.value = false; grantOpen.value = false; policyOpen.value = false; globalPolicyOpen.value = false; grantTarget.value = null;
});
watch(() => client.snapshot?.data.bodyCount, (count, previous) => {
  if (typeof count === 'number' && typeof previous === 'number' && count < previous) {
    messageGeneration++;
    localMessages.value = []; messagesLoaded.value = false; messageOffset.value = 0; messageTotal.value = 0;
  }
});

async function setExcluded(value: boolean, chat = selectedChat.value) {
  if (!chat?.selectable || client.busy || needsRenewal(chat)) return;
  const result = await updateChat({ selected: !value, decision: value ? 'denied' : 'allowed', actions: {} }, chat);
  if (!result) return;
  client.notify(value ? '已排除，读取和自动执行已停止。' : '已解除排除，跟随当前全局设置。');
  if (selectedChat.value?.chatId === chat.chatId) {
    grantOpen.value = false; policyOpen.value = false;
    expiryEdited = false; syncExpiry();
    if (!value && category.value === 'excluded') activeId.value = '';
  }
}
async function updateChat(overrides: Partial<Omit<MethodMap['chats.update'], 'chatId'>> = {}, chat = selectedChat.value) {
  if (!chat || !chat.selectable) return;
  // Preserve the control's draft before an immediate toggle reply; only saveActions submits it.
  if (chat.chatId === activeId.value) captureExpiryInput();
  const decision = overrides.decision ?? (chat.decision === 'expired' ? 'revoked' : chat.decision);
  const result = await client.call('chats.update', { chatId: chat.chatId, selected: chat.selected,
    paused: chat.paused, marker: chat.marker, actions: chat.actions, expiresAtMs: chat.expiresAtMs,
    ...(overrides.actions === undefined && (chat.readMode === 'inherit' || chat.readMode === 'off') ? { readMode: chat.readMode } : {}),
    ...overrides, decision });
  if (result && overrides.readMode === undefined) client.notify('会话设置已保存。');
  return result;
}
async function saveActions() {
  client.notice = null;
  const refollow = expiredUnselected.value;
  if (!selectedChat.value?.selected && !refollow) return;
  captureExpiryInput();
  if (expiryInput.value?.validity.badInput) { client.error = refollow ? '请完整填写未来到期时间。' : '请完整填写到期时间，或清空。'; return; }
  const expiry = draftExpiry.value ? new Date(draftExpiry.value).getTime() : null;
  if (refollow && expiry === null) { client.error = '解除排除须填写未来到期时间。'; return; }
  if (expiry !== null && (!Number.isFinite(expiry) || expiry <= Date.now())) { client.error = '到期时间须晚于现在。'; return; }
  const chatId = selectedChat.value?.chatId, alias = client.snapshot?.connection.accountAlias, generation = expiryEditGeneration;
  const result = await updateChat({ actions: draftActions.value, expiresAtMs: expiry, decision: 'allowed', ...(refollow ? { selected: true, paused: true } : {}) });
  if (result && chatId === selectedChat.value?.chatId && alias === client.snapshot?.connection.accountAlias && generation === expiryEditGeneration) {
    expiryEdited = false;
    syncExpiry();
  }
}
function openGrant(chat: Chat | null) {
  client.error = null;
  const time = Date.now();
  const previous = chat ? activeGrants.value[0] : globalGrant.value;
  grantTarget.value = chat;
  earliest.value = toLocalInput(previous ? previous.earliestReadSec * 1000 : time - 24 * 60 * 60_000);
  expires.value = toLocalInput(previous && previous.expiresAtMs > time + 60000 ? previous.expiresAtMs : time + 30 * 60_000);
  maxWindows.value = previous?.maxWindowsPerChat ?? 2;
  maxMessages.value = previous?.maxMessagesPerWindow ?? 100;
  maxRequests.value = previous?.maxRequestsPerWindow ?? 4;
  intervalSeconds.value = (previous?.minIntervalMs ?? 30_000) / 1000;
  grantReviewed.value = false; grantOpen.value = true;
}
watch([earliest, expires, maxWindows, maxMessages, maxRequests, intervalSeconds], () => { grantReviewed.value = false; });
async function grant() {
  if (!grantReviewed.value || !grantOpen.value || client.busy) return;
  const target = grantTarget.value;
  if (target && (!selectedChat.value?.selected || target.chatId !== selectedChat.value.chatId)) return;
  const start = Math.floor(new Date(earliest.value).getTime() / 1000);
  const end = new Date(expires.value).getTime();
  if (!Number.isSafeInteger(start) || start <= 0 || start >= Math.floor(Date.now() / 1000) || !Number.isFinite(end) ||
      end <= Date.now() || end > Date.now() + 30 * 86400000) {
    client.error = '起点须早于现在，到期时间须在未来 30 天内。'; return;
  }
  const result = await client.call('reading.grant', { scope: target ? 'chat' : 'global', chatIds: target ? [target.chatId] : [],
    earliestReadSec: start, expiresAtMs: end, maxWindowsPerChat: maxWindows.value, maxMessagesPerWindow: maxMessages.value,
    maxRequestsPerWindow: maxRequests.value, minIntervalMs: intervalSeconds.value * 1000 });
  if (result) { grantOpen.value = false; client.notify(target ? '已单独设置读取权限。' : '收集范围已保存。'); }
}
async function setReadMode(readMode: 'inherit' | 'off') {
  const result = await updateChat({ readMode, actions: {}, expiresAtMs: null, decision: 'allowed' });
  if (result) client.notify(readMode === 'off' ? '已禁止此会话读取。' : '已恢复全局读取。');
}
async function inheritPolicy() {
  const result = await client.call('agent.policy.inherit', { chatId: activeId.value });
  if (result) client.notify('已恢复全局策略。');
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
async function capture(message: MessageView) {
  if (await client.call('tasks.capture', {chatId:message.chatId,messageId:message.messageId})) client.notify('已加入任务。');
}
const sourceLabels: Record<string, string> = { peer: '对方', self_unattributed: '本人消息 · 来源待核对', agent_echo: '代理发送 · 已核对', system: '系统事件' };
</script>

<template>
  <div class="vs-page-heading">
    <h1>会话</h1>
    <div class="vs-default-actions">
    <button v-if="!globalGrant || !activeGrant(globalGrant)" class="vs-button vs-primary" type="button" :disabled="!client.feishuReady || client.busy" @click="client.error = null; inboxOpen = true">开启自动收信</button>
    <button class="vs-button" type="button" :disabled="!client.canSyncChats || client.busy || client.syncingChats" @click="client.syncChats()"><Icon name="refresh" />{{ client.syncingChats ? '同步中…' : '刷新会话' }}</button>
    </div>
  </div>
  <div v-if="client.chatSyncError" class="vs-inline-notice" role="alert">{{ client.chatSyncError }}</div>
  <section class="vs-panel vs-conversation-defaults" aria-label="全局设置">
    <div class="vs-row-title">
      <div><strong>{{ inboxOn ? '收集 · ' + formatTime(globalGrant!.expiresAtMs) + ' 到期' : '收集范围' }}</strong>
        <p v-if="inboxOn">{{ inboxStatus }}</p>
        <p v-else-if="globalGrant && activeGrant(globalGrant)">{{ readCount }} 个会话 · 每个限读 {{ globalGrant.maxWindowsPerChat }} 次</p>
        <p v-else>{{ globalGrant ? '已到期' : '未设置' }} · 适用于当前和新增会话</p>
      </div>
      <div class="vs-default-actions">
        <button v-if="globalGrant && activeGrant(globalGrant)" type="button" class="vs-text-action" :disabled="client.busy"
          aria-label="撤销全局读取" @click="client.call('reading.revoke', { grantId: globalGrant.grantId })">{{ inboxOn ? '停止收信' : '撤销' }}</button>
        <button v-if="!inboxOn" class="vs-button vs-button-small" type="button" :disabled="client.busy || !client.feishuReady" aria-label="设置全局读取" @click="openGrant(null)">设置读取</button>
      </div>
    </div>
    <div class="vs-row-title">
      <div><strong>{{ globalPolicy?.draftOnly ? '处理 · 私聊和群内 @ 我 · 逐条确认' : '全局自动执行策略' }}</strong>
        <p>{{ globalPolicy ? globalStatus : globalGrant && activeGrant(globalGrant) ? '未设置' : '先设置收集范围' }}</p>
      </div>
      <div class="vs-default-actions">
        <button v-if="globalPolicy" type="button" class="vs-text-action" :disabled="client.busy"
          aria-label="撤销全局策略" @click="client.call('agent.policy.revoke', { policyId: globalPolicy.policyId })">撤销</button>
        <button class="vs-button vs-button-small" type="button" :disabled="client.busy || !client.feishuReady || !globalGrant || !activeGrant(globalGrant)"
          aria-label="设置全局策略" @click="client.error = null; globalPolicyOpen = true">设置策略</button>
      </div>
    </div>
  </section>
  <div class="vs-tabs vs-chat-tabs" aria-label="会话分类">
    <button v-for="tab in filters" :key="tab.key" class="vs-tab" :class="{ 'is-active': category === tab.key }"
      :aria-pressed="category === tab.key" type="button" @click="category = tab.key; query = ''">{{ tab.label }} <span v-if="tab.key !== 'new' || tab.count">{{ tab.count }}</span></button>
  </div>
  <div class="vs-split vs-chat-split">
    <section class="vs-panel">
      <div class="vs-list-tools"><label class="vs-search"><Icon name="search" /><input v-model="query" aria-label="搜索联系人或群聊" placeholder="搜索联系人或群聊"></label></div>
      <div class="vs-choice-list vs-chat-list">
        <template v-for="group in groups" :key="group.title">
          <div class="vs-list-label">{{ showingRecent ? '最近活跃 · ' : '' }}{{ group.title }} · {{ group.rows.length }}</div>
          <div v-for="chat in group.rows" :key="chat.chatId" class="vs-chat-row">
          <button class="vs-chat-choice"
            :class="{ 'is-selected': chat.chatId === activeId }" type="button" :aria-pressed="chat.chatId === activeId" @click="activeId = chat.chatId">
            <span class="vs-avatar" :class="{ blue: chat.chatType === 'group' }">{{ (chat.name || '会话').slice(0, 1) }}</span>
            <span :title="chat.name">{{ chat.name }}<small v-if="pendingChatIds.has(chat.chatId)">待确认回复</small><small v-else-if="chat.activity">{{ chat.activity.kind === 'message' ? '新消息' : '新发现' }} · {{ formatTime(chat.activity.atMs) }}</small><small v-else-if="!chat.selected || chat.paused || chat.takenOver || chat.decision === 'expired' || custom(chat)">{{ chatStatus(chat) }}</small></span>
          </button>
          <button v-if="chat.selectable && !needsRenewal(chat)" class="vs-text-action vs-chat-exclude" type="button"
            :aria-label="(chat.selected ? '排除 ' : '解除排除 ') + chat.name" :disabled="client.busy || !client.canSyncChats"
            @click="setExcluded(chat.selected, chat)">{{ chat.selected ? '排除' : '解除排除' }}</button>
          </div>
        </template>
        <button v-if="matching.length > limit" type="button" class="vs-text-action" @click="limit += 30">显示更多</button>
      </div>
      <EmptyState v-if="!groups.length" icon="messages" :title="client.syncingChats ? '正在同步…' : query ? '没有匹配的会话' : category === 'excluded' ? '暂无排除项' : category === 'custom' ? '暂无单独设置' : category === 'new' ? '暂无新动态' : '暂无会话'" compact />
      <div class="vs-list-footer">
        <button v-if="client.hasOlderChats && (query || category === 'group' || category === 'p2p')" type="button" class="vs-text-action" :disabled="client.busy || client.syncingChats" @click="client.syncChats(true)">从飞书加载更多</button>
        <span v-else>{{ category === 'new' && !query ? '搜索可查找已有会话' : '匹配 ' + matching.length + ' 个会话' }}</span>
      </div>
    </section>
    <section v-if="selectedChat" class="vs-panel"><div class="vs-detail-head"><div class="vs-contact-info"><span class="vs-avatar">{{ (selectedChat.name || '会话').slice(0, 1) }}</span><span><h2>{{ selectedChat.name || '未命名会话' }}</h2><p>飞书 · {{ selectedChat.chatType === 'p2p' ? '私聊' : '群聊' }}</p></span></div><button v-if="selectedChat.activity" class="vs-text-action" type="button" :disabled="client.busy" @click="client.call('chats.seen', {chatId:selectedChat.chatId, activityId:selectedChat.activity.id})">标为已看</button><span class="vs-chip" :class="{ neutral: !selectedChat.selected || selectedChat.paused }">{{ chatStatus(selectedChat) }}</span></div>
      <div v-if="chatReplies.length" class="vs-detail-block">
        <ApprovalCard v-for="item in chatReplies" :key="item.approvalId" :approval="item" />
      </div>
      <div v-if="!selectedChat.selectable" class="vs-detail-block"><div class="vs-inline-notice">{{ selectedChat.unsupportedReason || '仅支持个人私聊和普通群。' }}</div></div>
      <template v-else>
        <div class="vs-detail-block">
          <div class="vs-row-title">
            <div><strong>排除此会话</strong><p>{{ selectedChat.selected ? '排除后停止读取和自动执行。' : '解除排除后跟随全局设置。' }}</p></div>
            <Toggle :model-value="!selectedChat.selected" label="排除此会话" :disabled="client.busy || expiredUnselected" @update:model-value="setExcluded" />
          </div>
          <div v-if="selectedChat.selected" class="vs-row-title vs-gap-top">
            <div><strong>暂停这个会话</strong><p>停止收集和处理。</p></div>
            <Toggle :model-value="selectedChat.paused" label="暂停这个会话" :disabled="client.isPending('chats.update')" @update:model-value="updateChat({ paused: $event })" />
          </div>
          <details v-if="(selectedChat.selected && legacyPermission) || expiredUnselected" :open="expiredUnselected || selectedChat.decision === 'expired'" class="vs-gap-top">
            <summary class="vs-field-help">{{ expiredUnselected ? '更新原许可' : '原会话许可与期限' }}</summary>
            <p v-if="expiredUnselected" class="vs-field-help">原许可已到期。请设置新期限，解除排除后仍暂停。</p>
            <div class="vs-permission-grid"><label v-for="action in actions" :key="action.key" class="vs-permission"><input v-model="draftActions[action.key]" type="checkbox" :disabled="client.busy"><span>{{ action.label }}</span></label></div>
            <div class="vs-field">
              <label class="vs-label" for="action-expiry">{{ expiredUnselected ? '新到期时间（必填）' : '许可到期时间（选填）' }}</label>
              <input id="action-expiry" ref="expiryInput" v-model="draftExpiry" @input="editExpiry" @change="editExpiry" class="vs-input" type="datetime-local" :disabled="!client.nativeAvailable || !client.ownedFeishuProfile">
            </div>
            <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy" @click="saveActions">{{ expiredUnselected ? '保存并解除排除' : '保存读取设置与期限' }}</button></div>
          </details>
        </div>
        <template v-if="selectedChat.selected">
        <div class="vs-detail-block"><div class="vs-row-title"><div><strong>显示代回复标识</strong><p>在回复末尾添加「由 Vesivo 代为回复」。</p></div><Toggle :model-value="selectedChat.marker" label="显示代回复标识" :disabled="client.busy" @update:model-value="updateChat({ marker: $event })" /></div></div>
        <div class="vs-detail-block">
          <div class="vs-section-heading">
            <h2>读取权限</h2>
            <span class="vs-chip neutral">{{ selectedChat.readMode === 'off' ? '已禁止' : localRead ? '单独设置' : '跟随全局' }}</span>
          </div>
          <p v-if="!activeGrants.length" class="vs-field-help">{{ selectedChat.readMode === 'off' ? '此会话不读取消息。' : localRead ? '单独许可已失效或未设置。' : '收集范围未生效。' }}</p>
          <div v-for="g in activeGrants" :key="g.grantId">
            <p class="vs-field-help">有效至 {{ formatTime(g.expiresAtMs) }} · 每次最多 {{ g.maxMessagesPerWindow }} 条</p>
            <div v-for="usage in g.usage.filter(u => u.chatId === activeId)" :key="usage.chatId" class="vs-grant-usage">
              <span>已读 {{ usage.windowsUsed }}/{{ g.maxWindowsPerChat }} 次 · 分页请求 {{ usage.requestsUsed }} 次</span>
              <button class="vs-button vs-button-small" type="button"
                :disabled="!client.feishuReady || usage.windowsUsed >= g.maxWindowsPerChat || client.snapshot?.runtime.paused || selectedChat.paused || client.busy"
                @click="readWindow(g, activeId)">读取一次</button>
            </div>
          </div>
          <div class="vs-form-actions">
            <button class="vs-button vs-button-small" type="button" :disabled="client.busy || !client.feishuReady || selectedChat.decision === 'expired'" @click="openGrant(selectedChat)">单独设置读取</button>
            <button v-if="selectedChat.readMode !== 'off'" class="vs-text-action" type="button" :disabled="client.busy" @click="setReadMode('off')">禁止读取</button>
            <button v-if="localRead" class="vs-text-action" type="button" :disabled="client.busy || !client.feishuReady" @click="setReadMode('inherit')">恢复全局读取</button>
          </div>
        </div>
        <div class="vs-detail-block">
          <div class="vs-section-heading">
            <h2>自动执行策略</h2>
            <span class="vs-chip neutral">{{ !localPolicy ? '跟随全局' : chatPolicy?.revoked ? '已停用' : '单独设置' }}</span>
          </div>
          <p class="vs-field-help">{{ localPolicy && chatPolicy?.revoked ? '此会话不自动执行。' : policyStatus }}</p>
          <template v-if="selectedPolicy">
            <p class="vs-field-help">{{ selectedActionSummary }} · 有效至 {{ formatTime(selectedPolicy.expiresAtMs) }}</p>
            <div class="vs-usage-line">
              <span>模型回合 {{ selectedPolicy.usage.modelCalls }}/{{ selectedPolicy.budget.maxModelCalls }}</span>
              <span>工具 {{ selectedPolicy.usage.toolCalls }}/{{ selectedPolicy.budget.maxToolCalls }}</span>
              <span v-for="label in tokenUsageLabels(selectedPolicy.usage, selectedPolicy.budget.maxTokens)" :key="label">{{ label }}</span>
              <span>外部动作 {{ selectedPolicy.usage.writes }}/{{ selectedPolicy.budget.maxWrites }}</span>
            </div>
          </template>
          <div class="vs-form-actions">
            <button class="vs-button vs-button-small" type="button" :disabled="!activeGrants.length || selectedChat.paused || client.busy" @click="client.error = null; policyOpen = true">单独设置策略</button>
            <button v-if="selectedPolicy" class="vs-text-action" type="button" :disabled="client.busy" @click="client.call('agent.policy.revoke', { policyId: selectedPolicy.policyId })">停用此会话策略</button>
            <button v-if="localPolicy" class="vs-text-action" type="button" :disabled="client.busy || !client.feishuReady" @click="inheritPolicy">恢复全局策略</button>
          </div>
        </div>
        <div class="vs-detail-block"><div class="vs-section-heading"><h2>本机消息</h2><button class="vs-text-action" type="button" :disabled="client.isPending('data.messages')" @click="loadMessages()">查看消息<Icon name="chevron" /></button></div><div v-if="messagesLoaded && localMessages.length" class="vs-chat-preview"><article v-for="message in localMessages" :key="message.messageId" class="vs-message" :class="{ outgoing: ['agent_echo', 'self_unattributed'].includes(message.source) }"><div class="vs-message-name">{{ sourceLabels[message.source] || '消息' }} · {{ formatTime(message.createTimeMs) }}</div><div class="vs-message-bubble">{{ message.text ?? (message.bodyDeleted ? '正文已删除' : `仅保存 ${message.msgType} 元数据`) }}</div><div class="vs-message-provenance">{{ message.baseline ? '历史消息 · 仅供参考' : message.eligibleForReply ? '新消息' : '仅收集' }} <button v-if="message.text && !message.bodyDeleted && selectedChat.selected" class="vs-text-action" :disabled="client.busy || !client.feishuReady" @click="capture(message)">加入任务</button></div></article></div><EmptyState v-else-if="messagesLoaded" icon="messages" title="暂无本机消息" compact /><p v-else class="vs-field-help">仅查看本机记录，不从飞书读取。</p><div v-if="messagesLoaded && messageTotal > 30" class="vs-form-actions"><button class="vs-button vs-button-small" :disabled="messageOffset === 0 || client.busy" type="button" @click="loadMessages(Math.max(0, messageOffset - 30))">上一页</button><span class="vs-field-help">{{ messageOffset + 1 }}–{{ Math.min(messageOffset + 30, messageTotal) }} / {{ messageTotal }}</span><button class="vs-button vs-button-small" :disabled="messageOffset + 30 >= messageTotal || client.busy" type="button" @click="loadMessages(messageOffset + 30)">下一页</button></div></div>
        </template>
      </template>
      <div v-if="selectedChat.selected && selectedPolicy" class="vs-detail-footer"><span class="vs-field-help"><Icon name="hand" />本人消息来源不明时，代理会暂停。</span><button class="vs-button" type="button" :disabled="!selectedChat.selected || client.isPending('agent.takeover') || ((selectedChat.takenOver || selectedPolicy?.takenOver) && !client.canRunAgent)" @click="client.call('agent.takeover', { chatId: selectedChat.chatId, takenOver: !(selectedChat.takenOver || selectedPolicy?.takenOver) })"><Icon :name="selectedChat.takenOver || selectedPolicy?.takenOver ? 'play' : 'hand'" />{{ selectedChat.takenOver || selectedPolicy?.takenOver ? '继续交给代理' : '我来处理' }}</button></div>
    </section>
    <section v-else class="vs-panel"><EmptyState icon="messages"
      :title="client.canSyncChats ? '选择会话查看设置' : '连接飞书后自动同步会话'"
      :detail="showingRecent ? inboxOn ? '新来信会显示在这里。' : '最近活跃按飞书排序。开启自动收信后可识别新来信。' : undefined"><button v-if="!client.canSyncChats" class="vs-button vs-primary" type="button" @click="client.connectionOpen = true">连接飞书</button></EmptyState></section>
  </div>

  <PolicyDialog :open="policyOpen" :chat-id="activeId" @update:open="policyOpen = $event" />


  <PolicyDialog :open="globalPolicyOpen" chat-id="" global @update:open="globalPolicyOpen = $event" />
  <Modal :open="inboxOpen" title="自动收信" description="从现在起 24 小时，轮询未排除的个人私聊和普通群。单独设置优先。" @update:open="inboxOpen = $event">
    <form @submit.prevent="startInbox">
      <p class="vs-field-help">新消息保存在本机。优先检查活跃会话，每个会话至少间隔 30 秒，每次最多 100 条。全部停止或退出后停止。</p>
      <label class="vs-consent"><input v-model="drafts" type="checkbox" :disabled="!client.canRunAgent" aria-label="自动起草回复"><span>启用自动起草，发送前逐条确认</span></label>
      <p v-if="!client.canRunAgent" class="vs-field-help">连接模型后可自动起草。</p>
      <p v-else-if="drafts" class="vs-field-help">将必要的来信、上下文和偏好发给 {{ client.modelLabel }}。使用默认预算，仅起草回复。</p>
      <label class="vs-consent"><input v-model="inboxConfirmed" type="checkbox" aria-label="确认自动收信范围"><span>{{ drafts ? '同意上述读取和模型传输范围' : '同意上述读取范围' }}</span></label>
      <p v-if="client.error" role="alert" class="vs-inline-notice">{{ client.error }}</p>
      <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="!inboxConfirmed || !client.feishuReady || client.busy || (drafts && !client.canRunAgent)">开启 24 小时</button></div>
    </form>
  </Modal>
  <Modal :open="grantOpen" :title="grantTitle" wide @update:open="grantOpen = $event"
    :description="grantTarget ? '仅替换此会话的读取权限。' : '适用于 ' + readCount + ' 个会话及以后新增的联系人和普通群，已排除或单独设置读取的除外。'">
    <form @submit.prevent="grant">
      <div class="vs-two-columns">
        <div class="vs-field"><label class="vs-label" for="read-earliest">最早消息时间</label><input id="read-earliest" v-model="earliest" class="vs-input" type="datetime-local" required></div>
        <div class="vs-field"><label class="vs-label" for="read-expires">到期时间（30 天内）</label><input id="read-expires" v-model="expires" class="vs-input" type="datetime-local" required></div>
        <div class="vs-field"><label class="vs-label" for="read-windows">每个会话最多读取次数</label><input id="read-windows" v-model.number="maxWindows" class="vs-input" type="number" min="1" max="1000" required></div>
        <div class="vs-field"><label class="vs-label" for="read-messages">每次最多消息条数</label><input id="read-messages" v-model.number="maxMessages" class="vs-input" type="number" min="1" max="1000" required></div>
        <div class="vs-field"><label class="vs-label" for="read-requests">每次最多分页请求（含重试）</label><input id="read-requests" v-model.number="maxRequests" class="vs-input" type="number" min="1" max="100" required></div>
        <div class="vs-field"><label class="vs-label" for="read-interval">最短间隔（秒）</label><input id="read-interval" v-model.number="intervalSeconds" class="vs-input" type="number" min="1" max="86400" required></div>
      </div>
      <p class="vs-field-help">首次读取的历史消息不触发回复。修改有效许可保留已用次数，失败和取消也计次。</p>
      <p v-if="client.error" role="alert" class="vs-inline-notice">{{ client.error }}</p>
      <label class="vs-consent vs-gap-top"><input v-model="grantReviewed" type="checkbox"><span>{{ grantTarget ? '允许此会话按上述范围读取消息。' : '允许当前和新增的适用会话按上述范围读取消息。' }}</span></label>
      <div class="vs-form-actions">
        <button class="vs-button vs-primary" type="submit" :disabled="!grantReviewed || client.busy || !client.feishuReady">{{ grantTarget ? '保存单独读取' : '保存全局读取' }}</button>
        <button class="vs-button" type="button" @click="grantOpen = false">取消</button>
      </div>
    </form>
  </Modal>
</template>
