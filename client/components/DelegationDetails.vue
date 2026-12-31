<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { AgentTask, Delegation, DelegationCandidate } from '../../shared/agent';
import type { DelegationRequest } from '../../shared/ipc';
import { useClientStore } from '../stores/client';
import { assistanceOptions, completedFeedback, confirmationIssue, delegationArchived, delegationChats, delegationLabels, delegationReason, delegationTab, feedbackIssue,
  planIssue, recheckIssue, reminderSummary } from '../delegation';
import { dayName, localDay, taskTitle, timeName } from '../tasks';
import { replyDirections, threadName } from '../conversations';
import { contactLabels } from '../communication';
import { withinTextLimit } from '../agent';
import ChoiceMenu from './ChoiceMenu.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import CommunicationShortcut from './CommunicationShortcut.vue';
import DelegationHistory from './DelegationHistory.vue';
import Icon from './Icon.vue';
import Modal from './Modal.vue';

const props=defineProps<{task:AgentTask;delegation:Delegation;locked:boolean;planning:boolean;today:string}>();
const emit=defineEmits<{back:[];edit:[];delete:[];apply:[request:DelegationRequest];action:[name:'remove'|'complete'|'archive']}>();
const client=useClientStore();
const stage=computed(()=>props.delegation.stage);
const first=computed(()=>['first','observe','clarify'].includes(stage.value));
const canEdit=computed(()=>!props.delegation.confirmed && (first.value || stage.value==='paused' || stage.value==='failed'));
const review=computed(()=>['first','observe','follow','expand'].includes(stage.value));
const canRefresh=computed(()=>props.delegation.confirmed && !props.task.bodyDeleted && ['first','follow','expand'].includes(stage.value));
// Draft freshness is checked by tasks.get. Never apply a late result to a
// different version of the task or to a replacement draft.
const refreshVersion=ref<number>();
const needsRefresh=computed(()=>props.delegation.needsRefresh || refreshVersion.value!=null && refreshVersion.value===props.task.informationVersion);
const detailCheck=ref(0);
let submittedVersion:number|undefined;
const info=ref(false), changing=ref(false), recipient=ref(''), clarification=ref('');
const route=ref<DelegationCandidate>();
const draft=ref(props.delegation.draft ?? ''), answer=ref('');
const choices=computed(()=>replyDirections(props.task));
const contact=ref('');
const assistants=computed(()=>assistanceOptions(client.snapshot,props.task,client.now));
const invalidContact=computed(()=>!!contact.value && !assistants.value.some(c=>c.value===contact.value));
const chats=computed(()=>new Map(client.snapshot?.chats.map(c=>[c.chatId,c])));
const target=computed(()=>chats.value.get(props.task.chatId));
const origin=computed(()=>props.delegation.originChatId || props.task.chatId);
const room=(id:string)=>chats.value.get(id)?.name || '未识别会话';
const options=computed(()=>{
  const available=delegationChats(client.snapshot,client.now);
  const counts=new Map<string,number>();
  for (const c of available) counts.set(c.name,(counts.get(c.name)??0)+1);
  return available.map(c=>{
    const kind=(c.chatType==='group'?'群聊':'私聊')+(counts.get(c.name)!>1?' · '+c.chatId.slice(-6):'');
    return {value:c.chatId,label:c.name,kind,detail:[kind,contactLabels(c)].filter(Boolean).join(' · ')};
  });
});
const candidates=computed(()=>props.delegation.candidates?.filter(c=>options.value.some(o=>o.value===c.chatId)) ?? []);
const destination=computed(()=>options.value.find(o=>o.value===props.task.chatId));
const why=computed(()=>destination.value && delegationReason(props.task));
const reminders=computed(()=>reminderSummary(props.delegation));
const blocker=computed(()=>stage.value==='completed'?undefined:props.delegation.blocker);
const label=computed(()=>{
  if (delegationArchived(props.task)) return '已归档';
  if (stage.value==='waiting' && blocker.value) return '进展有变';
  if (stage.value==='clarify' && !candidates.value.length) return '待补充信息';
  return delegationLabels[stage.value];
});
const next=computed(()=>props.task.dueAtMs ? dayName(localDay(props.task.dueAtMs),props.today)+' '+timeName(props.task.dueAtMs) : '');
const canRun=computed(()=>client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const base=computed(()=>({taskId:props.task.taskId,version:props.task.informationVersion!}));
const stale=ref(false);
const busy=computed(()=>props.locked || props.task.informationVersion==null
  || client.busyFor('chat',props.task) || !!props.task.bodyDeleted && stage.value!=='unknown');
const locked=computed(()=>busy.value || stale.value);
const issue=computed(()=>confirmationIssue(client.snapshot,props.task,draft.value,client.now,needsRefresh.value));
const checkIssue=computed(()=>recheckIssue(client.snapshot,props.task,client.now));
const instruction=computed(()=>[props.task.instruction,clarification.value.trim()].filter(Boolean).join('\n'));
const changingIssue=computed(()=>!withinTextLimit(instruction.value,4000)?'委托和补充内容合计最多 4000 字节。'
  :planIssue(client.snapshot,{chatId:recipient.value || undefined},client.now));
const canReplan=computed(()=>canEdit.value && !locked.value && !changingIssue.value
  && (!!recipient.value || stage.value==='clarify' && !!clarification.value.trim()));
const noteIssue=computed(()=>!canRun.value?'请先检查飞书和模型连接，并恢复青雀。'
  : invalidContact.value?'指定的协助对象已不可用，请更换或取消指定。'
  : !withinTextLimit(answer.value.trim(),4000)?'补充内容最多 4000 字节。':'');
const summary=computed(()=>stage.value==='paused' || stage.value==='failed' ? props.task.reason
  : props.delegation.summary || props.task.lastProgress || props.task.reason);
const delivery=computed(()=>props.delegation.kind==='notify'
  ? '核对发送结果后即完成通知。青雀会整理后续相关反馈，不主动催促。'
  : client.replies.delivery==='auto'?'已确认范围内的常规追问可按全局设置自动发送。':'后续消息按全局设置逐条确认。');
const feedback=computed(()=>completedFeedback(props.task));
const feedbackBlock=computed(()=>feedback.value && feedbackIssue(client.snapshot,props.task,client.now));
const feedbackLocked=computed(()=>locked.value || props.planning || !!feedbackBlock.value || feedback.value?.pending);
const continuing=ref(false), followNote=ref('');
const followIssue=computed(()=>withinTextLimit(followNote.value.trim(),4000)?'':'跟进要求最多 4000 字节，请精简。');
watch([()=>props.task.informationVersion,feedbackBlock,()=>target.value?.permissionRevision,()=>props.task.threadId],()=>{
  continuing.value=false;
});
watch(continuing,open=>{if (!open) followNote.value='';});
function continuePlan() {
  const note=followNote.value.trim();
  if (!continuing.value || !feedback.value || feedbackLocked.value || !note || followIssue.value) return;
  emit('apply',{...base.value,action:'continue',note});
}

// A rejected confirmation can expose a changed source without updating the
// list row. Re-read only the detail for that review. Never replay a send.
watch(busy,active=>{
  if (active || submittedVersion==null) return;
  if (client.error && props.task.informationVersion===submittedVersion && review.value) detailCheck.value++;
  submittedVersion=undefined;
});
// Leave edits visible on the disabled old review until its replacement arrives.
watch(needsRefresh,value=>{if (value) stale.value=false;});
// Never carry edited text across a changed recipient, question or plan, even
// if a worker refresh arrives between typing and clicking the primary button.
watch([stage,()=>props.task.informationVersion,()=>props.task.chatId,()=>props.task.threadId,()=>props.delegation.draft,
  ()=>props.task.question,()=>target.value?.permissionRevision],(_,[prior])=>{
  stale.value=!needsRefresh.value && (review.value || stage.value==='decision') && ['first','observe','follow','expand','decision'].includes(prior);
  info.value=changing.value=false;
  route.value=undefined;
  recipient.value=answer.value=clarification.value=contact.value='';
  draft.value=props.delegation.draft ?? '';
});
function replan() {
  if (!canReplan.value) return;
  const messageId=route.value?.threadId && route.value.chatId===recipient.value ? route.value.messageId : undefined;
  emit('apply',{...base.value,action:'plan',instruction:instruction.value,
    ...(recipient.value?{chatId:recipient.value}:{}),...(messageId?{messageId}:{})});
}
function approve() {
  if (locked.value || changing.value || issue.value || !review.value) return;
  submittedVersion=props.task.informationVersion;
  emit('apply',{...base.value,action:'confirm',...(stage.value==='observe'?{}:{text:draft.value})});
}
function decide() {
  if (stage.value!=='decision' || locked.value || !answer.value.trim() || noteIssue.value) return;
  emit('apply',{...base.value,action:'answer',note:answer.value.trim(),...(contact.value?{chatId:contact.value}:{})});
}
</script>

<template>
  <section class="right delegation" aria-label="委托详情">
    <button class="textbtn small-back" type="button" @click="emit('back')"><Icon name="back"/>任务列表</button>
    <div class="details">
      <div class="delegate-heading">
        <h2>{{taskTitle(task)}}</h2>
        <span class="pill" :class="{confirm:delegationTab(stage)==='confirm' || blocker,done:stage==='completed'}">
          {{label}}
        </span>
        <span class="grow"></span>
        <button v-if="canRefresh" type="button" class="textbtn" :disabled="busy || !canRun"
          title="重新核对最新进展和待审正文，不发送消息" @click="emit('apply',{...base,action:'refresh'})"><Icon name="refresh"/>重新核对</button>
        <button v-else-if="canEdit && review && needsRefresh && !changing" type="button" class="textbtn" :disabled="locked || !canRun || planning"
          title="按原委托和最新进展重新生成，仍需你确认" @click="emit('apply',{...base,action:'plan',instruction:task.instruction})">
          <Icon name="refresh"/>{{planning?'正在拟定计划…':'重新生成计划'}}
        </button>
        <button v-if="canEdit" type="button" class="textbtn" :disabled="locked" @click="emit('edit')">修改委托</button>
        <button v-else-if="!task.bodyDeleted" type="button" class="textbtn" @click="info=true">委托详情<Icon name="right"/></button>
      </div>
      <p v-if="task.bodyDeleted" class="delegate-hint">正文和关联内容已删除，保留状态和去重记录。</p>
      <template v-else-if="first || stage==='planning'">
        <h3>你的委托</h3>
        <p class="delegate-origin copy">{{task.instruction}}</p>
        <p v-if="stage==='planning'" class="delegate-hint" role="status">青雀正在查找相关会话和已有进展。生成计划不会发送消息。</p>
        <template v-else-if="changing || stage==='clarify'">
          <h3>{{task.question || (changing?'更换联系对象':'要联系谁？')}}</h3>
          <p v-if="summary && summary!==task.question && !changing" class="copy">{{summary}}</p>
          <textarea v-if="stage==='clarify'" v-model="clarification" class="vs-input" aria-label="补充委托信息" :disabled="locked" rows="2" maxlength="4000"
            placeholder="补充时间、对象或其他要求，也可以直接选择联系对象"></textarea>
          <div v-if="candidates.length" class="delegate-candidates" role="group" aria-label="候选联系对象">
            <button v-for="item in candidates" :key="item.chatId+(item.threadId || '')" class="delegate-person" type="button"
              :aria-pressed="route?.chatId===item.chatId && route?.threadId===item.threadId" :disabled="locked" @click="recipient=item.chatId;route=item">
              <ConversationAvatar :seed="item.chatId" :group="chats.get(item.chatId)?.chatType==='group'" :size="34"/>
              <span class="grow"><b>{{room(item.chatId)}}</b>
                <small>{{options.find(o=>o.value===item.chatId)?.detail}}{{item.threadId?' · '+threadName(item.threadId):''}} · {{item.reason}}</small>
              </span>
              <Icon v-if="route?.chatId===item.chatId && route?.threadId===item.threadId" name="check"/>
            </button>
          </div>
          <ChoiceMenu v-model="recipient" label="选择联系对象" placeholder="从获准会话中选择" search="搜索会话" icon="messages" :options="options" :disabled="locked || !options.length" @update:model-value="route=undefined"/>
          <p class="delegate-hint" :role="changingIssue?'alert':undefined">{{changingIssue || '重新生成计划后，仍会请你核对首条消息。'}}</p>
        </template>
        <template v-else>
          <h3>{{stage==='observe'?'跟进会话':'发给'}}</h3>
          <div class="delegate-person">
            <ConversationAvatar :seed="task.chatId" :group="target?.chatType==='group'" :size="34"/>
            <div class="grow"><b>{{room(task.chatId)}}</b>
              <small>{{destination?.kind || '待核对授权'}}{{task.threadId?' · '+threadName(task.threadId):''}}{{why?' · '+why:''}}</small>
            </div>
            <button v-if="canEdit" type="button" class="textbtn" :disabled="locked" @click="changing=true">更换<Icon name="right"/></button>
          </div>
          <CommunicationShortcut v-if="target && destination" :chat="target" :disabled="locked"/>
          <h3>跟进安排</h3>
          <p class="copy">{{delegation.plan || summary}}</p>
          <p v-if="next" class="delegate-hint">下次跟进 · {{next}}</p>
          <p v-if="reminders" class="delegate-hint">{{reminders}}</p>
          <p class="copy">完成条件 · {{task.completionCriteria}}</p>
        </template>
      </template>
      <template v-else>
        <div v-if="delegation.originalDue || delegation.estimate || next" class="delegate-schedule">
          <div v-if="delegation.originalDue">原定日期<strong>{{delegation.originalDue}}</strong></div>
          <Icon v-if="delegation.originalDue" name="right"/>
          <div v-if="delegation.estimate || delegation.originalDue">最新预计<strong :class="{risk:blocker}">{{delegation.estimate || '待确认'}}</strong></div>
          <div v-if="next" class="upcoming"><Icon name="clock"/>下次跟进<strong>{{next}}</strong></div>
        </div>
        <p v-if="summary && !feedback" class="copy">{{summary}}</p>
        <p v-if="blocker && !summary?.includes(blocker)" class="copy">当前阻塞 · {{blocker}}</p>
        <p v-if="stage==='waiting' && task.reason && task.reason!==summary" class="delegate-hint">{{task.reason}}</p>
        <p v-if="!summary && stage==='waiting'" class="copy">正在跟进 {{room(origin)}}，有新进展时会更新记录。</p>
        <CommunicationShortcut v-if="stage==='waiting' && target && destination && target.chatId===origin" :chat="target" :disabled="locked"/>
        <p v-if="stage==='sending'" class="delegate-hint" role="status">正在等待发送结果，请勿重复操作。</p>
        <p v-if="stage==='paused' && delegation.draft" class="delegate-hint">草稿尚未发送。恢复后请重新核对。</p>
        <p v-if="stage==='manual' && task.question!==summary" class="copy">{{task.question}}</p>
      </template>
      <template v-if="stage==='unknown'">
        <p class="copy">原会话 · {{room(task.chatId)}}{{task.threadId?' · '+threadName(task.threadId):''}}</p>
        <p class="delegate-hint">{{checkIssue || '发送结果待核对。只核对原操作，不会再次发送。'}}</p>
      </template>
      <DelegationHistory :key="detailCheck" :task="task" :today="today" :locked="locked" :feedback-block="feedbackBlock"
        @read="emit('apply',{...base,action:'readFeedback'})" @needs-refresh="refreshVersion=$event"/>
    </div>
    <div v-if="stale" class="foot">
      <p role="alert" class="delegate-hint">委托已变化，旧稿已失效。请重新核对。</p>
      <button class="btn" type="button" @click="stale=false">查看最新内容</button>
    </div>
    <div v-else-if="changing || stage==='clarify'" class="foot">
      <button v-if="changing" type="button" class="textbtn sub" :disabled="planning" @click="changing=false;recipient='';route=undefined">返回</button>
      <button v-else type="button" class="textbtn sub" :disabled="locked" @click="emit('action','remove')">取消委托</button>
      <span class="grow"></span>
      <button type="button" class="btn primary" :disabled="!canReplan" @click="replan">{{planning?'正在拟定计划…':'重新生成计划'}}</button>
    </div>
    <div v-else-if="review && !task.bodyDeleted" class="delegate-review">
      <template v-if="stage==='observe'">
        <h3>先观察进展</h3>
        <p class="copy">现在不发送消息。首次联系对方时，仍会请你确认正文。</p>
      </template>
      <template v-else>
        <div v-if="stage!=='first'" class="delegate-person">
          <ConversationAvatar :seed="task.chatId" :group="target?.chatType==='group'" :size="34"/>
          <div class="grow">
            <b>{{room(task.chatId)}}</b>
            <span v-if="stage==='expand'" class="pill confirm">新增联系对象</span>
            <small>{{destination?.kind || '待核对授权'}}{{task.threadId?' · '+threadName(task.threadId):''}}<template v-if="stage==='expand'"> · 原委托在{{room(origin)}}</template></small>
            <p v-if="stage==='expand' && why" class="delegate-reason">{{why}}</p>
          </div>
        </div>
        <label v-else for="delegation-message" class="delegate-label">首条消息</label>
        <CommunicationShortcut v-if="stage!=='first' && target && destination" :chat="target" :disabled="locked"/>
        <textarea id="delegation-message" v-model="draft" class="vs-input" :aria-label="stage==='first'?'首条消息':'消息正文'"
          :disabled="locked || needsRefresh" rows="2" maxlength="4000"></textarea>
      </template>
      <p class="delegate-hint" :role="issue?'alert':undefined"><Icon name="lock"/>{{issue || delivery}}</p>
      <div class="delegate-actions">
        <button type="button" class="textbtn" :disabled="locked" @click="emit('apply',{...base,action:'decline'})">
          {{stage==='expand'?'暂不联系':stage==='observe'?'暂不启动':'暂不发送'}}
        </button>
        <span class="grow"></span>
        <button type="button" class="btn primary" :disabled="locked || !!issue" @click="approve">
          <Icon :name="stage==='observe'?'eye':'send'"/>{{stage==='observe'?'确认并跟进':'确认并发送'}}
        </button>
      </div>
    </div>
    <div v-else-if="stage==='decision'" class="delegate-review">
      <h3>{{task.question || '需要你决定下一步'}}</h3>
      <div class="task-answer">
        <div v-if="choices.length" role="group" aria-label="建议方向">
          <button v-for="choice in choices" :key="choice" class="btn" type="button" :disabled="locked" :aria-pressed="answer===choice" @click="answer=choice">{{choice}}</button>
        </div>
        <textarea v-model="answer" class="vs-input" aria-label="你的决定" :disabled="locked" rows="2" maxlength="4000" placeholder="写下你的决定或补充信息"></textarea>
        <div v-if="delegation.canSelectContact || contact" class="delegate-contact">
          <ChoiceMenu v-model="contact" label="指定协助对象" placeholder="指定协助对象（可选）" search="搜索会话" icon="messages"
            :options="assistants" :disabled="locked || !assistants.length" :display-label="invalidContact?'协助对象已不可用':!assistants.length?'暂无可选协助对象':undefined"/>
          <button v-if="contact" type="button" class="textbtn sub" aria-label="取消指定协助对象" :disabled="locked" @click="contact=''">取消指定</button>
        </div>
      </div>
      <p class="delegate-hint" :role="noteIssue?'alert':undefined">{{noteIssue || (contact?'指定对象只用于拟稿，发送前仍需你确认。':'答复只提供给青雀。如需代发，仍会请你确认正文。')}}</p>
      <div class="delegate-actions">
        <button type="button" class="textbtn sub" :disabled="locked" @click="emit('apply',{...base,action:'pause'})">暂停跟进</button>
        <span class="grow"></span>
        <button v-if="delegation.confirmed" type="button" class="btn" :disabled="locked" @click="emit('action','complete')"><Icon name="check"/>标记完成</button>
        <button type="button" class="btn primary" :disabled="locked || !!noteIssue || !answer.trim()" @click="decide">提交并继续跟进</button>
      </div>
    </div>
    <div v-else-if="stage==='completed' && task.status==='completed'" class="foot">
      <button type="button" class="textbtn delete-task" :disabled="props.locked" @click="emit('delete')"><Icon name="trash"/>删除任务</button>
      <template v-if="feedback">
        <span class="grow"></span>
        <button type="button" class="textbtn" :disabled="feedbackLocked" title="核对原会话中已采集的相关消息，不会发信"
          @click="emit('apply',{...base,action:'reviewFeedback'})">{{feedback.pending?'正在补查…':feedback.more?'继续补查':'补查历史反馈'}}</button>
        <button type="button" class="btn primary" :disabled="feedbackLocked" @click="continuing=true">继续跟进</button>
      </template>
    </div>
    <div v-else-if="stage!=='completed' && stage!=='sending'" class="foot">
      <button v-if="stage!=='unknown'" type="button" class="textbtn sub" :disabled="locked" @click="emit('action','remove')">取消委托</button>
      <span class="grow"></span>
      <button v-if="stage==='unknown' && delegation.canRecheck===false" type="button" class="btn" :disabled="locked" @click="emit('action','archive')">已自行核实，归档</button>
      <button v-if="stage==='unknown'" type="button" class="btn primary" :disabled="locked || !!checkIssue" @click="emit('apply',{...base,action:'recheck'})"><Icon name="refresh"/>核对已有结果</button>
      <button v-if="stage==='waiting'" type="button" class="btn" :disabled="locked" @click="emit('apply',{...base,action:'pause'})"><Icon name="pause"/>暂停跟进</button>
      <button v-if="stage==='paused' || stage==='failed'" type="button" class="btn primary" :disabled="locked || !canRun" @click="emit('apply',{...base,action:'resume'})"><Icon name="play"/>恢复跟进</button>
      <button v-if="stage==='manual'" type="button" class="btn" :disabled="locked" @click="emit('apply',{...base,action:'personal'})">转为本机待办</button>
      <button v-if="delegation.confirmed && (stage==='waiting' || stage==='manual')" type="button" class="btn primary" :disabled="locked" @click="emit('action','complete')"><Icon name="check"/>标记完成</button>
    </div>
    <Modal v-if="feedback" v-model:open="continuing" title="继续跟进" :description="taskTitle(task)">
      <label class="vs-field continue-field">跟进要求<textarea v-model="followNote" class="vs-input" :disabled="feedbackLocked" maxlength="4000" rows="3"
        placeholder="希望青雀接下来确认什么？"></textarea></label>
      <p class="vs-field-help">青雀会结合原委托另拟计划，保留原记录。首条消息仍需你确认。</p>
      <p v-if="followIssue || client.error" role="alert">{{followIssue || client.error}}</p>
      <div class="vs-form-actions">
        <button type="button" class="vs-button" :disabled="planning" @click="continuing=false">返回</button>
        <button type="button" class="vs-button vs-primary" :disabled="feedbackLocked || !!followIssue || !followNote.trim()"
          @click="continuePlan">{{planning?'正在拟定计划…':'生成计划'}}</button>
      </div>
    </Modal>
    <Modal :open="info" title="委托详情" :description="taskTitle(task)" @update:open="info=$event">
      <p class="vt-confirm">{{task.instruction}}</p>
      <p v-if="origin">原会话 · {{room(origin)}}</p>
      <p v-for="c in delegation.contacts" :key="c.chatId+(c.threadId || '')">已确认联系 · {{room(c.chatId)}}{{c.threadId?' · '+threadName(c.threadId):''}}</p>
      <p v-if="delegation.plan">跟进安排 · {{delegation.plan}}</p>
      <p v-if="reminders" class="vs-field-help">{{reminders}}</p>
      <p>完成条件 · {{task.completionCriteria}}</p>
      <p v-if="feedback && summary">完成记录 · {{summary}}</p>
      <p class="vs-field-help">{{delivery}}</p>
    </Modal>
  </section>
</template>
