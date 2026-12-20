<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { MessageView } from '../../shared/ipc';
import FocusDialog from '../components/FocusDialog.vue';
import FocusFeed from '../components/FocusFeed.vue';
import ConversationReview from '../components/ConversationReview.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import ConversationAvatar from '../components/ConversationAvatar.vue';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import { activityGroups, type ConversationGroup, type ConversationTab } from '../conversations';
import { day, outgoing, sender, timeLabel, useConversationHistory } from '../conversation-history';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const tabs: ConversationTab[] = ['待处理', '关注', '新动态', '已处理'];
const tab = ref<ConversationTab>(client.queue.count ? '待处理' : '新动态');
const query = ref(''), chosen = ref(''), limit = ref(40);
const search = ref<HTMLInputElement>(), list = ref<HTMLElement>(), dock = ref<HTMLElement>();
const names = computed(() => new Map(client.snapshot?.chats.map(c => [c.chatId,c])));
const keyword = computed(() => query.value.trim().toLocaleLowerCase());
const focusGroup = ref(''), configure = ref<string>();
const focus = computed(() => client.snapshot?.agent.focus);
const watched = computed(() => (focus.value?.rules ?? []).filter(r => names.value.get(r.chatId)?.name.toLocaleLowerCase().includes(keyword.value))
  .sort((a,b) => b.count-a.count || b.since-a.since));
watch(() => client.snapshot?.connection.accountAlias, () => {focusGroup.value=''; configure.value=undefined;});
watch(focus, value => { if(!value?.rules.some(r => r.chatId===focusGroup.value))focusGroup.value=''; });
const groups = computed<ConversationGroup[]>(() => {
  if(tab.value==='关注')return [];
  const {replies,decisions,done} = client.queue;
  const term = keyword.value;
  const match = (id:string) => !term || names.value.get(id)?.name.toLocaleLowerCase().includes(term);
  let sections: ConversationGroup[];
  if (term) {
    const pending = [...replies, ...decisions].filter(r => match(r.chatId));
    const pendingIds = new Set(pending.map(r => r.chatId));
    const rest = client.selectedChats.filter(c => !pendingIds.has(c.chatId));
    sections = [{title:'待处理', rows:pending, icon:'reply'}, ...activityGroups(rest,client.recentChats,true)];
  } else if (tab.value === '待处理') {
    sections = [{title:'待回复', rows:replies, icon:'reply'}, {title:'待决定',rows:decisions,icon:'decision'}];
  } else if (tab.value === '已处理') {
    sections = [{title:'已处理',rows:done,icon:'check'}];
  } else {
    sections = activityGroups(client.newChats,client.recentChats,false);
  }
  return sections.map(section => ({...section, rows:section.rows.filter(row => match(row.chatId))})).filter(section => section.rows.length);
});
const rows = computed(() => groups.value.flatMap(group => group.rows.slice(0,limit.value)));
const active = computed(() => rows.value.find(r => r.key === chosen.value) ?? rows.value[0]);
const chat = computed(() => names.value.get(active.value?.chatId));
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === active.value?.chatId && !p.revoked));
const group = computed(() => chat.value?.chatType === 'group');
const task = computed(() => active.value?.task);
const approval = computed(() => active.value?.approval);
const target = computed(() => String(approval.value?.arguments.parentMessageId ?? task.value?.source.messageIds.at(-1) ?? ''));
const {scroller, history, more, loading, failed, load} = useConversationHistory(chat, target);
const source = computed(() => target.value ? history.value.find(m => m.messageId === target.value) : history.value.at(-1));
const incoming = computed(() => approval.value?.incoming || task.value?.incoming);
const reviewing = computed(() => !!approval.value || !!task.value && (tab.value==='待处理' || !!keyword.value));
const decision = computed(() => reviewing.value && !approval.value && task.value);
const taken = computed(() => chat.value?.takenOver || policy.value?.takenOver);
const subtitle = computed(() => {
  if (!chat.value?.selected) return '已排除';
  if (chat.value.paused) return '会话已暂停';
  if (taken.value) return policy.value?.autoUntil ? '本人已回复 · 暂缓起草' : '我来处理';
  if (!chat.value.actions.read_context) return '未开启读取';
  if (!client.inReplyScope(chat.value.chatType) || !policy.value?.enabled || !policy.value.actions.includes('reply')) return '仅收集';
  if (client.replies.delivery === 'auto') return group.value ? '仅在 @ 我时自动回复' : '自动发送';
  return group.value ? '仅在 @ 我时起草' : '发送前逐条确认';
});
const collectingAllowed = computed(() => !!client.globalRead);
const empty = computed(() => !client.feishuReady ? '连接飞书后收取消息' : keyword.value ? '未找到会话'
  : tab.value === '待处理' ? '暂无待处理消息' : tab.value === '已处理' ? '暂无处理记录' : client.syncingChats ? '正在同步…' : '暂无新动态');

