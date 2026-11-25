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
const { items: tasks, offset, total, loaded, loading, limit, load } = useLocalPage<AgentTask>('tasks.list', 'tasks', 'taskCount');
const visibleTasks = computed(() => tasks.value.filter(task => filter.value === '全部' || (filter.value === '进行中' && !isTerminal(task.status) && !needsAttention(task.status)) || (filter.value === '待确认' && needsAttention(task.status)) || (filter.value === '已完成' && task.status === 'completed')));
const selected = computed(() => client.snapshot?.agent.tasks.find(task => task.taskId === activeId.value) ?? tasks.value.find(task => task.taskId === activeId.value) ?? (detailTask.value?.taskId === activeId.value ? detailTask.value : null));
const approvals = computed(() => client.pendingApprovals.filter(approval => approval.taskId === selected.value?.taskId));
watch(() => route.query.task, value => { if (typeof value === 'string') activeId.value = value; }, { immediate: true });
watch([() => activeId.value, () => client.snapshot?.revision], () => { void loadDetail(); });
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
async function control(action: 'pause' | 'resume' | 'cancel' | 'complete') {
  if (!selected.value) return;
  const result = await client.call('tasks.control', { taskId: selected.value.taskId, action });
  if (result) { confirmAction.value = null; client.notify(({ pause: '任务已暂停。已派发的动作会保留真实结果。', resume: '任务恢复请求已保存，将重新核验当前策略和预算。', cancel: '任务已取消。已发送消息或已创建日程不会因此撤回。', complete: '已记录你的完成确认。' })[action]); await client.refresh(); }
}
function stepTitle(step: AgentTask['steps'][number]) { return toolLabels[step.name] ?? (['model', 'model_call', 'model.complete', 'model_inference'].includes(step.name) ? '模型推理' : '任务步骤'); }
</script>
<template>
  <div class="vs-page-heading"><div><h1>任务</h1><p>从一句话开始，持续推进到有结果。</p></div><button class="vs-button vs-primary" :disabled="!client.selectedChats.length || !client.snapshot" type="button" @click="create"><Icon name="plus" />新任务</button></div>
  <p v-if="total > limit" class="vs-field-help">筛选作用于当前页；可逐页查看全部本机任务。</p>
  <div class="vs-tabs" aria-label="当前页任务筛选"><button v-for="tab in ['全部', '进行中', '待确认', '已完成']" :key="tab" class="vs-tab" :class="{ 'is-active': filter === tab }" type="button" :aria-pressed="filter === tab" @click="filter = tab">{{ tab }}</button></div>
  <div class="vs-split">
    <section class="vs-panel"><button v-for="task in visibleTasks" :key="task.taskId" class="vs-task-choice" :class="{ 'is-selected': activeId === task.taskId }" type="button" :aria-pressed="activeId === task.taskId" @click="activeId = task.taskId"><span class="vs-chip" :class="chipClass(task.status)">{{ taskActivity(task) }}</span><strong>{{ task.title || (task.bodyDeleted ? '正文已删除的任务' : '待整理任务') }}</strong><small>{{ chatName(task.chatId) }} · {{ dateLabel(task.updatedAtMs) }}</small></button><EmptyState v-if="loaded && !visibleTasks.length" icon="tasks" :title="tasks.length ? '这个分类暂时没有任务' : '还没有任务'" detail="你可以下达任务，也可以在会话策略启用后，由获准的新消息进入任务队列。" compact /><p v-if="!loaded" class="vs-field-help vs-detail-block">{{ loading ? '正在读取本机任务…' : !client.nativeAvailable ? '连接原生服务后可查看本机任务。' : !client.snapshot?.connection.accountAlias ? '连接本人账号后可查看该账号的本机任务。' : '本机任务尚未读取，请重新读取状态。' }}</p><div v-if="total > limit" class="vs-detail-footer"><button class="vs-button vs-button-small" type="button" :disabled="!offset || loading" @click="load(Math.max(0, offset - limit))">上一页</button><span class="vs-field-help">{{ offset + 1 }}–{{ Math.min(offset + limit, total) }} / {{ total }}</span><button class="vs-button vs-button-small" type="button" :disabled="offset + limit >= total || loading" @click="load(offset + limit)">下一页</button></div></section>
    <section v-if="selected" class="vs-panel">
      <div class="vs-task-heading"><span class="vs-chip" :class="chipClass(selected.status)">{{ taskActivity(selected) }}</span><h2>{{ selected.title || '正文已删除的任务' }}</h2><div class="vs-meta"><Icon name="messages" /><span>{{ chatName(selected.chatId) }}</span><span>·</span><span>{{ selected.source.type === 'owner_gui' ? ('ownerApprovalId' in selected.source && typeof selected.source.ownerApprovalId === 'string' && selected.source.ownerApprovalId.trim().length > 0 ? '本人确认的会话事项' : '你在客户端下达') : '来源于获准会话' }}</span></div></div>
      <div class="vs-detail-block"><p v-if="selected.bodyDeleted" class="vs-inline-notice">任务正文和关联内容已删除，必要状态与防重放记录保留。</p><template v-else><p class="vs-preserve-text">{{ selected.instruction }}</p><div class="vs-field"><strong class="vs-label">完成条件</strong><p class="vs-preserve-text">{{ selected.completionCriteria || '等待明确完成条件' }}</p></div></template><p v-if="selected.reason" class="vs-inline-notice">{{ selected.reason }}</p><p class="vs-field-help">下次跟进 {{ dateLabel(selected.dueAtMs) }} · 时间到达只进行检查，不表示业务已完成。</p><div v-if="selected.status === 'unknown'" class="vs-inline-notice">已有外部动作结果待核对。此时不会重新发送或再建会议；恢复不等于重试写入。</div><div class="vs-usage-line"><span>模型 {{ selected.usage.modelCalls }} 回合</span><span>工具 {{ selected.usage.toolCalls }} 次</span><span v-for="label in tokenUsageLabels(selected.usage)" :key="label">{{ label }}</span><span>外部动作 {{ selected.usage.writes }} 次</span></div></div>
      <div v-if="approvals.length" class="vs-detail-block"><ApprovalCard v-for="approval in approvals" :key="approval.approvalId" :approval="approval" /></div>
      <div class="vs-detail-block"><h3 class="vs-settings-title">推进步骤</h3><div v-if="selected.steps.length" class="vs-timeline"><article v-for="(step, index) in selected.steps" :key="step.stepId" class="vs-timeline-step" :class="{ waiting: ['waiting_owner', 'unknown'].includes(step.status), future: ['queued', 'paused'].includes(step.status) }"><span class="vs-step-mark"><Icon v-if="['completed', 'verified', 'complete'].includes(step.status)" name="check" /><template v-else>{{ index + 1 }}</template></span><div><strong>{{ stepTitle(step) }}</strong><p>{{ stepLabels[step.status] || '已记录步骤' }} · {{ dateLabel(step.completedAtMs ?? step.startedAtMs) }}</p><ResultView :value="step.result" /></div></article></div><p v-else class="vs-field-help">尚未开始执行。当前授权、暂停状态与预算会在推进前核验。</p></div>
      <div v-if="selected.result" class="vs-detail-block"><h3 class="vs-settings-title">{{ selected.status === 'completed' ? '结果与依据' : '此前保存的说明' }}</h3><p v-if="selected.status !== 'completed'" class="vs-field-help">最新进展以上方状态与核验步骤为准。</p><ResultView :value="selected.result" /></div>
      <div class="vs-detail-block"><details class="vs-field-help"><summary>查看来源关联</summary><p>创建于 {{ dateLabel(selected.createdAtMs) }} · 最后更新 {{ dateLabel(selected.updatedAtMs) }}</p><p v-if="selected.source.messageIds.length" class="vs-break-anywhere">原会话消息：{{ selected.source.messageIds.join('、') }}</p><p v-else>来源为你在客户端下达的指令。</p></details></div>
      <div class="vs-detail-footer"><button class="vs-button" type="button" :disabled="client.busy || isTerminal(selected.status) || selected.bodyDeleted" @click="edit">修改</button><div class="vs-inline-actions"><button v-if="!isTerminal(selected.status) && selected.status !== 'paused'" class="vs-button" type="button" :disabled="client.isPending('tasks.control')" @click="control('pause')"><Icon name="pause" />暂停</button><button v-if="['paused', 'failed', 'waiting_information', 'waiting_owner', 'unknown'].includes(selected.status)" class="vs-button" type="button" :disabled="client.isPending('tasks.control') || !client.canResumeTask(selected.taskId) || (selected.bodyDeleted && selected.status !== 'unknown')" @click="control('resume')"><Icon :name="selected.status === 'unknown' ? 'refresh' : 'play'" />{{ selected.status === 'unknown' ? '核对已有结果' : selected.status === 'waiting_owner' ? '重新核验' : '恢复推进' }}</button><button v-if="!isTerminal(selected.status)" class="vs-button vs-ghost" type="button" :disabled="client.busy" @click="confirmAction = 'cancel'">取消任务</button><button v-if="!isTerminal(selected.status) && selected.status !== 'unknown'" class="vs-button" type="button" :disabled="client.busy" @click="confirmAction = 'complete'">我确认已完成</button></div></div>
    </section>
    <section v-else class="vs-panel"><EmptyState icon="tasks" title="选择一项任务查看进展" detail="计划、步骤、来源、待处理原因和结果都记录在同一任务中。暂停与取消不会抹去已派发动作的状态。" /></section>
  </div>
  <TaskComposer :open="composerOpen" :task="editing ? selected : null" @update:open="composerOpen = $event" @created="activeId = $event ?? activeId" />
  <Modal :open="confirmAction !== null" :title="confirmAction === 'complete' ? '确认任务已完成' : '取消这项任务'" :description="confirmAction === 'complete' ? '仅在你已确认交付符合完成条件时使用。系统会保存本人确认，时间到达或模型文字不作为完成证明。' : '停止后续推进和待发送动作。已经被外部服务接受的消息、日程与通知可能无法撤回。'" @update:open="value => { if (!value) confirmAction = null }"><p>{{ selected?.title }}</p><div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="client.busy || !confirmAction" @click="confirmAction && control(confirmAction)">{{ confirmAction === 'complete' ? '记录本人完成确认' : '确认取消任务' }}</button><button class="vs-button" type="button" @click="confirmAction = null">返回</button></div></Modal>
</template>
