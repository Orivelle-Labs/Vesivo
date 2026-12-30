<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import { useClientStore } from '../stores/client';
import { useGrowingTextarea } from '../composables/useGrowingTextarea';
import { plainMessageText } from '../message-text';
import { sameLogin } from '../revision';
import { canRequestDraft, issueThread, ownerHandles, reactionFor, reactionLabel, replyDirections, sameReplyDraft, turnSize, type ConversationItem } from '../conversations';
import CloudSources from './CloudSources.vue';
import ApprovalCard from './ApprovalCard.vue';
import ModelReviewAction from './ModelReviewAction.vue';
import Icon from './Icon.vue';

const props = defineProps<{item: ConversationItem; recipient: string; inCard?:boolean; topicName?:string; overview?:boolean}>();
const client = useClientStore();
const busy = computed(() => client.reviewBusy(props.item));
const approval = computed(() => props.item.approval);
const held = computed(() => props.item.heldDraft);
const reaction = computed(() => reactionFor(props.item));
const emojiType = computed(() => String(reaction.value?.arguments.emojiType ?? ''));
const reactionSubmitted = ref(false);
const retainedText = computed(() => {
  const original = String(held.value?.arguments.text ?? '');
  const edit = client.replyEdits[props.item.key];
  return edit ? edit.body + (original.match(/\n\n（由 Vesivo 代回复）$/u)?.[0] ?? '') : original;
});
const task = computed(() => props.item.task);
const count = computed(() => turnSize(task.value));
const scope = computed(() => count.value>1 ? '这 '+count.value+' 条消息' : '这条消息');
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === props.item.chatId && !p.revoked));
const review = computed(() => props.item.review);
const human = computed(() => review.value?.kind==='human' ? task.value?.humanHandling : undefined);
const handling = computed(() => task.value?.ownerReview==='handling');
const question = computed(() => review.value?.kind === 'question');
const fact = computed(() => question.value && task.value?.questionKind === 'fact');
const reconsider = computed(() => question.value && !fact.value && task.value?.canReconsiderReply);
const silentChoice = computed(() => reconsider.value ? task.value?.noReplyOption?.trim() : undefined);
const choices = computed(() => question.value
  ? replyDirections(task.value).filter(choice => choice !== '其他' && choice !== '其它' && choice !== silentChoice.value) : []);
const hasChoices = computed(() => choices.value.length > 0 || !!silentChoice.value);
const choiceLabel = computed(() => fact.value ? '实际情况' : '建议方向');
const notePlaceholder = computed(() => {
  if (!question.value) return '写下希望回复的要点（选填）';
  return fact.value ? '填写实际情况' : '写下你的决定或补充信息';
});
const running = computed(() => client.canRunAgent && client.snapshot?.agent.enabled && !client.snapshot.runtime.paused && !client.snapshot.runtime.sleeping);
const reactionAccess = computed(() => {
  const scopes = client.snapshot?.connection.scopeGranted;
  return scopes?.includes('im:message.reactions:read')
    && (scopes.includes('im:message') || scopes.includes('im:message.reactions:write_only'));
});
const idle = computed(() => {
  if (running.value) {
    if (!reaction.value || reactionAccess.value) return;
    return { text:'缺少飞书表情回应权限', action:client.missingFeishuPermissions.reactions ? '补充授权' : '查看飞书账号' };
  }
  const state = client.snapshot;
  if (!state) return { text:'正在读取本机状态…' };
  if (state.runtime.paused) return { text:'全部活动已暂停' };
  if (state.runtime.sleeping) return { text:'设备休眠中，处理已暂停' };
  if (!state.agent.enabled) return { text:'自主代理已暂停' };
  if (!client.feishuReady) {
    const c = state.connection;
    if (c.identityState === 'restoring') return { text:'正在连接飞书…' };
    if (client.ownedFeishuProfile && c.assetState === 'verified' && c.configState === 'ready') {
      if (c.identityState === 'unverified' && ['complete','partial'].includes(c.oauthState))
        return { text:'飞书账号待核验', action:'重新连接飞书' };
      if (c.identityState === 'verified' && c.oauthState === 'partial' && !c.readReady)
        return { text:'缺少飞书读取权限', action:'补充授权' };
    }
    return { text:client.connectionLabel, action:'查看飞书账号' };
  }
  return { text:'请在「设置」中连接模型' };
});
const submitting = ref(false);
const chat = computed(() => client.snapshot?.chats.find(c => c.chatId === props.item.chatId));
const replyScope = computed(() => {
  const p = policy.value, c = chat.value;
  return !!(p?.enabled && !p.readBlocked && p.actions.includes('reply')
    && c?.selected && !c.paused && client.inReplyScope(c.chatType));
});
const takenOver = computed(() => ownerHandles(policy.value,issueThread(props.item),chat.value?.takenOver));
const draftingAllowed = computed(() => replyScope.value && !takenOver.value);
const draftable = computed(() => replyScope.value && canRequestDraft(task.value,policy.value));
const canDraft = computed(() => draftingAllowed.value && draftable.value && !review.value?.recovery);
const reactionBlocked = computed(() => busy.value || reactionSubmitted.value || !running.value || !canDraft.value || !reactionAccess.value);
// A replacement approval, including a renewed one, needs a separate click.
async function confirmReaction(event: MouseEvent) {
  const a = reaction.value;
  if (!a || event.detail > 1 || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey
    || reactionBlocked.value || a !== approval.value || a.expiresAtMs <= Date.now()
    || !client.queue.replies.some(row => row.key === props.item.key && row.approval === a)) return;
  reactionSubmitted.value = true;
  const result = await client.call('approvals.decide', {approvalId:a.approvalId, decision:'approve'});
  if (!result) { reactionSubmitted.value = false; return; }
  client.notify('已确认添加表情，正在核对结果。');
  await client.refresh();
}
const resumeDraft = computed(() => takenOver.value && !!policy.value?.takenOver && draftable.value && task.value?.ownerReview==='owner_speaking'
  && task.value.status==='waiting_owner' && task.value.informationVersion!==undefined);
