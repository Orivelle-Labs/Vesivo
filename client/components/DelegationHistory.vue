<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import type { AgentTask, DelegationEvent } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { dayName, localDay, timeName } from '../tasks';
import { threadName } from '../conversations';
import { delegationChats } from '../delegation';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import TaskMessages from './TaskMessages.vue';

const props=defineProps<{task:AgentTask;today:string}>();
const emit=defineEmits<{needsRefresh:[version:number]}>();
const client=useClientStore();
const room=(id:string)=>client.snapshot?.chats.find(c=>c.chatId===id)?.name || '关联会话';
const when=(at:number)=>(localDay(at)===props.today?'':dayName(localDay(at),props.today)+' ')+timeName(at);
const source=shallowRef<AgentTask>();
const events=computed(()=>props.task.bodyDeleted?[]:source.value?.delegation?.events ?? []);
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
const rows=computed(()=>events.value.filter(event=>event.messageId).map(event=>{
  const message=original(event);
  return {
    id:[event.chatId,event.messageId,event.atMs].join('/'),at:message?.createTimeMs ?? event.atMs,
    me:message?.source==='self_unattributed' || message?.source==='self' || message?.source==='agent_echo',
    author:event.author || message?.senderName || room(event.chatId),
    tag:room(event.chatId)+(event.threadId?' · '+threadName(event.threadId,message?.threadTitle):'')+(event.clue?' · 可能相关，未作依据':''),
    text:!message?'原文暂不可用':message.deleted || message.bodyDeleted?'消息已删除':message.text || '暂无文字内容',
  };
}));
// The paged list intentionally contains no message bodies. Read only the
// selected task and forget its history on any change to its authorizations.
const access=computed(()=>{
  const state=client.snapshot;
  if (!state || !client.canRunAgent || !state.agent.enabled || state.runtime.sleeping || state.runtime.paused) return '';
  const chats=new Set([props.task.chatId,...(props.task.delegation?.contacts ?? []).map(c=>c.chatId)]);
  const available=delegationChats(state,client.now).filter(c=>chats.has(c.chatId))
    .map(c=>[c.chatId,c.permissionRevision,c.activity?.id,c.lastMessageAtMs]);
  if (!available.length) return '';
  const policies=state.agent.policies.filter(p=>chats.has(p.chatId)).map(p=>[p.policyId,p.version,p.readGrantId]);
  return JSON.stringify([state.model?.fingerprint,available,policies]);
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
          <span v-if="event.chatId" class="clip">· {{room(event.chatId)}}{{event.threadId?' · '+threadName(event.threadId):''}}</span>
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
