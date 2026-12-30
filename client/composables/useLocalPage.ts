import { nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useClientStore } from '../stores/client';
import { memoryListVersion } from '../memory';

/** Local-only pages. Neither a delayed account response nor deleted bodies can repopulate a page. */
export function useLocalPage<T>(method: 'tasks.work' | 'tasks.list' | 'memory.list', key: 'tasks' | 'memories', count: 'workCount' | 'taskCount' | 'memoryCount' | 'proposalCount', limit = 25, section?: 'proposals') {
  const client = useClientStore();
  const work = method === 'tasks.work';
  const version = () => work ? client.snapshot?.agent.workVersion
    : method === 'memory.list' ? memoryListVersion(client.snapshot, section) : undefined;
  const items = shallowRef<T[]>([]), offset = ref(0), total = ref(0), loaded = ref(false), loading = ref(false);
  let generation = 0, stopped = false;
  let reload: Promise<void> | undefined;
  async function load(nextOffset = offset.value) {
    if (!client.snapshot || !client.snapshot.connection.accountAlias || stopped) return;
    const alias = client.snapshot.connection.accountAlias, current = ++generation, expectedVersion = version();
    if (nextOffset !== offset.value) { items.value = []; loaded.value = false; }
    offset.value = nextOffset; loading.value = true;
    try {
      // Memory and work are grouped across pages. Only publish a complete
      // set for the current list version, so a later category cannot lose its badge.
      const combined: T[] = [];
      if (work && client.snapshot.data.workCount===0) {
        items.value=[]; total.value=0; loaded.value=true;
        return;
      }
      if (method==='memory.list') {
        // The snapshot already includes the newest confirmed records in
        // memory.list order. Only fetch any missing tail and pending items.
        const expected=client.snapshot.data[count];
        if (!section && nextOffset===0) combined.push(...(client.snapshot.agent.memories ?? []) as T[]);
        if (combined.length===expected) {
          items.value=combined; total.value=expected; loaded.value=true;
          return;
        }
      }
      for (;;) {
        const result = await client.call(method, { offset: nextOffset+combined.length, limit, ...(section ? {section} : {}) });
        if (stopped || current !== generation || alias !== client.snapshot?.connection.accountAlias) return;
        const page = result as Record<string,unknown> | undefined;
        if (!page || !Array.isArray(page[key]) || typeof page.total !== 'number'
          || (expectedVersion != null && (version() !== expectedVersion || (work ? page.workVersion : page.version) !== expectedVersion))) {
          loaded.value=false;
          return;
        }
        combined.push(...page[key] as T[]);
        if ((!work && method!=='memory.list') || combined.length>=page.total) {
          items.value=combined; total.value=page.total; loaded.value=true;
          return;
        }
        if (!page[key].length) { loaded.value=false; return; }
      }
    } finally { if (current === generation) loading.value = false; }
  }
  const identity = () => {
    const c = client.snapshot?.connection;
    return JSON.stringify([c?.accountAlias, c?.sessionId, c?.identityState]);
  };
  watch([identity, version, () => client.snapshot?.data.bodyCount, () => client.snapshot?.data[count], () => client.snapshot?.revision],
    ([login, stamp, bodies, size], [oldLogin, oldStamp, oldBodies, oldSize]) => {
      const erased = bodies != null && oldBodies != null && bodies < oldBodies;
      const shrank = size != null && oldSize != null && size < oldSize;
      // The deletion event can arrive before its IPC reply. Drop exactly the
      // committed rows immediately, so the survivors keep their DOM identity
      // while the complete list reloads. Other invalidations still fail closed.
      const removed = work && shrank && !erased && login===oldLogin && loaded.value
        ? client.snapshot?.taskChange?.deletedTaskIds : undefined;
      const ids = removed?.length ? new Set(removed) : undefined;
      const kept = ids && items.value.filter(t=>!ids.has((t as {taskId:string}).taskId));
      if (kept && kept.length===size && items.value.length===oldSize && ids?.size===oldSize-size) {
        items.value=kept;
        total.value=size;
      } else if (login !== oldLogin || erased || shrank) {
        generation++; loading.value = false; items.value = []; offset.value = 0; total.value = size ?? 0; loaded.value = false;
      } else if (stamp != null && stamp === oldStamp && size === oldSize && (loading.value || loaded.value)) {
        return;
      }
      if (client.snapshot?.connection.accountAlias) reload = load();
    }, { immediate: true });
  // A snapshot refresh schedules the page read separately. Only expose the
  // completed rows for that refresh, never a previous or superseded page.
  async function latestItems() {
    await nextTick();
    const current = generation;
    await reload;
    if (!stopped && current === generation && loaded.value && !loading.value) return items.value;
  }
  onBeforeUnmount(() => { stopped = true; generation++; items.value = []; });
  return { items, offset, total, loaded, loading, limit, load, latestItems };
}
