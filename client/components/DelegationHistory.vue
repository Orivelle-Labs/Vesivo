<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import type { AgentTask, DelegationEvent } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { dayName, localDay, timeName } from '../tasks';
import { threadName } from '../conversations';
import { completedFeedback, delegationChats, feedbackAttention, feedbackLabels } from '../delegation';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import TaskMessages from './TaskMessages.vue';

const props=defineProps<{task:AgentTask;today:string;locked:boolean;feedbackBlock?:string}>();
const emit=defineEmits<{needsRefresh:[version:number];read:[]}>();
const client=useClientStore();
const room=(id:string)=>client.snapshot?.chats.find(c=>c.chatId===id)?.name || '关联会话';
const when=(at:number)=>(localDay(at)===props.today?'':dayName(localDay(at),props.today)+' ')+timeName(at);
const source=shallowRef<AgentTask>();
// The work list may carry a badge but never supplies the conclusion.
const feedback=computed(()=>{
  const detail=source.value && completedFeedback(source.value);
  return !props.feedbackBlock && detail?.canReview ? detail : undefined;
});
const conclusion=computed(()=>{
  const value=feedback.value;
  if (!value) return '';
  if (value.state==='clue') return '有可能相关的消息，尚未用作结论依据。';
  if (value.summary) return value.summary;
  if (value.state) return '暂时无法核对反馈原文。';
  if (value.pending) return '正在核对相关消息。';
  if (value.error) return '';
  if (props.task.delegation?.kind==='notify') return '已通知对方，暂未发现可确认的反馈。';
  return source.value?.delegation?.summary || source.value?.reason;
});
const events=computed(()=>{
  if (props.task.bodyDeleted || !source.value) return [];
  const allowed=new Set(available.value.map(c=>c.chatId));
  return source.value.delegation?.events?.filter(e=>allowed.has(e.chatId) && (!e.feedback || feedback.value)) ?? [];
});
const expanded=ref(false);
const visible=computed(()=>expanded.value?events.value:events.value.slice(-4));
const open=ref(false), failed=ref(false), attempt=ref(0), checking=ref(false);
function showOriginals() {
  // A message can be edited or withdrawn without advancing this task's
  // informationVersion. Ask the core to revalidate the sources before display.
  checking.value=true;
  attempt.value++;
}
// Each excerpt may come from a different chat. Never borrow a similarly
// named person's message, a neighbouring topic or another task's history.
function original(event:DelegationEvent) {
  return source.value?.sourceMessages?.find(m=>m.messageId===event.messageId && m.chatId===event.chatId
    && (m.threadId || '')===(event.threadId || ''));
}
function roomLabel(event:DelegationEvent,title?:string) {
  const name=room(event.chatId);
  if (!event.threadId) return name===event.author?'':name;
  return name+' · '+threadName(event.threadId,title);
}
const rows=computed(()=>events.value.filter(event=>event.messageId).map(event=>{
  const message=original(event);
  return {
    id:[event.chatId,event.messageId,event.atMs].join('/'),at:message?.createTimeMs ?? event.atMs,
    me:message?.source==='self_unattributed' || message?.source==='self' || message?.source==='agent_echo',
    author:event.author || message?.senderName || room(event.chatId),
    tag:[roomLabel(event,message?.threadTitle),event.clue?'可能相关，未作依据':event.feedback?'后续反馈':''].filter(Boolean).join(' · '),
    text:!message?'原文暂不可用':message.deleted || message.bodyDeleted?'消息已删除':message.text || '暂无文字内容',
  };
}));
// The paged list intentionally contains no message bodies. Read only the
// selected task and forget its history on any change to its authorizations.
const chats=computed(()=>new Set([props.task.chatId,props.task.delegation?.originChatId,
  ...(props.task.delegation?.contacts ?? []).map(c=>c.chatId)]));
