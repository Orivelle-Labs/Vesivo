<script setup lang="ts">
import { computed, defineAsyncComponent, h, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { MessageView, MethodMap } from '../../shared/ipc';
import { useRouter } from 'vue-router';
import type { DelegationSeed } from '../delegation';
import FocusDialog from '../components/FocusDialog.vue';
import ConversationIssueBar from '../components/ConversationIssueBar.vue';
import ConversationReview from '../components/ConversationReview.vue';
import TopicMark from '../components/TopicMark.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import ConversationAvatar from '../components/ConversationAvatar.vue';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import MessageText from '../components/MessageText.vue';
import { messageBody, plainMessageText } from '../message-text';
import { chatKind, inboxSections, issueThread, nextIssueKey, reviewLabel, threadName, turnSize, type ConversationGroup, type ConversationItem, type ConversationTab } from '../conversations';
import { dateLabel } from '../agent';
import { day, outgoing, sender, timeLabel, useConversationHistory, useHandledHistory } from '../conversation-history';
import { useClientStore } from '../stores/client';
import { useTurnClickGuard } from '../composables/useTurnClickGuard';
import { useSelectionIndicator } from '../composables/useSelectionIndicator';
import { hasTopicDirectory, useTopicDirectory } from '../composables/useTopicDirectory';

const client = useClientStore();
const router = useRouter();
async function delegate(seed:DelegationSeed) {
  client.delegationSeed=seed;
  try { await router.push({name:'tasks'}); }
  finally { if (client.delegationSeed===seed) client.delegationSeed=undefined; }
}
const ConversationSummary = defineAsyncComponent(()=>import('../components/ConversationSummary.vue'));
const TopicIndex = defineAsyncComponent(()=>import('../components/TopicIndex.vue'));
const TopicToolbar = defineAsyncComponent(()=>import('../components/TopicToolbar.vue'));
const directory = useTopicDirectory();
const topicIndex = ref<InstanceType<typeof TopicIndex>>();
const FocusFeed = defineAsyncComponent({
  loader: () => import('../components/FocusFeed.vue'),
  errorComponent: () => h('p', { class:'empty', role:'alert' }, '关注页未能加载，请重新打开会话页。'),
});
const guardTurnClick = useTurnClickGuard();
const tabs: ConversationTab[] = ['待处理', '关注', '已处理'];
const tab = ref<ConversationTab>('待处理');
const filters = useSelectionIndicator(tab);
const query = ref(''), chosen = ref(''), limit = ref(40);
const opened = ref(''), recordId = ref(''), showRecords = ref(false);
const search = ref<HTMLInputElement>(), list = ref<HTMLElement>(), dock = ref<HTMLElement>();
const reviewPanel = ref<InstanceType<typeof ConversationReview>>();
const names = computed(() => new Map(client.snapshot?.chats.map(c => [c.chatId,c])));
const keyword = computed(() => query.value.trim().toLocaleLowerCase());
const inbox = computed(() => tab.value === '待处理' && !keyword.value);
const collapsed = ref(false), issueKey = ref('');
const focusGroup = ref(''), configure = ref<string>();
const focus = computed(() => client.snapshot?.agent.focus);
const {rows:done,loading:loadingRecords,failed:recordsFailed,load:reloadRecords} = useHandledHistory(computed(() => tab.value==='已处理'));
const clearing = ref(false);
const undo = ref<{changeId:string;message:string;key:string}>();
let undoTimer: ReturnType<typeof setTimeout> | undefined;
function dismissUndo() { clearTimeout(undoTimer); undo.value=undefined; }
onBeforeUnmount(dismissUndo);
const handledList = computed(()=>done.value.map(r=>[r.chatId,r.task?.taskId,r.time,r.records?.length].join('/')).join('|'));
watch([handledList,tab,keyword,loadingRecords],()=>{ clearing.value=false; });
async function changeHandled(params:MethodMap['tasks.handled']) {
  if(client.busyFor('handled') || params.action==='clear' && (!clearing.value || keyword.value || recordsFailed.value || loadingRecords.value)) return;
  const account = client.snapshot?.connection.accountAlias;
  const before = client.snapshot?.agent.handledRevision;
  const key = active.value?.key ?? '';
  const name = chat.value?.name;
  const result = await client.call('tasks.handled',params);
  const changeId = client.snapshot?.agent.handledRevision;
  if(!result || !account || client.snapshot?.connection.accountAlias!==account || !changeId || changeId===before) return;
  clearing.value=false;
  if(params.action==='undo') {
    chosen.value=undo.value?.key ?? '';
    dismissUndo();
    return;
  }
  dismissUndo();
  undo.value={changeId,key,message:params.action==='clear'?'已清理全部会话':name?'已关闭会话「'+name+'」':'已关闭会话'};
  undoTimer=setTimeout(dismissUndo,8000);
}
const counts = computed<Record<ConversationTab,number>>(() => ({
  '待处理':client.queue.count, '关注':focus.value?.count ?? 0, '已处理':0,
}));
const badge = (count:number) => count > 99 ? '99+' : count;
const tabHint: Partial<Record<ConversationTab,string>> = {
  '待处理':'按会话汇总未完成事项。其他未读与新会话单独列出，不计入待处理。',
  '关注':'你关注的群聊进展，数字为尚未标为知悉的动态条数。',
};
const watched = computed(() => (focus.value?.rules ?? []).filter(r => names.value.get(r.chatId)?.name.toLocaleLowerCase().includes(keyword.value))
  .sort((a,b) => b.count-a.count || b.since-a.since));
watch(() => client.snapshot?.connection.accountAlias, () => {
  dismissUndo(); clearing.value=false;
  focusGroup.value=''; configure.value=undefined;
  issueKey.value=''; collapsed.value=false;
  opened.value=chosen.value=recordId.value=''; showRecords.value=false;
});
watch(focus, value => { if(!value?.rules.some(r => r.chatId===focusGroup.value))focusGroup.value=''; });
const groups = computed<ConversationGroup[]>(() => {
  if(tab.value==='关注')return [];
  const term = keyword.value;
  const match = (id:string) => !term || client.contactMatches(names.value.get(id),term);
  let sections: ConversationGroup[];
  if (tab.value === '已处理') {
    sections = [{title:'已处理会话',rows:done.value,icon:'check'}];
  } else {
    sections = inboxSections(client.queue,client.selectedChats,client.recentChats,!!term,opened.value);
  }
  // Keep the transition group mounted while the final read row leaves.
  return sections.map(section => ({...section, rows:section.rows.filter(row => match(row.chatId))}))
    .filter(section => section.rows.length);
});
// New arrivals must not push the reader off the last visible page.
const visibleLimit = computed(() => inbox.value && chosen.value
  ? Math.max(limit.value, ...groups.value.map(section=>section.rows.findIndex(r=>r.key===chosen.value)+1))
  : limit.value);
const rows = computed(() => groups.value.flatMap(group => group.collapsible && collapsed.value ? [] : group.rows.slice(0,visibleLimit.value)));
const listRow = computed(() => rows.value.find(r => r.key === chosen.value) ?? rows.value[0]);
// The topic pane can navigate to a group outside the current list or to a
// topic with no pending issues. Never borrow the first draft in that group.
const activeRow = computed<ConversationItem|undefined>(() => {
  if (!directory.chat) return listRow.value;
  const chatId=directory.chat.chatId, id=directory.thread;
  const issues=id ? client.queue.all.filter(i=>i.chatId===chatId && issueThread(i)===id) : [];
  return {chatId, key:'topic/'+chatId+'/'+id, issues, time:0, summary:''};
});
const issues = computed(() => activeRow.value?.issues ?? []);
watch(issues,(items,previous)=>{ issueKey.value=nextIssueKey(items,issueKey.value,previous); },{immediate:true});
const active = computed(() => issues.value.find(item=>item.key===issueKey.value) ?? issues.value[0] ?? activeRow.value);
const withIssueBar = computed(() => issues.value.length>1 || !!client.quickNoReply(active.value));
const chat = computed(() => names.value.get(active.value?.chatId));
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === active.value?.chatId && !p.revoked));
const group = computed(() => chat.value?.chatType === 'group');
const records = computed(() => active.value?.records ?? []);
const task = computed(() => records.value.find(t => t.taskId === recordId.value) ?? active.value?.task);
const activeBusy = computed(() => client.busyFor('chat', {chatId:chat.value?.chatId, taskId:task.value?.taskId}));
const approval = computed(() => active.value?.approval);
// A review follows its source topic. Browsing a different topic or the whole
// group must never present that review's editor beside unrelated messages.
const browse = ref<string>();
const boundThread = computed(() => active.value && group.value ? issueThread(active.value,task.value) : '');
watch([()=>client.snapshot?.connection.accountAlias,()=>activeRow.value?.key,()=>active.value?.key,recordId],()=>{
  browse.value=undefined;
},{flush:'sync'});
const thread = computed(() => directory.chat ? directory.thread : browse.value ?? boundThread.value);
const onTarget = computed(() => thread.value === boundThread.value);
const target = computed(() => onTarget.value
  ? String((approval.value ?? active.value?.heldDraft)?.arguments.parentMessageId ?? task.value?.source.messageIds.at(-1) ?? '') : '');
