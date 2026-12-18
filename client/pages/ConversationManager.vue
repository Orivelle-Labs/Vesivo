<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { Chat, ReadGrant, MethodMap } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import EmptyState from '../components/EmptyState.vue';
import PolicyDialog from '../components/PolicyDialog.vue';
import ConversationAvatar from '../components/ConversationAvatar.vue';
import { actionLabels, tokenUsageLabels } from '../agent';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const query = ref('');
const panel = client.conversationPanel;
const activeId = ref(panel?.chatId ?? '');
const directory = panel?.kind === 'directory';
const globalOpen = ref(panel?.kind === 'global');
function close() { client.conversationPanel = null; }
function back() {
  if (directory) globalOpen.value = false;
  else close();
}
const selectedChat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === activeId.value) ?? null);
const globalPolicyOpen = ref(false);
const globalPolicy = computed(() => client.snapshot?.agent.defaultPolicy);
const globalGrant = computed(() => client.snapshot?.readGrants.find(g => g.scope === 'global' && g.decision !== 'revoked'));
const inboxOpen = ref(panel?.kind === 'inbox');
const drafts = ref(false);
const inboxOn = computed(() => globalGrant.value?.automatic && activeGrant(globalGrant.value));
const showRules = ref(directory || !globalPolicy.value);
const runtimePaused = computed(() => !!client.snapshot?.runtime.paused || !!client.snapshot?.runtime.sleeping);
const inboxState = computed(() => client.snapshot?.runtime.inbox);
const inboxStatus = computed(() => {
  if (!client.feishuReady) return '请恢复飞书登录';
  if (runtimePaused.value || globalGrant.value?.collectionPaused) return '收信已暂停';
  if (inboxState.value?.error) return inboxState.value.error;
  return inboxState.value?.lastReadMs ? '最近检查 ' + formatTime(inboxState.value.lastReadMs) : '正在检查新消息…';
});
watch([() => client.snapshot?.connection.accountAlias, () => client.snapshot?.model?.fingerprint, inboxOpen], () => {
  drafts.value = false;
}, { flush: 'sync' });
async function continueInbox() {
  const grant = globalGrant.value;
  if (!inboxOn.value || !grant?.expiresAtMs || !client.feishuReady || client.busy) return;
  const result = await client.call('reading.inbox', { confirm:true, drafts:false, modelFingerprint:null, extendGrantId:grant.grantId });
  if (result) client.notify('已改为持续收信。');
}
async function startInbox() {
  if (!inboxOpen.value || client.busy || !client.feishuReady || (drafts.value && !client.canRunAgent)) return;
  const result = await client.call('reading.inbox', { confirm: true, drafts: drafts.value,
    modelFingerprint: drafts.value ? client.snapshot?.model?.fingerprint ?? null : null });
  if (result) { close(); inboxOpen.value = false; if (!client.snapshot?.runtime.paused) client.notify('已开启持续收信。'); }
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
  if (p.expiresAtMs !== null && p.expiresAtMs <= now.value) return '已到期';
  if (p.modelFingerprint !== client.snapshot?.model?.fingerprint) return '模型已变更，请重新审阅';
  if (!p.enabled || !p.modelConsent) return '已停用';
  if (client.snapshot?.runtime.paused) return '全部停止';
  if (!client.snapshot?.agent.enabled) return inboxOn.value && client.feishuReady ? '已暂停 · 仍收集消息' : '处理已暂停';
  if (!globalGrant.value || !activeGrant(globalGrant.value)) return '仅限单独获准读取的会话';
  return p.expiresAtMs === null ? '随收信启用' : '有效至 ' + formatTime(p.expiresAtMs);
});
const policyOpen = ref(false);
const selectedActionSummary = computed(() => selectedPolicy.value?.actions.map(action => actionLabels[action]).join('、') || '未选择操作');
const policyStatus = computed(() => {
  const p = selectedPolicy.value;
  if (!p) return '未设置策略';
  if (p.takenOver || selectedChat.value?.takenOver) return p.autoUntil ? '本人回复后暂缓起草' : '我来处理';
  if (p.expiresAtMs !== null && p.expiresAtMs <= now.value) return '策略已到期';
  if (p.modelFingerprint !== client.snapshot?.model?.fingerprint) return '模型已更换，请重新审阅';
  if (!p.enabled || !p.modelConsent) return '策略未启用';
  if (selectedChat.value?.paused || client.snapshot?.runtime.paused) return '活动已暂停';
  if (p.readBlocked || !activeGrants.value.some(g => g.grantId === p.readGrantId)) return '等待读取权限';
  if (!client.snapshot?.agent.enabled) return '代理未启用';
  return '策略已保存';
});
const category = ref<'p2p' | 'group' | 'excluded'>(selectedChat.value?.chatType ?? 'p2p');
const chats = computed(() => (client.snapshot?.chats ?? []).filter(c => c.selectable));
const filters = computed(() => ([
  { key:'p2p', label:'联系人', count:chats.value.filter(c => c.chatType === 'p2p' && c.selected).length },
  { key:'group', label:'群聊', count:chats.value.filter(c => c.chatType === 'group' && c.selected).length },
  { key:'excluded', label:'已排除', count:chats.value.filter(c => !c.selected).length },
] as const));
const limit = ref(30);
const matching = computed(() => chats.value.filter(c => c.name.toLocaleLowerCase().includes(query.value.trim().toLocaleLowerCase())
  && (category.value === 'excluded' ? !c.selected : (c.selected || needsRenewal(c)) && c.chatType === category.value)));
