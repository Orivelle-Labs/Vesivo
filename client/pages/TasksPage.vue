<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useRoute } from 'vue-router';
import type { AgentTask, TaskStatus } from '../../shared/agent';
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
import TaskComposer from '../components/TaskComposer.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import ResultView from '../components/ResultView.vue';
import Modal from '../components/Modal.vue';
import { useClientStore } from '../stores/client';
import { dateLabel, isTerminal, needsAttention, stepLabels, taskActivity, tokenUsageLabels, toolLabels } from '../agent';
import { useLocalPage } from '../composables/useLocalPage';
const client = useClientStore(), route = useRoute();
const filter = ref('全部'), activeId = ref(''), composerOpen = ref(false), editing = ref(false);
const confirmAction = ref<'cancel' | 'complete' | null>(null);
const detailTask = shallowRef<AgentTask | null>(null);
let detailGeneration = 0;
const { items: tasks, offset, total, loaded, loading, limit, load } = useLocalPage<AgentTask>('tasks.work', 'tasks', 'workCount');
const visibleTasks = computed(() => tasks.value.filter(task => filter.value === '全部' || (filter.value === '进行中' && !isTerminal(task.status) && !needsAttention(task.status)) || (filter.value === '待确认' && needsAttention(task.status)) || (filter.value === '已完成' && task.status === 'completed')));
const selected = computed(() => client.snapshot?.agent.tasks.find(task => task.taskId === activeId.value) ?? tasks.value.find(task => task.taskId === activeId.value) ?? (detailTask.value?.taskId === activeId.value ? detailTask.value : null));
const approvals = computed(() => client.pendingApprovals.filter(approval => approval.taskId === selected.value?.taskId));
watch(() => route.query.task, value => { if (typeof value === 'string') activeId.value = value; }, { immediate: true });
watch([() => activeId.value, () => client.snapshot?.revision], () => { void loadDetail(); }, { immediate: true });
watch(() => client.snapshot?.connection.accountAlias, () => { detailGeneration++; detailTask.value = null; activeId.value = ''; composerOpen.value = false; confirmAction.value = null; });
watch(() => client.snapshot?.data.bodyCount, (count, previous) => { if (typeof count === 'number' && typeof previous === 'number' && count < previous) { detailGeneration++; detailTask.value = null; composerOpen.value = false; confirmAction.value = null; } });
onBeforeUnmount(() => { detailGeneration++; });
async function loadDetail() {
  const taskId = activeId.value, generation = ++detailGeneration, alias = client.snapshot?.connection.accountAlias;
  detailTask.value = null;
  if (!taskId || tasks.value.some(task => task.taskId === taskId) || client.snapshot?.agent.tasks.some(task => task.taskId === taskId)) return;
  const result = await client.call('tasks.get', { taskId });
  if (generation !== detailGeneration || taskId !== activeId.value || alias !== client.snapshot?.connection.accountAlias) return;
  if (result && typeof result === 'object' && 'taskId' in result && result.taskId === taskId) detailTask.value = result as AgentTask;
}
function chatName(chatId: string) { return client.snapshot?.chats.find(chat => chat.chatId === chatId)?.name || '关联会话'; }
function chipClass(status: TaskStatus) { return needsAttention(status) || status === 'waiting_information' ? 'waiting' : ['queued', 'paused', 'cancelled'].includes(status) ? 'neutral' : ''; }
function create() { editing.value = false; composerOpen.value = true; }
function edit() { editing.value = true; composerOpen.value = true; }
async function confirmReview() {
  const task = selected.value;
  if (!task?.review?.candidate) return;
  const result = await client.call('tasks.review', {taskId: task.taskId, confirm: true});
  if (result) await client.refresh();
}
async function control(action: 'pause' | 'resume' | 'cancel' | 'complete') {
  if (!selected.value) return;
  const result = await client.call('tasks.control', { taskId: selected.value.taskId, action });
  if (result) { confirmAction.value = null; client.notify(({ pause: '任务已暂停，已发出的操作仍可能完成。', resume: '已申请恢复，待核对策略和预算。', cancel: '任务已取消，已发消息和日程保留。', complete: '已确认完成。' })[action]); await client.refresh(); }
}
function stepTitle(step: AgentTask['steps'][number]) { return toolLabels[step.name] ?? (['model', 'model_call', 'model.complete', 'model_inference'].includes(step.name) ? '模型推理' : '任务步骤'); }
</script>
<template>
  <div class="vs-page-heading"><h1>任务</h1><button class="vs-button vs-primary" :disabled="!client.selectedChats.length || !client.snapshot" type="button" @click="create"><Icon name="plus" />新任务</button></div>
  <p v-if="total > limit" class="vs-field-help">仅筛选当前页。</p>
  <div class="vs-tabs vs-chat-tabs" aria-label="当前页任务筛选"><button v-for="tab in ['全部', '进行中', '待确认', '已完成']" :key="tab" class="vs-tab" :class="{ 'is-active': filter === tab }" type="button" :aria-pressed="filter === tab" @click="filter = tab">{{ tab }}</button></div>
  <div class="vs-split" :class="{ 'vs-empty-tasks': !visibleTasks.length && !selected }">
    <section class="vs-panel"><button v-for="task in visibleTasks" :key="task.taskId" class="vs-task-choice" :class="{ 'is-selected': activeId === task.taskId }" type="button" :aria-pressed="activeId === task.taskId" @click="activeId = task.taskId"><span class="vs-chip" :class="chipClass(task.status)">{{ task.localOnly && task.status==='waiting_information' ? '待跟进' : taskActivity(task) }}</span><strong>{{ task.title || (task.bodyDeleted ? '任务正文已删除' : '待整理任务') }}</strong><small>{{ chatName(task.chatId) }} · {{ dateLabel(task.updatedAtMs) }}</small></button><EmptyState v-if="loaded && !visibleTasks.length" icon="tasks" :title="tasks.length ? '此分类暂无任务' : '暂无任务'" compact /><p v-if="!loaded" class="vs-field-help vs-detail-block">{{ loading ? '正在加载…' : !client.nativeAvailable ? '请在客户端查看任务。' : !client.snapshot?.connection.accountAlias ? '请先连接飞书。' : '加载失败，请刷新本机状态。' }}</p><div v-if="total > limit" class="vs-detail-footer"><button class="vs-button vs-button-small" type="button" :disabled="!offset || loading" @click="load(Math.max(0, offset - limit))">上一页</button><span class="vs-field-help">{{ offset + 1 }}–{{ Math.min(offset + limit, total) }} / {{ total }}</span><button class="vs-button vs-button-small" type="button" :disabled="offset + limit >= total || loading" @click="load(offset + limit)">下一页</button></div></section>
    <section v-if="selected" class="vs-panel">
      <div class="vs-task-heading"><span class="vs-chip" :class="chipClass(selected.status)">{{ selected.localOnly && selected.status==='waiting_information' ? '待跟进' : taskActivity(selected) }}</span><h2>{{ selected.title || '任务正文已删除' }}</h2><div class="vs-meta"><Icon name="messages" /><span>{{ chatName(selected.chatId) }}</span><span>·</span><span>{{ selected.localOnly ? (selected.businessKey.startsWith('local:') ? '来自本人回复' : '从会话添加') : selected.source.type === 'owner_gui' ? ('ownerApprovalId' in selected.source && typeof selected.source.ownerApprovalId === 'string' && selected.source.ownerApprovalId.trim().length > 0 ? '本人确认的会话事项' : '你在客户端下达') : '来源于获准会话' }}</span></div></div>
      <div v-if="selected.localOnly && !selected.bodyDeleted" class="vs-detail-block">
        <p>负责人 · {{ selected.owner }} <span v-if="selected.dueDay">　截止 · {{ selected.dueDay }}</span></p>
        <p v-if="selected.lastProgress && selected.lastProgress!==selected.instruction" class="vs-preserve-text">最近进展 · {{ selected.lastProgress }}</p>
      </div>
      <div v-if="!selected.review || selected.bodyDeleted || !selected.review.candidate" class="vs-detail-block"><p v-if="selected.bodyDeleted" class="vs-inline-notice">正文和关联内容已删除，保留状态和去重记录。</p><template v-else><p class="vs-preserve-text">{{ selected.instruction }}</p><div v-if="!selected.localOnly || selected.completionCriteria!=='本人确认完成'" class="vs-field"><strong class="vs-label">完成条件</strong><p class="vs-preserve-text">{{ selected.completionCriteria || '待补充' }}</p></div></template><p v-if="selected.reason && !selected.localOnly" class="vs-inline-notice">{{ selected.reason }}</p><p v-if="selected.dueAtMs" class="vs-field-help">下次跟进 {{ dateLabel(selected.dueAtMs) }}</p><div v-if="selected.status === 'unknown'" class="vs-inline-notice">请先核对结果。系统不会重复发消息或创建会议。</div><div v-if="!selected.localOnly" class="vs-usage-line"><span>模型 {{ selected.usage.modelCalls }} 回合</span><span>工具 {{ selected.usage.toolCalls }} 次</span><span v-for="label in tokenUsageLabels(selected.usage)" :key="label">{{ label }}</span><span>外部动作 {{ selected.usage.writes }} 次</span></div></div>
      <div v-if="selected.review && !selected.bodyDeleted" class="vs-detail-block">
        <template v-if="selected.review.incoming">
          <h3 class="vs-settings-title">对方消息</h3><p class="vs-preserve-text">{{ selected.review.incoming }}</p>
        </template>
        <h3 class="vs-settings-title vs-gap-top">模型草稿</h3><p class="vs-preserve-text">{{ selected.review.draft }}</p>
        <h3 class="vs-settings-title vs-gap-top">{{ selected.review.candidate ? '飞书消息 · 待核对' : '实际回复' }}</h3><p class="vs-preserve-text">{{ selected.review.actual }}</p>
        <template v-if="selected.review.candidate && !isTerminal(selected.status)">
          <p class="vs-field-help">核对后，模型会对照两版回复，提炼本会话的表达习惯和经验。接管期间暂停复盘。</p>
          <div class="vs-form-actions">
            <button class="vs-button vs-primary" type="button" :disabled="client.busy || !client.canRunAgent" @click="confirmReview">确认是我的回复并复盘</button>
            <button class="vs-button" type="button" :disabled="client.busy" @click="control('cancel')">跳过复盘</button>
          </div>
        </template>
        <template v-else-if="selected.status === 'paused' && client.snapshot?.chats.some(c => c.chatId === selected?.chatId && c.takenOver)">
          <p class="vs-field-help">继续后，恢复本会话的代理活动并复盘。旧草稿不会发送。</p>
          <button class="vs-button" type="button" :disabled="client.busy || !client.canRunAgent" @click="client.call('agent.takeover', {chatId:selected.chatId,takenOver:false})">继续此会话</button>
        </template>
      </div>
      <div v-if="approvals.length" class="vs-detail-block"><ApprovalCard v-for="approval in approvals" :key="approval.approvalId" :approval="approval" /></div>
      <div v-if="!selected.localOnly && (!selected.review || selected.steps.length)" class="vs-detail-block"><h3 class="vs-settings-title">执行步骤</h3><div v-if="selected.steps.length" class="vs-timeline"><article v-for="(step, index) in selected.steps" :key="step.stepId" class="vs-timeline-step" :class="{ waiting: ['waiting_owner', 'unknown'].includes(step.status), future: ['queued', 'paused'].includes(step.status) }"><span class="vs-step-mark"><Icon v-if="['completed', 'verified', 'complete'].includes(step.status)" name="check" /><template v-else>{{ index + 1 }}</template></span><div><strong>{{ stepTitle(step) }}</strong><p>{{ stepLabels[step.status] || '已记录步骤' }} · {{ dateLabel(step.completedAtMs ?? step.startedAtMs) }}</p><ResultView :value="step.result" /></div></article></div><p v-else class="vs-field-help">尚未执行。</p></div>
      <div v-if="selected.result" class="vs-detail-block"><h3 class="vs-settings-title">{{ selected.status === 'completed' ? '结果与依据' : '此前保存的说明' }}</h3><p v-if="selected.status !== 'completed'" class="vs-field-help">最新进展见上方执行步骤。</p><ResultView :value="selected.result" /></div>
      <div class="vs-detail-block"><details class="vs-field-help"><summary>查看来源</summary><p>创建于 {{ dateLabel(selected.createdAtMs) }} · 最后更新 {{ dateLabel(selected.updatedAtMs) }}</p><p v-if="selected.source.messageIds.length" class="vs-break-anywhere">原会话消息：{{ selected.source.messageIds.join('、') }}</p><p v-else>{{ selected.review ? '已核验的修改稿' : '本人创建。' }}</p></details></div>
      <div v-if="!selected.review?.candidate" class="vs-detail-footer"><button class="vs-button" v-if="!selected.review" type="button" :disabled="client.busy || isTerminal(selected.status) || selected.bodyDeleted" @click="edit">修改</button><div class="vs-inline-actions"><button v-if="!isTerminal(selected.status) && selected.status !== 'paused'" class="vs-button" type="button" :disabled="client.isPending('tasks.control')" @click="control('pause')"><Icon name="pause" />暂停</button><button v-if="selected.localOnly ? selected.status==='paused' : ['paused', 'failed', 'waiting_information', 'waiting_owner', 'unknown'].includes(selected.status)" class="vs-button" type="button" :disabled="client.isPending('tasks.control') || (!selected.localOnly && !client.canResumeTask(selected.taskId)) || (selected.bodyDeleted && selected.status !== 'unknown')" @click="control('resume')"><Icon :name="selected.status === 'unknown' ? 'refresh' : 'play'" />{{ selected.status === 'unknown' ? '核对已有结果' : selected.status === 'waiting_owner' ? '重新核验' : '恢复任务' }}</button><button v-if="!isTerminal(selected.status)" class="vs-button vs-ghost" type="button" :disabled="client.busy" @click="confirmAction = 'cancel'">取消任务</button><button v-if="!isTerminal(selected.status) && selected.status !== 'unknown'" class="vs-button" type="button" :disabled="client.busy" @click="confirmAction = 'complete'">标记完成</button></div></div>
    </section>
    <section v-else class="vs-panel"><EmptyState icon="tasks" :title="visibleTasks.length ? '选择任务查看进展' : client.selectedChats.length ? '暂无任务进展' : '暂无可用会话'" /></section>
  </div>
  <TaskComposer :open="composerOpen" :task="editing ? selected : null" @update:open="composerOpen = $event" @created="activeId = $event ?? activeId" />
  <Modal :open="confirmAction !== null" :title="confirmAction === 'complete' ? '确认任务已完成' : '取消这项任务'" :description="confirmAction === 'complete' ? '请核对完成条件。确认后将记录为本人验收。' : '停止后续操作。已发出的消息、日程和通知可能无法撤回。'" @update:open="value => { if (!value) confirmAction = null }"><p>{{ selected?.title }}</p><div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !confirmAction" @click="confirmAction && control(confirmAction)">{{ confirmAction === 'complete' ? '确认完成' : '确认取消任务' }}</button><button class="vs-button" type="button" @click="confirmAction = null">返回</button></div></Modal>
</template>