const readingActivity = computed(() => !directory.chat && !!opened.value && opened.value === activeRow.value?.key);
const historyChat = computed(()=>directory.chat && !directory.feed && !thread.value ? undefined : chat.value);
const {scroller, history, more, newer, loading, failed, load, markRead, restore, restoreOption, hit, moveHit, loadNewer} =
  useConversationHistory(historyChat, target, readingActivity, thread, computed(()=>directory.chat ? directory.term : undefined));
const showTopics = computed(()=>chat.value && group.value && chat.value.selected && client.feishuReady &&
  (hasTopicDirectory(chat.value) || thread.value || history.value.some(m=>m.threadId)));
const threadTitle = computed(() => thread.value && (directory.current?.threadTitle || history.value.find(m=>m.threadId===thread.value && m.threadTitle)?.threadTitle));
const topicName = computed(() => thread.value && threadName(thread.value,threadTitle.value));
const created = computed(()=>{
  const at=directory.current?.rootCreatedAtMs;
  if (!directory.current || directory.feed) return '';
  if (!at) return '原帖不在当前可读范围内';
  const utcDay=(ms:number)=>{ const d=new Date(ms);return Date.UTC(d.getFullYear(),d.getMonth(),d.getDate()); };
  const days=(utcDay(client.now)-utcDay(at))/86400000;
  return days>0 ? '话题创建于 '+days+' 天前' : '';
});
function openTopics(id=thread.value,detail=false) {
  if (activeBusy.value || !showTopics.value || !chat.value) return;
  opened.value='';
  directory.open(chat.value.chatId,id,detail);
}
function openRecentGroup() {
  if (activeBusy.value || !client.feishuReady) return;
  if (showTopics.value) return openTopics();
  const group=directory.groups[0];
  if (group) {
    opened.value='';
    directory.open(group.chatId);
  }
}
function readHistory() {
  if (!directory.chat) opened.value=activeRow.value?.key || '';
  void markRead();
}
const source = computed(() => target.value ? history.value.find(m => m.messageId === target.value) : history.value.at(-1));
const incoming = computed(() => onTarget.value && ((approval.value ?? active.value?.heldDraft)?.incoming || task.value?.incoming));
const reviewing = computed(() => onTarget.value && (!!approval.value || !!task.value && (!!directory.chat || tab.value==='待处理')));
const groupedIds = computed(() => new Set(reviewing.value && turnSize(task.value)>1 ? task.value?.source.messageIds : []));
const turnStart = computed(() => groupedIds.value.size
  ? history.value.find(m=>groupedIds.value.has(m.messageId))?.messageId ?? target.value : target.value);
