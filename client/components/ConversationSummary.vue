<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { Chat, SummaryFilter, SummaryPreview, SummaryRow, SummarySelection } from '../../shared/ipc';
import type { AgentMemory, RelatedMemory, SummaryProposal } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { withinTextLimit } from '../agent';
import { chatKind, threadName, threadOptions } from '../conversations';
import { canUseGlobal, memoryOptions, memoryTypes, proposalScope, scopeParams, relationHint,
  knowledgeChanges, knowledgeDraft, knowledgeTypes, type KnowledgeDraft, type MemoryScope } from '../memory';
import KnowledgeFields from './KnowledgeFields.vue';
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
const submitting = ref(false);
const busy = computed(() => submitting.value || client.busyFor('memory'));
const chatId = props.chat.chatId;
const model = computed(() => client.snapshot?.model);
const modelName = computed(() => savedModelName(model.value,model.value?.models?.learning));
const learning = computed(() => client.snapshot?.agent.learning);
const phase = ref<'select'|'running'|'review'|'empty'|'stopped'>('select');
const tab = ref<'current'|'find'>('current');
const query = ref(''), foundId = ref(''), useDates = ref(false);
const searchField = ref<HTMLInputElement>();
const finding = computed(()=>tab.value==='find' && !foundId.value);
const keywords = computed(()=>query.value.trim());
const queryTooLong = computed(()=>!!keywords.value && !withinTextLimit(keywords.value,160));
const canSearch = computed(()=>!queryTooLong.value && (!!keywords.value || useDates.value));
const preview = shallowRef<SummaryPreview>();
const checked = ref<string[]>([]);
const allRows = computed(() => preview.value?.messages ?? []);
const showingHits = computed(()=>finding.value && !!keywords.value);
const topics = computed(() => threadOptions(allRows.value));
const thread = ref('');
const rows = computed(() => showingHits.value ? allRows.value : allRows.value.filter(m=>(m.threadId ?? '')===thread.value));
function chooseThread(id:string) {
  thread.value=id;
  // Choosing a topic or a search hit grants no permission to send an image.
  checked.value=rows.value.filter(m=>!m.imageCount).map(m=>m.messageId);
}
const canSelect = computed(()=>!showingHits.value && rows.value.length>0);
const selected = computed(() => rows.value.filter(m => checked.value.includes(m.messageId)));
const hasImages = computed(()=>rows.value.some(m=>m.imageCount));
const imageCount = computed(()=>selected.value.reduce((n,m)=>n+(m.imageCount??0),0));
const tooManyImages = computed(()=>preview.value?.maxImages!=null && imageCount.value>preview.value.maxImages);
const large = computed(() => selected.value.reduce((sum,m)=>sum+m.bytes,0) > (preview.value?.maxBytes ?? 0));
const loading = ref(false), error = ref(''), emptyReason = ref('');
const pending = shallowRef<{id:string; messages:SummaryRow[]}>();
type Review = {
  memoryId:string; category:AgentMemory['category']; draft:string; scope:MemoryScope;
  sources:SummaryRow[]; original:string; version?:string; knowledge:KnowledgeDraft; relatedMemory?:RelatedMemory;
};
function tabLabel(item:Review) {
  const type=item.knowledge.knowledgeType??item.knowledge.original.knowledgeType;
  return item.category==='knowledge'&&type?knowledgeTypes[type]:memoryTypes[item.category].label;
}
const reviews = ref<Review[]>([]), index = ref(0);
const current = computed(() => reviews.value[index.value]);
const editor = ref<HTMLTextAreaElement>();
const editable = computed(() => current.value?.draft.trim() && withinTextLimit(current.value.draft.trim(),2000));
const stamp = (ms:number) => new Date(ms-new Date(ms).getTimezoneOffset()*60_000).toISOString().slice(0,16);
const end = props.at || Date.now();
const from = ref(stamp(end-3600_000)), to = ref(stamp(end));
let serial=0, closed=false;
onBeforeUnmount(() => {closed=true; serial++;});
const fingerprint = model.value?.fingerprint;
const session = client.snapshot?.connection.sessionId, account = client.snapshot?.connection.accountAlias;
const permission = props.chat.permissionRevision;
const available = computed(() => client.canRunAgent && !client.snapshot?.runtime.paused && !client.snapshot?.runtime.sleeping
  && account===client.snapshot?.connection.accountAlias && session===client.snapshot?.connection.sessionId && model.value?.fingerprint===fingerprint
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
  if(!data || data.chatId!==chatId || data.modelFingerprint!==fingerprint || !Array.isArray(data.messages)
    || !data.messages.every(m=>(m.imageCount===undefined || m.imageCount===0) && m.imageHash===undefined
      || Number.isSafeInteger(m.imageCount) && (m.imageCount??0)>0 && typeof m.imageHash==='string' && /^[a-f0-9]{64}$/i.test(m.imageHash))){
    error.value='未能读取可总结的原文，请核对读取授权、模型和消息状态。';return;
  }
  preview.value=data;
  if(filter.mode!=='search'){
    const anchor='anchorId' in filter && filter.anchorId ? data.messages.find(m=>m.messageId===filter.anchorId) : data.messages.at(-1);
    if(!anchor && data.messages.length){preview.value=undefined;error.value='未能核对选定的原消息，请重新选择。';return;}
    chooseThread(anchor?.threadId ?? '');
  }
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
  if(!p || !canSelect.value || !selected.value.length || selected.value.length!==checked.value.length
      || large.value || tooManyImages.value || !available.value || phase.value!=='select' || busy.value || learning.value?.running) return;
  const id=crypto.randomUUID(), messages=selected.value;
  const selection:SummarySelection={id,chatId,scope:p.scope,grantId:p.grantId,
    samples:messages.map(m=>({id:m.messageId,hash:m.hash,...(m.imageCount?{imageCount:m.imageCount,imageHash:m.imageHash}:{})}))};
  error.value='';phase.value='running';
  const ok=await client.call('agent.learnNow',{modelFingerprint:p.modelFingerprint,selection});
  if(closed || !available.value)return;
  if(!ok){phase.value='select';error.value='未能开始总结，请重新核对所选原文和授权。';return;}
  pending.value={id,messages};
}

