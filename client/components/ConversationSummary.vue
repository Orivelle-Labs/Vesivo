<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { Chat, SummaryFilter, SummaryPreview, SummarySelection } from '../../shared/ipc';
import type { AgentMemory } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { withinTextLimit } from '../agent';
import { chatScope, scopeParams } from '../memory';
import { savedModelName } from '../model-state';
import { sourceDate } from '../composables/useMemorySource';
import MemoryScopePicker from './MemoryScopePicker.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import Icon from './Icon.vue';
import MessageText from './MessageText.vue';
import Modal from './Modal.vue';

const props = defineProps<{chat: Chat; anchorId?: string; at?: number}>();
const emit = defineEmits<{close:[]}>();
const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const chatId = props.chat.chatId;
const model = computed(() => client.snapshot?.model);
const modelName = computed(() => savedModelName(model.value,model.value?.models?.learning));
const learning = computed(() => client.snapshot?.agent.learning);
const phase = ref<'select'|'running'|'review'|'stopped'>('select');
const tab = ref<'current'|'find'>('current');
const query = ref(''), foundId = ref(''), useDates = ref(false);
const searchField = ref<HTMLInputElement>();
const finding = computed(()=>tab.value==='find' && !foundId.value);
const keywords = computed(()=>query.value.trim());
const queryTooLong = computed(()=>!!keywords.value && !withinTextLimit(keywords.value,160));
const canSearch = computed(()=>!queryTooLong.value && (!!keywords.value || useDates.value));
const categories = [{value:'experience',label:'经验'},{value:'knowledge',label:'知识'}] as const;
const category = ref<(typeof categories)[number]['value']>('experience');
const preview = shallowRef<SummaryPreview>();
const checked = ref<string[]>([]);
const rows = computed(() => preview.value?.messages ?? []);
const showingHits = computed(()=>finding.value && !!keywords.value);
const canSelect = computed(()=>!showingHits.value && rows.value.length>0);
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
function clearPreview(){
  serial++;loading.value=false;preview.value=undefined;checked.value=[];error.value='';
}
watch([query,useDates,from,to],()=>{if(finding.value)clearPreview();},{flush:'sync'});

async function load(filter:SummaryFilter){
  clearPreview();
  const n=serial;
  const current=()=>!closed && serial===n && available.value;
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
  checked.value=filter.mode==='search' ? [] : data.messages.map(m=>m.messageId);
}
function currentConversation(){
  if(tab.value==='current' && (loading.value || preview.value))return;
  tab.value='current'; foundId.value='';
  return load({mode:'topic',...(props.anchorId?{anchorId:props.anchorId}:{})});
}
function openFinder(){
  if(!finding.value){
    tab.value='find';foundId.value='';
    clearPreview();
    if(canSearch.value) search();
  }
  void nextTick(()=>searchField.value?.focus());
}
function search(anchorId=''){
  if(!canSearch.value || loading.value)return;
  const dates=useDates.value?{fromMs:Date.parse(from.value),toMs:Date.parse(to.value)+59999}:undefined;
  if(dates && !(dates.fromMs>0 && dates.toMs>=dates.fromMs)){
    clearPreview();error.value='请核对开始时间和结束时间。';return;
  }
  foundId.value=anchorId;
  if(anchorId) return load({mode:'topic',anchorId,...dates});
  if(keywords.value) return load({mode:'search',query:keywords.value,...dates});
  if(dates) return load({mode:'range',...dates});
}
onMounted(currentConversation);

async function generate(){
  const p=preview.value;
  if(!p || !canSelect.value || !selected.value.length || large.value || !available.value || phase.value!=='select' || busy.value || learning.value?.running) return;
  const id=crypto.randomUUID();
  const selection:SummarySelection={id,chatId,category:'auto',scope:p.scope,grantId:p.grantId,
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
  if(data?.memoryId!==memoryId || data.chatId!==chatId || (data.category!=='experience' && data.category!=='knowledge') || !data.pending || data.disabled
    || data.source.type!=='conversation_summary' || JSON.stringify(data.source.messageIds)!==JSON.stringify(selected.value.map(m=>m.messageId))){
    phase.value='stopped'; error.value='请到「记忆」查看这条建议的最新状态。'; return;
  }
  note.value=data;category.value=data.category;draft.value=data.text;phase.value='review';
});