const taken = computed(() => !policy.value?.autoUntil && (chat.value?.takenOver || policy.value?.takenOver));
const subtitle = computed(() => {
  if (!chat.value?.selected) return '已排除';
  if (chat.value.paused) return '会话已暂停';
  if (!chat.value.actions.read_context) return '未开启读取';
  if (client.snapshot?.runtime.paused || client.snapshot?.runtime.sleeping) return '全部活动已暂停';
  if (!client.snapshot?.agent.enabled) return '自主代理已关闭';
  if (taken.value) return '由你回复';
  if (!client.inReplyScope(chat.value.chatType) || !policy.value?.enabled || !policy.value.actions.includes('reply')) return '仅收集';
  if (!client.modelReady) return '模型未就绪';
  if (!policy.value.modelConsent || policy.value.modelFingerprint!==client.snapshot.model?.fingerprint) return '待确认模型授权';
  if (reviewing.value && task.value?.humanHandling) return '本轮不会自动发送';
  const quietUntil = thread.value ? policy.value.topicQuietUntil?.[thread.value] : policy.value.autoUntil;
  if ((quietUntil ?? 0) > client.now) return thread.value ? '此话题的新回复发送前由你确认' : '新来信先起草，发送前由你确认';
  if (group.value && client.snapshot?.agent.broadcastNeedsDecision) return '@我时自动回复，@所有人由你决定';
  if (client.replies.delivery === 'auto') return group.value ? '@我或 @所有人时自动回复' : '自动发送';
  return group.value ? '@我或 @所有人时起草' : '发送前逐条确认';
});
const collectingAllowed = computed(() => !!client.globalRead);
const empty = computed(() => !client.feishuReady ? '连接飞书后收取消息' : loadingRecords.value ? '正在加载处理记录…' : recordsFailed.value ? '处理记录未加载完整' : keyword.value ? '未找到会话'
  : tab.value === '待处理' ? '暂无待处理消息' : tab.value === '已处理' ? '暂无处理记录' : '暂无关注');
const pendingHint = computed(() => {
  const state = client.snapshot;
  if (!state || !client.feishuReady || keyword.value || tab.value !== '待处理') return '';
  if (state.runtime.paused || state.runtime.sleeping) return '全部活动已暂停，暂时不会生成新草稿。';
  if (!state.agent.enabled) return '自主代理已关闭。要生成回复草稿，请在「概览」开启自主代理。';
  if (!client.modelReady) return '模型尚未就绪，请在「设置」检查模型连接。';
  if (client.globalRead?.collectionPaused) return '自动收集已暂停，请在「概览」检查收信状态。';
  if (active.value?.review?.recovery) return '';
  if (!state.autonomousEnabled) return '暂无可处理的会话，请检查收信授权和会话设置。';
  if (client.replies.delivery === 'auto') return '已开启自动发送，仍需你决定的事项会留在这里。';
  return '';
});

let manualTab = false;
function changeTab(value: ConversationTab) {
  directory.close();
  manualTab = true;
  opened.value = '';
  tab.value = value;
  query.value = '';
  chosen.value = '';
}
function openFocusReply(chatId:string, taskId?:string) {
  changeTab('待处理');
  chosen.value='chat/'+chatId;
  issueKey.value=issues.value.find(item=>item.task?.taskId===taskId)?.key ?? '';
}
watch(() => client.conversationTarget, target => {
  if (target) {
    if (target==='列表') directory.close();
    else changeTab('待处理');
    if(target==='未读'){
      collapsed.value=false;
      chosen.value=groups.value.flatMap(s=>s.rows).find(r=>r.unread)?.key ?? groups.value.find(s=>s.collapsible)?.rows[0]?.key ?? '';
    }
    client.conversationTarget = null;
  }
}, { immediate: true });
function openRow(key:string) {
  opened.value = chosen.value = key;
  nextTick(() => {
    if (!readingActivity.value || !scroller.value) return;
    // Opening a pending reply to the newest message should reveal it even
    // after a resize or a history repair. Keep older review targets in view.
    if (activeRow.value?.unread && (!reviewing.value || history.value.at(-1)?.messageId === target.value)) {
      scroller.value.scrollTop = scroller.value.scrollHeight;
    }
    void markRead();
  });
}
function leaveActivity(element: Element) {
  if (!inbox.value) return;
  const row = element as HTMLButtonElement;
  // Preserve the outgoing row's position as the other rows move up. It is
  // no longer a target for clicks, accessibility or arrow-key navigation.
  row.style.setProperty('--row-top', row.offsetTop + 'px');
  row.inert = true;
  row.classList.remove('chosen');
}
watch(() => client.queue.count, (count, old) => {
  if (count && !old && !manualTab && !keyword.value && !opened.value) tab.value = '待处理';
});
watch([tab, keyword], () => {
  opened.value = '';
  limit.value = 40;
  if (list.value) list.value.scrollTop = 0;
});
watch(() => listRow.value?.key, key => {
  recordId.value = '';
  showRecords.value = false;
  if (key !== opened.value) opened.value = '';
  chosen.value = key || '';
  nextTick(() => list.value?.querySelector('.chosen')?.scrollIntoView({block:'nearest'}));
}, {immediate:true});