watch([category, query], () => { limit.value = 30; });
const draftActions = ref<Record<string, boolean>>({});
const draftExpiry = ref('');
const expiryInput = ref<HTMLInputElement | null>(null);
let expiryEdited = false;
let expiryEditGeneration = 0;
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
  draftActions.value = { ...(selectedChat.value?.actions ?? {}) };
  if (chatId !== previousChatId) { expiryEdited = false; expiryEditGeneration++; }
  else captureExpiryInput();
  // Toggle replies may update permissionRevision while this field is being edited.
  if (!expiryEdited) syncExpiry();
});
const settingsOpen = computed(() => !(inboxOpen.value || grantOpen.value || policyOpen.value || globalPolicyOpen.value));
const individual = ref(false), blocked = ref(false), collect = ref(false), process = ref(false);
const useGlobal = computed(() => !individual.value || !selectedChat.value?.selected);
const globalRead = computed(() => !!globalGrant.value && activeGrant(globalGrant.value));
const globalDraft = computed(() => !!globalPolicy.value?.enabled && globalPolicy.value.actions.includes('reply'));
const configured = computed(() => individual.value ? process.value : globalDraft.value);
const canDraft = computed(() => globalPolicy.value?.draftOnly && globalDraft.value && globalRead.value && selectedChat.value?.readMode !== 'custom');
const directoryList = ref<HTMLElement>();
watch(matching, rows => {
  const index = rows.findIndex(c => c.chatId === activeId.value);
  if (index < 0) activeId.value = rows[0]?.chatId ?? '';
  else limit.value = Math.max(limit.value, index + 1);
}, { immediate:true });
watch([activeId,settingsOpen,globalOpen], () => {
  directoryList.value?.querySelector?.('.selected')?.scrollIntoView({block:'nearest'});
}, {flush:'post'});
watch([activeId, () => selectedChat.value?.permissionRevision, () => chatPolicy.value?.version], () => {
  const chat = selectedChat.value;
  individual.value = !!chat && !!(custom(chat) || chat.paused);
  collect.value = !!chat && chat.readMode !== 'off' && !chat.paused;
  process.value = !!selectedPolicy.value?.enabled && selectedPolicy.value.actions.includes('reply');
  blocked.value = !chat?.selected;
}, { immediate:true });

