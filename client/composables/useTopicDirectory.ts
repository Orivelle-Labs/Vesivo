import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue';
import type { Chat, TopicFilter, TopicPage } from '../../shared/ipc';
import { issueThread } from '../conversations';
import { useClientStore } from '../stores/client';

export function hasTopicDirectory(chat: Chat) {
  return chat.chatType==='group' && chat.selected && chat.selectable &&
    (chat.hasTopics || chat.chatMode==='topic' || chat.groupMessageType==='thread');
}

export const pageSize = 6;
export const topicFilters: Record<TopicFilter,string> = {
  all:'全部', at:'@我', pending:'待处理', mine:'我参与的',
};

// Directory and history have independent pages. Opening an old approval or
// clearing a search should locate the topic directly, without paging the chat.
export function useTopicDirectory() {
  const client = useClientStore();
  const chatId = ref(''), query = ref(''), filter = ref<TopicFilter>('all');
  const chat = computed(()=>client.selectedChats.find(c=>c.chatId===chatId.value && c.chatType==='group'));
  const lastActivity = (c:Chat)=>Math.max(c.activity?.atMs ?? 0,c.lastMessageAtMs ?? 0);
  const groups = computed(()=>client.selectedChats.filter(c=>c.chatId===chatId.value || hasTopicDirectory(c))
    .sort((a,b)=>lastActivity(b)-lastActivity(a)));
  const page = shallowRef<TopicPage>();
  const selected = ref(''), feed = ref(false), detail = ref(false);
  const current = computed(()=>page.value?.topics.find(t=>t.threadId===selected.value));
  const thread = computed(()=>feed.value ? '' : current.value?.threadId ?? '');
  const term = computed(()=>thread.value ? query.value.trim() : '');
  const queryError = computed(()=>{
    const text=query.value.trim();
    if (Array.from(text).length>80) return '关键词最多 80 个字符';
    return /\p{Cc}/u.test(text) ? '请移除关键词中的控制字符' : '';
  });
  const loading = ref(false), failed = ref(false);
  let serial = 0, timer: ReturnType<typeof setTimeout> | undefined;
  function cancel() {
    clearTimeout(timer);
    serial++;
    loading.value=false;
  }
  onScopeDispose(cancel);

  function load(anchor = selected.value, offset = 0, delay = false) {
    cancel();
    failed.value=false;
    if (!chat.value || !client.feishuReady || queryError.value) return;
    loading.value=true;
    const token = serial;
    const valid = ()=>token===serial;
    const text = query.value.trim();
    const get = ()=>client.call('data.topics',{
      chatId:chatId.value, filter:filter.value, limit:pageSize,
      ...(text ? {query:text} : {}), ...(anchor ? {threadId:anchor} : {offset}),
    },{isCurrent:valid});
    async function read() {
      let data = await get() as TopicPage | undefined;
      // A background collector may advance the revision during a local read.
      if (!data && valid() && !client.error) data=await get() as TopicPage | undefined;
      if (!valid()) return;
      loading.value=false;
      if (!data || !Array.isArray(data.topics) || !data.counts || !Number.isInteger(data.offset)) {
        page.value=undefined;
        failed.value=true;
        return;
      }
      page.value=data;
      selected.value=data.topics.find(t=>t.threadId===anchor)?.threadId ?? data.topics[0]?.threadId ?? '';
      if (!selected.value && !feed.value) detail.value=false;
    }
    if (delay) timer=setTimeout(read,180);
    else void read();
  }
  function open(id:string, anchor='', showDetail=false) {
    cancel();
    chatId.value=id;
    page.value=undefined;
    query.value=selected.value='';
    filter.value='all';
    feed.value=failed.value=false;
    detail.value=showDetail;
    if (id) load(anchor);
  }
  function close() { open(''); }
  function find(value:string, scope=filter.value) {
    const keep = !value.trim() || value===query.value;
    query.value=value;
    filter.value=scope;
    if (!keep) selected.value='';
    page.value=undefined;
    feed.value=detail.value=false;
    load(keep ? selected.value : '',0,!keep);
  }
  function choose(id:string) {
    if (!page.value?.topics.some(t=>t.threadId===id)) return;
    selected.value=id;
    feed.value=false;
    detail.value=true;
  }
  function move(delta:number) {
    if (!page.value || loading.value) return;
    const offset = page.value.offset+delta*pageSize;
    if (offset<0 || offset>=page.value.total) return;
    feed.value=detail.value=false;
    load('',offset);
  }
  function allMessages() {
    feed.value=true;
    detail.value=true;
  }

  // Never carry search text, message snippets or an outstanding request into
  // a different login. Paged results are not stored outside this component.
  watch([()=>client.snapshot?.connection.accountAlias,()=>client.snapshot?.connection.sessionId,
    ()=>client.feishuReady], close, {flush:'sync'});
  watch(()=>chat.value?.chatId, id=>{ if (chatId.value && !id) close(); });
  const pending = computed(()=>chatId.value ? JSON.stringify(client.queue.all
    .filter(item=>item.chatId===chatId.value).map(item=>[issueThread(item),item.key])) : '');
  const access = computed(()=>{
    const c=chat.value;
    if (!c) return '';
    const grants=client.snapshot?.readGrants?.filter(g=>g.chatIds.includes(c.chatId))
      .map(g=>[g.grantId,g.decision,g.earliestReadSec,g.expiresAtMs!=null && g.expiresAtMs<=client.now]);
    return JSON.stringify([c.permissionRevision,c.decision,c.paused,c.readMode,grants]);
  });
  watch([chatId,()=>chat.value?.activity?.id,access,
    ()=>client.snapshot?.data.messageCount,()=>client.snapshot?.data.bodyCount,pending],
    ([id,,permission,count,bodies],[before,,oldPermission,oldCount,oldBodies])=>{
      if (!id || id!==before || !chat.value) return;
      if (permission!==oldPermission || (bodies ?? 0)<(oldBodies ?? 0) || (count ?? 0)<(oldCount ?? 0)) page.value=undefined;
      load(selected.value);
    });
  return reactive({chat,groups,page,selected,detail,feed,current,thread,term,query,filter,loading,failed,queryError,
    open,close,find,choose,move,allMessages,retry:()=>load()});
}
export type TopicDirectory = ReturnType<typeof useTopicDirectory>;
