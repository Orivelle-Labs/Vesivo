import { nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useClientStore } from '../stores/client';

/** Local-only pages. Neither a delayed account response nor deleted bodies can repopulate a page. */
export function useLocalPage<T>(method: 'tasks.work' | 'tasks.list' | 'memory.list', key: 'tasks' | 'memories', count: 'workCount' | 'taskCount' | 'memoryCount' | 'proposalCount', limit = 25, section?: 'proposals') {
  const client = useClientStore();
  const items = shallowRef<T[]>([]), offset = ref(0), total = ref(0), loaded = ref(false), loading = ref(false);
  let generation = 0, stopped = false;
  let reload: Promise<void> | undefined;
  async function load(nextOffset = offset.value) {
    if (!client.snapshot || !client.snapshot.connection.accountAlias || stopped) return;
    const alias = client.snapshot.connection.accountAlias, current = ++generation;
    if (nextOffset !== offset.value) { items.value = []; loaded.value = false; }
    offset.value = nextOffset; loading.value = true;
    try {
      // Memory is grouped and searched across pages. Only publish a complete
      // set for the current revision, so a later category cannot lose its badge.
      const combined: T[] = [];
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
        if (!page || !Array.isArray(page[key]) || typeof page.total !== 'number') {
          loaded.value=false;
          return;
        }
        combined.push(...page[key] as T[]);
        if (method!=='memory.list' || combined.length>=page.total) {
          items.value=combined; total.value=page.total; loaded.value=true;
          return;
        }
        if (!page[key].length) { loaded.value=false; return; }
      }
    } finally { if (current === generation) loading.value = false; }
  }
  watch([() => client.snapshot?.connection.accountAlias, () => client.snapshot?.revision, () => client.snapshot?.data.bodyCount, () => client.snapshot?.data[count]], (current, previous) => {
    const changedAccount = current[0] !== previous?.[0];
    const deleted = (typeof current[2] === 'number' && typeof previous?.[2] === 'number' && current[2] < previous[2]) || (typeof current[3] === 'number' && typeof previous?.[3] === 'number' && current[3] < previous[3]);
    if (changedAccount || deleted) { generation++; loading.value=false; items.value = []; offset.value = 0; total.value = current[3] ?? 0; loaded.value = false; }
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