let manualTab = false;
function changeTab(value: ConversationTab) {
  manualTab = true;
  tab.value = value;
  query.value = '';
  chosen.value = '';
}
watch(() => client.queue.count, (count, old) => {
  if (count && !old && !manualTab && !keyword.value) tab.value = '待处理';
});
watch([tab, keyword], () => {
  limit.value = 40;
  if (list.value) list.value.scrollTop = 0;
});
watch(() => active.value?.key, key => {
  chosen.value = key || '';
  nextTick(() => list.value?.querySelector('.chosen')?.scrollIntoView({block:'nearest'}));
}, {immediate:true});

function shortcuts(event: KeyboardEvent) {
  if (event.isComposing || event.defaultPrevented || document.querySelector('[role="dialog"]')) return;
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    search.value?.select();
    return;
  }
  if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey || !active.value) return;
  const el = event.target as HTMLElement;
  if (el.closest('textarea, input, select, [contenteditable], a, button:not(.row)')) return;
  if (event.key === 'Enter') {
    event.preventDefault();
    dock.value?.querySelector('textarea')?.focus();
  } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault();
    const index = rows.value.indexOf(active.value) + (event.key === 'ArrowDown' ? 1 : -1);
    if (rows.value[index]) chosen.value = rows.value[index].key;
    nextTick(() => list.value?.querySelector<HTMLElement>('.chosen')?.focus());
  }
}
onMounted(() => window.addEventListener('keydown', shortcuts));
onBeforeUnmount(() => window.removeEventListener('keydown', shortcuts));

async function saveDecision() {
  const t = task.value;
  if (!t || client.busy) return;
  if (await client.call('tasks.inbox',{action:'save',taskId:t.taskId,version:t.informationVersion??0,note:''}))
    client.notify('已加入任务。');
}
const capture = ref<MessageView>(), title = ref('');
const titleTooLong = computed(() => new TextEncoder().encode(title.value.trim()).length > 240);
function add(message?:MessageView) {
  if (!message?.text || message.deleted || message.bodyDeleted) return;
  capture.value = message;
  title.value = Array.from(message.text.trim()).slice(0,56).join('');
}
watch([() => active.value?.key, () => client.snapshot?.data.bodyCount], ([key,count],[old,previous]) => {
  if (key !== old || (count ?? 0) < (previous ?? 0)) capture.value = undefined;
});
async function saveTask() {
  const message = capture.value;
  if (!message || !title.value.trim() || titleTooLong.value || client.busy) return;
  if (await client.call('tasks.capture',{chatId:message.chatId,messageId:message.messageId,title:title.value.trim()})) {
    capture.value = undefined;
    client.notify('已加入任务。');
  }
}
</script>