const hasNote = computed(() => !!client.decisionNotes[props.item.key]?.trim());
const quick = computed(() => props.inCard && client.quickNoReply(props.item));
const details = ref(false);
const checkReply = computed(() => review.value?.kind==='check-reply');
const canClose = computed(()=>task.value?.businessKey.startsWith('inbox:') || task.value?.businessKey.startsWith('focus-reply:'));
const tracking = ref(false), title = ref('');
const noteEditor = useGrowingTextarea(computed(() => question.value || !!human.value), 4);
const draftCard = ref<InstanceType<typeof ApprovalCard>>();
const addingNote = ref(!!client.decisionNotes[props.item.key]);
const editing = computed(() => canDraft.value && (addingNote.value || question.value && !hasChoices.value));
const editorHint = computed(() => tracking.value ? '编辑任务名' : noteEditor.value ? '补充要点'
  : draftCard.value?.simple ? '编辑草稿' : '');
defineExpose({editorHint});
function toggleNote() {
  if (editing.value) {
    if (!question.value) delete client.decisionNotes[props.item.key];
    addingNote.value = false;
  } else {
    addingNote.value = true;
    nextTick(() => noteEditor.value?.focus());
  }
}
const titleTooLong = computed(() => new TextEncoder().encode(title.value.trim()).length > 240);
function beginTracking() {
  if (!canClose.value || !task.value || busy.value || !client.feishuReady) return;
  const incoming = task.value.humanHandling?.summary || task.value.incoming || approval.value?.incoming || held.value?.incoming || '';
  title.value = Array.from(plainMessageText(incoming,true).replace(/\s+/g,' ').trim()).slice(0,56).join('');
  tracking.value = true;
}
async function recheck() {
  const draft = held.value, connection = client.snapshot?.connection;
  if (!draft || !running.value || busy.value || !client.feishuReady) return;
  if (reaction.value && (reactionBlocked.value || !client.queue.decisions.some(row => row.heldDraft === draft))) return;
  const edit = client.replyEdits[props.item.key];
  const result = await client.call('approvals.decide',{approvalId:draft.approvalId,decision:'recheck'});
  if (!result || draft.toolName==='messages_react' || !client.snapshot || !client.feishuReady || !sameLogin(connection,client.snapshot.connection)) return;
  const fresh = client.queue.replies.find(row => row.approval && sameReplyDraft(draft,row.approval));
  if (fresh && edit && !client.replyEdits[fresh.key]) client.replyEdits[fresh.key] = edit;
}
async function resume() {
  const t = task.value, key = props.item.key;
  if (!t || busy.value || !resumeDraft.value || !running.value) return;
  const draft = {taskId:t.taskId, version:t.informationVersion!};
  submitting.value = true;
  const result = await client.call('agent.takeover',{chatId:t.chatId,takenOver:false,draft});
  submitting.value = false;
  if (result) delete client.decisionNotes[key];
}
async function act(action:'answer'|'dismiss'|'redraft'|'replied'|'takeover'|'track'|'handled', choice?:string) {
  const t = task.value, key = props.item.key;
  if (!t || busy.value || submitting.value || action === 'redraft' && (question.value || !canDraft.value || !running.value)) return;
  if (action==='handled' && !human.value || action==='takeover' && handling.value) return;
  if (choice !== undefined && !choices.value.includes(choice)) return;
  const note = action === 'answer' ? (choice ?? client.decisionNotes[key])?.trim() : action === 'track' ? title.value.trim() : '';
  if (action === 'answer' && (!note || !canDraft.value || !running.value)) return;
  if (action === 'track' && (!note || titleTooLong.value || !client.feishuReady)) return;
  submitting.value = action === 'answer' || action === 'redraft';
  const result = await client.call('tasks.inbox',{action,taskId:t.taskId,version:t.informationVersion??0,note});
  submitting.value = false;
  if (result) {
    delete client.decisionNotes[key];
    if (action === 'track') client.notify(t.humanHandling?'已转为任务。':'已转为任务，未发送回复。');
    if (action === 'replied') client.notify('已标记为已回复。');
    if (action === 'handled') client.notify('已标记为已处理。');
    if (action === 'takeover') client.notify(t.humanHandling?'你已接手，事项会保留在「待处理」。':'本轮由你回复，后续来信仍按原设置处理。');
  }
}
</script>
<template>
  <CloudSources :documents="task?.cloudDocuments"/>
  <p v-if="idle && !review?.recovery" class="idle-note" role="status">
    {{idle.text}}
    <button v-if="idle.action" type="button" class="plain" aria-haspopup="dialog" @click="client.connectionOpen=true">{{idle.action}}</button>
  </p>
  <form v-if="tracking" class="draft" aria-label="转为任务" @submit.prevent="act('track')">
    <div class="editor-title"><strong><Icon name="addTask"/>转为任务</strong></div>
    <p class="vs-field-help">将{{scope}}转为一个本机任务，不发送回复。如果已有待办，将保留原任务。</p>
    <input v-model="title" class="vs-input task-title" aria-label="任务名称" placeholder="任务名称" maxlength="120" autocomplete="off" />
    <p v-if="titleTooLong" class="vs-field-help">任务名称最多 240 字节。</p>
    <div class="draft-actions">
      <button class="plain" type="button" :disabled="busy" @click="tracking=false">取消</button>
      <span class="spacer"></span>
      <button class="primary" type="submit" :disabled="busy || !client.feishuReady || !title.trim() || titleTooLong">确认转为任务</button>
    </div>
  </form>
  <div v-else-if="submitting || review?.kind==='progress'" class="done drafting" role="status">
    <Icon name="spark"/>{{submitting ? '正在提交起草请求，尚未发送。' : review?.prompt}}
  </div>
  <article v-else-if="reaction" class="draft reaction-draft" aria-label="表情回应">
    <div class="editor-title">
      <strong><Icon name="spark"/>建议表情回应</strong>
      <span class="spacer"></span>
      <button v-if="canClose" type="button" class="plain" :disabled="busy || !client.feishuReady" @click="beginTracking"><Icon name="addTask"/>转为任务</button>
    </div>
    <div class="reaction-preview">
      <strong :title="emojiType">{{reactionLabel(emojiType)}}</strong>
      <div><b>{{recipient}}</b><p>{{plainMessageText(reaction.incoming || task?.incoming || '',true)}}</p></div>
    </div>
    <p v-if="held" class="vs-field-help">{{review?.prompt}}</p>
    <div class="draft-actions">
      <button type="button" class="plain" :disabled="busy" @click="act('takeover')"><Icon name="hand"/>这次我回复</button>
      <button type="button" class="plain" :disabled="busy" @click="act('dismiss')">无需回复</button>
      <span class="spacer"></span>
      <button type="button" class="plain rewrite-action" :disabled="busy || !running || !canDraft" @click="act('redraft')"><Icon name="edit"/>改用文字</button>
      <button v-if="held" type="button" class="primary" :disabled="reactionBlocked" title="仅核对消息和权限，不添加表情" @click="recheck">重新核对</button>
      <button v-else type="button" class="primary" :disabled="reactionBlocked" @keydown.enter.ctrl.prevent @keydown.enter.meta.prevent @click="confirmReaction"><Icon name="check"/>确认添加</button>
    </div>
  </article>
  <ApprovalCard v-else-if="approval" ref="draftCard" :key="item.key" :approval="approval" inline :in-card="inCard" :recipient="recipient" :message-count="count" :topic-name="topicName" :assisted="!!task?.humanHandling"
    v-model:edit="client.replyEdits[item.key]" :redraft="canDraft" :can-close="canClose"
    @redraft="act('redraft')" @dismiss="act('dismiss')" @takeover="act('takeover')" @track="beginTracking"/>
  <article v-else-if="quick" class="skip-review">
    <div class="skip-row">
      <strong><Icon name="spark"/>{{review?.prompt}}</strong>
      <div class="skip-actions">
        <button type="button" class="plain" :aria-expanded="details" @click="details=!details">{{details?'收起详情':'查看详情'}}</button>
        <button type="button" class="primary" title="结束本轮处理，不发送消息"
          :disabled="busy" @click="client.confirmNoReply(item)"><Icon name="check"/>确认无需回复</button>
      </div>
    </div>
    <template v-if="details">
      <p class="vs-field-help">确认后，{{scope}}会标记为已处理，不会发送回复。</p>
      <div class="draft-actions">
        <button type="button" class="plain" :disabled="busy" @click="act('takeover')"><Icon name="hand"/>这次我回复</button>
        <button v-if="canClose" type="button" class="plain" :disabled="busy || !client.feishuReady" @click="beginTracking"><Icon name="addTask"/>转为任务</button>
        <span class="spacer"></span>
        <button v-if="canDraft" type="button" class="plain" :disabled="busy || !running" @click="act('redraft')"><Icon name="spark"/>起草回复</button>
      </div>
    </template>
  </article>
  <article v-else-if="review && task" class="draft review-status" :class="{askbox:question || human || review.kind==='unknown' || review.kind==='retry','issue-question':inCard && (question || human),'human-review':!!human}">
    <div class="editor-title">
      <strong><Icon :name="question || checkReply?'decision':review.kind==='owner' || human?'hand':'info'"/>{{review.prompt}}</strong>
      <span class="spacer"></span>
      <button v-if="human && canDraft" class="plain" type="button" :disabled="busy" :aria-expanded="editing" @click="toggleNote"><Icon :name="editing?'x':'edit'"/>{{editing?'取消补充':'补充要点'}}</button>
      <button v-if="canClose && review.kind!=='unknown' && review.kind!=='broadcast'" class="plain" :disabled="busy || !client.feishuReady" @click="beginTracking"><Icon name="addTask"/>转为任务</button>
    </div>
    <p v-if="held" class="vs-preserve-text vc-review">{{retainedText}}</p>
    <button v-if="review.kind==='unknown'" class="btn" :disabled="busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:task.taskId,action:'resume'})">核对已有结果</button>
    <template v-else-if="review.kind==='broadcast'">
      <p class="vs-field-help">{{canDraft ? '青雀会先起草，等你确认后再发送。' : '当前会话未开启代理回复。'}}</p>
      <div class="draft-actions">
        <button class="plain" :disabled="busy" @click="act('dismiss')"><Icon name="check"/>无需理会</button>
        <span class="spacer"></span>
        <button class="primary" :disabled="busy || !running || !canDraft" @click="act('redraft')"><Icon name="spark"/>交给青雀</button>
      </div>
    </template>
    <template v-else>
      <div v-if="human" class="human-reason">
        <p>{{human.summary}}</p>
        <p>{{human.reason}}</p>
      </div>
      <div v-if="canDraft && hasChoices" class="directions" role="group" :aria-label="choiceLabel">
        <span v-if="!inCard">{{choiceLabel}}</span>
        <button v-for="choice in choices" :key="choice" type="button" class="choice"
          :disabled="busy || !running" @click="act('answer', choice)">{{ choice }}</button>
        <button v-if="silentChoice" type="button" class="choice" title="结束本轮，不起草也不发送消息"
          :disabled="busy" @click="act('dismiss')">{{silentChoice}} · 无需回复</button>
        <button type="button" class="choice" :aria-expanded="editing" :disabled="busy" @click="toggleNote">其他</button>
      </div>
      <textarea v-if="editing" ref="noteEditor" v-model="client.decisionNotes[item.key]" aria-label="补充信息"
        :placeholder="notePlaceholder" :class="{'question-note':question || human}"
        :required="question" :rows="question || human ? 1 : 2" maxlength="320"/>
      <div v-if="human" class="draft-actions">
        <button class="plain" type="button" title="结束这件事，不发送消息" :disabled="busy" @click="act('dismiss')">无需处理</button>
        <button v-if="!handling" class="plain" type="button" title="标记已处理，不发送消息" :disabled="busy" @click="act('handled')">我已处理</button>
        <span class="spacer"></span>
        <button v-if="canDraft" class="plain rewrite-action" type="button" title="仅起草回复，确认后才发送。发送后仍保留此事。" :disabled="busy || !running" @click="act(hasNote?'answer':'redraft')"><Icon name="spark"/>辅助起草</button>
        <button v-if="handling" class="primary" type="button" title="标记已处理，不发送消息" :disabled="busy" @click="act('handled')"><Icon name="check"/>我已处理</button>
        <button v-else class="primary" type="button" title="接手这件事，保留在待处理，不发送消息" :disabled="busy" @click="act('takeover')"><Icon name="hand"/>我来处理</button>
      </div>
      <div v-else class="draft-actions">
        <button v-if="checkReply" class="plain" :title="'将'+scope+'标为已回复，不发送消息'" :disabled="busy" @click="act('replied')"><Icon name="check"/>我已回复</button>
        <button v-else class="plain" :title="task.humanHandling?'停止辅助起草，保留在待处理':scope+'由你自行回复，不影响后续来信'" :disabled="busy" @click="act('takeover')"><Icon name="hand"/>{{task.humanHandling?'由我处理':'这次我回复'}}</button>
        <button v-if="!silentChoice || !canDraft" class="plain" :title="'结束'+scope+'的处理，不发送消息'" :disabled="busy" @click="act('dismiss')">{{task.humanHandling?'无需处理':'无需回复'}}</button>
        <span class="spacer"></span>
        <ModelReviewAction v-if="review.recovery && (!overview || review.recovery.target!=='overview')" :item="item"/>
        <button v-else-if="resumeDraft" class="primary"
          :title="(policy?.autoUntil?'':'恢复此会话的代理回复，')+'为'+scope+'起草，确认后才发送'"
          :disabled="busy || !running" @click="resume">
          <Icon name="spark"/>{{policy?.autoUntil?'起草回复':'恢复代理并起草'}}
        </button>
        <template v-else-if="held">
          <button v-if="canDraft" class="plain" :disabled="busy || !running" @click="act('redraft')"><Icon name="refresh"/>重新起草</button>
          <button class="primary" type="button" title="核对当前来信和权限，不发送消息" :disabled="busy || !running" @click="recheck">重新核对</button>
        </template>
        <template v-else-if="canDraft">
          <button v-if="!checkReply && !question" class="plain" :disabled="busy" :aria-expanded="editing" @click="toggleNote"><Icon :name="editing?'x':'edit'"/>{{editing?'取消补充':'补充要点'}}</button>
          <span v-if="hasChoices && !editing" class="direction-hint">{{reconsider?'只在需要回复时起草，确认后发送':fact?'选择答案后自动起草，确认后发送':'选择方向后自动起草，确认后发送'}}</span>
          <button v-else class="primary" :disabled="busy || !running || question && !hasNote" @click="act(hasNote?'answer':'redraft')">
            <Icon :name="review.kind==='redraft'||review.kind==='retry'?'refresh':'spark'"/>{{reconsider?'提交决定':review.kind==='redraft'?'重新起草':review.kind==='retry'?'重试起草':'起草回复'}}
          </button>
        </template>
      </div>
    </template>
  </article>
</template>
