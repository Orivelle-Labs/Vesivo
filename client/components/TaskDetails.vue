<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import type { AgentTask } from '../../shared/agent';
import { dateLabel, isTerminal, needsAttention, stepLabels, taskActivity, tokenUsageLabels, toolLabels } from '../agent';
import { matchingTopic, replyDirections, threadName } from '../conversations';
import { participationLabel, participationReview, taskDate, taskSourcePreview, taskSources, taskTitle, waitingForProgress } from '../tasks';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import ApprovalCard from './ApprovalCard.vue';
import Modal from './Modal.vue';
import ResultView from './ResultView.vue';
import TaskMessages from './TaskMessages.vue';

const props = defineProps<{selected:AgentTask; room:string; today:string; locked:boolean}>();
const emit = defineEmits<{back:[];edit:[];delegate:[];delete:[];action:[name:'pause'|'resume'|'remove'|'reopen'|'complete'|'accept'|'dismissProgress'] }>();
const client = useClientStore();
const chat = computed(()=>client.snapshot?.chats.find(c=>c.chatId===props.selected.chatId));
const question = computed(()=>props.selected.status==='waiting_owner' && !props.selected.bodyDeleted && !props.selected.localOnly
  ? props.selected.question?.trim() : undefined);
const approvals = computed(()=>client.pendingApprovals.filter(a=>a.taskId===props.selected.taskId
  && matchingTopic(a,props.selected,chat.value)
  && a.chatId===props.selected.chatId && props.selected.status==='waiting_owner' && !props.selected.bodyDeleted && !question.value
  && (a.informationVersion==null || props.selected.informationVersion==null || a.informationVersion===props.selected.informationVersion)));
const reply = computed(()=>approvals.value.length===1 && approvals.value[0].toolName==='messages_reply' ? approvals.value[0] : null);
const replyKey = computed(()=>[reply.value?.approvalId,reply.value?.digest,reply.value?.policyVersion].join('/'));
const card = ref<InstanceType<typeof ApprovalCard>>();
const sourceOpen = ref(false), source = shallowRef<AgentTask>();
const messages = computed(()=>source.value?.sourceMessages ?? []);
const topicName = computed(()=>props.selected.threadId
  ? threadName(props.selected.threadId,messages.value.find(m=>m.threadId===props.selected.threadId && m.threadTitle)?.threadTitle) : '');
const group = computed(()=>chat.value?.chatType==='group');
const rows = computed(()=>taskSources(source.value ?? props.selected,messages.value,props.room,group.value));
const preview = computed(()=>taskSourcePreview(props.selected,rows.value));
const locked = computed(()=>props.locked || (!!props.selected.participation && !props.selected.localVersion)
  || !!reply.value && client.busyFor('chat',reply.value));
const t = computed(()=>props.selected);
const done = computed(()=>t.value.status==='completed');
const paused = computed(()=>t.value.status==='paused');
const review = computed(()=>participationReview(t.value));
const tracking = computed(()=>waitingForProgress(t.value));
const attention = computed(()=>review.value || needsAttention(t.value.status));
const waiting = computed(()=>!approvals.value.length && ['waiting_information','waiting_owner'].includes(t.value.status));
const canResume = computed(()=>(!t.value.bodyDeleted || t.value.status==='unknown') && client.canResumeTask(t.value.taskId));
const fact = computed(()=>t.value.questionKind==='fact');
const questionLabel = computed(()=>fact.value ? '待你补充' : '待你决定');
const badge = computed(()=>done.value ? '已完成' : question.value ? questionLabel.value : reply.value ? '待你确认发送' : approvals.value.length ? '待你确认'
  : participationLabel(t.value) || (attention.value || paused.value ? taskActivity(t.value) : t.value.localOnly ? '我来跟进' : '青雀跟进'));
const statusIcon = computed(()=>done.value ? 'check' : attention.value ? 'decision' : paused.value ? 'pause' : tracking.value ? 'clock' : t.value.localOnly ? 'hand' : 'spark');
const pending = computed(()=>!isTerminal(t.value.status) && !t.value.bodyDeleted);
const canEdit = computed(()=>pending.value && !t.value.review && t.value.status!=='unknown');
const hasProgress = computed(()=>t.value.participation!=='progress' && !!t.value.lastProgress && t.value.lastProgress!==t.value.instruction
  && !preview.value.some(m=>m.text===t.value.lastProgress || m.tag==='最新进展'));