const available=computed(()=>{
  const state=client.snapshot;
  if (!state || !client.canRunAgent || !state.agent.enabled || state.runtime.sleeping || state.runtime.paused) return [];
  return delegationChats(state,client.now).filter(c=>chats.value.has(c.chatId));
});
const access=computed(()=>{
  const state=client.snapshot;
  if (!state || !available.value.length) return '';
  const current=available.value.map(c=>[c.chatId,c.permissionRevision,c.activity?.id,c.lastMessageAtMs]);
  const policies=state.agent.policies.filter(p=>chats.value.has(p.chatId)).map(p=>[p.policyId,p.version,p.readGrantId]);
  const status=completedFeedback(props.task);
  return JSON.stringify([state.model?.fingerprint,current,policies,props.feedbackBlock,status?.pending,status?.more,status?.error]);
});
watch([()=>props.task.informationVersion,()=>props.task.bodyDeleted,access,attempt],async ([version,deleted,allowed,request],previous,cleanup)=>{
  const requested=checking.value && request!==previous[3];
  checking.value=requested;
  source.value=undefined;
  open.value=failed.value=false;
  if (deleted || !allowed || props.task.delegation?.stage==='planning') {checking.value=false;return;}
  const taskId=props.task.taskId;
  let current=true;
  cleanup(()=>{current=false;});
  const read=()=>client.call('tasks.get',{taskId},{isCurrent:()=>current}) as Promise<AgentTask|undefined>;
  const revision=client.snapshot?.revision;
  let data=await read();
  if (!data && current && revision!==client.snapshot?.revision) data=await read();
  if (!current) return;
  if (data?.taskId===taskId && data.informationVersion===version && !data.bodyDeleted && data.chatId===props.task.chatId
    && data.threadId===props.task.threadId && data.delegation?.stage===props.task.delegation?.stage) {
    source.value=data;
    if (version!=null && data.delegation?.needsRefresh) emit('needsRefresh',version);
  }
  failed.value=!source.value;
  checking.value=false;
  if (requested && source.value) {
    if (rows.value.length) open.value=true;
    else client.notify('关联原文已变化或暂不可用。');
  }
},{immediate:true});
</script>
<template>
  <section v-if="feedback" class="feedback-summary" aria-label="青雀总结">
    <div class="delegate-row">
      <h3>青雀总结</h3>
      <span v-if="feedback.state" class="pill" :class="{confirm:feedbackAttention(feedback)}">{{feedbackLabels[feedback.state]}}</span>
      <span class="grow"></span>
      <button v-if="feedback.unread" type="button" class="textbtn" :disabled="locked" @click="emit('read')"><Icon name="check"/>标记已读</button>
    </div>
    <p v-if="conclusion" class="copy">{{conclusion}}</p>
    <p v-if="feedback.error && !feedback.pending" class="delegate-hint" role="alert">部分反馈未能核对，请补查重试。</p>
    <p v-else-if="feedback.more && !feedback.pending" class="delegate-hint">还有历史消息可供补查。</p>
  </section>
  <p v-else-if="feedbackBlock" class="delegate-hint">{{feedbackBlock}}</p>
  <p v-if="checking" role="status" class="delegate-hint">正在核对原文…</p>
  <button v-else-if="failed" type="button" class="textbtn" @click="attempt++">跟进记录加载失败，点击重试</button>
  <section v-else-if="events.length" class="delegate-history" aria-label="跟进记录">
    <div class="delegate-row">
      <h3>跟进记录</h3>
      <span class="grow"></span>
      <button v-if="events.some(e=>e.messageId)" type="button" class="textbtn" @click="showOriginals"><Icon name="external"/>查看原文</button>
    </div>
    <button v-if="!expanded && events.length>visible.length" type="button" class="textbtn sub" @click="expanded=true">查看更早的 {{events.length-visible.length}} 条记录</button>
    <ol>
      <li v-for="(event,index) in visible" :key="index">
        <div class="delegate-row">
          <strong>{{event.author}}</strong>
          <small v-if="event.feedback && !event.clue" class="peer-feedback">后续反馈</small>
          <span v-if="event.chatId && roomLabel(event)" class="clip">· {{roomLabel(event)}}</span>
          <span class="grow"></span><time>{{when(event.atMs)}}</time>
        </div>
        <small v-if="event.clue">可能相关 · 未作依据</small>
        <p class="copy">{{event.text}}</p>
      </li>
    </ol>
    <Modal :open="open" title="关联原文" description="与这项委托有关的本机消息，按跟进记录展示。" wide @update:open="open=$event">
      <div class="vt-source"><TaskMessages :rows="rows" :today="today"/></div>
    </Modal>
  </section>
</template>