async function decide(action:'confirm'|'dismiss'){
  const memoryId=note.value?.memoryId;
  if(!memoryId || busy.value || !available.value || phase.value!=='review' || (action==='confirm'&&!editable.value))return;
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
        <div class="summary-tools">
          <div class="summary-tabs" role="group" aria-label="消息范围">
            <button :aria-pressed="tab==='current'" @click="currentConversation"><Icon name="messages"/>当前对话</button>
            <button :aria-pressed="tab==='find'" @click="openFinder"><Icon name="search"/>查找消息</button>
          </div>
          <button v-if="foundId" @click="openFinder">返回结果</button>
          <button v-if="canSelect" class="push" @click="checked=checked.length===rows.length?[]:rows.map(m=>m.messageId)">{{checked.length===rows.length?'取消全选':'全选'}}</button>
        </div>
        <form v-if="finding" class="summary-finder" @submit.prevent="search()">
          <div class="summary-dates">
            <input ref="searchField" class="vs-input" type="search" v-model="query" aria-label="查找本会话历史消息" placeholder="输入关键词，多个词用空格分开">
            <button class="vs-button" type="button" :aria-expanded="useDates" @click="useDates=!useDates"><Icon name="calendar"/>时间范围</button>
            <button type="submit" class="vs-button" :class="{'vs-primary':!canSelect}" :disabled="!canSearch || loading">查找</button>
          </div>
          <div v-if="useDates" class="summary-dates">
            <input v-model="from" type="datetime-local" aria-label="开始时间" class="vs-input">至
            <input v-model="to" type="datetime-local" aria-label="结束时间" class="vs-input">
          </div>
        </form>
        <div v-if="showingHits && rows.length" class="summary-rows" aria-label="本机查找结果">
          <button v-for="m of [...rows].reverse()" :key="m.messageId" class="summary-match" @click="search(m.messageId)">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}</small><MessageText :text="m.text"/></span>
            <b>查看对话</b>
          </button>
        </div>
        <div v-else-if="rows.length" class="summary-rows" aria-label="选择消息">
          <label v-for="m of rows" :key="m.messageId">
            <input type="checkbox" v-model="checked" :value="m.messageId">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}} <b v-if="(tab==='current'?anchorId:foundId)===m.messageId">选定消息</b></small><MessageText :text="m.text"/></span>
          </label>
        </div>
        <p v-if="loading">正在读取本机消息…</p>
        <p v-else-if="finding && queryTooLong" class="warning">关键词最多 160 字节。</p>
        <p v-else-if="finding && !preview && !error">在本会话的本机消息中，按关键词、时间范围或两者一起查找。</p>
        <p v-else-if="preview && !rows.length">{{finding?'没有找到匹配的消息，试试其他关键词或时间范围。':'当前没有可用的文字消息，可通过「查找消息」选择其他对话。'}}</p>
        <p v-else-if="preview && preview.total>rows.length">共 {{preview.total}} 条，当前列出 {{rows.length}} 条。可缩小时间范围。</p>
        <p v-else-if="showingHits && rows.length">找到 {{rows.length}} 条消息，点「查看对话」选择要总结的原文。</p>
        <p v-if="large" class="warning">所选文字较多，请减少勾选后再生成。</p>
        <p v-else-if="learning?.running">当前有总结正在进行，请稍候。</p>
        <p v-else-if="canSelect">只把勾选的文字、发言角色和时间交给 {{modelName}} 总结一次，确认后才写入记忆。</p>
      </template>
      <div v-if="phase==='running'" class="summary-wait" role="status"><Icon name="wand"/>
        <strong>正在总结 {{selected.length}} 条消息…</strong><p>可以先关闭窗口，稍后在「记忆」里核对建议。</p>
      </div>
      <template v-if="phase==='review'">
        <div class="summary-caption">
          <label for="summary-kind">记忆类型</label>
          <ChoiceMenu id="summary-kind" v-model="category" label="记忆类型" :options="categories" :disabled="busy"/>
          <small>{{category==='experience'?'这次如何处理、结果如何':'哪些规则适用、有哪些例外'}}</small>
        </div>
        <textarea class="vs-input" v-model="draft" rows="8" aria-label="记忆内容" :disabled="busy"></textarea>
        <p v-if="!editable" class="warning">请输入有效内容，最多 2,000 字节。</p>
        <details><summary>查看选中的 {{selected.length}} 条原文</summary>
          <div class="summary-rows"><div v-for="m of selected" :key="m.messageId"><span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}</small><MessageText :text="m.text"/></span></div></div>
        </details>
        <p>关闭后仍可在「记忆」核对原建议。确认写入不会向会话发消息。</p>
      </template>
      <p v-if="error" class="warning" role="alert">{{error}}</p>
      <footer v-if="phase==='review'">
        <MemoryScopePicker v-model="scope" :chat-id="chatId" :category="category"/>
        <button class="vs-button push" :disabled="busy" @click="decide('dismiss')">忽略</button>
        <button class="vs-button vs-primary" :disabled="busy || !editable || !available" @click="decide('confirm')">确认写入</button>
      </footer>
      <footer v-else-if="phase==='stopped' || phase==='select' && (canSelect || !finding)">
        <span v-if="phase==='select'">已选 {{selected.length}} 条</span>
        <button class="vs-button push" @click="emit('close')">{{phase==='stopped'?'关闭':'取消'}}</button>
        <button v-if="phase==='select'" class="vs-button vs-primary" :disabled="!selected.length || large || loading || busy || learning?.running || !available" @click="generate"><Icon name="wand"/>生成总结</button>
      </footer>
    </section>
  </Modal>
</template>
