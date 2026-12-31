import { computed, onScopeDispose, reactive, ref, watch, type ComputedRef } from 'vue';
import { useClientStore } from '../stores/client';

// Only an explicit click fetches directory pages. The query stays local.
// Stop on the first new match and bound each pass on large accounts.
const pagesPerPass = 5;
export function useGroupSearch(term:ComputedRef<string>) {
  const client = useClientStore();
  const running = ref(false), failed = ref(false), complete = ref(false);
  const pages = ref(0);
  const seen = new Set<string>();
  let cursor:string|undefined, generation=0;
  function stop() {
    generation++;
    running.value=false;
  }
  function reset() {
    stop();
    cursor=undefined;
    pages.value=0;
    seen.clear();
    failed.value=complete.value=false;
  }
  watch([term,()=>client.canSyncChats,()=>client.snapshot?.connection.accountAlias,
    ()=>client.snapshot?.connection.sessionId],reset,{flush:'sync'});
  onScopeDispose(stop);
  const label=computed(()=>failed.value ? '重试查找' : complete.value ? '重新查找' :
    pages.value ? '继续查找群聊' : '从飞书查找群聊');
  const status=computed(()=>running.value ? '正在查找第 '+(pages.value+1)+' 页…' : failed.value ? '查找中断' :
    complete.value ? '已查完飞书群聊' : pages.value ? '已查 '+pages.value+' 页' : '');
  async function find() {
    if (!term.value || running.value || !client.canSyncChats || client.syncingChats || client.busy) return;
    if (complete.value) reset();
    const pass=++generation;
    const current=()=>pass===generation;
    const matched=()=>client.selectedChats.filter(c=>c.chatType==='group' && client.contactMatches(c,term.value));
    const known=new Set(matched().map(c=>c.chatId));
    running.value=true;
    failed.value=false;
    try {
      for (let i=0;i<pagesPerPass;i++) {
        const page=await client.discoverGroups(cursor,current);
        if (!current()) return;
        if (!page || page.next && seen.has(page.next)) {
          // A stale or cycling cursor may no longer be usable. The next
          // explicit attempt starts from the top, retaining discovered chats.
          reset();
          failed.value=true;
          return;
        }
        pages.value++;
        cursor=page.next;
        if (!cursor) { complete.value=true; return; }
        seen.add(cursor);
        if (client.busy || matched().some(c=>!known.has(c.chatId))) return;
      }
    } finally {
      if (current()) running.value=false;
    }
  }
  return reactive({running,failed,complete,pages,label,status,find,stop});
}
