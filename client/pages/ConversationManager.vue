<script setup lang="ts">
import { computed, defineAsyncComponent, h, onBeforeUnmount, ref, watch } from 'vue';
import type { Chat, ReadGrant, MethodMap } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Toggle from '../components/Toggle.vue';
import Modal from '../components/Modal.vue';
import EmptyState from '../components/EmptyState.vue';
import FocusDialog from '../components/FocusDialog.vue';
import PolicyDialog from '../components/PolicyDialog.vue';
import ConversationAvatar from '../components/ConversationAvatar.vue';
import { actionLabels, tokenUsageLabels } from '../agent';
import { chatKind } from '../conversations';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const CommunicationEditor = defineAsyncComponent({
  loader:()=>import('../components/CommunicationEditor.vue'),
  errorComponent:()=>h('p',{class:'empty',role:'alert'},'无法加载沟通偏好，请重新打开会话设置。'),
});
const query = ref('');
const focusOpen = ref(false);
const activeId = ref(client.conversationPanel?.chatId ?? '');
const communication = ref(client.conversationPanel?.kind==='directory' && client.conversationPanel.section==='communication');
const busy = computed(() => client.busyFor('policies', {chatId:activeId.value}));
function close() { client.conversationPanel = null; }
const selectedChat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === activeId.value) ?? null);
const canEditCommunication = computed(()=>client.canEditCommunication(selectedChat.value));
watch([activeId,canEditCommunication],([id,allowed],[previous])=>{
  if (allowed || !id || !communication.value) return;
  if (id===previous) close();
  communication.value=false;
});
const globalPolicy = computed(() => client.snapshot?.agent.defaultPolicy);
const chatPolicy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === activeId.value));
const selectedPolicy = computed(() => chatPolicy.value?.revoked ? null : chatPolicy.value);
const ownerReplies = computed(() => !selectedPolicy.value?.autoUntil && (selectedPolicy.value?.takenOver || selectedChat.value?.takenOver));
const localPolicy = computed(() => !!chatPolicy.value && !chatPolicy.value.inherited);
const localRead = computed(() => selectedChat.value?.readMode !== 'inherit');
const customIds = computed(() => new Set(client.snapshot?.agent.policies.filter(p => !p.inherited).map(p => p.chatId)));
const custom = (c: Chat) => c.selected && (c.readMode && c.readMode !== 'inherit' || customIds.value.has(c.chatId));
const activeGrants = computed(() => (client.snapshot?.readGrants ?? []).filter(g => g.chatIds.includes(activeId.value) && activeGrant(g)));
const legacyPermission = computed(() => !selectedChat.value?.readMode || selectedChat.value.expiresAtMs != null);
const policyOpen = ref(false);
const selectedActionSummary = computed(() => selectedPolicy.value?.actions.map(action => actionLabels[action]).join('、') || '未选择操作');
const policyStatus = computed(() => {
  const p = selectedPolicy.value;
  if (!p) return '未设置策略';
  if (p.expiresAtMs !== null && p.expiresAtMs <= now.value) return '策略已到期';
  if (!p.enabled) return '策略未启用';
  if (!client.modelReady) return '模型未就绪，请在设置中检查模型连接';
  if (!p.modelConsent || p.modelFingerprint !== client.snapshot?.model?.fingerprint)
    return p.inherited && p.draftOnly ? '请在概览审阅全局模型授权' : '请在单独设置策略中确认模型授权';
  if (selectedChat.value?.paused || client.snapshot?.runtime.paused) return '活动已暂停';
  if (p.readBlocked || !activeGrants.value.some(g => g.grantId === p.readGrantId)) return '等待读取权限';
  if (!client.snapshot?.agent.enabled) return '代理未启用';
  if (ownerReplies.value) return '由你回复';
  if ((p.autoUntil ?? 0) > now.value) return '新来信先起草，发送前由你确认';
  return '策略已保存';
});
const category = ref<'p2p' | 'group' | 'excluded'>(selectedChat.value && !selectedChat.value.selected ? 'excluded' : selectedChat.value?.chatType ?? 'p2p');
const chats = computed(() => (client.snapshot?.chats ?? []).filter(c => c.selectable));
const filters = computed(() => ([
  { key:'p2p', label:'联系人', count:chats.value.filter(c => c.chatType === 'p2p' && c.selected).length },
  { key:'group', label:'群聊', count:chats.value.filter(c => c.chatType === 'group' && c.selected).length },
  { key:'excluded', label:'已排除', count:chats.value.filter(c => !c.selected).length },
] as const));
const limit = ref(30);
const matching = computed(() => {
  const keyword=query.value.trim().toLocaleLowerCase();
  return chats.value.filter(c => (category.value === 'excluded' ? !c.selected : (c.selected || needsRenewal(c)) && c.chatType === category.value)
    && (!keyword || client.contactMatches(c,keyword)));
});
watch([category, query], () => { limit.value = 30; });
const draftActions = ref<Record<string, boolean>>({});
const draftExpiry = ref('');
const expiryInput = ref<HTMLInputElement | null>(null);
let expiryEdited = false;
let expiryEditGeneration = 0;
const grantOpen = ref(false);
const grantTarget = ref<Chat | null>(null);
const grantTitle = computed(() => '单独读取 · ' + grantTarget.value?.name);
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
const settingsOpen = computed(() => !grantOpen.value && !policyOpen.value);
const individual = ref(false), blocked = ref(false), collect = ref(false), process = ref(false);
const useGlobal = computed(() => !individual.value || !selectedChat.value?.selected);
const globalRead = computed(() => client.globalRead);
const globalDraft = computed(() => !!globalPolicy.value?.enabled && globalPolicy.value.actions.includes('reply'));
const inScope = computed(() => !!selectedChat.value && client.inReplyScope(selectedChat.value.chatType));
const configured = computed(() => inScope.value && (individual.value ? process.value : globalDraft.value));
const canDraft = computed(() => globalPolicy.value?.draftOnly && globalDraft.value && globalRead.value && selectedChat.value?.readMode !== 'custom');
const directoryList = ref<HTMLElement>();
watch(matching, rows => {
  const index = rows.findIndex(c => c.chatId === activeId.value);
  // A changed task recipient or revoked conversation must never open the
  // next contact's profile as if it still belonged to the original target.
  if (communication.value && activeId.value && index<0 && !canEditCommunication.value) {
    communication.value=false;
    close();
    return;
  }
  if (index < 0) activeId.value = rows[0]?.chatId ?? '';
  else limit.value = Math.max(limit.value, index + 1);
}, { immediate:true });
watch([activeId,settingsOpen], () => {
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
  if (!chat || busy.value || expiredUnselected.value) return;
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
function openGrant(chat: Chat) {
  client.error = null;
  const time = Date.now();
  const previous = activeGrants.value[0];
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
  if (!grantReviewed.value || !grantOpen.value || busy.value) return;
  const target = grantTarget.value;
  if (!target || !selectedChat.value?.selected || target.chatId !== selectedChat.value.chatId) return;
  const start = Math.floor(new Date(earliest.value).getTime() / 1000);
  const end = new Date(expires.value).getTime();
  if (!Number.isSafeInteger(start) || start <= 0 || start >= Math.floor(Date.now() / 1000) || !Number.isFinite(end) ||
      end <= Date.now() || end > Date.now() + 30 * 86400000) {
    client.error = '起点须早于现在，到期时间须在未来 30 天内。'; return;
  }
  const result = await client.call('reading.grant', { scope: 'chat', chatIds: [target.chatId],
    earliestReadSec: start, expiresAtMs: end, maxWindowsPerChat: maxWindows.value, maxMessagesPerWindow: maxMessages.value,
    maxRequestsPerWindow: maxRequests.value, minIntervalMs: intervalSeconds.value * 1000 });
  if (result) { grantOpen.value = false; client.notify('已单独设置读取权限。'); }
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
  <Modal :open="settingsOpen" title="会话管理" manager @update:open="close">
    <div class="vc">
      <div class="dir">
        <div class="dir-left">
          <label class="searchbar"><Icon name="search"/><input v-model="query" aria-label="查找会话" :placeholder="category==='p2p'?'搜索联系人或称呼':'搜索当前分类'" autocomplete="off"></label>
          <div class="tabs" aria-label="会话分类">
            <button v-for="tab in filters" :key="tab.key" class="vs-tab" :class="{selected:category===tab.key}"
              :aria-pressed="category===tab.key" :aria-label="tab.label+' '+tab.count" @click="category=tab.key;query=''">{{ tab.label }}</button>
          </div>
          <div class="directory" ref="directoryList">
            <button v-for="chat in matching.slice(0,limit)" :key="chat.chatId" class="vs-chat-choice" :class="{selected:chat.chatId===activeId}" :aria-pressed="chat.chatId===activeId" @click="activeId=chat.chatId">
              <ConversationAvatar :seed="chat.chatId" :group="chat.chatType==='group'" :size="34"/>
              <span class="ellipsis" :title="client.contactNames.get(chat.chatId) || chat.name">{{ client.contactNames.get(chat.chatId) || chat.name }}</span>
              <small v-if="chat.chatType==='p2p' && chat.communication?.alias && !chat.communication.never && client.canEditCommunication(chat)"
                class="ellipsis contact-alias" :title="chat.communication.alias">{{chat.communication.alias}}</small>
              <small v-else-if="chat.paused || custom(chat)">{{ chat.paused ? '已暂停' : '单独设置' }}</small>
              <small v-else-if="chat.chatMode==='topic' || chat.groupMessageType==='thread'">{{chat.chatMode==='topic'?'话题群':'话题模式'}}</small>
            </button>
            <button v-if="matching.length>limit" class="plain" @click="limit+=30">显示更多</button>
            <button v-if="client.hasOlderChats && category!=='excluded'" class="plain" :disabled="busy || client.syncingChats" @click="client.syncChats(true)">从飞书加载更多</button>
            <p v-if="!matching.length" class="empty">{{ query?'未找到会话':'暂无会话' }}</p>
          </div>
          <button class="plain directory-sync" :disabled="!client.canSyncChats || busy || client.syncingChats" @click="client.syncChats()"><Icon name="refresh"/>{{client.syncingChats?'同步中…':'刷新会话'}}</button>
        </div>
        <div v-if="selectedChat" class="dir-detail">
          <div class="who">
            <ConversationAvatar :seed="activeId" :size="46" :group="selectedChat.chatType==='group'"/>
            <div class="identity"><h3 class="ellipsis" :title="client.contactNames.get(activeId) || selectedChat.name">{{ client.contactNames.get(activeId) || selectedChat.name }}</h3><small>飞书 · {{chatKind(selectedChat)}}{{ selectedChat.muted?' · 免打扰':'' }}</small></div>
            <div v-if="canEditCommunication" class="seg contact-sections" role="group" aria-label="会话设置分区">
              <button :class="{selected:!communication}" :aria-pressed="!communication" @click="communication=false">会话设置</button>
              <button :class="{selected:communication}" :aria-pressed="communication" @click="communication=true">沟通偏好</button>
            </div>
          </div>
          <component v-if="communication && canEditCommunication" :is="CommunicationEditor" :key="activeId"
            :chat="selectedChat" @close="close"/>
          <template v-else>
          <div class="conf-body" :key="activeId">
            <template v-if="!blocked">
              <div class="line"><span>会话规则</span>
                <div class="seg">
                  <button :class="{selected:useGlobal}" :aria-pressed="useGlobal" @click="individual=false">跟随全局</button>
                  <button :class="{selected:!useGlobal}" :aria-pressed="!useGlobal" :disabled="!selectedChat.selected" @click="individual=true">单独设置</button>
                </div>
              </div>
              <div class="line"><span>收集新消息</span>
                <b v-if="useGlobal">{{ !globalRead ? '未开启' : client.snapshot?.runtime.paused || globalRead.collectionPaused ? '已暂停' : globalRead.automatic ? '已开启' : '按需读取' }}</b>
                <Toggle v-else v-model="collect" label="收集此会话" :disabled="busy"/>
              </div>
              <template v-if="useGlobal || collect">
                <div class="line"><span>处理</span>
                  <div v-if="!useGlobal && canDraft && inScope" class="seg">
                    <button :class="{selected:process}" :aria-pressed="process" @click="process=true">起草</button>
                    <button :class="{selected:!process}" :aria-pressed="!process" @click="process=false">仅收集</button>
                  </div>
                  <b v-else>{{ configured ? selectedChat.chatType==='group' ? '@我 或 @所有人 时起草' : '收到私聊后起草' : '仅收集' }}</b>
                </div>
                <div v-if="configured" class="line"><span>发送</span><b>{{ client.replies.delivery === 'auto' ? '自动发送' : '逐条确认' }}</b></div>
              </template>
            </template>
            <div v-if="selectedChat.chatType==='group' && selectedChat.selected && !blocked" class="line">
              <span>重点关注<small>分析未 @ 我的新消息，不改变回复范围。</small></span>
              <button type="button" class="plain" @click="focusOpen=true">{{client.snapshot?.agent.focus?.rules.some(r=>r.chatId===activeId)?'关注设置':'关注群'}}</button>
            </div>
            <div class="line"><span>排除此会话<small>{{blocked?'解除后跟随全局设置':'停止收集和处理'}}</small></span>
              <Toggle v-model="blocked" label="排除此会话" :disabled="busy || expiredUnselected"/>
            </div>
            <details v-if="selectedChat.selected || expiredUnselected" :open="expiredUnselected || selectedChat.decision==='expired'" class="vc-advanced">
              <summary>更多设置</summary>
              <p class="vs-field-help">下列操作单独生效。</p>
<div class="vs-detail-block">
          <div v-if="selectedChat.selected" class="vs-row-title vs-gap-top">
            <div><strong>暂停这个会话</strong><p>停止收集和处理。</p></div>
            <Toggle :model-value="selectedChat.paused" label="暂停这个会话" :disabled="busy" @update:model-value="updateChat({ paused: $event })" />
          </div>
          <details v-if="(selectedChat.selected && legacyPermission) || expiredUnselected" :open="expiredUnselected || selectedChat.decision === 'expired'" class="vs-gap-top">
            <summary class="vs-field-help">{{ expiredUnselected ? '更新原许可' : '原会话许可与期限' }}</summary>
            <p v-if="expiredUnselected" class="vs-field-help">原许可已到期。请设置新期限，解除排除后仍暂停。</p>
            <div class="vs-permission-grid"><label v-for="action in actions" :key="action.key" class="vs-permission"><input v-model="draftActions[action.key]" type="checkbox" :disabled="busy"><span>{{ action.label }}</span></label></div>
            <div class="vs-field">
              <label class="vs-label" for="action-expiry">{{ expiredUnselected ? '新到期时间（必填）' : '许可到期时间（选填）' }}</label>
              <input id="action-expiry" ref="expiryInput" v-model="draftExpiry" @input="editExpiry" @change="editExpiry" class="vs-input" type="datetime-local" :disabled="!client.nativeAvailable || !client.ownedFeishuProfile">
            </div>
            <div class="vs-form-actions"><button class="vs-button" type="button" :disabled="busy" @click="saveActions">{{ expiredUnselected ? '保存并解除排除' : '保存读取设置与期限' }}</button></div>
          </details>
        </div>
        <template v-if="selectedChat.selected">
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
                :disabled="!client.feishuReady || (g.maxWindowsPerChat !== null && usage.windowsUsed >= g.maxWindowsPerChat) || client.snapshot?.runtime.paused || selectedChat.paused || busy"
                @click="readWindow(g, activeId)">读取一次</button>
            </div>
          </div>
          <div class="vs-form-actions">
            <button class="vs-button vs-button-small" type="button" :disabled="busy || !client.feishuReady || selectedChat.decision === 'expired'" @click="openGrant(selectedChat)">单独设置读取</button>
            <button v-if="selectedChat.readMode !== 'off'" class="vs-text-action" type="button" :disabled="busy" @click="setReadMode('off')">禁止读取</button>
            <button v-if="localRead" class="vs-text-action" type="button" :disabled="busy || !client.feishuReady" @click="setReadMode('inherit')">恢复全局读取</button>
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
              <span>模型回合 {{ selectedPolicy.usage.modelCalls }}</span>
              <span>工具 {{ selectedPolicy.usage.toolCalls }}</span>
              <span v-for="label in tokenUsageLabels(selectedPolicy.usage)" :key="label">{{ label }}</span>
              <span>外部动作 {{ selectedPolicy.usage.writes }}</span>
            </div>
          </template>
          <div class="vs-form-actions">
            <button class="vs-button vs-button-small" type="button" :disabled="!activeGrants.length || selectedChat.paused || busy" @click="client.error = null; policyOpen = true">单独设置策略</button>
            <button v-if="selectedPolicy" class="vs-text-action" type="button" :disabled="busy" @click="client.call('agent.policy.revoke', { policyId: selectedPolicy.policyId })">停用此会话策略</button>
            <button v-if="localPolicy" class="vs-text-action" type="button" :disabled="busy || !client.feishuReady" @click="inheritPolicy">恢复全局策略</button>
          </div>
        </div>
        </template>
      <div v-if="selectedChat.selected && selectedPolicy" class="vs-detail-footer">
        <span class="vs-field-help"><Icon name="hand" />接管后，代理停止起草和发送回复。{{selectedChat.chatType==='group'?'关注、':''}}记忆提炼、任务和学习按原设置继续。</span>
        <div class="vs-inline-actions">
          <button v-if="!ownerReplies" class="vs-button" type="button" :disabled="busy" @click="client.call('agent.takeover', { chatId: selectedChat.chatId, takenOver: true })"><Icon name="hand" />由我回复</button>
          <button v-if="ownerReplies" class="vs-button" type="button" :disabled="busy || !client.canRunAgent" @click="client.call('agent.takeover', { chatId: selectedChat.chatId, takenOver: false })"><Icon name="play" />恢复代理回复</button>
        </div>
      </div>
            </details>
          </div>
          <footer class="actions">
            <span v-if="client.error || client.chatSyncError" class="vs-field-help" role="alert">{{client.error || client.chatSyncError}}</span>
            <button class="btn" @click="close">取消</button><button class="primary" :disabled="busy || !client.feishuReady || expiredUnselected" @click="saveRules">保存</button>
          </footer>
          </template>
        </div>
        <EmptyState v-else icon="messages" title="选择联系人或群聊" />
      </div>
    </div>
  </Modal>
  <FocusDialog v-if="focusOpen" :chat-id="activeId" @close="focusOpen=false" />
  <PolicyDialog :open="policyOpen" :chat-id="activeId" @update:open="policyOpen = $event" />
  <Modal :open="grantOpen" :title="grantTitle" wide @update:open="grantOpen = $event" description="仅替换此会话的读取权限。">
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
      <label class="vs-consent vs-gap-top"><input v-model="grantReviewed" type="checkbox"><span>允许此会话按上述范围读取消息。</span></label>
      <div class="vs-form-actions">
        <button class="vs-button vs-primary" type="submit" :disabled="!grantReviewed || busy || !client.feishuReady">保存单独读取</button>
        <button class="vs-button" type="button" @click="grantOpen = false">取消</button>
      </div>
    </form>
  </Modal>
</template>
