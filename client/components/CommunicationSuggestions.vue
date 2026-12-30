<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ClientSnapshot, CommunicationSuggestion, MethodMap } from '../../shared/ipc';
import { validAddress } from '../communication';
import { useClientStore } from '../stores/client';
import ConversationAvatar from './ConversationAvatar.vue';
import Icon from './Icon.vue';
import Modal from './Modal.vue';

const client=useClientStore();
const rows=shallowRef<CommunicationSuggestion[]>([]);
const editor=ref<HTMLInputElement>();
const open=ref(false), loading=ref(false), writing=ref(false), editing=ref(false);
const alias=ref(''), error=ref(''), readError=ref('');
const selected=shallowRef<{id:string;chatId:string;binding?:string}>();
const last=ref<{changeId:string;until:number;message:string}>();
const index=computed(()=>rows.value.findIndex(row=>row.id===selected.value?.id && row.chatId===selected.value?.chatId));
const current=computed(()=>rows.value[index.value]);
// Keep the recipient pinned through a reload and the undo window, even when
// the suggestion itself is no longer in the list.
const chat=computed(()=>{
  const target=selected.value;
  if (!target) return;
  const contact=client.snapshot?.chats.find(c=>c.chatId===target.chatId);
  if (contact?.communicationBinding===target.binding && client.canEditCommunication(contact)) return contact;
});
const busy=computed(()=>loading.value || writing.value || client.busyFor('memory',{chatId:chat.value?.chatId}));
const valid=computed(()=>validAddress(alias.value.trim()) && alias.value.trim()!==current.value?.currentAlias);
const available=computed(()=>{
  const s=client.snapshot, cfg=s?.agent.learning;
  if (!s?.communicationAvailable || !client.feishuReady || !cfg?.enabled || s.runtime.paused || s.runtime.sleeping) return '';
  return JSON.stringify([s.connection.accountAlias,s.connection.sessionId,cfg.generation,cfg.modelFingerprint,s.model?.fingerprint]);
});

// Recheck data-bearing changes, but not every collector progress revision.
// A new list may remove the selected suggestion. Never silently switch the
// confirm button to whichever item now happens to be at that index.
const scope=computed(()=>{
  const s=client.snapshot;
  if (!available.value || !s) return '';
  const cfg=s.agent.learning;
  return JSON.stringify([s.data.bodyCount,s.data.operationCount,cfg?.ready,cfg?.messages,cfg?.outcomes,s.model?.ready,
    s.chats.filter(c=>c.chatType==='p2p').map(c=>[c.chatId,c.communicationBinding,c.permissionRevision,c.selected,c.decision,c.paused,c.expiresAtMs,c.communication]),
    s.readGrants.map(g=>[g.grantId,g.revision,g.decision,g.collectionPaused,g.expiresAtMs,g.chatIds]),
    s.agent.policies.map(p=>[p.policyId,p.version,p.enabled,p.revoked,p.readBlocked,p.expiresAtMs])]);
});
// A finite permission can expire without a state event. The clock should
// invalidate evidence only at a boundary, not re-read it every second.
const deadlines=computed(()=>{
  const s=client.snapshot;
  if (!s || !available.value) return [];
  return [...s.chats,...s.readGrants,...s.agent.policies].flatMap(p=>p.expiresAtMs==null?[]:[p.expiresAtMs]);
});
const expired=()=>deadlines.value.filter(at=>at<=client.now).length;
let serial=0, disposed=false;
async function load() {
  const seq=++serial;
  const active=()=>!disposed && seq===serial && !!available.value;
  readError.value='';
  rows.value=[];
  if (!active() || writing.value) { loading.value=false; return; }
  loading.value=true;
  const options={isCurrent:active,onCommunicationError:(message:string)=>{ if (active()) readError.value=message; }};
  const revision=client.snapshot?.revision;
  let data=await client.call('communication.suggestions',{},options);
  if (active() && !data && !readError.value && revision!==client.snapshot?.revision)
    data=await client.call('communication.suggestions',{},options);
  if (!active()) return;
  loading.value=false;
  const list=(data as {suggestions?:CommunicationSuggestion[]} | undefined)?.suggestions;
  if (!Array.isArray(list)) { readError.value ||= '未能加载称呼建议，请重试。'; return; }
  const contacts=new Set(client.snapshot?.chats.filter(c=>c.chatType==='p2p' && client.canEditCommunication(c)
    && !c.communication?.never).map(c=>c.chatId));
  rows.value=list.filter(row=>contacts.has(row.chatId) && !!row.proof?.length);
}
function close() {
  open.value=editing.value=false;
  selected.value=undefined;
  alias.value=error.value='';
  last.value=undefined;
}
function choose(row:CommunicationSuggestion) {
  if (!row || busy.value || !available.value || !rows.value.some(r=>r.id===row.id && r.chatId===row.chatId)) return;
  const contact=client.snapshot?.chats.find(c=>c.chatId===row.chatId);
  if (!contact || !client.canEditCommunication(contact)) return;
  open.value=true;
  editing.value=false;
  error.value='';
  selected.value={id:row.id,chatId:row.chatId,binding:contact.communicationBinding};
  alias.value=row.alias;
  last.value=undefined;
}
function edit() {
  editing.value=!editing.value;
  if (editing.value) void nextTick(()=>editor.value?.focus());
}
function proofDate(ms:number) {
  const d=new Date(ms);
  return d.getMonth()+1+' 月 '+d.getDate()+' 日';
}
watch(available,()=>{ close(); writing.value=false; },{flush:'sync'});
watch(chat,contact=>{ if (!contact && selected.value) close(); },{flush:'sync'});
watch([available,scope,expired],load,{immediate:true});
onBeforeUnmount(()=>{ disposed=true; });