// Bind every citation to the submitted selection, never to the unfiltered preview.
function validProposals(items:SummaryProposal[], count:number) {
  return Array.isArray(items) && items.length<=6 && items.every((p,i) =>
    typeof p?.memoryId==='string' && !!p.memoryId && items.findIndex(m=>m?.memoryId===p.memoryId)===i
    && (p.category==='knowledge' || p.category==='preference' && i===items.length-1)
    && Array.isArray(p.indices) && p.indices.length>0
    && p.indices.every((n,j)=>Number.isInteger(n) && n>=0 && n<count && (!j || n>p.indices[j-1]))
  );
}
async function readProposal(memoryId:string) {
  const data=await client.call('memory.list',{section:'proposal',memoryId},
    {isCurrent:()=>!closed && available.value}) as (AgentMemory & {version?:string})|undefined;
  if(data?.memoryId!==memoryId || data.chatId!==chatId || data.pending!==true || data.disabled
    || typeof data.text!=='string' || !data.text.trim()
    || data.source?.type!=='conversation_summary' || !Array.isArray(data.allowedChatIds)) return;
  const {version,...note}=data;
  return {note,version,original:JSON.stringify(note)};
}
watch([pending,()=>learning.value?.running],async ([run,running])=>{
  if(!run || running || closed || !available.value || phase.value!=='running')return;
  pending.value=undefined;
  const result=learning.value?.conversation;
  if(result?.id!==run.id || result.chatId!==chatId || result.status!=='completed' || !validProposals(result.proposals,run.messages.length)){
    phase.value='stopped';
    error.value=result?.id===run.id && result.chatId===chatId && result.reason || '本次总结已停止，请重新核对原文和授权。';
    return;
  }
  if(!result.proposals.length){
    emptyReason.value=result.reason || '这次没有需要新增的记忆。';
    phase.value='empty';
    return;
  }
  const drafts:Review[]=[];
  for (const proposal of result.proposals) {
    const row=await readProposal(proposal.memoryId);
    if(closed || !available.value)return;
    const sources=proposal.indices.map(i=>run.messages[i]);
    if(!row || row.note.category!==proposal.category
      || JSON.stringify(row.note.source.messageIds)!==JSON.stringify(sources.map(m=>m.messageId))){
      error.value='建议已变化，请到「记忆」核对最新内容。';
      continue;
    }
    drafts.push({memoryId:proposal.memoryId,category:proposal.category,draft:row.note.text,
      knowledge:knowledgeDraft(row.note),relatedMemory:row.note.relatedMemory,
      sources,scope:proposalScope(row.note),original:row.original,version:row.version});
  }
  reviews.value=drafts;
  phase.value=drafts.length?'review':'stopped';
});

