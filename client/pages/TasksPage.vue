<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import { useRoute } from 'vue-router';
import { DropdownMenuContent, DropdownMenuItem, DropdownMenuPortal, DropdownMenuRoot, DropdownMenuSeparator, DropdownMenuTrigger } from 'reka-ui';
import type { AgentTask, DelegationSuggestion } from '../../shared/agent';
import type { DelegationRequest, LocalTaskChange, PersonalTaskFields, ReviewDecision } from '../../shared/ipc';
import { useClientStore } from '../stores/client';
import { useLocalPage } from '../composables/useLocalPage';
import { useRowSwipe } from '../composables/useRowSwipe';
import { useTaskDeletion } from '../composables/useTaskDeletion';
import { useTaskExit } from '../composables/useTaskExit';
import { useSelectionIndicator } from '../composables/useSelectionIndicator';
import { localDay, participationLabel, participationReview, taskGroups, taskLists, taskTab, taskTabs, taskTitle, type TaskRow, type TaskTab } from '../tasks';
import { isTerminal } from '../agent';
import { completedFeedback, delegationArchived, delegationLabels, feedbackAttention, type DelegationSeed } from '../delegation';
import { contactLabels } from '../communication';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import TaskDetails from '../components/TaskDetails.vue';
import TaskDeleteDialog from '../components/TaskDeleteDialog.vue';
import TaskSelection from '../components/TaskSelection.vue';
import DelegationComposer from '../components/DelegationComposer.vue';

const client = useClientStore(), route = useRoute();
const DelegationDetails=defineAsyncComponent({
  loader:()=>import('../components/DelegationDetails.vue'),
  onError(_error,_retry,fail) {
    client.notify('无法加载委托详情，请重新打开任务页。');
    fail();
  },
});
const {items:tasks,loaded,loading,load,latestItems} = useLocalPage<AgentTask>('tasks.work','tasks','workCount',100);
const tab = ref<TaskTab>('todo'), search = ref(''), activeId = ref(''), mobile = ref(false);
const composer=shallowRef<DelegationSeed|undefined>(client.delegationSeed);
const planning=ref(false), reviewEpoch=ref(0);
client.delegationSeed=undefined;
const suggestions=computed(()=>client.snapshot?.agent.delegationSuggestions ?? []);
const staleSeed=computed(()=>{
  const from=composer.value?.source;
  if (from?.taskId) return !tasks.value.some(t=>t.taskId===from.taskId && !t.bodyDeleted && t.informationVersion===from.version);
  if (from?.suggestionId) return !suggestions.value.some(s=>s.suggestionId===from.suggestionId);
  if (from?.sourceTaskId) return !tasks.value.some(t=>t.taskId===from.sourceTaskId && t.localOnly && !t.bodyDeleted && !['completed','cancelled'].includes(t.status));
  return false;
});
const tabbar = useSelectionIndicator(tab);
const searchBox = ref<HTMLInputElement>(), feed = ref<HTMLElement>();
// Swiping only reveals an action. Confirmation always goes through the same
// version-checked dialogs as the detail pane, even after a full-width drag.
const swipe = useRowSwipe(feed);
watch([tab, search], swipe.reset);
const today = computed(()=>localDay(client.now));
const names = computed(()=>new Map(client.snapshot?.chats.map(c=>[c.chatId,c.name])));
const labels = computed(()=>new Map(client.snapshot?.chats.filter(c=>c.communication).map(c=>[c.chatId,contactLabels(c)])));
const pending = computed(()=>new Set(client.pendingApprovals.map(a=>a.taskId)));
const legacy = computed(()=>tasks.value.filter(t=>t.legacyCandidate && t.localVersion));
const lists = computed(()=>taskLists(tasks.value,names.value,pending.value,search.value,labels.value));
const unreadFeedback = computed(()=>lists.value.done.filter(row=>completedFeedback(row.task)?.unread).length);
const groups = computed(()=>taskGroups(lists.value[tab.value],tab.value,today.value));
const selected = computed(()=>lists.value[tab.value].find(r=>r.task.taskId===activeId.value) ?? groups.value[0]?.rows[0]);
const locked = computed(()=>!loaded.value || loading.value || client.busyFor('taskList'));
const completed = computed(()=>tab.value==='done' ? groups.value.flatMap(g=>g.rows).filter(r=>r.task.status==='completed') : []);
const {prepareExit,leaveRow,pinVisibleRow}=useTaskExit(feed);
const {picking,checked,picked,allChecked,toggle,toggleAll,stopPicking,deletion,deleting,
  deleteError,stale,blocked,askDelete,deleteCompleted}=useTaskDeletion(tasks,completed,search,locked,latestItems,afterDeletion);