async function resolve(request:MethodMap['communication.resolve']) {
  const contact=chat.value, login=available.value;
  if (!login || !open.value || busy.value || !contact || !client.canEditCommunication(contact)) return;
  if (request.action==='undo') {
    if (!last.value || last.value.changeId!==request.changeId || client.now>=last.value.until) return;
  } else if (request.id!==current.value?.id || (request.action==='confirm' && (!valid.value || request.alias!==alias.value.trim()))) return;
  const sameSession=()=>!disposed && login===available.value;
  const stillEditing=()=>sameSession() && open.value && (request.action==='undo'
    ? request.changeId===last.value?.changeId : request.id===current.value?.id);
  writing.value=true;
  error.value='';
  const until=Date.now()+5*60_000;
  const result=await client.call('communication.resolve',request,{
    stillEditing,communicationChatId:contact.chatId,onCommunicationError:message=>{ if (sameSession()) error.value=message; },
  }) as ClientSnapshot | undefined;
  if (!sameSession()) return;
  writing.value=false;
  if (open.value) {
    if (!result) error.value ||= '处理结果已更新，请重新核对。';
    else {
      editing.value=false;
      alias.value='';
      last.value=request.action==='undo'?undefined:{
        changeId:result.communicationChange?.changeId ?? '', until,
        message:request.action==='confirm'?'已改为「'+request.alias+'」':'已忽略这条建议',
      };
    }
  }
  await load();
  if (sameSession() && open.value && result && request.action==='undo') {
    const restored=rows.value.find(row=>row.chatId===contact.chatId);
    if (restored) choose(restored);
    else { close(); client.notify('已撤销上次操作。'); }
  }
}
</script>

<template>
  <button v-if="rows.length || readError" class="review-toggle contact-suggestions" aria-haspopup="dialog"
    :disabled="busy" :aria-expanded="open" @click="readError?load():choose(rows[0])">
    <template v-if="readError"><Icon name="refresh"/>重试称呼建议</template>
    <template v-else><Icon name="clock"/>称呼建议<b>{{rows.length}}</b></template>
  </button>
  <Teleport defer to="#vesivo-ui">
    <Modal v-if="open" open title="核对称呼建议" @update:open="close">
      <div class="contact-review">
        <article>
          <div v-if="chat && (current || last)" class="contact-review-person">
            <ConversationAvatar :seed="chat.chatId" :size="43"/>
            <div><b>{{client.contactNames.get(chat.chatId) || chat.name}}</b><small>飞书 · 私聊</small></div>
            <div v-if="!last && rows.length>1" class="contact-pages">
              <button aria-label="上一条称呼建议" :disabled="busy || index===0" @click="choose(rows[index-1])"><Icon name="back"/></button>
              {{index+1}} / {{rows.length}}
              <button aria-label="下一条称呼建议" :disabled="busy || index===rows.length-1" @click="choose(rows[index+1])"><Icon name="right"/></button>
            </div>
          </div>
          <p v-if="last" role="status">{{last.message}}</p>
          <template v-else-if="current && chat">
            <p>你最近几次私聊时都叫{{chat.name}}「{{current.alias}}」。以后也这样称呼吗？</p>
            <div class="contact-change">
              <div><small>当前称呼</small><strong>{{current.currentAlias || '未设置'}}</strong></div>
              <Icon name="arrow"/>
              <div><small>建议称呼</small>
                <input v-if="editing" ref="editor" v-model="alias" aria-label="修改建议称呼" maxlength="18" autocomplete="off" :disabled="busy">
                <strong v-else>{{alias}}</strong>
              </div>
              <button class="contact-link" :disabled="busy" @click="edit"><Icon name="edit"/>{{editing?'完成':'修改'}}</button>
            </div>
            <small v-if="!valid" role="alert">请填写与当前称呼不同、18 字以内的称谓。</small>
            <details :key="current.id" open class="contact-proof">
              <summary>依据 · 你发出的 {{current.proof.length}} 条消息<Icon name="down"/></summary>
              <div v-for="(piece,i) in current.proof" :key="i">
                <time :title="new Date(piece.atMs).toLocaleString('zh-CN')">{{proofDate(piece.atMs)}}</time>
                <span v-if="piece.text.startsWith(current.alias)"><em>{{current.alias}}</em>{{piece.text.slice(current.alias.length)}}</span>
                <span v-else>{{piece.text}}</span>
              </div>
            </details>
            <div class="contact-restrict"><Icon name="info"/>只更新私聊称呼，关系和群内称呼保持不变。</div>
          </template>
          <p v-else role="status">{{writing?'正在处理…':loading?'正在核对称呼建议…':'这条建议或依据已变化。'}}</p>
          <small v-if="error || readError" role="alert">{{error || readError}}</small>
        </article>
        <footer>
          <template v-if="current && !last">
            <button class="vs-button" :disabled="busy" @click="resolve({action:'dismiss',id:current.id})">忽略</button>
            <button class="vs-button vs-primary" :disabled="busy || !valid"
              @click="resolve({action:'confirm',id:current.id,alias:alias.trim()})">确认使用</button>
          </template>
          <template v-else>
            <button v-if="last?.changeId && client.now<last.until" class="contact-link" :disabled="busy"
              @click="resolve({action:'undo',changeId:last.changeId})"><Icon name="undo"/>撤销</button>
            <button v-if="readError" class="vs-button" :disabled="busy" @click="load">重试</button>
            <button v-else-if="rows.length" class="vs-button" :disabled="busy" @click="choose(rows[0])">查看其他建议</button>
            <button class="vs-button vs-primary" @click="close">完成</button>
          </template>
        </footer>
      </div>
    </Modal>
  </Teleport>
</template>
