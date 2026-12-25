<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { Chat, SummaryFilter, SummaryPreview, SummarySelection } from '../../shared/ipc';
import type { AgentMemory } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { withinTextLimit } from '../agent';
import { chatScope, scopeParams } from '../memory';
import { savedModelName } from '../model-state';
import { sourceDate } from '../composables/useMemorySource';
import MemoryScopePicker from './MemoryScopePicker.vue';
import Icon from './Icon.vue';
import MessageText from './MessageText.vue';
import Modal from './Modal.vue';

const props = defineProps<{chat: Chat; anchorId?: string; context: boolean; at?: number}>();
const emit = defineEmits<{close:[]}>();
const client = useClientStore();
const chatId = props.chat.chatId;
const model = computed(() => client.snapshot?.model);
const modelName = computed(() => savedModelName(model.value,model.value?.models?.learning));
const learning = computed(() => client.snapshot?.agent.learning);
const phase = ref<'select'|'running'|'review'|'stopped'>('select');
const mode = ref<SummaryFilter['mode']>(props.context ? 'context' : 'topic');
const query = ref(''), foundId = ref('');
const canSearch = computed(()=>!!query.value.trim() && withinTextLimit(query.value.trim(),160));
const category = ref<SummarySelection['category']>('experience');
const preview = shallowRef<SummaryPreview>();
const checked = ref<string[]>([]);
const rows = computed(() => preview.value?.messages ?? []);
const selected = computed(() => rows.value.filter(m => checked.value.includes(m.messageId)));
const large = computed(() => selected.value.reduce((sum,m)=>sum+m.bytes,0) > (preview.value?.maxBytes ?? 0));
const loading = ref(false), error = ref(''), requestId = ref('');
const note = shallowRef<AgentMemory>();
const draft = ref(''), scope = ref(chatScope(chatId));
const editable = computed(() => draft.value.trim() && withinTextLimit(draft.value.trim(),2000));
const stamp = (ms:number) => new Date(ms-new Date(ms).getTimezoneOffset()*60_000).toISOString().slice(0,16);
const end = props.at || Date.now();
const from = ref(stamp(end-3600_000)), to = ref(stamp(end));
let serial=0, closed=false;
onBeforeUnmount(() => {closed=true; serial++;});
const fingerprint = model.value?.fingerprint;
const session = client.snapshot?.connection.sessionId;
const permission = props.chat.permissionRevision;
const available = computed(() => client.canRunAgent && !client.snapshot?.runtime.paused && !client.snapshot?.runtime.sleeping
  && session===client.snapshot?.connection.sessionId && model.value?.fingerprint===fingerprint
  && props.chat.chatId===chatId && props.chat.permissionRevision===permission && props.chat.selected && !props.chat.paused
  && (props.chat.expiresAtMs===null || props.chat.expiresAtMs>client.now)
  && (!preview.value || !!client.snapshot?.readGrants.some(g=>g.grantId===preview.value?.grantId && g.decision==='allowed'
    && g.chatIds.includes(chatId) && (g.expiresAtMs===null || g.expiresAtMs>client.now))));
watch(available, ok=>{ if(!ok) emit('close'); });
watch(()=>client.snapshot?.data.bodyCount,(n,previous)=>{if((n??0)<(previous??0))emit('close');});
watch([from,to],()=>{if(mode.value==='range'){serial++;loading.value=false;preview.value=undefined;error.value='';}});
watch(query,()=>{if(mode.value==='search'){serial++;loading.value=false;preview.value=undefined;checked.value=[];error.value='';}});

async function load(next:SummaryFilter['mode'], match=''){
  mode.value=next; preview.value=undefined; checked.value=[]; error.value='';
  foundId.value=match;
  const n=++serial;
  if(next==='search' && !canSearch.value){loading.value=false;return;}
  const current=()=>!closed && serial===n && available.value;
  const filter:SummaryFilter = next==='search' ? {mode:'search',query:query.value.trim()}
    : next==='range' ? {mode:'range',fromMs:Date.parse(from.value),toMs:Date.parse(to.value)+59999}
    : next==='context' && props.anchorId ? {mode:'context',anchorId:props.anchorId}
    : {mode:'topic',...((match||props.anchorId)?{anchorId:match||props.anchorId}:{})};
  if(filter.mode==='range' && !(filter.fromMs>0 && filter.toMs>=filter.fromMs)){
    loading.value=false; error.value='请核对开始时间和结束时间。';return;
  }
  if(!available.value){error.value='请先核对会话读取权限和模型连接。';return;}
  loading.value=true;
  const get=()=>client.call('data.messages',{chatId,summary:filter},{isCurrent:current});
  let data=await get() as SummaryPreview|undefined;
  // One read may have crossed a collector update. Never repeat a model call.
  if(!data && current() && !client.error) data=await get() as SummaryPreview|undefined;
  if(!current())return;
  loading.value=false;
  if(!data || data.chatId!==chatId || data.modelFingerprint!==fingerprint || !Array.isArray(data.messages)){
    error.value='未能读取可总结的原文，请核对读取授权、模型和消息状态。';return;
  }
  preview.value=data;
  checked.value=next==='search' ? [] : data.messages.map(m=>m.messageId);
}
onMounted(()=>load(mode.value));

