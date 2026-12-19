import { onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useClientStore } from '../stores/client';

/** Local-only pages. Neither a delayed account response nor deleted bodies can repopulate a page. */
export function useLocalPage<T>(method: 'tasks.work' | 'tasks.list' | 'memory.list', key: 'tasks' | 'memories' | 'samples', count: 'workCount' | 'taskCount' | 'memoryCount' | 'proposalCount', limit = 25, section?: 'proposals' | 'samples') {
  const client = useClientStore();
  const items = shallowRef<T[]>([]), offset = ref(0), total = ref(0), loaded = ref(false), loading = ref(false);
  let generation = 0, stopped = false;
  async function load(nextOffset = offset.value) {
    if (!client.snapshot || !client.snapshot.connection.accountAlias || stopped) return;
    const alias = client.snapshot.connection.accountAlias, current = ++generation;
    if (nextOffset !== offset.value) { items.value = []; loaded.value = false; }
    offset.value = nextOffset; loading.value = true;
    try {
      const result = await client.call(method, { offset: nextOffset, limit, ...(section ? {section} : {}) });
      if (stopped || current !== generation || alias !== client.snapshot?.connection.accountAlias) return;
      if (result && typeof result === 'object' && key in result && 'total' in result) {
        const page = result as Record<string, unknown>;
        if (Array.isArray(page[key]) && typeof page.total === 'number') { items.value = page[key] as T[]; total.value = page.total; loaded.value = true; }
      }
    } finally { if (current === generation) loading.value = false; }
  }
  watch([() => client.snapshot?.connection.accountAlias, () => client.snapshot?.revision, () => client.snapshot?.data.bodyCount, () => section === 'samples' ? client.snapshot?.agent.learning?.ready : client.snapshot?.data[count]], (current, previous) => {
    const changedAccount = current[0] !== previous?.[0];
    const deleted = (typeof current[2] === 'number' && typeof previous?.[2] === 'number' && current[2] < previous[2]) || (typeof current[3] === 'number' && typeof previous?.[3] === 'number' && current[3] < previous[3]);
    if (changedAccount || deleted) { generation++; items.value = []; offset.value = 0; total.value = current[3] ?? 0; loaded.value = false; }
    if (client.snapshot?.connection.accountAlias) void load();
  }, { immediate: true });
  onBeforeUnmount(() => { stopped = true; generation++; items.value = []; });
  return { items, offset, total, loaded, loading, limit, load };
}