const note = ref(''), submitting = ref(false);
const choices = computed(()=>replyDirections(t.value));
const answerBlocked = computed(()=>!question.value || !note.value.trim() || t.value.informationVersion==null || locked.value
  || submitting.value || !canResume.value || !client.snapshot?.agent.enabled || client.snapshot.runtime.paused || client.snapshot.runtime.sleeping);
watch([()=>t.value.taskId,()=>t.value.informationVersion,question,()=>client.snapshot?.connection.sessionId],()=>{ note.value=''; });
async function answer() {
  if (answerBlocked.value || t.value.informationVersion==null) return;
  submitting.value=true;
  try {
    await client.call('tasks.inbox',{taskId:t.value.taskId,version:t.value.informationVersion,action:'answer',note:note.value.trim()});
  } finally { submitting.value=false; }
}
function stepTitle(step: AgentTask['steps'][number]) {
  return toolLabels[step.name] ?? (['model','model_call','model.complete','model_inference'].includes(step.name) ? '模型推理' : '任务步骤');
}
// The work list never fetches entire chat histories. Load only stored references
// for this task, and discard a late answer after a selection or login change.
watch(()=>[props.selected.taskId,props.selected.localVersion,props.selected.updatedAtMs,props.selected.bodyDeleted,
    client.snapshot?.connection.sessionId,client.snapshot?.connection.identityState].join('/'),
  async (_, __, cleanup)=>{
    source.value=undefined;
    sourceOpen.value=false;
    const task = props.selected;
    if (task.bodyDeleted || !task.source.messageIds.length) return;
    let current=true;
    cleanup(()=>{current=false;});
    const get = ()=>client.call('tasks.get',{taskId:task.taskId},{isCurrent:()=>current});
    const rev = client.snapshot?.revision;
    let data = await get();
    if (!data && current && rev!==client.snapshot?.revision) data = await get();
    const result = data as AgentTask|undefined;
    if (current && result?.taskId===task.taskId && result.chatId===task.chatId && !result.bodyDeleted) source.value=result;
  }, {immediate:true});
</script>