function shortcuts(event: KeyboardEvent) {
  if (event.isComposing || event.defaultPrevented || document.querySelector('[role="dialog"]')) return;
  if (directory.chat) {
    if (activeBusy.value) return;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase()==='f') {
      event.preventDefault();
      topicIndex.value?.focus();
    } else if (event.key==='Escape' && !(event.target as HTMLElement).closest('textarea,input,[contenteditable]')) {
      if (directory.query) topicIndex.value?.clear();
      else if (directory.detail && topicIndex.value?.$el.offsetWidth===0) directory.detail=false;
      else directory.close();
    }
    return;
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    search.value?.select();
    return;
  }
  if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey || !activeRow.value) return;
  const el = event.target as HTMLElement;
  if (el.closest('textarea, input, select, [contenteditable], a, button:not(.row)')) return;
  if (event.key === 'Enter') {
    event.preventDefault();
    if (reviewing.value) dock.value?.querySelector<HTMLElement>('textarea, input.task-title')?.focus();
    else openRow(activeRow.value.key);
  } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault();
    const index = rows.value.indexOf(activeRow.value) + (event.key === 'ArrowDown' ? 1 : -1);
    if (rows.value[index]) openRow(rows.value[index].key);
    nextTick(() => list.value?.querySelector<HTMLElement>('.chosen')?.focus());
  }
}
onMounted(() => window.addEventListener('keydown', shortcuts));
onBeforeUnmount(() => window.removeEventListener('keydown', shortcuts));

async function saveDecision() {
  const t = task.value;
  if (!t || activeBusy.value) return;
  if (await client.call('tasks.inbox',{action:'save',taskId:t.taskId,version:t.informationVersion??0,note:''}))
    client.notify('已加入任务。');
}
const capture = ref<MessageView>(), title = ref('');
const summary = ref<{chatId:string;anchorId?:string;at?:number}>();
const summaryAnchor = computed(() => summaryCandidate(source.value) ? source.value
  : thread.value ? [...history.value].reverse().find(m=>summaryCandidate(m)) : undefined);
const summaryBlock = computed(() => {
  const c = chat.value, state = client.snapshot;
  if (!state || !client.feishuReady) return '请先核对飞书连接';
  if (!client.modelReady) return '请先连接总结使用的模型';
  if (state.runtime.paused || state.runtime.sleeping) return '请先恢复活动';
  if (c?.paused) return '请先恢复此会话';
  if (!c?.selected || c.decision !== 'allowed' || c.readMode === 'off' || !c.actions.read_context
      || !state.readGrants.some(g => g.decision === 'allowed' && g.chatIds.includes(c.chatId)
        && (g.expiresAtMs === null || g.expiresAtMs > client.now))) return '此会话没有有效的读取授权';
  const rule = state.agent.policies.find(p => p.chatId === c.chatId);
  if (rule && !rule.inherited && (rule.revoked || !rule.enabled || !rule.modelConsent || rule.readBlocked))
    return '此会话已单独停用处理，请先在会话设置中核对';
  if (thread.value && !summaryAnchor.value) return '当前话题暂无可总结的消息';
  return '';
});
const canSummarize = computed(() => !summaryBlock.value);
function summaryCandidate(m?:MessageView) {
  if(!m || m.deleted || m.bodyDeleted || m.baseline) return false;
  if(m.msgType==='image' || m.msgType==='post' && !m.richText?.trim() && m.text?.includes('[图片]'))
    return m.source==='peer' || m.source==='self_unattributed';
  return m.msgType==='text' && m.text?.trim() || m.msgType==='post' && m.richText?.trim();
}
function summarize(m?:MessageView,event?:MouseEvent) {
  if(!canSummarize.value || !chat.value || (m && !summaryCandidate(m)) || event && window.getSelection()?.toString())return;
  event?.preventDefault();
  const anchor=m ?? summaryAnchor.value;
  summary.value={chatId:chat.value.chatId,anchorId:anchor?.messageId,at:anchor?.createTimeMs};
}
watch([()=>chat.value?.chatId, thread, summaryBlock],()=>{summary.value=undefined;});
const titleTooLong = computed(() => new TextEncoder().encode(title.value.trim()).length > 240);
function add(message?:MessageView) {
  if (!message?.text || message.deleted || message.bodyDeleted) return;
  capture.value = message;
  title.value = Array.from(plainMessageText(message.text,false,true)).slice(0,56).join('');
}
watch([() => active.value?.key, () => client.snapshot?.data.bodyCount], ([key,count],[old,previous]) => {
  if (key !== old || (count ?? 0) < (previous ?? 0)) capture.value = undefined;
});
async function saveTask() {
  const message = capture.value;
  if (!message || !title.value.trim() || titleTooLong.value || client.busyFor('chat', message)) return;
  if (await client.call('tasks.capture',{chatId:message.chatId,messageId:message.messageId,title:title.value.trim()})) {
    if (capture.value === message) capture.value = undefined;
    client.notify('已加入任务。');
  }
}
</script>

