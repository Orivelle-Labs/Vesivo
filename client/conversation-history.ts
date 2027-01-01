import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch, type ComputedRef } from 'vue';
import type { AgentTask, ConversationTask } from '../shared/agent';
import type { Chat, ClientSnapshot, MessageView, MethodMap } from '../shared/ipc';
import { handledConversations, handledTurn, hasNewActivity, topicReadScope } from './conversations';
import { useClientStore } from './stores/client';

// Snapshot tasks prioritise live work and decisions. The paged list is in
// creation order, so the first page can also contain omitted handled turns.
export function useHandledHistory(active: ComputedRef<boolean>) {
  const client = useClientStore();
  const archived = shallowRef<ConversationTask[]>([]);
  const loading = ref(false), failed = ref(false);
  const total = computed(() => client.snapshot?.data.taskCount ?? 0);
  const rows = computed(() => {
    if (!archived.value.length) return client.queue.done;
    const current = new Set(client.snapshot?.agent.tasks.map(t => t.taskId));
    for (const t of client.snapshot?.agent.extraDecisions ?? []) current.add(t.taskId);
    for (const a of client.pendingApprovals) current.add(a.taskId);
    const pending = new Set(client.pendingApprovals.map(a=>a.taskId));
    const recent = (client.snapshot?.agent.tasks ?? []).flatMap(t=>pending.has(t.taskId) ? [] : handledTurn(t) ?? []);
    return handledConversations([...recent, ...archived.value.filter(t => !current.has(t.taskId))]);
  });
  let generation = 0;
  async function load() {
    const token = ++generation;
    const current = () => generation === token && active.value;
    const records = new Map<string, ConversationTask>();
    failed.value = false;
    loading.value = true;
    for (let offset = 0; offset < total.value;) {
      const result = await client.call('tasks.list', {offset,limit:100}, {isCurrent:current});
      if (!current()) return;
      if (!result || typeof result !== 'object' || !('tasks' in result) || !Array.isArray(result.tasks) || !result.tasks.length) {
        failed.value = true;
        break;
      }
      const page = result.tasks as AgentTask[];
      for (const t of page) {
        const record = handledTurn(t);
        if (record) records.set(t.taskId,record);
      }
      offset += page.length;
    }
    if (!failed.value) archived.value = [...records.values()];
    loading.value = false;
  }
  const login = () => client.reviewKey('');
  const revision = () => client.snapshot?.agent.handledRevision;
  const writing = ref(false);
  let archivedRevision: string | undefined;
  async function change(params:MethodMap['tasks.handled']) {
    if (writing.value || !client.snapshot?.connection.accountAlias) return;
    const owner = login(), before = revision(), token = generation;
    writing.value = true;
    try {
      const result = await client.call('tasks.handled',params) as ClientSnapshot | undefined;
      const id = result?.agent?.handledRevision;
      if (!id || id === before || id !== revision() || owner !== login()) return;
      // A close only stamps visible turns. Undo must leave older batches closed.
      if (token === generation && !loading.value && !failed.value && archivedRevision === before) {
        archived.value = archived.value.map(t => {
          if (params.action === 'undo') return t.handledClosed === params.changeId ? {...t,handledClosed:undefined} : t;
          if (t.handledClosed || (params.action === 'close' && t.chatId !== params.chatId)) return t;
          return {...t,handledClosed:id};
        });
        archivedRevision = id;
      }
      return id;
    } finally {
      writing.value = false;
    }
  }
  watch([active, login, total, () => client.snapshot?.data.bodyCount, revision, writing],
    ([show,owner,count,bodies,id,pending], [wasVisible,previous,oldCount,oldBodies]) => {
      // A state event can precede the receipt. Wait only for a same-scope
      // marker change, never for a logout, expired message body or changed set.
      if (show === wasVisible && owner === previous && count === oldCount && (bodies ?? 0) >= (oldBodies ?? 0)
          && (pending || id === archivedRevision)) return;
      generation++;
      archivedRevision = id;
      archived.value = [];
      loading.value = failed.value = false;
      if (show && client.snapshot?.connection.accountAlias && count > client.snapshot.agent.tasks.length) void load();
    }, {immediate:true});
  onBeforeUnmount(() => { generation++; });
  return { rows, loading, failed, load, change };
}

