import { computed, ref, shallowRef, watch, type Ref } from 'vue';
import { useClientStore } from '../stores/client';
import type { AgentTask } from '../../shared/agent';
import { completedDeletion, type TaskRow } from '../tasks';

interface Deletion {
  rows:TaskRow[];
  all:boolean;
  workVersion:number;
  login:string;
}

// The snapshot only includes a prefix. Match against the complete visible
// selection, including rows reloaded from later pages after message expiry.
function unchanged(plan:Deletion, rows:TaskRow[]) {
  if (plan.all && plan.rows.length!==rows.length) return false;
  const current=new Map(rows.map(r=>[r.task.taskId,r]));
  return plan.rows.every(({task,room})=>{
    const row=current.get(task.taskId);
    return row && row.room===room && (row.task===task || JSON.stringify(row.task)===JSON.stringify(task));
  });
}

export function useTaskDeletion(
  tasks:Readonly<Ref<AgentTask[]>>, rows:Readonly<Ref<TaskRow[]>>, search:Ref<string>, locked:Readonly<Ref<boolean>>,
  latestItems:()=>Promise<AgentTask[]|undefined>,
  deleted:(ids:Set<string>, all:boolean, animate:boolean)=>void,
) {
  const client = useClientStore();
  const picking = ref(false), checked = ref(new Set<string>());
  const picked = computed(()=>rows.value.filter(r=>checked.value.has(r.task.taskId)));
  const allChecked = computed(()=>!!rows.value.length && picked.value.length===rows.value.length);
  const deletion = shallowRef<Deletion>(), deleting = ref(false), failure = ref('');
  const version = computed(()=>client.snapshot?.agent.workVersion);
  const blocked = computed(()=>locked.value || version.value==null || deleting.value);
  const stale = computed(()=>!!deletion.value && (deletion.value.workVersion!==version.value
    || deletion.value.login!==client.reviewKey('') || deletion.value.all && !!search.value.trim()
    || !unchanged(deletion.value,rows.value)));
  const deleteError = computed(()=>deleting.value ? '' : stale.value ? '已完成任务已变化，请重新核对后再删除。' : failure.value);

  // Changing the filter never keeps invisible choices. A refresh can remove
  // a choice, but must not opt a newly completed task into an earlier 全选.
  watch(search,()=>checked.value.clear());
  watch(picked,shown=>{
    if (shown.length!==checked.value.size) checked.value=new Set(shown.map(r=>r.task.taskId));
  });
  function toggle(id:string) {
    if (!checked.value.delete(id)) checked.value.add(id);
  }
  function toggleAll() {
    checked.value=new Set(allChecked.value ? [] : rows.value.map(r=>r.task.taskId));
  }
  function stopPicking() {
    picking.value=false;
    checked.value.clear();
    deletion.value=undefined;
    deleting.value=false;
  }
  function askDelete(mode:'single'|'batch'|'all', row?:TaskRow) {
    if (blocked.value || version.value==null || deletion.value || (mode==='all' && search.value.trim())) return;
    const targets=mode==='all' ? rows.value : mode==='batch' ? picked.value : rows.value.filter(r=>r.task.taskId===row?.task.taskId);
    if (!targets.length) return;
    failure.value='';
    deletion.value={rows:targets,all:mode==='all',workVersion:version.value,login:client.reviewKey('')};
  }
  function finish(plan:Deletion, animate:boolean) {
    stopPicking();
    deleted(new Set(plan.rows.map(r=>r.task.taskId)),plan.all,animate);
  }

  // The native snapshot event may arrive before the command returns. Only
  // this request's receipt can start an exit, while old rows are still mounted.
  watch(()=>client.snapshot?.taskChange?.deletedTaskIds, ids=>{
    const plan=deletion.value;
    if (!ids || !plan || !deleting.value || plan.login!==client.reviewKey('') || plan.rows.length!==ids.length) return;
    const removed=new Set(ids);
    if (plan.rows.every(r=>removed.has(r.task.taskId))) finish(plan,true);
  }, {flush:'sync'});

  async function deleteCompleted() {
    const plan=deletion.value;
    if (blocked.value || stale.value || !plan) return;
    deleting.value=true;
    try {
      const params=await completedDeletion(tasks.value,plan.rows.map(r=>r.task.taskId),plan.workVersion);
      if (deletion.value!==plan || stale.value || locked.value) return;
      const result=await client.call('tasks.deleteCompleted',params,{
        isCurrent:()=>plan.login===client.reviewKey(''),
        canRetryDelete:async()=>{
          const current=await latestItems();
          return !!current && current.length===client.snapshot?.data.workCount
            && deletion.value===plan && deleting.value && !stale.value;
        },
      });
      if (deletion.value!==plan) return;
      if (!result) failure.value=client.error || '未能删除任务，请重新核对。';
      else if (plan.login===client.reviewKey('')) finish(plan,false);
    } catch (error) {
      if (deletion.value===plan) failure.value=error instanceof RangeError
        ? '所选任务过多，请分批删除。' : '无法核对已完成任务，请刷新列表后重试。';
    } finally {
      if (deletion.value===plan) deleting.value=false;
    }
  }
  return {picking,checked,picked,allChecked,toggle,toggleAll,stopPicking,
    deletion,deleting,deleteError,stale,blocked,askDelete,deleteCompleted};
}