function nearest(rows:TaskRow[], keep:(id:string)=>boolean) {
  const index=rows.findIndex(r=>r.task.taskId===activeId.value);
  const next=rows.find((r,i)=>i>=index && keep(r.task.taskId)) ?? rows.slice(0,index).reverse().find(r=>keep(r.task.taskId));
  return next?.task.taskId;
}
function afterDeletion(ids:Set<string>,all:boolean,animate:boolean) {
  if (animate) prepareExit();
  activeId.value=nearest(completed.value,id=>!ids.has(id)) ?? '';
  mobile.value=false;
  notify((all?'已清空 ':'已删除 ')+ids.size+(all?' 项已完成任务':' 项任务'));
}
function startPicking() {
  if (blocked.value || !completed.value.length || composer.value) return;
  navigation++;
  mobile.value=false;
  picking.value=true;
}
function taskLocked(task: {taskId:string}) {
  return tab.value==='done' && blocked.value || !loaded.value || loading.value || client.busyFor('task', task);
}
function canSwipe(task:AgentTask) {
  if (picking.value || composer.value || task.bodyDeleted) return false;
  if (tab.value==='done') return task.status==='completed' && (!task.delegation || task.delegation.stage==='completed');
  return tab.value==='todo' && !task.delegation && (!task.localOnly || !!task.localVersion);
}
const empty = computed(()=>{
  if (!client.nativeAvailable) return '请在客户端查看任务。';
  if (!client.snapshot?.connection.accountAlias) return '请先连接飞书。';
  if (!loaded.value) return loading.value ? '正在加载…' : '任务加载失败';
  if (search.value.trim()) return '没有匹配的任务';
  if (!tasks.value.length) return '暂无任务';
  return {todo:'待办都处理完了',confirm:'暂时没有需要确认的事',done:'还没有已完成的任务'}[tab.value];
});
const reviewOpen = ref(false);
const TaskReview = defineAsyncComponent({
  loader: () => import('../components/TaskReview.vue'),
  onError(_error, _retry, fail) {
    if (reviewOpen.value) {
      reviewOpen.value = false;
      client.notify('无法加载旧任务，请重新打开任务页。');
    }
    fail();
  },
});
const form = shallowRef<{task?:AgentTask;resources?:true}>();
const TaskComposer = defineAsyncComponent({
  loader: () => import('../components/TaskComposer.vue'),
  onError(_error, _retry, fail) {
    if (form.value) {
      form.value = undefined;
      client.notify('无法加载任务编辑器，请重新打开任务页。');
    }
    fail();
  },
});
const confirm = shallowRef<{task:AgentTask; action:'remove'|'complete'|'archive'}>();
const dialog=computed(()=>{
  const item=confirm.value;
  if (!item) return;
  if (item.action==='archive') return {
    title:'已在原会话核实？', description:'归档后停止跟进，保留未知回执。青雀不会将消息记为已送达，也不会补发。', button:'确认归档',
  };
  if (item.action==='complete') return {
    title:'确认任务已完成', description:'请核对完成条件。确认后将记录为本人验收。', button:'确认完成',
  };
  return item.task.localOnly ? {
    title:'移出待办？', description:item.task.chatId?'会话中的原消息将保留，可以撤销。':'移出后可以撤销。', button:'移出待办',
  } : {
    title:'取消这项任务？', description:'青雀将停止后续跟进，已发出的消息、日程和通知可能无法撤回。', button:'确认取消任务',
  };
});
function changed(task?:AgentTask) {
  if (!task) return false;
  const latest=tasks.value.find(t=>t.taskId===task.taskId);
  return !latest || latest.bodyDeleted || latest.status!==task.status || latest.localVersion!==task.localVersion
    || latest.updatedAtMs!==task.updatedAtMs || latest.informationVersion!==task.informationVersion;
}
function view(change:LocalTaskChange) {
  const moving=tab.value==='todo' && (change.action==='remove' || change.action==='complete');
  return {id:selected.value?.task.taskId || '',tab:tab.value,search:search.value,mobile:mobile.value,
    position:moving ? {navigation,top:feed.value?.clientHeight ? feed.value.scrollTop : undefined} : undefined};
}
const notice = shallowRef<{text:string;changeId?:string;before?:ReturnType<typeof view>}>();
let timeout:ReturnType<typeof setTimeout>;
function clearNotice() { clearTimeout(timeout); notice.value=undefined; }
function notify(text:string,changeId?:string,before?:ReturnType<typeof view>) {
  clearNotice();
  notice.value={text,changeId,before};
  timeout=setTimeout(clearNotice,changeId ? 12000 : 4000);
}
function closeDialogs() { stopPicking(); form.value=undefined; confirm.value=undefined; reviewOpen.value=false; composer.value=undefined; }
let epoch = 0, lastChangeRevision = 0, navigation = 0;
function reset() { epoch++; lastChangeRevision=0; closeDialogs(); clearNotice(); activeId.value=''; mobile.value=false; search.value=''; }
// Message retention can invalidate cached details in any tab. Only a change of
// login needs to reset the workspace to the initial tab.
watch(()=>[client.snapshot?.connection.accountAlias,client.snapshot?.connection.sessionId,client.snapshot?.connection.identityState].join('/'),()=>{
  reset();
  tab.value='todo';
});
watch(()=>client.snapshot?.data.bodyCount,(n,prev)=>{
  if (n==null || prev==null || n>=prev) return;
  // useLocalPage discards obsolete source details. Keep only the in-flight
  // deletion for a same-login, unchanged work list until it can be rechecked.
  const plan=deletion.value;
  if (n>0 && deleting.value && plan && plan.workVersion===client.snapshot?.agent.workVersion && plan.login===client.reviewKey('')) return;
  reset();
});
onBeforeUnmount(()=>{epoch++;stopPicking();clearNotice();window.removeEventListener('keydown',shortcut);});
function shortcut(e:KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing || document.querySelector('[role="dialog"]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase()==='f') {
    e.preventDefault(); searchBox.value?.focus(); searchBox.value?.select();
  } else if (e.key==='Escape' && picking.value) {
    e.preventDefault(); stopPicking();
  } else if (e.key==='Escape' && !search.value) {
    if (notice.value) clearNotice(); else if (composer.value) composer.value=undefined; else mobile.value=false;
  }
}
onMounted(()=>window.addEventListener('keydown',shortcut));
function switchTab(value:TaskTab) {
  navigation++;
  stopPicking();
  composer.value=undefined;
  tab.value=value; activeId.value=''; mobile.value=false;
  if (feed.value) feed.value.scrollTop=0;
}
function filter() {
  navigation++;
  composer.value=undefined;
  mobile.value=false;
  if (feed.value) feed.value.scrollTop=0;
}
function reveal() {
  void nextTick(()=>feed.value?.querySelector('[aria-current="true"]')?.scrollIntoView({block:'nearest'}));
}
function select(id:string,detail=true) {
  const match = tasks.value.find(t=>t.taskId===id);
  const target = match && taskTab(match,pending.value);
  if (!target) return;
  stopPicking();
  navigation++;
  composer.value=undefined;
  tab.value=target; activeId.value=id; mobile.value=detail; reveal();
}
let initial = true;
watch([()=>route.query.task,tasks,loaded],([id,,ready],prev)=>{
  if (id!==prev[0]) initial=true;
  if (!ready || !initial) return;
  initial=false;
  if (composer.value) return;
  if (typeof id==='string') select(id);
  else if (!lists.value.todo.length && lists.value.confirm.length) switchTab('confirm');
},{immediate:true});
// A delegation or a group follow-up can move tabs on a later snapshot.
// Keep that exact task open without pulling the user out of another draft.
watch(tasks,rows=>{
  if (composer.value || picking.value || deletion.value || search.value.trim()) return;
  const current=rows.find(t=>t.taskId===activeId.value);
  if (!current || !current.delegation && !participationReview(current)) return;
  const to=taskTab(current,pending.value);
  if (to && to!==tab.value) { tab.value=to; reveal(); }
});
watch([groups,tab,search,()=>selected.value?.task.taskId],([current,mode,query,id],[previous,oldMode,oldQuery])=>{
  // The work snapshot may arrive before the IPC receipt. Use the previous
  // visible order before the fallback can switch the detail pane to row one.
  if (mode==='todo' && oldMode===mode && query===oldQuery && activeId.value && activeId.value!==id) {
    const removed=tasks.value.find(t=>t.taskId===activeId.value);
    if (removed && isTerminal(removed.status)) {
      const kept=new Set(current.flatMap(group=>group.rows.map(row=>row.task.taskId)));
      id=nearest(previous.flatMap(group=>group.rows),key=>kept.has(key)) ?? id;
      prepareExit();
      mobile.value=false;
    }
  }
  if (id) activeId.value=id;
  else if (!loading.value) {activeId.value='';mobile.value=false;}
});