type MessagePage = {
  messages:MessageView[]; total:number; offset?:number;
  hitCount?:number; hitIndex?:number; hitMessageId?:string;
};
export function useConversationHistory(chat: ComputedRef<Chat | undefined>, target: ComputedRef<string>,
  opened: ComputedRef<boolean>, thread: ComputedRef<string>, search?: ComputedRef<string|undefined>) {
  const client = useClientStore();
  const scroller = ref<HTMLElement>();
  const history = ref<MessageView[]>([]);
  const loading = ref(false), more = ref(false), failed = ref(false);
  const newer = ref(0);
  const hit = ref<{count:number;index:number;messageId?:string}>({count:0,index:0});
  const identity = computed(() => {
    if (!client.feishuReady || !chat.value?.selected) return '';
    const key = thread.value ? topicReadScope(chat.value,client.snapshot,client.now)
      : JSON.stringify([client.snapshot?.connection.accountAlias,client.snapshot?.connection.sessionId,chat.value.chatId]);
    return key ? JSON.stringify([key,thread.value,search?.value]) : '';
  });
  const scope = () => thread.value ? {threadId:thread.value} : {};
  let generation = 0;
  let renderedActivity = '', marking = '';

  // Keep a grouped turn together when it fits. For a longer turn follow
  // the message the decision refers to, without scrolling the page itself.
  let followTurn = false;
  function revealTurn(view:HTMLElement) {
    const current = view.querySelector('.msg.found') ?? view.querySelector('.msg.current');
    // A switch need not produce a scroll event if both messages fit right
    // now. Remember the new target before the editor or window resizes.
    followTurn = !!current;
    if (!current || current===view.lastElementChild) {
      view.scrollTop = view.scrollHeight;
      return;
    }
    const bounds = view.getBoundingClientRect();
    const focus = current.getBoundingClientRect();
    const first = hit.value.messageId ? focus : view.querySelector('.msg.grouped')?.getBoundingClientRect() ?? focus;
    const top = focus.bottom-first.top <= bounds.height-24 ? first.top : focus.top;
    if (focus.bottom > bounds.bottom-12) view.scrollTop += focus.bottom-bounds.bottom+12;
    else if (top < bounds.top+12) view.scrollTop += top-bounds.top-12;
  }

  // Resizing the card follows the displayed turn, unless the reader has
  // scrolled away to consult another part of the conversation.
  watch(scroller, (view, _, cleanup) => {
    if (!view) return;
    const rememberPosition = () => {
      const current = view.querySelector('.msg.found') ?? view.querySelector('.msg.current');
      if (!current || current===view.lastElementChild) {
        followTurn = !!current && view.scrollHeight-view.scrollTop-view.clientHeight < 64;
        return;
      }
      const bounds = view.getBoundingClientRect(), focus = current.getBoundingClientRect();
      followTurn = focus.top>=bounds.top && focus.bottom<=bounds.bottom;
    };
    const observer = new ResizeObserver(() => {
      if (followTurn) revealTurn(view);
    });
    view.addEventListener('scroll', rememberPosition, {passive:true});
    observer.observe(view);
    cleanup(() => {
      observer.disconnect();
      view.removeEventListener('scroll', rememberPosition);
    });
  }, {flush:'post'});

  const restoreWindow = computed(() => {
    const c = chat.value, state = client.snapshot;
    if (!identity.value || !c || !state || !c.actions.read_context || c.paused || c.decision !== 'allowed'
      || state.runtime.sleeping || state.runtime.paused) return;
    const grant = state.readGrants.find(g => g.decision === 'allowed' && !g.collectionPaused
      && (g.expiresAtMs === null || g.expiresAtMs > client.now) && g.chatIds.includes(c.chatId));
    if (!grant) return;
    const usage = grant.usage.find(u => u.chatId === c.chatId);
    if (!usage || grant.maxWindowsPerChat !== null && usage.windowsUsed >= grant.maxWindowsPerChat) return;
    const remaining = (usage.lastStartedAtMs ?? 0) + grant.minIntervalMs - client.now;
    return {grant,wait:remaining>0 ? '（'+Math.ceil(remaining/1000)+' 秒后）' : ''};
  });
  function restoreOption(m: MessageView) {
    const option = restoreWindow.value;
    if (!option || !(m.canRestore || (m.quote?.unavailable && m.quote.canRestore))
      || m.deleted || m.bodyDeleted || m.chatId !== chat.value?.chatId) return;
    const {grant} = option;
    if (m.createTimeMs >= grant.earliestReadSec * 1000 && (!grant.automatic || m.createTimeMs > grant.approvedAtMs)) return option;
  }
  async function restore(m: MessageView) {
    const option = restoreOption(m), key = identity.value;
    if (!option || option.wait || loading.value || client.busyFor('chat', m)) return;
    const {chatId,messageId} = m;
    const result = await client.call('reading.run', {grantId:option.grant.grantId,chatId,restoreMessageId:messageId});
    if (!result || key !== identity.value) return;
    // An increased body count already refreshes the newest page. Older
    // pages and name-only repairs need the exact local row refreshed.
    const index = history.value.findIndex(row => row.messageId === messageId);
    const offset = newer.value + history.value.length - index - 1;
    if (index < 0 || m.canRestore && offset < 30 && m.msgType !== 'text') return;
    const token = generation;
    const current = () => generation === token && key === identity.value;
    const page = await client.call('data.messages',{chatId,...scope(),offset,limit:1},{isCurrent:current});
    if (!current() || !page || typeof page !== 'object' || !('messages' in page) || !Array.isArray(page.messages)) return;
    const row = page.messages[0] as MessageView | undefined;
    if (row?.messageId !== messageId || row.chatId !== chatId || row.threadId !== m.threadId) return;
    history.value[index] = row;
    if (row.parentId && row.quote && !row.quote.unavailable) {
      for (const item of history.value) {
        if (item.threadId === row.threadId && item.parentId === row.parentId && item.quote?.unavailable) item.quote = row.quote;
      }
    }
  }

  // A filtered topic cannot acknowledge unread messages in the rest of the
  // group. Only the latest page of the deliberately opened chat can do so.
  async function markRead() {
    const view = scroller.value, selected = chat.value, activity = selected?.activity;
    if (thread.value || !view || !selected || !opened.value || !identity.value || !activity || !hasNewActivity(selected) || activity.id !== renderedActivity
      || loading.value || failed.value || marking === activity.id || document.hidden || !document.hasFocus()
      || document.querySelector('[role="dialog"]') || view.scrollHeight - view.scrollTop - view.clientHeight > 24) return;
    const key = identity.value;
    const params = {chatId:selected.chatId, activityId:activity.id};
    marking = activity.id;
    try {
      await client.call('chats.markRead', params, {stillReading:()=>opened.value && identity.value===key
        && chat.value?.activity?.id===activity.id && hasNewActivity(chat.value)
        && scroller.value===view && !document.hidden && document.hasFocus() && !document.querySelector('[role="dialog"]')
        && view.scrollHeight-view.scrollTop-view.clientHeight<=24});
    } finally {
      if (marking === activity.id) marking = '';
    }
  }
  onMounted(() => window.addEventListener('focus', markRead));
  onBeforeUnmount(() => { generation++; window.removeEventListener('focus', markRead); });

  function moveHit(delta:number) {
    const {index,count} = hit.value;
    if (!loading.value && count>1 && search?.value) void load(false,(index+delta+count)%count);
  }
  function loadNewer() {
    if (!loading.value && newer.value) void load(false,'newer');
  }
  async function load(older = false, position?:number|'newer') {
    const chatId = chat.value?.chatId;
    if (!chatId || !identity.value) return;
    const forward = position==='newer';
    const offset = older ? newer.value+history.value.length : forward ? Math.max(0,newer.value-30) : 0;
    const query = search?.value;
    // A search hit changes only the viewed page. The original target is
    // still used for the draft, approval, summary and task actions.
    const locate = !older && !forward && thread.value && query!==undefined;
    const hitIndex = typeof position==='number' ? position : hit.value.count ? hit.value.index : undefined;
    const params:MethodMap['data.messages'] = locate && query
      ? {chatId,threadId:thread.value,query,limit:30,...(hitIndex!==undefined?{hitIndex}:{})}
      : locate && target.value.startsWith('om_') ? {chatId,threadId:thread.value,anchorMessageId:target.value,limit:30}
      : {chatId,...scope(),offset,limit:forward ? newer.value-offset : 30};
    const token = ++generation, key = identity.value;
    const current = () => generation === token && identity.value === key;
    const el = scroller.value;
    const nearEnd = !el || el.scrollHeight - el.scrollTop - el.clientHeight < 64;
    loading.value = true;
    const read=()=>client.call('data.messages',params,{isCurrent:current});
    let result = await read() as MessagePage | undefined;
    if (!result && locate && current() && !client.error) result=await read() as MessagePage | undefined;
    if (!current()) return;
    loading.value = false;
    const found = result?.hitMessageId;
    if (!result || !Array.isArray(result.messages)
      || thread.value && result.messages.some(m => m?.threadId !== thread.value || m.chatId !== chatId)
      || locate && query && result.hitCount && !result.messages.some(m=>m.messageId===found)) {
      failed.value = true;
      return;
    }
    failed.value = false;
    const page = result.messages.filter(m => m.chatId === chatId).reverse();
    const first = history.value[0]?.messageId;
    const top = el?.scrollTop ?? 0, height = el?.scrollHeight ?? 0;
    // Preserve previously loaded pages if a fresh page overlaps them.
    const overlap = history.value.findIndex(m => m.messageId === page[0]?.messageId);
    const rows = older ? [...page, ...history.value] : forward ? [...history.value,...page]
      : locate ? page : [...history.value.slice(0, Math.max(0,overlap)), ...page];
    history.value = [...new Map(rows.map(m => [m.messageId, m])).values()];
    if (!older) newer.value=result.offset ?? offset;
    if (locate && query) hit.value={count:result.hitCount ?? 0,index:result.hitIndex ?? 0,messageId:result.hitMessageId};
    more.value = page.length > 0 && newer.value+history.value.length < result.total;
    await nextTick();
    const view = scroller.value;
    if (!view || !current()) return;
    if (older) view.scrollTop = top + view.scrollHeight - height;
    else if (forward) view.scrollTop = top;
    else if (locate || !first || nearEnd) revealTurn(view);
    if (!older && (page.length || chat.value?.activity?.kind === 'discovered')) renderedActivity = chat.value?.activity?.id ?? '';
    void markRead();
  }

  watch([identity, target, () => chat.value?.activity?.id,
    () => client.snapshot?.data.messageCount, () => client.snapshot?.data.bodyCount,
    () => client.snapshot?.data.operationCount],
  ([key, message, activity, count, bodies, ops], [previous, oldMessage, oldActivity, oldCount, oldBodies, oldOps]) => {
    // Switching between loaded messages in this chat is only navigation.
    // Preserve older pages and avoid flashing an empty history on each step.
    if (key && key===previous && message && message!==oldMessage && activity===oldActivity
        && count===oldCount && bodies===oldBodies && ops===oldOps && !loading.value && !failed.value
        && history.value.some(m=>m.messageId===message)) {
      void nextTick(()=>{
        if (identity.value===key && target.value===message && scroller.value) revealTurn(scroller.value);
      });
      return;
    }
    generation++;
    if (key !== previous || message !== oldMessage || (bodies ?? 0) < (oldBodies ?? 0) || (count ?? 0) < (oldCount ?? 0)) {
      renderedActivity = '';
      history.value = [];
      hit.value={count:0,index:0};
      newer.value=0;
      more.value = failed.value = loading.value = false;
    }
    if (key) void load();
  }, {immediate:true});
  return { scroller, history, loading, failed, more, load, markRead, restore, restoreOption, hit, moveHit, newer, loadNewer };
}

export const outgoing = (message: {source?:string}) => ['agent_echo','self_unattributed'].includes(message.source ?? '');
export function sender(message: {source?:string;senderName?:string}, chat: Chat) {
  if (outgoing(message)) return '我';
  if (message.source === 'system') return '系统';
  return chat.chatType === 'group' ? message.senderName || '群成员' : chat.name;
}
export function day(time: number) {
  const date = new Date(time);
  return date.toDateString() === new Date().toDateString() ? '今天' : date.toLocaleDateString('zh-CN');
}
export function timeLabel(time: number, date = false) {
  if (!time) return '';
  if (date && day(time) !== '今天') return day(time);
  return new Date(time).toLocaleTimeString('zh-CN', {hour:'2-digit', minute:'2-digit', hour12:false});
}