<template>
  <section class="right" aria-label="任务详情">
    <button class="textbtn small-back" type="button" @click="emit('back')"><Icon name="back"/>任务列表</button>
    <div class="details">
      <div class="hero">
        <span class="pill" :class="{done,confirm:attention}"><Icon :name="statusIcon"/>{{badge}}</span>
        <h2>{{taskTitle(selected)}}</h2>
        <div v-if="(review || tracking) && !selected.dueAtMs && !selected.dueDay" class="props">
          <Icon name="messages"/>{{review ? (selected.participation==='confirm'?'核对原话后，决定是否加入待办。':'如需自己跟进，可以加入待办。') : '关注与你这次发言有关的后续消息。'}}
        </div>
        <div v-else class="props"><Icon name="calendar"/>{{taskDate(selected,today)}}</div>
      </div>
      <div class="content">
        <p v-if="selected.bodyDeleted" class="vs-inline-notice">正文和关联内容已删除，保留状态和去重记录。</p>
        <ApprovalCard v-if="reply" :key="replyKey" ref="card" task-view :approval="reply" :topic-name="topicName" v-model:edit="client.replyEdits[replyKey]"/>
        <div v-else-if="approvals.length" class="other-approvals">
          <ApprovalCard v-for="a in approvals" :key="a.approvalId" :approval="a"/>
        </div>
        <template v-if="rows.length">
          <div class="quote-head">
            <h3>{{selected.localOnly ? '来源会话' : '任务来源'}}</h3>
            <button class="textbtn" type="button" :title="room" @click="sourceOpen=true"><Icon name="messages"/><span class="clip">{{room}}<template v-if="topicName"> · {{topicName}}</template></span><Icon name="external"/></button>
          </div>
          <TaskMessages :rows="preview" :today="today"/>
          <button v-if="rows.length>preview.length" type="button" class="textbtn" @click="sourceOpen=true">查看全部 {{rows.length}} 条来源</button>
        </template>
        <div v-if="selected.localOnly && !selected.bodyDeleted">
          <template v-if="hasProgress"><div class="quote-head note-head"><h3>最近进展</h3></div><p class="copy">{{selected.lastProgress}}</p></template>
          <template v-if="selected.completionCriteria && selected.completionCriteria!=='本人确认完成'">
            <div class="quote-head note-head"><h3>完成条件</h3></div><p class="copy">{{selected.completionCriteria}}</p>
          </template>
          <template v-if="selected.note || canEdit && !review && !tracking">
            <div class="quote-head note-head"><h3>备注</h3></div>
            <p v-if="selected.note" class="copy">{{selected.note}}</p>
            <button v-else class="textbtn sub" type="button" :disabled="locked" @click="emit('edit')"><Icon name="plus"/>添加备注</button>
          </template>
          <p v-else-if="!rows.length && !hasProgress" class="copy manual-created">手动创建于 {{dateLabel(selected.createdAtMs)}}</p>
        </div>
        <template v-if="!selected.localOnly">
          <p v-if="selected.status==='unknown'" class="vs-inline-notice">请先核对已有结果。系统不会重复发消息或创建会议。</p>
          <p v-if="reply && card && !card.enabled" class="vs-inline-notice">请先检查飞书和模型连接，并恢复自主代理后再确认发送。</p>
          <div v-if="!reply" class="quote-head note-head"><h3>{{question ? questionLabel : '执行进度'}}</h3>
            <button v-if="canEdit" type="button" class="textbtn" :disabled="locked" @click="emit('edit')"><Icon name="edit"/>编辑任务</button>
          </div>
          <p v-if="!reply" class="copy">{{ question || selected.reason || taskActivity(selected) }}</p>
          <form v-if="question" id="task-answer" class="task-answer" @submit.prevent="answer">
            <div v-if="choices.length" role="group" :aria-label="fact ? '实际情况' : '建议方向'">
              <button v-for="choice in choices" :key="choice" type="button" class="btn" :aria-pressed="note===choice"
                :disabled="locked || submitting" @click="note=choice">{{choice}}</button>
            </div>
            <textarea v-model="note" class="vs-input" :aria-label="fact ? '实际情况' : '你的决定'" :disabled="locked || submitting" maxlength="320"
              rows="2" required :placeholder="fact ? '填写实际情况' : '写下你的决定或补充信息'"></textarea>
          </form>
          <button v-else-if="waiting" class="textbtn" type="button" :disabled="locked || !canResume" @click="emit('action','resume')">
            <Icon name="play"/>{{selected.status==='waiting_owner' ? '重新核验' : '继续跟进'}}
          </button>
          <details class="progress" :open="!reply && !!selected.steps.length">
            <summary>执行步骤与完成条件</summary>
            <p v-if="!selected.bodyDeleted" class="copy">完成条件 · {{selected.completionCriteria || '待补充'}}</p>
            <div v-if="selected.steps.length" class="vs-timeline">
              <article v-for="(step,index) in selected.steps" :key="step.stepId" class="vs-timeline-step" :class="{waiting:['waiting_owner','unknown'].includes(step.status),future:['queued','paused'].includes(step.status)}">
                <span class="vs-step-mark"><Icon v-if="['completed','verified','complete'].includes(step.status)" name="check"/><template v-else>{{index+1}}</template></span>
                <div><strong>{{stepTitle(step)}}</strong><p>{{stepLabels[step.status] || '已记录步骤'}} · {{dateLabel(step.completedAtMs ?? step.startedAtMs)}}</p><ResultView :value="step.result"/></div>
              </article>
            </div>
            <p v-else class="vs-field-help">尚未执行。</p>
            <div class="vs-usage-line"><span>模型 {{selected.usage.modelCalls}} 回合</span><span>工具 {{selected.usage.toolCalls}} 次</span><span v-for="label in tokenUsageLabels(selected.usage)" :key="label">{{label}}</span><span>外部动作 {{selected.usage.writes}} 次</span></div>
          </details>
          <div v-if="selected.result" class="result">
            <h3>{{selected.status === 'completed' ? '结果与依据' : '此前保存的说明'}}</h3>
            <p v-if="selected.status !== 'completed'" class="vs-field-help">最新进展见上方执行步骤。</p>
            <ResultView :value="selected.result"/>
          </div>
        </template>
      </div>
    </div>
    <div v-if="reply" class="foot">
      <button type="button" class="textbtn sub" :disabled="locked || !card?.canDecide" @click="card?.decline()">不发送</button>
      <span class="grow"></span>
      <button type="button" class="btn primary" :disabled="locked || !card?.canDecide || !card?.canApprove" @click="card?.show()"><Icon name="send"/>确认发送</button>
    </div>
    <div v-else-if="done" class="foot">
      <button class="textbtn delete-task" type="button" :disabled="locked" @click="emit('delete')"><Icon name="trash"/>删除任务</button>
      <span class="grow"></span>
      <button v-if="selected.localVersion" class="btn" type="button" :disabled="locked" @click="emit('action','reopen')"><Icon name="refresh"/>重新打开</button>
    </div>
    <div v-else-if="review && selected.localOnly" class="foot participation">
      <button v-if="selected.participation==='progress'" type="button" class="textbtn sub" :disabled="locked"
        title="仅忽略这条进展，继续跟进原事项" @click="emit('action','dismissProgress')">忽略进展</button>
      <button v-else type="button" class="textbtn sub" :disabled="locked" title="忽略建议，保留群聊原文" @click="emit('action','remove')">忽略</button>
      <span class="grow"></span>
      <button v-if="canEdit" class="btn" type="button" :disabled="locked" title="编辑并加入待办" @click="emit('edit')">编辑</button>
      <button v-if="selected.participation==='progress'" class="btn" type="button" :disabled="locked" @click="emit('action','complete')">标记完成</button>
      <button class="btn primary" type="button" :disabled="locked" @click="emit('action','accept')"><Icon name="plus"/>加入待办</button>
    </div>
    <div v-else-if="!isTerminal(selected.status)" class="foot" :class="{participation:selected.participation}">
      <template v-if="selected.localOnly">
        <button type="button" class="textbtn sub" :disabled="locked" @click="emit('action','remove')"><Icon :name="selected.chatId?'decision':'trash'"/>{{selected.chatId ? '这不是任务' : '移出待办'}}</button>
        <span class="grow"></span>
        <button v-if="paused" class="btn" type="button" :disabled="locked" @click="emit('action','resume')"><Icon name="play"/>恢复跟进</button>
        <button v-if="canEdit" class="btn" type="button" :disabled="locked" @click="emit('edit')"><Icon name="edit"/>编辑</button>
        <button v-if="tracking" class="btn" type="button" :disabled="locked" @click="emit('action','pause')"><Icon name="pause"/>暂停跟进</button>
        <button v-else-if="canEdit && !(selected.participation && paused)" class="btn" :class="{primary:!selected.participation}" type="button" :disabled="locked" @click="emit('delegate')"><Icon name="spark"/>交给青雀</button>
      </template>
      <template v-else>
        <button v-if="selected.status!=='unknown'" type="button" class="textbtn sub" :disabled="locked" @click="emit('action','remove')">取消任务</button>
        <span class="grow"></span>
        <button v-if="!paused && selected.status!=='unknown' && selected.status!=='failed'" type="button" class="btn" :disabled="locked" @click="emit('action','pause')"><Icon name="pause"/>暂停跟进</button>
        <button v-if="!approvals.length && ['paused','failed','unknown'].includes(selected.status)" class="btn" type="button" :disabled="locked || !canResume" @click="emit('action','resume')"><Icon :name="selected.status==='unknown'?'refresh':'play'"/>{{selected.status==='unknown' ? '核对已有结果' : paused ? '恢复跟进' : '继续跟进'}}</button>
      </template>
      <button v-if="selected.status!=='unknown' && !approvals.length" class="btn" :class="{primary:!question}" type="button" :disabled="locked" @click="emit('action','complete')"><Icon name="check"/>标记完成</button>
      <button v-if="question" type="submit" form="task-answer" class="btn primary" :disabled="answerBlocked">提交并继续跟进</button>
    </div>
    <Modal :open="sourceOpen" :title="room" description="与这项任务关联的本机记录" wide @update:open="sourceOpen=$event">
      <div class="vt-source">
        <TaskMessages :rows="rows" :today="today"/>
        <p>{{ selected.localOnly ? (selected.businessKey.startsWith('local:') ? '来自本人回复' : '从会话添加') : selected.source.type === 'owner_gui' ? ('ownerApprovalId' in selected.source && typeof selected.source.ownerApprovalId === 'string' && selected.source.ownerApprovalId.trim().length > 0 ? '本人确认的会话事项' : '你在客户端下达') : '来源于获准会话' }}</p>
        <p>创建于 {{dateLabel(selected.createdAtMs)}} · 最后更新 {{dateLabel(selected.updatedAtMs)}}</p>
        <details v-if="selected.source.messageIds.length" class="vs-field-help"><summary>原会话消息标识</summary><p class="vs-break-anywhere">{{selected.source.messageIds.join('、')}}</p></details>
      </div>
    </Modal>
  </section>
</template>