async function saveLocal(change:LocalTaskChange, message:string) {
  const blocked = change.action==='create' ? client.busyFor('create')
    : 'taskId' in change ? taskLocked(change) : locked.value;
  if (blocked) return;
  const snapshot=view(change), version=epoch;
  const editor=form.value, confirmation=confirm.value;
  const result = await client.call('tasks.local',change) as {revision:number;taskChange?:{changeId?:string;taskId?:string}}|undefined;
  if (!result || version!==epoch) return;
  // An earlier row can finish while the user is editing a different one.
  if (form.value===editor) form.value=undefined;
  if (confirm.value===confirmation) confirm.value=undefined;
  if (change.action==='review') reviewOpen.value=false;
  // The undo token belongs to the most recent successful write, even if
  // the IPC replies arrive out of order or a later click failed.
  if (result.revision < lastChangeRevision) return;
  lastChangeRevision = result.revision;
  clearNotice();
  const rows = await latestItems();
  if (version!==epoch || result.revision!==lastChangeRevision) return;
  if (change.action==='undo') {
    notify(message);
    return true;
  }
  if (change.action==='remove' || change.action==='complete') {
    if (activeId.value===change.taskId) mobile.value=false;
    // In a narrow window the feed was hidden while viewing the detail pane.
    if (snapshot.position) snapshot.position.top ??= feed.value?.scrollTop;
  } else if (result.taskChange?.taskId && rows) {
    search.value='';
    select(result.taskChange.taskId,change.action!=='review');
  }
  notify(message,result.taskChange?.changeId,snapshot);
}
async function undoLocal(changeId:string) {
  const prior=notice.value?.before, place=prior?.position, list=feed.value;
  const top=list?.scrollTop ?? 0;
  // A last-row removal can clamp the scroll offset. Only restore its selection
  // if explicit navigation or scrolling hasn't superseded either request.
  const atRemoval=list && Math.abs(top-Math.min(place?.top ?? top,list.scrollHeight-list.clientHeight))<1;
  const stayed=()=>!place || atRemoval && navigation===place.navigation && feed.value===list
    && tab.value===prior.tab && search.value===prior.search && list?.scrollTop===top && !composer.value;
  const stop=place && watch([groups,tab,search],([,mode,q],[,oldMode,oldQ])=>{
    if (mode===oldMode && q===oldQ && !stayed()) pinVisibleRow();
  });
  try {
    if (!await saveLocal({action:'undo',changeId},'已撤销') || !prior || !stayed()) return;
    tab.value=prior.tab; search.value=prior.search; activeId.value=prior.id; mobile.value=prior.mobile;
    if (place?.top!=null && list) list.scrollTop=place.top;
    else reveal();
  } finally { stop?.(); }
}
function savePersonal(fields:PersonalTaskFields) {
  const task=form.value?.task;
  if (changed(task)) return;
  if (task?.localVersion) void saveLocal({action:'edit',...fields,taskId:task.taskId,version:task.localVersion},
    participationReview(task)?'已加入待办':'已保存更改');
  else if (!task) void saveLocal({action:'create',...fields},'已创建待办');
}
async function savedDelegation(id:string) {
  const version=epoch;
  form.value=undefined;
  await latestItems();
  if (version===epoch) { search.value=''; select(id); }
}
function adopt(item:DelegationSuggestion) {
  composer.value={source:{suggestionId:item.suggestionId},context:item.title+' · '+item.reason,instruction:item.instruction};
}
function fromTodo(task:AgentTask) {
  composer.value={source:{sourceTaskId:task.taskId},context:taskTitle(task)};
}
function editPlan(task:AgentTask) {
  composer.value={source:{taskId:task.taskId,version:task.informationVersion},instruction:task.instruction};
}
async function delegate(request:DelegationRequest) {
  const plan=request.action==='plan' || request.action==='continue';
  if (plan && (planning.value || staleSeed.value || client.busyFor('create'))) return;
  const id='taskId' in request ? request.taskId : undefined;
  const task=id ? tasks.value.find(t=>t.taskId===id) : undefined;
  if (id && (!task || taskLocked(task) || !('version' in request) || request.version==null || request.version!==task.informationVersion)) return;
  const generation=epoch, draft=composer.value, page=navigation, confirmation=confirm.value;
  if (plan) planning.value=true;
  const result=await client.call('tasks.delegate',request,{taskChatId:task?.chatId}) as {taskChange?:{taskId?:string;existing?:boolean}}|undefined;
  if (plan) planning.value=false;
  if (!result || generation!==epoch) return;
  if (confirmation && confirm.value===confirmation) confirm.value=undefined;
  if (request.action==='dismiss') return;
  const rows=await latestItems();
  // A conversion removes the old row before the receipt can select the new
  // local task. Only an explicit navigation should suppress that selection.
  if (generation!==epoch || composer.value!==draft || navigation!==page) return;
  if (request.action==='readFeedback' || request.action==='reviewFeedback') {
    if (request.action==='reviewFeedback') notify('已安排补查，不会发送消息。');
    reveal();
    return;
  }
  const target=result.taskChange?.taskId || id;
  if (request.action==='plan') composer.value=undefined;
  if (rows && target && request.action!=='cancel') {
    // A synchronous replan or owner decision can replace one review directly
    // with another. Reset the editor only on a matching successful receipt.
    if (target===id && (plan || request.action==='answer' || request.action==='refresh')) reviewEpoch.value++;
    search.value='';
    select(target);
  }
  if (request.action==='cancel') {mobile.value=false;notify('已取消委托');}
  if (request.action==='archive') notify('委托已归档，保留未知回执');
  if (request.action==='personal') notify('已转为本机待办');
  if (result.taskChange?.existing) notify('已找到相同的委托');
}
function review(entries:ReviewDecision[]) {
  const removed = entries.filter(e=>e.choice==='remove').length;
  void saveLocal({action:'review',entries},'已移出 '+removed+' 条，保留 '+(entries.length-removed)+' 条');
}
type Action = 'pause'|'resume'|'remove'|'reopen'|'complete'|'archive'|'accept'|'dismissProgress';
async function action(task:AgentTask,name:Action,confirmed=false) {
  if (taskLocked(task) || changed(task)) return;
  if (name==='accept' || name==='dismissProgress' || name==='remove' && participationReview(task)) {
    if (!task.localOnly || !task.localVersion || !participationReview(task)) return;
    if (name==='remove' && task.participation!=='confirm' || name==='dismissProgress' && task.participation!=='progress') return;
    const message={accept:'已加入待办',dismissProgress:'已忽略进展，继续跟进原事项',remove:'已忽略建议，群聊原文已保留'};
    return saveLocal({taskId:task.taskId,version:task.localVersion,action:name},message[name]);
  }
  if (!confirmed && (name==='remove' || name==='archive' || (name==='complete' && !task.localVersion))) {
    confirm.value={task,action:name};return;
  }
  if (name==='archive') {
    if (task.delegation?.stage==='unknown' && task.delegation.canRecheck===false && task.informationVersion!=null)
      return delegate({taskId:task.taskId,version:task.informationVersion,action:'archive'});
    return;
  }
  if (task.delegation && (name==='remove' || name==='complete') && task.informationVersion!=null) {
    return delegate({taskId:task.taskId,version:task.informationVersion,action:name==='remove'?'cancel':'complete'});
  }
  if (task.localOnly && task.localVersion) {
    const message = {pause:'已暂停跟进',resume:'已恢复跟进',remove:task.chatId?'已移出待办，会话原文已保留':'已移出待办',
      reopen:'已移回待办',complete:'已标记完成，可在「已完成」中查看'}[name];
    return saveLocal({taskId:task.taskId,version:task.localVersion,action:name},message);
  }
  if (name==='reopen') return;
  const version=epoch, confirmation=confirm.value;
  const result=await client.call('tasks.control',{taskId:task.taskId,action:name==='remove'?'cancel':name});
  if (!result || version!==epoch) return;
  if (confirm.value===confirmation) confirm.value=undefined;
  if ((name==='remove' || name==='complete') && activeId.value===task.taskId) mobile.value=false;
  client.notify({pause:'任务已暂停，已发出的操作仍可能完成。',resume:task.status==='unknown'?'已申请核对结果。':'已申请恢复，待核对会话策略。',remove:'任务已取消，已发消息和日程保留。',complete:'已确认完成。'}[name]);
}
function caption(t:AgentTask) {
  if (delegationArchived(t)) return '已归档';
  if (tab.value==='done') {
    const feedback=completedFeedback(t);
    if (feedbackAttention(feedback)) return '需处理';
    if (feedback?.error) return '待补查';
    return feedback?.unread ? feedback.state==='clue'?'待核实':'新反馈' : '';
  }
  if (t.delegation?.stage==='clarify' && !t.delegation.candidates?.length) return '待补充信息';
  if (t.delegation) return delegationLabels[t.delegation.stage];
  if (t.status==='unknown') return '待核对结果';
  if (t.status==='failed') return '未完成';
  const label=participationLabel(t);
  if (label) return label;
  if (tab.value==='confirm') return '等你确认';
  if (t.status==='paused') return '已暂停';
  return t.localOnly ? '' : '青雀跟进';
}
</script>

