import { computed, onScopeDispose, reactive, ref, shallowRef, watch, type ComputedRef } from 'vue';
import type { Chat, TopicFilter, TopicPage, TopicRow } from '../../shared/ipc';
import { issueThread, topicReadScope } from '../conversations';
import { useClientStore } from '../stores/client';

export const pageSize = 6;
export const topicFilters: Record<TopicFilter,string> = {
  all:'全部', at:'@我', pending:'待处理', mine:'我参与的',
};

// The conversation owns the selection. Looking through pages and filters in
// the directory must never replace its history, search hit or review target.
export function useTopicDirectory(chat:ComputedRef<Chat|undefined>, selected:ComputedRef<string>) {
  const client = useClientStore();
  const opened = ref(false), query = ref(''), filter = ref<TopicFilter>('all');
  const page = shallowRef<TopicPage>(), current = shallowRef<TopicRow>();
  const total = ref<number>();
  const scope = computed(()=>client.feishuReady ? topicReadScope(chat.value,client.snapshot,client.now) : '');
  const searchText = computed(()=>query.value.trim().replace(/\s+/gu,' '));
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
    const key=scope.value, chatId=chat.value?.chatId;
    if (!key || !chatId || (opened.value && queryError.value)) return;
    loading.value=true;
    const token = serial;
    const valid = ()=>token===serial && key===scope.value;
    // A closed directory only refreshes the badge and selected title. Never
    // rerun a dismissed search just because new messages have arrived.
    const text = opened.value ? searchText.value : '';
    const mode = opened.value ? filter.value : 'all';
    // Reopening a filtered view while this badge read is in flight must
    // request that filter again, even if the previous page was cached.
    if (!opened.value && (searchText.value || filter.value!=='all')) page.value=undefined;
    const get = ()=>client.call('data.topics',{
      chatId, filter:mode, limit:pageSize,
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
      // A background change can remove the last row of a filtered page.
      // Only move backwards, without changing the selected conversation.
      if (!anchor && data.total>0 && offset>=data.total) {
        load('',Math.floor((data.total-1)/pageSize)*pageSize);
        return;
      }
      page.value=text===searchText.value && mode===filter.value ? data : undefined;
      if (!text) total.value=data.counts.all;
      const match=data.topics.find(t=>t.threadId===selected.value);
      if (match || (!text && mode==='all' && anchor===selected.value)) current.value=match;
    }
    if (delay) timer=setTimeout(read,180);
    else void read();
  }
  function open() {
    if (!scope.value || opened.value) return;
    opened.value=true;
    if (!page.value && (!loading.value || query.value || filter.value!=='all')) load();
  }
  function close() {
    opened.value=false;
    if (loading.value && (query.value || filter.value!=='all')) {
      cancel();
      page.value=undefined;
    }
  }
  function find(value:string, next=filter.value) {
    const keep = !value.trim() || value===query.value;
    query.value=value;
    filter.value=next;
    page.value=undefined;
    load(keep ? selected.value : '',0,!keep);
  }
  function move(delta:number) {
    if (!page.value || loading.value) return;
    const offset = page.value.offset+delta*pageSize;
    if (offset>=0 && offset<page.value.total) load('',offset);
  }

  const pending = computed(()=>scope.value ? JSON.stringify(client.queue.all
    .filter(item=>item.chatId===chat.value?.chatId).map(item=>[issueThread(item),item.key])) : '');
  watch([scope,selected,()=>chat.value?.activity?.id,
    ()=>client.snapshot?.data.messageCount,()=>client.snapshot?.data.bodyCount,pending],
    ([key,id,activity,count,bodies,issues],[before,oldId,oldActivity,oldCount,oldBodies,oldIssues])=>{
      if (key!==before) {
        cancel();
        opened.value=failed.value=false;
        query.value='';
        filter.value='all';
        page.value=current.value=total.value=undefined;
      }
      if (!key) return;
      if ((bodies ?? 0)<(oldBodies ?? 0) || (count ?? 0)<(oldCount ?? 0)) {
        page.value=current.value=undefined;
      }
      if (key===before && id!==oldId) {
        current.value=page.value?.topics.find(t=>t.threadId===id);
        if ((!id || current.value) && activity===oldActivity && count===oldCount &&
            bodies===oldBodies && issues===oldIssues) return;
      }
      if (opened.value && page.value) load('',page.value.offset);
      else load();
    },{immediate:true});
  return reactive({available:computed(()=>!!scope.value),opened,page,selected,current,total,query,searchText,filter,
    loading,failed,queryError,open,close,find,move,retry:()=>load()});
}
export type TopicDirectory = ReturnType<typeof useTopicDirectory>;