<template>
  <div class="vc vc-workspace">
    <section class="vc-list">
      <div class="list-title" data-tauri-drag-region>
        <h1 data-tauri-drag-region>会话</h1>
      </div>
      <label class="searchbar">
        <Icon name="search"/>
        <input ref="search" v-model="query" aria-label="搜索联系人或群聊" placeholder="搜索联系人或群聊" autocomplete="off" @keydown.esc="query=''" @keydown.enter="search?.blur()">
        <button v-if="query" class="icon" aria-label="清空搜索" @click="query=''"><Icon name="x"/></button><kbd v-else>⌘ K</kbd>
      </label>
      <div class="tabs" aria-label="会话筛选">
        <button v-for="name in tabs" :key="name" :aria-label="name" :class="{selected:tab===name}" :aria-pressed="tab===name" @click="changeTab(name)">
          {{ name }}<span v-if="name==='关注'&&focus?.count" class="vs-nav-count">{{focus.count>99?'99+':focus.count}}</span>
        </button>
      </div>
      <div v-if="tab==='关注'" class="vc-rows">
        <button class="row" :class="{chosen:!focusGroup}" @click="focusGroup=''">
          <Icon name="messages"/><span class="row-name">全部关注</span>
        </button>
        <button v-for="r in watched" :key="r.chatId" class="row" :class="{chosen:r.chatId===focusGroup}" @click="focusGroup=r.chatId">
          <ConversationAvatar :seed="r.chatId" group :size="40"/>
          <span class="row-main">
            <span class="row-top"><span class="row-name ellipsis">{{names.get(r.chatId)?.name}}</span><b v-if="r.count" class="vs-nav-count">{{r.count}}</b></span>
            <span class="row-summary ellipsis">{{r.until && r.until<=client.now?'已到期':!r.active?'待核对授权':r.failed?'分析中断 · 查看详情':r.pending?'有 '+r.pending+' 条待分析':r.instruction || '综合关注'}}{{names.get(r.chatId)?.muted?' · 免打扰':''}}</span>
          </span>
        </button>
        <p v-if="keyword&&!watched.length" class="idle-note">没有匹配的关注群</p>
      </div>
      <div v-else ref="list" class="vc-rows">
        <p v-if="client.chatSyncError" class="vs-inline-notice" role="alert">{{ client.chatSyncError }}</p>
        <template v-for="section of groups" :key="section.title">
          <h3 v-if="section.title" class="section-name" :class="{ask:section.icon==='decision'}">
            <Icon v-if="section.icon" :name="section.icon"/>{{section.title}}<span class="digit">{{section.rows.length}}</span>
          </h3>
          <button v-for="r in section.rows.slice(0,limit)" :key="r.key" class="row" :class="{chosen:r.key===active?.key}" :aria-pressed="r.key===active?.key" @click="chosen=r.key">
            <ConversationAvatar :seed="r.chatId" :group="names.get(r.chatId)?.chatType==='group'" :size="42"/>
            <span class="row-main">
              <span class="row-top"><span class="row-name ellipsis">{{ names.get(r.chatId)?.name || '未识别会话' }}</span><time v-if="r.time">{{timeLabel(r.time,true)}}</time></span>
              <span v-if="r.summary" class="row-summary ellipsis"><template v-if="r.senderName">{{r.senderName}}：</template><b v-if="r.mentionedMe || (r.approval?.toolName==='messages_reply' && names.get(r.chatId)?.chatType==='group' && r.task?.businessKey.startsWith('inbox:'))">@我 </b>{{r.summary}}</span>
            </span>
          </button>
          <button v-if="section.rows.length>limit" class="plain" @click="limit+=40">显示更多</button>
        </template>
        <div v-if="!groups.length" class="empty">{{ empty }}</div>
      </div>
      <div v-if="tab==='关注'" class="list-foot"><button class="plain" :disabled="!client.feishuReady" @click="configure=''">添加关注群</button></div>
      <div v-else class="list-foot"><kbd>↑</kbd><kbd>↓</kbd>切换会话<template v-if="reviewing"><i class="divider"></i><kbd>↵</kbd>{{decision?'补充决定':'编辑草稿'}}</template></div>
    </section>
    <FocusFeed v-if="tab==='关注'" :chat-id="focusGroup" @configure="configure=$event" @pending="changeTab('待处理')" />
    <section v-else class="vc-thread">
      <template v-if="active && chat">
        <header class="detail-title" data-tauri-drag-region>
          <ConversationAvatar :seed="chat.chatId" :group="group" :size="41"/>
          <div class="identity" data-tauri-drag-region>
            <div class="name" data-tauri-drag-region><h2 class="ellipsis">{{chat.name}}</h2><span class="tag">{{ group?'群聊':'私聊' }}</span></div>
            <small class="ellipsis">{{subtitle}}</small>
          </div>
          <button v-if="group && chat.selected" class="plain" @click="configure=chat.chatId">{{focus?.rules.some(r=>r.chatId===chat?.chatId)?'已关注':'关注群'}}</button>
          <button v-if="source?.text && !source.bodyDeleted && !source.deleted && chat.selected" class="plain" :disabled="client.busy || !client.feishuReady" @click="add(source)"><Icon name="addTask"/>加入任务</button>
          <button v-else-if="task?.businessKey.startsWith('inbox:') && task.status!=='unknown' && chat.selected" class="plain" :disabled="client.busy || !client.feishuReady" @click="saveDecision"><Icon name="addTask"/>加入任务</button>
          <i class="separator"></i>
          <button class="icon" title="会话设置" aria-label="会话设置" @click="client.conversationPanel={kind:'directory',chatId:chat.chatId}"><Icon name="settings"/></button>
        </header>
        <div class="history" ref="scroller">
          <button v-if="more || failed" class="plain" :disabled="loading" @click="load(more)">{{ failed?'重新加载':'查看更早消息' }}</button>
          <template v-for="(m,index) of history" :key="m.messageId">
            <div v-if="!index || day(m.createTimeMs)!==day(history[index-1].createTimeMs)" class="date">{{day(m.createTimeMs)}}</div>
            <div v-if="m.messageId===target && reviewing" class="unread"><i class="quote"></i>新消息<i class="quote"></i></div>
            <article class="msg" :class="{mine:outgoing(m),current:m.messageId===target}">
              <ConversationAvatar :seed="outgoing(m)?'owner':group?sender(m,chat):chat.chatId" :size="35"/>
              <div class="content">
                <div class="sender">
                  <span class="ellipsis" :title="m.source==='self_unattributed'?'本人消息 · 来源待核对':m.source==='agent_echo'?'代理发送 · 已核对':''">{{sender(m,chat)}}</span>
                  <time class="time">{{timeLabel(m.createTimeMs)}}</time>
                  <span v-if="m.baseline" class="tag">历史消息</span>
                  <button v-if="m.text && !m.bodyDeleted && !m.deleted && chat.selected" class="vc-bookmark" title="加入任务" aria-label="从此消息加入任务" :disabled="client.busy || !client.feishuReady" @click="add(m)"><Icon name="addTask"/></button>
                </div>
                <div class="bubble"><b v-if="m.mentionedMe" class="at">@我 </b>{{ m.bodyDeleted?'正文已删除':m.deleted?'消息已撤回':m.text || '仅保存 '+m.msgType+' 元数据' }}</div>
              </div>
            </article>
          </template>
          <div v-if="incoming && !source && !loading" class="msg"><div class="content"><span class="sender">消息原文</span><div class="bubble">{{ incoming }}</div></div></div>
          <div v-if="!history.length && !incoming && !loading" class="empty"><Icon name="messages"/>暂无本机消息</div>
        </div>
        <div ref="dock" class="dock">
          <ConversationReview v-if="reviewing" :key="active.key" :item="active" :recipient="source?.senderName || chat.name"/>
          <div v-else-if="taken || task && !reviewing" class="done">
            <Icon name="check"/>{{ taken?'本人处理中':task?.reason || '已处理' }}
            <span class="spacer"></span>
            <button v-if="taken" class="btn" :disabled="client.busy || !client.canRunAgent" @click="client.call('agent.takeover',{chatId:chat.chatId,takenOver:false})">继续此会话</button>
          </div>
          <div v-else-if="!collectingAllowed && client.feishuReady" class="idle-note">
            <button class="plain" @click="client.conversationPanel={kind:'inbox'}">开启自动收信</button>
          </div>
        </div>
      </template>
      <div v-else class="empty" data-tauri-drag-region>
        <button v-if="client.feishuReady" class="icon empty-settings" title="会话设置" aria-label="会话设置" @click="client.conversationPanel={kind:'directory'}"><Icon name="settings"/></button>
        <Icon name="messages"/>{{active?'会话不可用':empty}}
        <ApprovalCard v-if="approval" :key="active.key" :approval="approval"/>
        <button v-if="client.feishuReady && !collectingAllowed" class="primary" @click="client.conversationPanel={kind:'inbox'}">开启自动收信</button>
        <button v-else-if="client.feishuReady && tab!=='新动态'" class="plain manage" @click="changeTab('新动态')">查看新动态</button>
      </div>
    </section>
  </div>
  <FocusDialog v-if="configure!==undefined" :chat-id="configure" @close="configure=undefined" @saved="focusGroup=$event"/>
  <Modal :open="!!capture" title="加入任务" @update:open="capture=undefined">
    <form @submit.prevent="saveTask">
      <p class="vs-field-help">{{ chat?.name }}</p>
      <input v-model="title" class="vs-input" aria-label="任务名称" maxlength="120" autocomplete="off">
      <p v-if="titleTooLong" class="vs-field-help">任务名称最多 240 字节。</p>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
      <div class="vs-form-actions">
        <button type="button" class="vs-button" @click="capture=undefined">取消</button>
        <button class="vs-button vs-primary" :disabled="client.busy || !title.trim() || titleTooLong">加入</button>
      </div>
    </form>
  </Modal>
</template>