<template>
  <div class="vt">
    <div class="head" :data-tauri-drag-region="client.macDragRegion ?? ''">
      <h1 data-tauri-drag-region>任务</h1><span class="grow" data-tauri-drag-region></span>
      <label class="search"><Icon name="search"/><input ref="searchBox" v-model="search" type="search" aria-label="搜索任务和会话" placeholder="搜索任务或会话" autocomplete="off" @input="filter"></label>
      <button type="button" class="btn" :disabled="!client.snapshot?.connection.accountAlias || client.busyFor('create')" @click="stopPicking();form={}"><Icon name="plus"/>新建待办</button>
      <button type="button" class="btn primary" :disabled="!client.snapshot?.connection.accountAlias || client.busyFor('create')" @click="stopPicking();composer ??= {}"><Icon name="spark"/>交给青雀</button>
    </div>
    <section class="board" :class="{split:composer || mobile && selected}" aria-label="任务列表及详情">
      <div class="left">
        <div v-if="picking" class="tabbar batch" role="group" aria-label="批量选择">
          <button type="button" role="checkbox" :aria-checked="allChecked ? true : picked.length ? 'mixed' : false"
            class="toggle-all" :disabled="blocked || !completed.length" @click="toggleAll">
            <span class="square"><Icon v-if="picked.length" :name="allChecked?'check':'mini'"/></span>{{search.trim()?'全选结果':'全选'}}
          </button>
          <span class="selected-total" aria-live="polite">已选 {{picked.length}} 项</span>
          <button class="textbtn" type="button" @click="stopPicking">取消</button>
        </div>
        <div v-else ref="tabbar" class="tabbar" :class="{manageable:completed.length && !composer}" role="group" aria-label="任务类型">
          <button v-for="(label,key) in taskTabs" :key="key" class="tab" :data-tab="key" type="button" :aria-pressed="tab===key"
            :aria-description="key==='done' && unreadFeedback ? unreadFeedback+' 项新反馈' : undefined" @click="switchTab(key)">
            {{label}}<b v-if="key!=='done' || search.trim()">{{lists[key].length}}</b>
            <span v-if="key==='done' && unreadFeedback" class="feedback-dot" aria-hidden="true" :title="unreadFeedback+' 项新反馈'"></span>
          </button>
          <DropdownMenuRoot v-if="completed.length && !composer" :modal="false">
            <DropdownMenuTrigger class="textbtn manage" :disabled="blocked">管理<Icon name="down"/></DropdownMenuTrigger>
            <DropdownMenuPortal to="#vs-content">
              <DropdownMenuContent class="vt-manage-menu" align="end" :side-offset="15" :collision-padding="10" hide-when-detached>
                <DropdownMenuItem :disabled="blocked" @select="startPicking"><Icon name="check" class="vt-select-icon"/>批量选择</DropdownMenuItem>
                <template v-if="!search.trim()">
                  <DropdownMenuSeparator/>
                  <DropdownMenuItem class="clear" :disabled="blocked" @select="askDelete('all')"><Icon name="trash"/>清空已完成</DropdownMenuItem>
                </template>
              </DropdownMenuContent>
            </DropdownMenuPortal>
          </DropdownMenuRoot>
        </div>
        <div :key="tab" ref="feed" class="feed" :aria-busy="loading">
          <button v-if="!loaded && !loading && groups.length" type="button" class="textbtn" @click="load()">加载未完成，点击重试</button>
          <details v-if="suggestions.length && tab==='todo' && !search.trim()" class="delegate-suggestions" :open="!groups.length">
            <summary>青雀建议跟进 · {{suggestions.length}}</summary>
            <article v-for="item in suggestions" :key="item.suggestionId">
              <h4>{{item.title}}</h4>
              <p>{{names.get(item.chatId) || '来自会话'}} · {{item.reason}}</p>
              <button type="button" class="textbtn" :disabled="locked" @click="adopt(item)">采纳建议</button>
              <button type="button" class="textbtn sub" :disabled="locked" @click="delegate({action:'dismiss',suggestionId:item.suggestionId})">忽略</button>
            </article>
          </details>
          <TransitionGroup :css="false" @leave="leaveRow">
          <template v-for="group in groups" :key="group.day">
            <h3 class="group" :class="{overdue:group.overdue}">{{group.label}}<b>{{group.rows.length}}</b></h3>
            <div v-for="{task,room,time} in group.rows" :key="'row:'+task.taskId" class="task"
              :data-swipe-key="canSwipe(task) && !taskLocked(task) ? task.taskId : undefined"
              :class="{picked:picking && checked.has(task.taskId)}" :aria-current="!picking && !composer && task.taskId===selected?.task.taskId">
              <div class="vs-task-choice">
                <button v-if="picking" type="button" role="checkbox" :aria-checked="checked.has(task.taskId)" class="hit"
                  :aria-label="'选择 '+taskTitle(task)" :disabled="task.status!=='completed' || blocked" @click="toggle(task.taskId)"></button>
                <button v-else type="button" class="hit" data-swipe-handle :aria-keyshortcuts="canSwipe(task) && !taskLocked(task) ? 'ArrowLeft' : undefined"
                  :aria-label="'查看 '+taskTitle(task)" @click="select(task.taskId)"></button>
                <span v-if="picking" class="square"><Icon v-if="checked.has(task.taskId)" name="check"/></span>
                <button v-else-if="tab==='todo' && task.localOnly" type="button" class="mark" :aria-label="'标记完成 '+taskTitle(task)" title="标记完成" :disabled="taskLocked(task)" @click="action(task,'complete')"><Icon name="check"/></button>
                <span v-else class="mark" :class="tab==='todo'?'agent':tab"><Icon :name="tab==='done'?'check':tab==='confirm'?'decision':'spark'"/></span>
                <span class="task-content">
                  <strong :title="taskTitle(task)">{{taskTitle(task)}}</strong>
                  <span class="meta">
                    <template v-if="time"><span class="time"><Icon name="clock"/>{{time}}</span><span class="vert"></span></template>
                    <span class="clip from" :title="room">{{room}}</span>
                    <span v-if="caption(task)" class="line" :class="{attention:feedbackAttention(completedFeedback(task))}">{{caption(task)}}</span>
                  </span>
                </span>
              </div>
              <button v-if="canSwipe(task)" type="button" data-swipe-action :disabled="taskLocked(task)"
                :aria-label="(tab==='done'?'删除任务 ':task.localOnly?'移出待办 ':'取消任务 ')+taskTitle(task)"
                @click="tab==='done' ? askDelete('single',task.taskId) : action(task,'remove')">
                <Icon v-if="tab==='done'" name="trash"/>
                <Icon v-else-if="task.localOnly" name="mini" class="minus"/>
                <Icon v-else name="x"/>
                <span>{{tab==='done'?'删除':task.localOnly?'移出':'取消任务'}}</span>
              </button>
            </div>
          </template>
          </TransitionGroup>
          <div v-if="!groups.length && !(tab==='todo' && suggestions.length && !search.trim())" class="blank">
            <Icon name="inbox"/><strong>{{empty}}</strong>
            <button v-if="search.trim()" type="button" class="textbtn" @click="search='';filter()">清除搜索</button>
            <button v-else-if="!loaded && !loading && client.snapshot?.connection.accountAlias" class="textbtn" type="button" @click="load()">重新加载</button>
          </div>
        </div>
        <div v-if="picking" class="compact-selection">
          <span>会话消息会保留</span>
          <button type="button" class="btn vt-danger" :disabled="blocked || !picked.length" @click="askDelete('batch')"><Icon name="trash"/>删除所选</button>
        </div>
        <div v-else-if="legacy.length" class="review-foot">
          <button class="review-open" type="button" :disabled="locked" @click="reviewOpen=true"><Icon name="inbox"/>核对旧任务<span class="grow"></span><b>{{legacy.length}} 条</b><Icon name="right"/></button>
        </div>
      </div>
      <TaskSelection v-if="picking" :rows="picked" :today="today" :filtered="!!search.trim()" :total="completed.length"
        :locked="blocked" @uncheck="toggle" @delete="askDelete('batch')"/>
      <DelegationComposer v-else-if="composer" :key="JSON.stringify(composer.source)" :seed="composer" :stale="staleSeed"
        :locked="locked" :planning="planning" @close="composer=undefined" @plan="delegate" @resources="form={resources:true}"/>
      <DelegationDetails v-else-if="selected?.task.delegation" :key="client.reviewKey(selected.task.taskId)+reviewEpoch" :task="selected.task"
        :delegation="selected.task.delegation" :locked="taskLocked(selected.task)" :planning="planning" :today="today"
        @back="navigation++;mobile=false;reveal()" @edit="editPlan(selected.task)" @apply="delegate" @action="action(selected.task,$event)" @delete="askDelete('single',selected.task.taskId)"/>
      <TaskDetails v-else-if="selected" :key="client.reviewKey(selected.task.taskId)" :selected="selected.task" :room="selected.room" :today="today" :locked="taskLocked(selected.task)"
        @back="mobile=false;reveal()" @edit="form={task:selected.task}" @action="action(selected.task,$event)" @delegate="fromTodo(selected.task)" @delete="askDelete('single',selected.task.taskId)"/>
      <div v-else class="blank">
        <Icon name="tasks"/><strong>{{search.trim()?'试试其他关键词':'没有待查看的任务'}}</strong>
        <button v-if="legacy.length && tab==='todo'" type="button" class="textbtn" :disabled="locked" @click="reviewOpen=true"><Icon name="inbox"/>核对旧任务</button>
      </div>
    </section>
    <div v-if="notice" class="snack" role="status">
      <span>{{notice.text}}</span>
      <button v-if="notice.changeId" type="button" :disabled="locked" @click="undoLocal(notice.changeId)">撤销</button>
      <button class="sqr" type="button" aria-label="关闭提示" @click="clearNotice"><Icon name="x"/></button>
    </div>
  </div>
  <TaskComposer v-if="form" :task="form.task" :resources="form.resources" :stale="changed(form.task)" :locked="form.task ? taskLocked(form.task) : client.busyFor('create')" @close="form=undefined" @pause="form.task && action(form.task,'pause')" @saved="savedDelegation" @personal="savePersonal"/>
  <TaskReview v-if="reviewOpen" :tasks="legacy" :locked="locked" @close="reviewOpen=false" @apply="review"/>
  <TaskDeleteDialog v-if="deletion" :rows="deletion.rows" :all="deletion.all" :today="today" :locked="blocked || stale"
    :busy="deleting" :error="deleteError" @close="deletion=undefined" @apply="deleteCompleted"/>
  <Modal v-if="confirm && dialog" :open="true" :title="dialog.title" :description="dialog.description"
    @update:open="confirm=undefined">
    <p class="vt-confirm">{{confirm.task.title}}</p>
    <p v-if="confirm.action==='complete'">{{confirm.task.completionCriteria}}</p>
    <p v-if="changed(confirm.task) || client.error" role="alert">{{changed(confirm.task)?'任务已变化，请重新核对。':client.error}}</p>
    <div class="vs-form-actions">
      <button type="button" class="vs-button" @click="confirm=undefined">返回</button>
      <button type="button" class="vs-button vs-primary" :disabled="taskLocked(confirm.task) || changed(confirm.task)" @click="action(confirm.task,confirm.action,true)">{{dialog.button}}</button>
    </div>
  </Modal>
</template>