function choose(i:number){
  if(busy.value || !reviews.value[i])return;
  index.value=i;
  error.value='';
}
async function decide(action:'confirm'|'dismiss'){
  const item=current.value;
  if(!item || closed || busy.value || !available.value || phase.value!=='review')return;
  if(action==='confirm' && (!editable.value || item.scope.scope==='global' && !canUseGlobal(item.category)))return;
  const changes=()=>({text:item.draft.trim(),category:item.category,...scopeParams(item.scope),
    ...knowledgeChanges(item.category,item.knowledge,item.draft)});
  const seen=JSON.stringify(changes());
  const same=()=>!closed && !!available.value && current.value===item && seen===JSON.stringify(changes());
  submitting.value=true;
  error.value='';
  try {
    // Deciding the sibling advances the queue version. Re-read only this
    // original when the list changed, without replacing either local draft.
    const version=client.snapshot?.data.proposalVersion;
    if(!version || version!==item.version){
      const row=await readProposal(item.memoryId);
      if(!same())return;
      if(row?.original!==item.original || row.version!==client.snapshot?.data.proposalVersion){
        error.value='建议已变化，请到「记忆」核对最新内容。';
        return;
      }
    }
    const canRetryDismiss=async()=>!!version && client.snapshot?.data.proposalVersion===version && same();
    const ok=await client.call('memory.manage',{memoryId:item.memoryId,action,...(action==='confirm'?changes():{})},
      {canRetryConfirm:same,canRetryDismiss});
    if(closed || !available.value || current.value!==item)return;
    if(!ok){error.value=client.error||'未能保存，请核对这条建议。';return;}
    client.notify(action==='confirm'?'已写入记忆。':'已忽略这条建议。');
    reviews.value.splice(index.value,1);
    index.value=0;
    if(!reviews.value.length)emit('close');
    else void nextTick(()=>editor.value?.focus());
  } finally {
    submitting.value=false;
  }
}
</script>

