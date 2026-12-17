<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { AgentTask } from '../../shared/agent';
import EmptyState from '../components/EmptyState.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
const client = useClientStore();
const tab=ref<'待回复'|'待决定'|'已处理'>('待回复');
const notes=ref<Record<string,string>>({});
const hasInbox=computed(()=>client.snapshot?.readGrants?.some(g=>g.decision==='allowed'&&g.expiresAtMs>client.now));
const replies=computed(()=>client.pendingApprovals.filter(a=>a.toolName==='messages_reply'));
const other=computed(()=>client.pendingApprovals.filter(a=>a.toolName!=='messages_reply'));
const jobs=computed(()=>(client.snapshot?.agent.tasks??[]).filter(t=>!t.bodyDeleted&&t.businessKey.startsWith('inbox:')).sort((a,b)=>b.updatedAtMs-a.updatedAtMs));
const decisions=computed(()=>jobs.value.filter(t=>['waiting_owner','unknown','failed','waiting_information'].includes(t.status)&&!client.pendingApprovals.some(a=>a.taskId===t.taskId)));
const done=computed(()=>jobs.value.filter(t=>['completed','cancelled'].includes(t.status)||t.status==='paused'&&['reply_declined','takeover'].includes(t.pauseSource??'')));
const tabs=computed(()=>({'待回复':replies.value.length,'待决定':decisions.value.length+other.value.length,'已处理':done.value.length}));
const chatName=(id:string)=>client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
const turn=(t:AgentTask)=>t.taskId+'/'+t.informationVersion;
const find=(id:string)=>jobs.value.find(t=>t.taskId===id);
watch(()=>client.snapshot?.connection.accountAlias,()=>{notes.value={};tab.value='待回复';});
watch(decisions,items=>{for(const key of Object.keys(notes.value))if(!items.some(t=>turn(t)===key))delete notes.value[key];});
watch(tabs,n=>{if(tab.value!=='已处理'&&!n[tab.value])tab.value=n['待回复']?'待回复':n['待决定']?'待决定':'待回复';},{immediate:true});
async function act(t:AgentTask|undefined,action:'answer'|'dismiss'|'save'){
  if (!t)return;
  const note=action==='answer'?notes.value[turn(t)]?.trim():'';
  if(action==='answer'&&!note)return;
  if(await client.call('tasks.inbox',{action,taskId:t.taskId,version:t.informationVersion??0,note})){
    delete notes.value[turn(t)];if(action==='save')client.notify('已加入任务。');
  }
}
</script>
<template>
  <div class="vs-page-heading">
    <h1>收件箱</h1>
    <button v-if="!client.feishuReady" class="vs-button vs-primary" @click="client.connectionOpen=true">开始连接</button>
    <RouterLink v-else-if="!hasInbox" class="vs-button vs-primary" to="/conversations">设置收集</RouterLink>
    <RouterLink v-else class="vs-inline-link" to="/conversations">查看会话</RouterLink>
  </div>
  <div class="vs-tabs vs-chat-tabs" aria-label="收件箱筛选">
    <button v-for="(count,key) in tabs" :key="key" class="vs-tab" :class="{'is-active':key===tab}" :aria-pressed="key===tab" @click="tab=key">{{key}}<span v-if="count"> {{count}}</span></button>
  </div>
  <div v-if="client.snapshot?.runtime.inbox?.error && !client.snapshot.runtime.paused" role="status" class="vs-inline-notice">{{client.snapshot.runtime.inbox.error}}</div>
  <section class="vs-inbox" v-if="tab==='待回复'">
    <ApprovalCard v-for="a of replies" :key="a.approvalId" :approval="a" inline>
      <button v-if="find(a.taskId)" class="vs-text-action" :disabled="client.busy" @click="act(find(a.taskId),'save')">加入任务</button>
    </ApprovalCard>
  </section>
  <section v-else-if="tab==='待决定'" class="vs-inbox">
    <ApprovalCard v-for="a of other" :key="a.approvalId" :approval="a" />
    <article class="vs-panel vs-inbox-card" v-for="t of decisions" :key="turn(t)">
      <div class="vs-row-title"><h3>{{chatName(t.chatId)}}</h3><small>{{ dateLabel(t.updatedAtMs) }}</small></div>
      <p v-if="t.incoming" class="vs-preserve-text">{{t.incoming}}</p>
      <p class="vs-inbox-prompt">{{ t.question || (t.pendingCalls?.length && t.status==='waiting_owner' ? '草稿已过期' : t.reason) }}</p>
      <button v-if="t.status==='unknown'" class="vs-button" :disabled="client.busy || !client.feishuReady" @click="client.call('tasks.control',{taskId:t.taskId,action:'resume'})">核对已有结果</button>
      <template v-else>
        <textarea v-model="notes[turn(t)]" class="vs-input" aria-label="补充信息" placeholder="补充你的决定或回复要点" rows="2" maxlength="320"/>
        <div class="vs-default-actions">
          <button class="vs-button vs-primary" :disabled="client.busy || !client.canRunAgent || !client.snapshot?.agent.enabled || client.snapshot.runtime.paused || !notes[turn(t)]?.trim()" @click="act(t,'answer')">重新起草</button>
          <button class="vs-text-action" :disabled="client.busy" @click="act(t,'save')">加入任务</button>
          <button class="vs-text-action" :disabled="client.busy" @click="client.call('agent.takeover',{chatId:t.chatId,takenOver:true})">我来处理</button>
          <button class="vs-text-action" :disabled="client.busy" @click="act(t,'dismiss')">忽略</button>
        </div>
      </template>
    </article>
  </section>
  <section v-else class="vs-inbox">
    <article v-for="t of done" :key="t.taskId" class="vs-panel vs-inbox-card">
      <div class="vs-row-title"><h3>{{ chatName(t.chatId) }}</h3><span class="vs-meta">{{dateLabel(t.updatedAtMs)}}</span></div>
      <p v-if="t.incoming" class="vs-preserve-text">{{t.incoming}}</p>
      <div class="vs-row-title"><span class="vs-meta">{{t.reason || '已处理'}}</span><button class="vs-text-action" :disabled="client.busy" @click="act(t,'save')">加入任务</button></div>
    </article>
  </section>
  <section v-if="!tabs[tab]" class="vs-panel">
    <EmptyState icon="messages" :title="!client.feishuReady?'连接飞书后收取消息':!hasInbox?'尚未开启收集':tab==='已处理'?'暂无处理记录':tab==='待决定'?'暂无需要决定的消息':'暂无待回复消息'" />
  </section>
</template>