<template>
  <div class="vc vc-workspace" :class="{'vc-topic-workspace':directory.chat,'topic-detail-open':directory.detail}">
    <TopicToolbar v-if="directory.chat" :directory="directory" :busy="activeBusy"/>
    <TopicIndex v-if="directory.chat" ref="topicIndex" :directory="directory" :busy="activeBusy"/>
    <section v-show="!directory.chat" class="vc-list">
      <div class="list-title" data-tauri-drag-region>
        <h1 data-tauri-drag-region>会话</h1>
        <button v-if="client.feishuReady && directory.groups.length" class="plain manage group-topics" :disabled="activeBusy" @click="openRecentGroup"><Icon name="stack"/>群话题</button>
        <TopicToolbar v-else-if="!directory.chat && client.feishuReady && client.snapshot?.runtime.mentionInbox?.enabled" :directory="directory" :busy="activeBusy"/>
      </div>
      <label class="searchbar">
        <Icon name="search"/>
        <input ref="search" v-model="query" :aria-label="tab==='关注'?'搜索关注群':'搜索联系人或群聊'" :placeholder="tab==='关注'?'搜索关注群':'搜索联系人或群聊'" autocomplete="off" @keydown.esc="query=''" @keydown.enter="search?.blur()">
        <button v-if="query" class="icon" aria-label="清空搜索" @click="query=''"><Icon name="x"/></button><kbd v-else>{{ client.isWindows ? 'Ctrl+K' : '⌘ K' }}</kbd>
      </label>
      <div ref="filters" class="tabs" aria-label="会话筛选">
        <button v-for="name in tabs" :key="name" :aria-label="name" :title="tabHint[name]" :aria-description="tabHint[name]" :class="{selected:tab===name}" :aria-pressed="tab===name" @click="changeTab(name)">
          {{ name }}<span v-if="counts[name]" class="vs-nav-count">{{badge(counts[name])}}</span>
        </button>
      </div>
      <div v-if="tab==='关注'" class="vc-rows focus-groups">
        <button class="row focus-all" :class="{chosen:!focusGroup}" :aria-pressed="!focusGroup" @click="focusGroup=''"
          aria-label="全部关注" :aria-description="counts.关注 ? counts.关注+' 条未知悉动态' : undefined">
          <Icon name="messages"/><span class="row-name">全部关注</span>
          <span v-if="counts.关注" class="vs-nav-count">{{badge(counts.关注)}}</span>
        </button>
        <button v-for="r in watched" :key="r.chatId" class="row" :class="{chosen:r.chatId===focusGroup}" :aria-pressed="r.chatId===focusGroup" @click="focusGroup=r.chatId">
          <ConversationAvatar :seed="r.chatId" group :size="40"/>
          <span class="row-main">
            <span class="row-top"><span class="row-name ellipsis">{{names.get(r.chatId)?.name}}</span><span v-if="r.count" class="vs-nav-count" :aria-label="r.count+' 条未知悉动态'">{{badge(r.count)}}</span></span>
            <span class="row-summary ellipsis">
              <span v-if="r.failed" class="focus-warning"><Icon name="warning"/>分析中断</span>
              <template v-else-if="r.until && r.until<=client.now">已到期</template>
              <span v-else-if="!r.active" class="focus-warning"><Icon name="warning"/>待核对授权</span>
              <template v-else>{{r.pending?'有 '+r.pending+' 条待分析':r.instruction || '综合关注'}}</template>
            </span>
          </span>
        </button>
        <p v-if="keyword&&!watched.length" class="idle-note">没有匹配的关注群</p>
      </div>
      <div v-else :key="tab" ref="list" class="vc-rows">
        <p v-if="client.chatSyncError" class="vs-inline-notice" role="alert">{{ client.chatSyncError }}</p>
        <template v-for="section of groups" :key="section.title">
          <button v-if="section.collapsible" class="section-name fold" :aria-expanded="!collapsed" @click="collapsed=!collapsed">
            <Icon name="messages"/>{{section.title}}<span class="digit">{{section.rows.length}}</span><Icon name="chevron"/>
          </button>
          <h3 v-else-if="section.title" class="section-name" :class="{handled:tab==='已处理'}">
            <Icon v-if="section.icon" :name="section.icon"/>{{section.title}}<span class="digit">{{section.rows.length}}</span>
            <button v-if="tab==='已处理'&&!keyword" class="plain manage clear" :disabled="client.busyFor('handled')||loadingRecords||recordsFailed" @click="clearing=true">清理全部</button>
          </h3>
          <TransitionGroup v-if="!section.collapsible || !collapsed" tag="div" :name="inbox?'vc-activity':'vc-static'" :css="inbox" class="vc-items"
            :role="section.title ? undefined : 'group'" :aria-label="section.title ? undefined : '待处理会话 '+section.rows.length" @before-leave="leaveActivity">
            <button v-for="r in section.rows.slice(0,visibleLimit)" :key="r.key" class="row" :class="{chosen:r.key===activeRow?.key}" :aria-pressed="r.key===activeRow?.key" @click="openRow(r.key)">
              <span class="avatar-wrap">
                <ConversationAvatar :seed="r.chatId" :group="names.get(r.chatId)?.chatType==='group'" :size="42"/>
                <Transition name="vc-badge">
                  <span v-if="r.unread" class="unread-badge" :title="r.unread+' 条未读消息'" :aria-label="r.unread+' 条未读'">{{badge(r.unread)}}</span>
                </Transition>
              </span>
              <span class="row-main">
                <span class="row-top">
                  <span class="row-name ellipsis">{{ (keyword && client.contactNames.get(r.chatId)) || names.get(r.chatId)?.name || '未识别会话' }}</span>
                  <span v-if="r.records && r.records.length>1" class="tag">{{r.records.length}} 条</span>
                  <span v-if="r.issues" class="tag">{{ r.issues.length>1 ? r.issues.length+' 项' : reviewLabel(r) }}</span>
                  <time v-if="r.time">{{timeLabel(r.time,true)}}</time>
                </span>
                <span v-if="r.summary" class="row-summary ellipsis"><template v-if="r.senderName">{{r.senderName}}：</template><MessageText :text="r.summary" preview single-line :mentions-all="r.mentionsAll || r.task?.mentionsAll" :mentioned-me="r.mentionedMe || (r.approval?.toolName==='messages_reply' && names.get(r.chatId)?.chatType==='group' && r.task?.businessKey.startsWith('inbox:'))"/></span>
              </span>
            </button>
          </TransitionGroup>
          <button v-if="section.rows.length>visibleLimit && (!section.collapsible || !collapsed)" class="plain" @click="limit=visibleLimit+40">显示更多</button>
        </template>
        <button v-if="recordsFailed" class="plain" @click="reloadRecords">重新加载处理记录</button>
        <div v-else-if="!groups.length" class="empty">{{ empty }}</div>
        <div v-else-if="loadingRecords" class="empty">正在加载更早的记录…</div>
      </div>
      <div v-if="tab==='关注'" class="list-foot focus-add">
        <button class="primary" :disabled="!client.feishuReady" :title="!client.feishuReady?'请先连接飞书':undefined" @click="configure=''">
          <Icon name="plus"/>添加关注群
        </button>
      </div>
      <div v-else class="list-foot"><kbd>↑</kbd><kbd>↓</kbd>切换会话<template v-if="reviewPanel?.editorHint"><i class="divider"></i><kbd>↵</kbd>{{reviewPanel.editorHint}}</template></div>
    </section>
    <FocusFeed v-if="tab==='关注' && !directory.chat" :chat-id="focusGroup" @configure="configure=$event" @pending="openFocusReply"
      @delegate="x=>delegate({source:{chatId:x.chatId,focusItemId:x.itemId},context:x.title})"/>
    <section v-else class="vc-thread">
      <template v-if="active && chat">
        <header class="detail-title" :class="{'topic-head':directory.chat}" data-tauri-drag-region>
          <template v-if="directory.chat">
            <Icon name="messages"/>
            <div class="identity" data-tauri-drag-region>
              <div class="name">
                <h2 class="ellipsis" :title="thread?topicName+' · '+thread:undefined"><TopicMark :text="directory.feed?'全群消息':topicName || '本群话题'" :query="directory.term"/></h2>
                <span v-if="reviewing" class="tag">待处理</span>
              </div>
              <small class="ellipsis">{{subtitle}}</small>
            </div>
            <button v-if="directory.feed" class="plain manage" :disabled="activeBusy" @click="directory.feed=false; directory.detail=false"><Icon name="stack"/>本群话题</button>
            <button v-else class="plain manage" :disabled="activeBusy" @click="directory.allMessages"><Icon name="listFeed"/>全群消息</button>
          </template>
          <ConversationAvatar v-else :seed="chat.chatId" :group="group" :size="41"/>
          <div v-if="!directory.chat" :key="chat.chatId" class="identity" data-tauri-drag-region>
            <div class="name" data-tauri-drag-region><h2 class="ellipsis">{{chat.name}}</h2><span class="tag">{{chatKind(chat)}}</span></div>
            <small class="ellipsis">{{subtitle}}</small>
          </div>
          <button v-if="chat.selected" class="plain vc-summary-action" :disabled="!canSummarize"
            :title="summaryBlock || '从会话中提炼记忆'" aria-label="总结会话" @click="summarize()"><Icon name="wand"/><span>总结</span></button>
          <button v-if="group && chat.selected" class="plain group-action" :title="focus?.rules.some(r=>r.chatId===chat?.chatId)?'已关注':'关注群'" @click="configure=chat.chatId"><Icon v-if="directory.chat" name="follow"/><span>{{focus?.rules.some(r=>r.chatId===chat?.chatId)?'已关注':'关注群'}}</span></button>
          <button v-if="source?.text && !source.bodyDeleted && !source.deleted && chat.selected" class="plain group-action" aria-label="加入任务" title="保存为本机待办，保留当前回复机会" :disabled="activeBusy || !client.feishuReady" @click="add(source)"><Icon name="addTask"/><span>加入任务</span></button>
          <button v-else-if="onTarget && task?.businessKey.startsWith('inbox:') && task.status!=='unknown' && chat.selected" class="plain group-action" aria-label="加入任务" title="保存为本机待办，保留当前回复机会" :disabled="activeBusy || !client.feishuReady" @click="saveDecision"><Icon name="addTask"/><span>加入任务</span></button>
          <i class="separator"></i>
          <button class="icon" title="会话设置" aria-label="会话设置" @click="client.conversationPanel={kind:'directory',chatId:chat.chatId}"><Icon name="settings"/></button>
        </header>
        <div v-if="showTopics && !directory.chat" class="topic-bar">
          <button class="plain" type="button" :disabled="activeBusy" @click="openTopics()"><Icon name="stack"/>本群话题</button>
          <template v-if="thread">
            <button type="button" class="plain" :disabled="activeBusy" @click="browse=''"><Icon name="back"/>全群消息</button>
            <span class="ellipsis" :title="topicName+' · '+thread" aria-live="polite"><template v-if="threadTitle">话题 · </template>{{topicName}}</span>
          </template>
          <span v-else>搜索话题、正文或发言人</span>
        </div>
        <div v-if="directory.term && !failed" class="topic-hitbar">
          <span aria-live="polite">{{hit.count?'匹配消息　'+(hit.index+1)+' / '+hit.count:loading?'正在定位…':'匹配话题标题'}}</span>
          <template v-if="hit.count>1">
            <button class="icon" aria-label="上一条匹配消息" :disabled="loading" @click="moveHit(-1)"><Icon name="down" class="turn-up"/></button>
            <button class="icon" aria-label="下一条匹配消息" :disabled="loading" @click="moveHit(1)"><Icon name="down"/></button>
          </template>
        </div>
        <div v-if="directory.chat && !directory.feed && !thread" class="empty"><Icon name="messages"/>选择一个话题查看消息<span>搜索范围为本群已收录的话题标题、消息正文和发言人。</span></div>
        <div v-else class="history" :class="{'issue-history':withIssueBar}" ref="scroller" @scroll.passive="markRead" @pointerdown="readHistory">
          <button v-if="more || failed" class="plain" :disabled="loading" @click="load(more)">{{ failed?'重新加载':'查看更早消息' }}</button>
          <template v-for="(m,index) of history" :key="m.messageId">
            <div v-if="!index || day(m.createTimeMs)!==day(history[index-1].createTimeMs)" class="date">{{day(m.createTimeMs)}}<template v-if="!index && created"> · {{created}}</template></div>
            <div v-if="!withIssueBar && (!directory.chat || groupedIds.size) && m.messageId===turnStart && (reviewing || records.length)" class="unread"><i class="quote"></i>{{groupedIds.size?'合并处理 '+groupedIds.size+' 条来信':reviewing?'待处理消息':'本次处理的消息'}}<i class="quote"></i></div>
            <article class="msg" :class="{mine:outgoing(m),current:m.messageId===target,found:m.messageId===hit.messageId,grouped:groupedIds.has(m.messageId)}" @contextmenu="summarize(m,$event)">
              <ConversationAvatar :seed="outgoing(m)?'owner':group?sender(m,chat):chat.chatId" :size="35"/>
              <div class="content">
                <div class="sender">
                  <span class="ellipsis" :title="m.source==='self_unattributed'?'本人消息':m.source==='agent_echo'?'代理发送 · 已核对':''"><TopicMark :text="sender(m,chat)" :query="directory.term"/></span>
                  <time class="time">{{timeLabel(m.createTimeMs)}}</time>
                  <span v-if="m.mentionBackfill" class="caught" title="通过 @我专项收信补入，已按消息去重"><Icon name="inbox"/>专项补收</span>
                  <span v-if="m.baseline" class="tag">历史消息</span>
                  <button v-if="canSummarize && summaryCandidate(m)" class="vc-bookmark" title="总结这条消息和上下文" aria-label="从此消息总结" @click="summarize(m)"><Icon name="wand"/></button>
                  <button v-if="m.text && !m.bodyDeleted && !m.deleted && chat.selected" class="vc-bookmark" title="加入任务" aria-label="从此消息加入任务" :disabled="activeBusy || !client.feishuReady" @click="add(m)"><Icon name="addTask"/></button>
                </div>
                <button v-if="group && !thread && m.threadId" type="button" class="topic-link" :disabled="activeBusy"
                  :title="'查看话题 · '+threadName(m.threadId,m.threadTitle)+' · '+m.threadId" @pointerdown.stop @click="openTopics(m.threadId,true)">
                  <Icon name="messages"/><span class="ellipsis">{{threadName(m.threadId,m.threadTitle)}}</span>
                </button>
                <div class="bubble">
                  <blockquote v-if="m.quote && !m.deleted && !m.bodyDeleted" class="message-quote" aria-label="引用的消息">
                    <template v-if="m.quote.unavailable">引用的原消息暂不可用</template>
                    <template v-else><b v-if="m.quote.source">{{sender(m.quote,chat)}}</b><MessageText :text="messageBody(m.quote)"/></template>
                  </blockquote>
                  <MessageText :text="messageBody(m)" :query="!m.deleted && !m.bodyDeleted ? directory.term : ''" :mentioned-me="m.mentionedMe && !m.deleted && !m.bodyDeleted" :mentions-all="m.mentionsAll && !m.deleted && !m.bodyDeleted"/>
                </div>
                <small v-if="m.cloudLinks?.length && !m.deleted && !m.bodyDeleted" class="vs-field-help">飞书云文档 · {{m.cloudLinks.length}} 份</small>
                <button v-if="restoreOption(m)" class="plain restore-message"
                  title="仅从飞书补读一条消息，占用一次当前会话的读取额度"
                  :disabled="activeBusy || loading || !!restoreOption(m)?.wait"
                  @pointerdown.stop @click="restore(m)">{{!m.canRestore?'从飞书补读引用':m.msgType==='text'?'从飞书补全提及':'从飞书补读正文'}}{{restoreOption(m)?.wait || ''}}</button>
              </div>
            </article>
          </template>
          <button v-if="newer" class="plain manage" :disabled="loading" @click="loadNewer">查看更新消息</button>
          <div v-if="incoming && !source && !loading && !directory.term" class="msg current"><div class="content"><span class="sender">消息原文</span><div class="bubble"><MessageText :text="incoming" preview/></div></div></div>
          <div v-if="!history.length && !incoming && !loading && !failed" class="empty"><Icon name="messages"/>{{thread?'此话题暂无本机消息':'暂无本机消息'}}</div>
        </div>
        <div ref="dock" class="dock">
          <div v-if="directory.thread && !task && !approval && !taken" class="done topic-done">
            <template v-if="directory.current?.pending">待处理事项有变化<button class="plain manage" @click="client.refresh().then(directory.retry)">刷新</button></template>
            <template v-else><Icon name="check"/>这个话题暂无待处理回复</template>
          </div>
          <div v-else-if="!onTarget && (task || approval)" class="done">
            <button class="plain" type="button" :disabled="activeBusy" @click="browse=undefined"><Icon name="back"/>{{tab==='已处理'?'返回处理记录':'返回待处理消息'}}</button>
          </div>
          <section v-else-if="reviewing" :class="{'turn-card':withIssueBar}" aria-label="当前待处理事项" @click.capture="guardTurnClick($event,active.key)">
            <ConversationIssueBar v-if="withIssueBar" :key="client.reviewKey(chat.chatId)" :items="issues" :current="active"
              :chat="chat" :history="history" :busy="client.busyFor('chat', chat)" @select="issueKey=$event"/>
            <ConversationReview ref="reviewPanel" :key="client.reviewKey(active.key)" :item="active"
              :in-card="withIssueBar" :recipient="source?.senderName || chat.name" :topic-name="topicName"/>
          </section>
          <div v-else-if="taken || task" class="done">
            <Icon name="check"/><span class="result">{{ task?.reason || '本人处理中' }}</span>
            <span class="spacer"></span>
            <button v-if="records.length>1" class="plain manage" @click="showRecords=true">{{records.length}} 条处理记录<Icon name="chevron"/></button>
            <button v-if="taken" class="btn" :disabled="activeBusy || !client.canRunAgent" @click="client.call('agent.takeover',{chatId:chat.chatId,takenOver:false})">恢复代理回复</button>
            <button v-if="tab==='已处理' && !directory.chat" class="btn close-one" title="从已处理列表移除，保留消息和处理记录" :disabled="client.busyFor('handled')" @click="changeHandled({action:'close',chatId:chat.chatId})"><Icon name="x"/>关闭会话</button>
          </div>
          <div v-else-if="!collectingAllowed && client.feishuReady" class="idle-note">
            <button class="plain" @click="client.conversationPanel={kind:'inbox'}">开启自动收信</button>
          </div>
        </div>
      </template>
      <div v-else class="empty" data-tauri-drag-region>
        <button v-if="client.feishuReady" class="icon empty-settings" title="会话设置" aria-label="会话设置" @click="client.conversationPanel={kind:'directory'}"><Icon name="settings"/></button>
        <Icon name="messages"/>{{active?'会话不可用':empty}}
        <div v-if="!active && !keyword && client.feishuReady && tab==='待处理'" class="empty-detail">
          <p>需要你确认发送、补充信息或核对结果时，会在这里提醒你。</p>
          <p v-if="pendingHint">{{pendingHint}}</p>
        </div>
        <button v-if="active&&tab==='已处理'" class="btn close-one" :disabled="client.busyFor('handled')" @click="changeHandled({action:'close',chatId:active.chatId})"><Icon name="x"/>关闭会话</button>
        <ApprovalCard v-if="approval" :key="client.reviewKey(active.key)" :approval="approval"/>
        <button v-if="tab==='待处理' && client.feishuReady && !collectingAllowed" class="primary" @click="client.conversationPanel={kind:'inbox'}">开启自动收信</button>
      </div>
    </section>
  </div>
  <div v-if="undo" class="vc-undo" role="status">
    <Icon name="check"/><span>{{undo.message}}</span>
    <button :disabled="client.busyFor('handled')" @click="changeHandled({action:'undo',changeId:undo.changeId})">撤销</button>
  </div>
  <Modal surface :open="clearing" title="清理全部已处理会话？" @update:open="clearing=$event">
    <header class="dlg-title"><h2 aria-hidden="true">清理全部已处理会话？</h2>
      <button class="cross" aria-label="关闭" @click="clearing=false"><Icon name="x"/></button>
    </header>
    <div class="vc-clear-info">
      <p>将 {{done.length}} 个会话从「已处理」列表移除。聊天消息、处理记录和待处理事项都会保留。</p>
      <p>有新的处理结果时，对应会话会再次出现。</p>
    </div>
    <div class="actions">
      <button class="btn" @click="clearing=false">取消</button>
      <button class="btn primary" :disabled="client.busyFor('handled')||!done.length||loadingRecords||recordsFailed" @click="changeHandled({action:'clear'})">清理全部</button>
    </div>
  </Modal>
  <Modal :open="showRecords" :title="(chat?.name || '会话')+'的处理记录'" @update:open="showRecords=$event">
    <div class="vc-records">
      <button v-for="record in records" :key="record.taskId" type="button" :aria-pressed="task?.taskId===record.taskId" @click="recordId=record.taskId; showRecords=false">
        <time>{{dateLabel(record.updatedAtMs)}}</time>
        <strong>{{record.reason}}<template v-if="record.threadId"> · {{threadName(record.threadId)}}</template></strong>
        <span v-if="record.incoming"><MessageText :text="record.incoming" preview/></span>
      </button>
    </div>
  </Modal>
  <FocusDialog v-if="configure!==undefined" :chat-id="configure" @close="configure=undefined" @saved="focusGroup=$event"/>
  <ConversationSummary v-if="summary && chat && chat.chatId===summary.chatId" :chat="chat" :anchor-id="summary.anchorId" :at="summary.at" @close="summary=undefined"/>
  <Modal :open="!!capture" title="加入任务" @update:open="capture=undefined">
    <form @submit.prevent="saveTask">
      <p class="vs-field-help">{{ chat?.name }}</p>
      <input v-model="title" class="vs-input" aria-label="任务名称" maxlength="120" autocomplete="off">
      <p v-if="titleTooLong" class="vs-field-help">任务名称最多 240 字节。</p>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
      <div class="vs-form-actions">
        <button v-if="capture" type="button" class="vs-button vs-ghost" :disabled="client.busyFor('chat',capture)"
          @click="delegate({source:{chatId:capture.chatId,messageId:capture.messageId},context:plainMessageText(capture.text || '')})"><Icon name="spark"/>交给青雀</button>
        <button type="button" class="vs-button" @click="capture=undefined">取消</button>
        <button class="vs-button vs-primary" :disabled="client.busyFor('chat', capture) || !title.trim() || titleTooLong">加入</button>
      </div>
    </form>
  </Modal>
</template>