<template>
  <Modal :open="true" wide :title="phase==='review'?'核对记忆':'总结会话'" :description="chat.name+' · '+chatKind(chat)" @update:open="!$event && emit('close')">
    <section class="summary-panel">
      <template v-if="phase==='select'">
        <div class="summary-tools">
          <div class="summary-tabs" role="group" aria-label="消息范围">
            <button :aria-pressed="tab==='current'" @click="currentConversation"><Icon name="messages"/>当前对话</button>
            <button :aria-pressed="tab==='find'" @click="openFinder"><Icon name="search"/>查找消息</button>
          </div>
          <button v-if="foundId" @click="openFinder">返回结果</button>
          <button v-if="canSelect" class="push" @click="checked=checked.length===rows.length?[]:rows.map(m=>m.messageId)">{{checked.length===rows.length?'取消全选':hasImages?'全选（含图片）':'全选'}}</button>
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
        <div v-if="!showingHits && topics.length>1" class="summary-scope">
          <small>一次只总结一个话题或普通消息。</small>
          <ChoiceMenu label="选择总结范围" :model-value="thread" :options="topics" :disabled="busy || loading" @update:model-value="chooseThread"/>
        </div>
        <small v-else-if="!showingHits && thread && rows.length">仅总结话题「{{topics[0]?.label}}」内的消息</small>
        <div v-if="showingHits && rows.length" class="summary-rows" aria-label="本机查找结果">
          <button v-for="m of [...rows].reverse()" :key="m.messageId" class="summary-match" @click="search(m.messageId)">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}<template v-if="m.threadId"> · {{threadName(m.threadId,m.threadTitle)}}</template></small><MessageText :text="m.text"/></span>
            <b>查看对话</b>
          </button>
        </div>
        <div v-else-if="rows.length" class="summary-rows" aria-label="选择消息">
          <label v-for="m of rows" :key="m.messageId">
            <input type="checkbox" v-model="checked" :value="m.messageId">
            <span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}<b v-if="m.imageCount">含 {{m.imageCount}} 张图片</b><b v-if="(tab==='current'?anchorId:foundId)===m.messageId">选定消息</b></small><MessageText :text="m.text"/></span>
          </label>
        </div>
        <p v-if="loading">正在读取本机消息…</p>
        <p v-else-if="finding && queryTooLong" class="warning">关键词最多 160 字节。</p>
        <p v-else-if="finding && !preview && !error">在本会话的本机消息中，按关键词、时间范围或两者一起查找。</p>
        <p v-else-if="preview && !rows.length">{{finding?'没有找到匹配的消息，试试其他关键词或时间范围。':'当前没有可用的消息，可通过「查找消息」选择其他对话。'}}</p>
        <p v-else-if="preview && preview.total>allRows.length">共 {{preview.total}} 条，已加载 {{allRows.length}} 条。可缩小时间范围。</p>
        <p v-else-if="showingHits && rows.length">找到 {{rows.length}} 条消息，点「查看对话」选择要总结的原文。</p>
        <p v-if="tooManyImages" class="warning" role="alert">本次读取许可最多支持 {{preview?.maxImages}} 张图片，请减少勾选。</p>
        <p v-else-if="large" class="warning">所选文字较多，请减少勾选后再生成。</p>
        <p v-else-if="learning?.running">当前有总结正在进行，请稍候。</p>
        <p v-else-if="canSelect" aria-live="polite"><template v-if="hasImages && !imageCount">图片默认不选，勾选后会一并交给模型。</template>本次只将勾选的文字、<template v-if="imageCount"><strong>{{imageCount}} 张图片、</strong></template>发言角色和时间交给 {{modelName}} 总结，确认后才写入记忆。</p>
      </template>
      <div v-if="phase==='running'" class="summary-wait" role="status"><Icon name="wand"/>
        <strong>正在总结 {{selected.length}} 条消息…</strong><p>可以先关闭窗口，稍后在「记忆」里核对建议。</p>
      </div>
      <p v-if="phase==='empty'" role="status">{{emptyReason}}</p>
      <template v-if="phase==='review' && current">
        <div v-if="reviews.length>1" class="summary-tools">
          <div class="summary-tabs" role="group" aria-label="待核对建议">
            <button v-for="(item,i) in reviews" :key="item.memoryId" :aria-pressed="index===i"
              :disabled="busy" @click="choose(i)">
              <Icon :name="memoryTypes[item.category].icon"/>{{i+1}} · {{tabLabel(item)}}
            </button>
          </div>
          <small>请分别确认或忽略</small>
        </div>
        <span class="sr-only" aria-live="polite">待核对 {{reviews.length}} 条，当前为{{memoryTypes[current.category].label}}</span>
        <textarea :key="'text-'+current.memoryId" ref="editor" class="vs-input" v-model="current.draft" rows="7" aria-label="记忆内容" :disabled="busy"></textarea>
        <p v-if="!editable" class="warning">请输入有效内容，最多 2,000 字节。</p>
        <KnowledgeFields v-if="current.category==='knowledge'" :key="'knowledge-'+current.memoryId"
          v-model="current.knowledge" :text="current.draft" :disabled="busy"/>
        <p v-if="current.relatedMemory && current.category==='knowledge'" class="warning">{{relationHint(current.relatedMemory)}}</p>
        <details :key="'quotes-'+current.memoryId"><summary>查看本条引用的 {{current.sources.length}} 条原文</summary>
          <div class="summary-rows"><div v-for="m of current.sources" :key="m.messageId"><span><small>{{m.senderName}} · {{sourceDate(m.createTimeMs)}}<b v-if="m.imageCount">含 {{m.imageCount}} 张图片</b></small><MessageText :text="m.text"/></span></div></div>
        </details>
        <p>关闭后仍可在「记忆」核对未处理的原建议。确认写入不会向会话发消息。</p>
      </template>
      <p v-if="error" class="warning" role="alert">{{error}}</p>
      <footer v-if="phase==='review' && current" :key="current.memoryId" class="summary-caption" :inert="submitting">
        <ChoiceMenu id="summary-kind" v-model="current.category" label="记忆类型" :options="memoryOptions" :disabled="busy"/>
        <MemoryScopePicker v-model="current.scope" :chat-id="chatId" :category="current.category"/>
        <button class="vs-button push" :disabled="busy" @click="decide('dismiss')">忽略</button>
        <button class="vs-button vs-primary" :disabled="busy || !editable || !available" @click="decide('confirm')">确认写入</button>
      </footer>
      <footer v-else-if="phase==='stopped' || phase==='empty' || phase==='select' && (canSelect || !finding)">
        <span v-if="phase==='select'">已选 {{selected.length}} 条<template v-if="imageCount">，含 {{imageCount}} 张图片</template></span>
        <button class="vs-button push" @click="emit('close')">{{phase==='select'?'取消':'完成'}}</button>
        <button v-if="phase==='select'" class="vs-button vs-primary" :disabled="!selected.length || large || tooManyImages || loading || busy || learning?.running || !available" @click="generate"><Icon name="wand"/>生成总结</button>
      </footer>
    </section>
  </Modal>
</template>