async function saveRules() {
  const chat = selectedChat.value;
  if (!chat || client.busy || expiredUnselected.value) return;
  if (blocked.value !== !chat.selected) {
    if (await updateChat({selected:!blocked.value,decision:blocked.value?'denied':'allowed',actions:{}}, chat)) close();
    return;
  }
  if (!chat.selected) { close(); return; }
  const changes: Partial<MethodMap['chats.update']> = {};
  if (useGlobal.value) {
    if (chat.readMode !== 'inherit') Object.assign(changes, { readMode:'inherit', actions:{} });
    if (chat.paused) changes.paused = false;
    if (localPolicy.value) changes.processing = 'inherit';
  } else {
    if (!collect.value) {
      if (!chat.paused) changes.paused = true;
    } else {
      if (chat.paused) changes.paused = false;
      if (chat.readMode === 'off') Object.assign(changes, {readMode:'inherit',actions:{}});
      if (process.value && !selectedPolicy.value?.enabled && canDraft.value) changes.processing = 'inherit';
      if (!process.value && selectedPolicy.value?.enabled && selectedPolicy.value.actions.includes('reply')) changes.processing = 'off';
    }
  }
  if (!Object.keys(changes).length || await updateChat(changes, chat)) close();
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
  expires.value = toLocalInput(previous?.expiresAtMs && previous.expiresAtMs > time + 60000 ? previous.expiresAtMs : time + 30 * 60_000);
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
function activeGrant(grant: ReadGrant) { return grant.decision === 'allowed' && (grant.expiresAtMs === null || grant.expiresAtMs > now.value); }
async function readWindow(grant: ReadGrant, chatId: string) {
  const result = await client.call('reading.run', { grantId: grant.grantId, chatId });
  if (result) client.notify('本次读取已结束。');
}
</script>

<template>
  <Modal :open="directory && settingsOpen && !globalOpen" title="会话管理" manager @update:open="close">
    <div class="vc">
      <button class="plain manage vc-global" @click="globalOpen=true"><Icon name="settings"/>全局规则</button>
      <div class="dir">
        <div class="dir-left">
          <label class="searchbar"><Icon name="search"/><input v-model="query" aria-label="查找会话" placeholder="搜索当前分类" autocomplete="off"></label>
          <div class="tabs" aria-label="会话分类">
            <button v-for="tab in filters" :key="tab.key" class="vs-tab" :class="{selected:category===tab.key}"
              :aria-pressed="category===tab.key" :aria-label="tab.label+' '+tab.count" @click="category=tab.key;query=''">{{ tab.label }}</button>
          </div>
          <div class="directory" ref="directoryList">
            <button v-for="chat in matching.slice(0,limit)" :key="chat.chatId" class="vs-chat-choice" :class="{selected:chat.chatId===activeId}" :aria-pressed="chat.chatId===activeId" @click="activeId=chat.chatId">
              <ConversationAvatar :seed="chat.chatId" :group="chat.chatType==='group'" :size="34"/>
              <span class="ellipsis">{{ chat.name }}</span>
              <small v-if="chat.paused || custom(chat)">{{ chat.paused ? '已暂停' : '单独设置' }}</small>
            </button>
            <button v-if="matching.length>limit" class="plain" @click="limit+=30">显示更多</button>
            <button v-if="client.hasOlderChats && category!=='excluded'" class="plain" :disabled="client.busy || client.syncingChats" @click="client.syncChats(true)">从飞书加载更多</button>
            <p v-if="!matching.length" class="empty">{{ query?'未找到会话':'暂无会话' }}</p>
          </div>
          <button class="plain" :disabled="!client.canSyncChats || client.busy || client.syncingChats" @click="client.syncChats()"><Icon name="refresh"/>{{client.syncingChats?'同步中…':'刷新会话'}}</button>
        </div>
        <div v-if="selectedChat" class="dir-detail">
          <div class="conf-body" :key="activeId">
            <div class="who">
              <ConversationAvatar :seed="activeId" :size="46" :group="selectedChat.chatType==='group'"/>
              <div class="identity"><h3 class="ellipsis">{{ selectedChat.name }}</h3><small>飞书 · {{ selectedChat.chatType==='group'?'群聊':'私聊' }}</small></div>
            </div>
            <template v-if="!blocked">
              <div class="line"><span>会话规则</span>
                <div class="seg">
                  <button :class="{selected:useGlobal}" :aria-pressed="useGlobal" @click="individual=false">跟随全局</button>
                  <button :class="{selected:!useGlobal}" :aria-pressed="!useGlobal" :disabled="!selectedChat.selected" @click="individual=true">单独设置</button>
                </div>
              </div>
              <div class="line"><span>收集新消息</span>
                <b v-if="useGlobal">{{ !globalRead ? '未开启' : client.snapshot?.runtime.paused ? '全部暂停' : inboxOn ? '已开启' : '按需读取' }}</b>
                <Toggle v-else v-model="collect" label="收集此会话" :disabled="client.busy"/>
              </div>
              <template v-if="useGlobal || collect">
                <div class="line"><span>处理</span>
                  <div v-if="!useGlobal && canDraft" class="seg">
                    <button :class="{selected:process}" :aria-pressed="process" @click="process=true">起草</button>
                    <button :class="{selected:!process}" :aria-pressed="!process" @click="process=false">仅收集</button>
                  </div>
                  <b v-else>{{ configured ? selectedChat.chatType==='group' ? '仅在 @ 我时起草' : '收到私聊后起草' : '仅收集' }}</b>
                </div>
                <div v-if="configured" class="line"><span>发送</span><b>逐条确认</b></div>
              </template>
            </template>
            <div class="line"><span>排除此会话<small>{{blocked?'解除后跟随全局设置':'停止收集和处理'}}</small></span>
              <Toggle v-model="blocked" label="排除此会话" :disabled="client.busy || expiredUnselected"/>
            </div>
            <details v-if="selectedChat.selected || expiredUnselected" :open="expiredUnselected || selectedChat.decision==='expired'" class="vc-advanced">
              <summary>更多设置</summary>
              <p class="vs-field-help">下列操作单独生效。</p>
<div class="vs-detail-block">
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
            <p class="vs-field-help">{{ g.expiresAtMs === null ? '持续收信' : '有效至 ' + formatTime(g.expiresAtMs) }} · 每次最多 {{ g.maxMessagesPerWindow }} 条</p>
            <div v-for="usage in g.usage.filter(u => u.chatId === activeId)" :key="usage.chatId" class="vs-grant-usage">
              <span>已读 {{ usage.windowsUsed }}{{ g.maxWindowsPerChat === null ? '' : '/' + g.maxWindowsPerChat }} 次 · 分页请求 {{ usage.requestsUsed }} 次</span>
              <button class="vs-button vs-button-small" type="button"
                :disabled="!client.feishuReady || (g.maxWindowsPerChat !== null && usage.windowsUsed >= g.maxWindowsPerChat) || client.snapshot?.runtime.paused || selectedChat.paused || client.busy"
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
            <p class="vs-field-help">{{ selectedActionSummary }} · {{ selectedPolicy.expiresAtMs === null ? '随收信启用' : '有效至 ' + formatTime(selectedPolicy.expiresAtMs) }}</p>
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
        </template>
      <div v-if="selectedChat.selected && selectedPolicy" class="vs-detail-footer"><span class="vs-field-help"><Icon name="hand" />本人消息来源不明时，代理会暂停。</span><button class="vs-button" type="button" :disabled="!selectedChat.selected || client.isPending('agent.takeover') || ((selectedChat.takenOver || selectedPolicy?.takenOver) && !client.canRunAgent)" @click="client.call('agent.takeover', { chatId: selectedChat.chatId, takenOver: !(selectedChat.takenOver || selectedPolicy?.takenOver) })"><Icon :name="selectedChat.takenOver || selectedPolicy?.takenOver ? 'play' : 'hand'" />{{ selectedChat.takenOver || selectedPolicy?.takenOver ? '继续交给代理' : '我来处理' }}</button></div>
            </details>
          </div>
          <footer class="actions">
            <span v-if="client.error || client.chatSyncError" class="vs-field-help" role="alert">{{client.error || client.chatSyncError}}</span>
            <button class="btn" @click="close">取消</button><button class="primary" :disabled="client.busy || !client.feishuReady || expiredUnselected" @click="saveRules">保存</button>
          </footer>
        </div>
        <EmptyState v-else icon="messages" title="选择联系人或群聊" />
      </div>
    </div>
  </Modal>
  <Modal :open="globalOpen && settingsOpen" title="收集与处理" :wide="!inboxOn || showRules" @update:open="back">
    <template v-if="inboxOn && globalGrant">
      <div class="vs-row-title vo-setting">
        <div><strong>自动收集</strong><p>{{ globalGrant.expiresAtMs ? formatTime(globalGrant.expiresAtMs)+' 到期' : '持续接收未排除的私聊和普通群消息。' }}</p></div>
        <Toggle label="自动收集" :model-value="!runtimePaused && !globalGrant.collectionPaused"
          :disabled="client.busy || runtimePaused || !client.feishuReady"
          @update:model-value="client.call('reading.pause',{grantId:globalGrant!.grantId,paused:!$event})"/>
      </div>
      <div class="vs-row-title vo-setting">
        <div><strong>自主代理</strong><p>{{ !client.modelReady ? '请先连接模型。' : '起草回复、处理任务和定期学习。' }}</p></div>
        <Toggle label="自主代理" :model-value="!runtimePaused && !!client.snapshot?.agent.enabled"
          :disabled="client.busy || runtimePaused || (!client.snapshot?.agent.enabled && !client.canRunAgent)"
          @update:model-value="client.call('agent.configure',{enabled:$event})"/>
      </div>
      <div class="vo-rules">
        <div>回复范围<span>{{ globalPolicy?.draftOnly ? '私聊和群内 @我' : globalPolicy ? '按授权策略' : '未设置全局策略' }}</span></div>
        <div>发送方式<span>逐条确认</span></div>
      </div>
      <button v-if="!directory" class="vs-text-action vo-edit" :aria-expanded="showRules" @click="showRules=!showRules">{{showRules?'收起规则':'全局规则'}}</button>
    </template>
    <button v-if="!globalRead" class="vs-button vs-primary vs-gap-top" :disabled="!client.feishuReady || client.busy" @click="client.error=null;inboxOpen=true">开启自动收信</button>
  <section v-if="!inboxOn || showRules" class="vs-panel vs-conversation-defaults" aria-label="全局设置">
    <div class="vs-row-title">
      <div><strong>{{ !inboxOn ? '收集范围' : globalGrant?.expiresAtMs ? '收集 · ' + formatTime(globalGrant.expiresAtMs) + ' 到期' : '持续收信' }}</strong>
        <p v-if="inboxOn">{{ inboxStatus }}</p>
        <p v-else-if="globalGrant && activeGrant(globalGrant)">{{ readCount }} 个会话 · 每个限读 {{ globalGrant.maxWindowsPerChat }} 次</p>
        <p v-else>{{ globalGrant ? '已到期' : '未设置' }} · 适用于当前和新增会话</p>
      </div>
      <div class="vs-default-actions">
        <button v-if="inboxOn && globalGrant?.expiresAtMs" type="button" class="vs-button vs-button-small" :disabled="client.busy || !client.feishuReady" @click="continueInbox">改为持续收信</button>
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
    <div v-if="!inboxOn" class="vs-row-title vs-gap-top">
      <div><strong>处理消息</strong><p class="vs-field-help">{{ client.snapshot?.agent.enabled ? '发送前逐条确认' : '已暂停' }}</p></div>
      <Toggle label="处理消息" :model-value="!!client.snapshot?.agent.enabled"
        :disabled="client.busy || !!client.snapshot?.runtime.paused || (!client.snapshot?.agent.enabled && !client.canRunAgent)"
        @update:model-value="client.call('agent.configure',{enabled:$event})"/>
    </div>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
    <div class="vs-form-actions vo-runtime-actions">
      <button class="vs-button" :disabled="!client.snapshot || client.busy || (client.snapshot.runtime.paused && !client.feishuReady)" @click="client.call('runtime.pause',{paused:!client.snapshot?.runtime.paused})">{{client.snapshot?.runtime.paused?'继续活动':'全部停止'}}</button>
      <button class="vs-button vs-primary" @click="back">完成</button>
    </div>
  </Modal>
  <PolicyDialog :open="policyOpen" :chat-id="activeId" @update:open="policyOpen = $event" />


  <PolicyDialog :open="globalPolicyOpen" chat-id="" global @update:open="globalPolicyOpen = $event" />
  <Modal :open="inboxOpen" title="自动收信" description="持续收集未排除的私聊和普通群新消息，可随时停止。单独设置优先。" @update:open="inboxOpen=false; if (!globalOpen) close()">
    <form @submit.prevent="startInbox">
      <div class="vs-row-title vs-gap-top">
        <div><strong>自动起草回复</strong><p>{{ client.canRunAgent ? '私聊和群内 @ 我，发送前逐条确认。' : '连接模型后可开启。' }}</p></div>
        <Toggle v-model="drafts" label="自动起草回复" :disabled="!client.canRunAgent || client.busy" />
      </div>
      <p v-if="drafts" class="vs-field-help">收信期间将必要的消息和偏好交给 {{ client.snapshot?.model?.models?.reply || client.snapshot?.model?.model }} 起草，沿用默认预算。</p>
      <p v-if="client.error" role="alert" class="vs-inline-notice">{{ client.error }}</p>
      <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="!client.feishuReady || client.busy || (drafts && !client.canRunAgent)">{{ drafts ? '开启收信和起草' : '开启收信' }}</button></div>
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