async function generate(){
  const p=preview.value;
  if(!p || !selected.value.length || large.value || !available.value || phase.value!=='select' || client.busy || learning.value?.running) return;
  const id=crypto.randomUUID();
  const selection:SummarySelection={id,chatId,category:category.value,scope:p.scope,grantId:p.grantId,
    samples:selected.value.map(m=>({id:m.messageId,hash:m.hash}))};
  error.value='';phase.value='running';
  const ok=await client.call('agent.learnNow',{modelFingerprint:p.modelFingerprint,selection});
  if(closed)return;
  if(!ok){phase.value='select';error.value='未能开始总结，请重新核对所选原文和授权。';return;}
  requestId.value=id;
}
watch([requestId,()=>learning.value?.running],async ([id,running])=>{
  if(!id || running || phase.value!=='running')return;
  const result=learning.value?.conversation;
  if(result?.id!==id || result.chatId!==chatId || result.status!=='completed' || !result.memoryId){
    phase.value='stopped';
    error.value=result?.id===id && result.reason || '本次总结已停止，请重新核对原文和授权。';
    return;
  }
  const memoryId=result.memoryId;
  const data=await client.call('memory.list',{section:'proposal',memoryId},{isCurrent:()=>!closed && available.value}) as AgentMemory|undefined;
  if(closed)return;
  if(data?.memoryId!==memoryId || data.chatId!==chatId || data.category!==category.value || !data.pending || data.disabled
    || data.source.type!=='conversation_summary' || JSON.stringify(data.source.messageIds)!==JSON.stringify(selected.value.map(m=>m.messageId))){
    phase.value='stopped'; error.value='请到「记忆」查看这条建议的最新状态。'; return;
  }
  note.value=data;draft.value=data.text;phase.value='review';
});

async function decide(action:'confirm'|'dismiss'){
  const memoryId=note.value?.memoryId;
  if(!memoryId || client.busy || !available.value || phase.value!=='review' || (action==='confirm'&&!editable.value))return;
  const changes=()=>({text:draft.value.trim(),category:category.value,...scopeParams(scope.value)});
  const seen=JSON.stringify(changes());
  const same=()=>!closed && !!available.value && memoryId===note.value?.memoryId && seen===JSON.stringify(changes());
  const version=client.snapshot?.data.proposalVersion;
  const canRetryDismiss=async()=>!!version && client.snapshot?.data.proposalVersion===version && same();
  const ok=await client.call('memory.manage',{memoryId,action,...(action==='confirm'?changes():{})},{canRetryConfirm:same,canRetryDismiss});
  if(ok){client.notify(action==='confirm'?'已写入记忆。':'已忽略这条建议。');emit('close');}
  else if(!closed)error.value=client.error||'未能保存，请核对这条建议。';
}
</script>

<template>
  <Modal :open="true" wide :title="phase==='review'?'核对记忆':'总结会话'" :description="chat.name+' · '+(chat.chatType==='group'?'群聊':'私聊')" @update:open="!$event && emit('close')">
    <section class="summary-panel">
      <template v-if="phase==='select'">
        <div class="summary-types" aria-label="总结类型">
          <button :aria-pressed="category==='experience'" @click="category='experience'"><Icon name="openbook"/><span>案例复盘<small>问题、原因、做法和结果</small></span></button>
          <button :aria-pressed="category==='knowledge'" @click="category='knowledge'"><Icon name="light"/><span>知识规则<small>适用条件、例外和依据</small></span></button>
        </div>
        <div class="summary-tools">
          <button :aria-pressed="mode==='topic' && !foundId" @click="load('topic')">当前话题</button>
          <button v-if="anchorId" :aria-pressed="mode==='context'" @click="load('context')">前后消息</button>
          <button :aria-pressed="mode==='range'" @click="load('range')">自选时间</button>
          <button :aria-pressed="mode==='search'||!!foundId" @click="load('search')">{{foundId?'返回查找':'查找往期案例'}}</button>
          <button v-if="rows.length && mode!=='search'" class="push" @click="checked=checked.length===rows.length?[]:rows.map(m=>m.messageId)">{{checked.length===rows.length?'取消全选':'全选'}}</button>
        </div>
        <div v-if="mode==='range'" class="summary-dates">
          <input v-model="from" type="datetime-local" aria-label="开始时间" class="vs-input">至
          <input v-model="to" type="datetime-local" aria-label="结束时间" class="vs-input">
          <button class="vs-button" @click="load('range')">查看原文</button>
        </div>
        <form v-if="mode==='search'" class="summary-dates" @submit.prevent="load('search')">
          <input class="vs-input" type="search" v-model="query" aria-label="查找本会话历史消息" placeholder="输入业务名、问题或报错，多个词用空格分开">
          <button class="vs-button" :disabled="!canSearch || loading">查找</button>
        </form>
        <div v-if="mode==='search' && rows.length" class="summary-rows" aria-label="本机查找结果">
          <button v-for="m of [...rows].reverse()" :key="m.messageId" class="summary-match" @click="load('topic',m.messageId)">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}</small><MessageText :text="m.text"/></span>
            <b>查看对话</b>
          </button>
        </div>
        <div v-else-if="rows.length" class="summary-rows" aria-label="选择消息">
          <label v-for="m of rows" :key="m.messageId">
            <input type="checkbox" v-model="checked" :value="m.messageId">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}} <b v-if="(foundId||anchorId)===m.messageId">选定消息</b></small><MessageText :text="m.text"/></span>
          </label>
        </div>
        <p v-if="loading">正在读取本机消息…</p>
        <p v-else-if="mode==='search'">{{query.trim() && !canSearch?'关键词最多 160 字节。':preview ? rows.length ? '找到 '+preview.total+' 条，点击消息查看相关对话。':'没有找到匹配的本机文字，试试其他关键词。':'只在本会话获准使用的本机文字中查找。'}}</p>
        <p v-else-if="preview && !rows.length">当前范围没有可用的文字消息，试试其他时间段。</p>
        <p v-else-if="preview && preview.total>rows.length">范围内有 {{preview.total}} 条，当前仅列出 {{rows.length}} 条。可缩小时间范围。</p>
        <p v-if="large" class="warning">所选文字较多，请减少勾选后再生成。</p>
        <p v-else-if="learning?.running">当前有总结正在进行，请稍候。</p>
        <p v-else>仅将勾选的本机文字、发言角色和时间交给 {{modelName}} 总结一次。图片内容不会发送。</p>
      </template>
      <div v-if="phase==='running'" class="summary-wait" role="status"><Icon name="wand"/>
        <strong>正在总结 {{selected.length}} 条消息…</strong><p>可以先关闭窗口，稍后在「记忆」里核对建议。</p>
      </div>
      <template v-if="phase==='review'">
        <div class="summary-caption">{{category==='experience'?'经验 · 案例复盘':'知识 · 规则'}}<small>确认写入前可修改</small></div>
        <textarea class="vs-input" v-model="draft" rows="8" aria-label="记忆内容" :disabled="client.busy"></textarea>
        <p v-if="!editable" class="warning">请输入有效内容，最多 2,000 字节。</p>
        <details><summary>查看选中的 {{selected.length}} 条原文</summary>
          <div class="summary-rows"><div v-for="m of selected" :key="m.messageId"><span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}</small><MessageText :text="m.text"/></span></div></div>
        </details>
        <p>关闭后仍可在「记忆」核对原建议。确认写入不会向会话发消息。</p>
      </template>
      <p v-if="error" class="warning" role="alert">{{error}}</p>
      <footer v-if="phase==='review'">
        <MemoryScopePicker v-model="scope" :chat-id="chatId" :category="category"/>
        <button class="vs-button push" :disabled="client.busy" @click="decide('dismiss')">忽略</button>
        <button class="vs-button vs-primary" :disabled="client.busy || !editable || !available" @click="decide('confirm')">确认写入</button>
      </footer>
      <footer v-else-if="phase!=='running'">
        <span v-if="phase==='select'">已选 {{selected.length}} 条</span>
        <button class="vs-button push" @click="emit('close')">{{phase==='stopped'?'关闭':'取消'}}</button>
        <button v-if="phase==='select'" class="vs-button vs-primary" :disabled="!selected.length || large || loading || client.busy || learning?.running || !available" @click="generate"><Icon name="wand"/>生成总结</button>
      </footer>
    </section>
  </Modal>
</template>
