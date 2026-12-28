<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { FocusAction, FocusItem, FocusPage, FocusSource } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { timeLabel } from '../conversation-history';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';
import MessageText from './MessageText.vue';
import Icon from './Icon.vue';

const props=defineProps<{chatId:string}>();
const emit=defineEmits<{configure:[chatId:string];pending:[chatId:string,taskId?:string]}>();
const client=useClientStore();
const busy = computed(() => client.busyFor('focus', {chatId:props.chatId}));
const focus=computed(()=>client.snapshot?.agent.focus);
const names=computed(()=>new Map(client.selectedChats.map(c=>[c.chatId,c.name])));
const ownerReplies=computed(()=>new Set(client.snapshot?.agent.policies.filter(p=>p.takenOver && !p.autoUntil).map(p=>p.chatId)));
function pendingReply(x:FocusItem) {
  const target=x.sources.at(-1);
  return target && client.queue.all.find(row=>row.chatId===x.chatId && row.task?.ownerReview!=='focus'
    && (row.task?.businessKey.startsWith('focus-reply:') || row.task?.businessKey.startsWith('inbox:'))
    && row.task.source.messageIds.includes(target))?.task?.taskId;
}
const rule=computed(()=>focus.value?.rules.find(r=>r.chatId===props.chatId));
const failedGroups=computed(()=>focus.value?.rules.filter(r=>r.failed>0).length);
const status=computed(()=>{
  if(!client.snapshot?.agent.enabled || client.snapshot.runtime.paused || client.snapshot.runtime.sleeping)
    return '代理已暂停，暂不分析新消息。';
  if(client.globalRead?.collectionPaused)return '收信已暂停。';
  const r=rule.value;
  if(r && (!r.active || r.until!=null && r.until<=client.now))return '关注已到期或授权不可用，请核对关注设置。';
  return r?.failed && !client.canRunAgent ? '请先检查飞书和模型连接。' : '';
});
const day=ref(''), days=ref<string[]>([]), items=ref<FocusItem[]>([]), more=ref(false), loading=ref(false);
const dayOptions=computed(()=>[
  {value:'',label:'动态与每日简报'},
  ...days.value.map(d=>({value:d,label:d})),
]);
const expanded=ref('');
const source=ref<FocusSource>(), failed=ref(false);
const labels={urgent:'紧急',important:'重要',info:'知悉'};
let generation=0,sourceGeneration=0;
async function load(extend=false){
  const token=++generation;
  const current=()=>generation===token;
  loading.value=true;failed.value=false;
  const result=await client.call('agent.focusList',{day:day.value,offset:extend?items.value.length:0,...(props.chatId?{chatId:props.chatId}:{})},{isCurrent:current}) as FocusPage|undefined;
  if(!current())return;
  loading.value=false;
  if(!result?.items){failed.value=true;return;}
  days.value=result.days;
  items.value=extend?[...items.value,...result.items]:result.items;
  more.value=result.more;
}
function closeSource(){sourceGeneration++;source.value=undefined;}
watch(()=>props.chatId,()=>{day.value='';});
watch([()=>client.snapshot?.connection.accountAlias,()=>props.chatId,day],()=>{expanded.value='';});
watch([()=>client.snapshot?.connection.accountAlias,()=>client.feishuReady,()=>focus.value?.version,()=>props.chatId,day,
  ()=>client.snapshot?.readGrants.map(g=>g.grantId+'-'+g.decision).join('/')],()=>{
  generation++;closeSource();items.value=[];more.value=false;
  if(client.feishuReady && focus.value?.rules.length)void load();
  else {days.value=[];loading.value=false;}
},{immediate:true});
async function original(itemId:string,at=day.value){
  const token=++sourceGeneration;
  const result=await client.call('agent.focusSource',{itemId,day:at},{isCurrent:()=>token===sourceGeneration}) as FocusSource|undefined;
  if(token===sourceGeneration&&result?.messages)source.value=result;
}
async function act(x:FocusItem,action:FocusAction){
  if(busy.value||day.value||action==='draft'&&(ownerReplies.value.has(x.chatId)||client.busyFor('chat',x)))return;
  const result=await client.call('agent.focusAction',{itemId:x.itemId,version:x.version,action},{focusChatId:x.chatId});
  if(!result)return;
  if(action==='draft'){client.notify('正在起草，发送前需逐条确认。');emit('pending',x.chatId,pendingReply(x));}
  else if(action==='useful'||action==='irrelevant')client.notify('反馈将用于该群后续分析。');
}
async function capture(x:FocusItem){
  const title=Array.from(x.title).slice(0,60).join('');
  if(await client.call('tasks.capture',{chatId:x.chatId,messageId:x.sources.at(-1)!,title}))client.notify('已加入任务。');
}
const timestamp=(at:number)=>new Date(at).toLocaleString('zh-CN',{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false});
</script>
<template>
  <section class="vc-thread focus-feed">
    <header class="detail-title" data-tauri-drag-region>
      <div class="identity"><h2 class="ellipsis">{{chatId?names.get(chatId):'全部关注'}}</h2>
        <small v-if="day">每日简报 · 当天各事项的最新进展</small>
        <small v-else-if="focus?.rules.length">{{chatId ? rule?.instruction || '综合关注' : '按重要程度排列'}}</small>
      </div>
      <ChoiceMenu v-if="day || days.length" v-model="day" class="briefs" label="查看每日简报"
        :options="dayOptions" :search="days.length>7?'搜索简报日期':undefined"/>
      <button v-if="chatId" class="plain" :disabled="!client.feishuReady" @click="emit('configure',chatId)"><Icon name="settings"/>关注设置</button>
    </header>
    <div class="feed-scroll">
      <p v-if="status" class="idle-note">{{status}}</p>
      <div v-if="rule?.failed" class="focus-failure">
        <div role="status" class="failure-info">
          <strong><Icon name="warning"/>{{rule.failed}} 条消息未完成分析</strong>
          <p v-if="rule.failure?.reason"><span v-if="rule.failed>1">最近一次 · </span>{{rule.failure.reason}}</p>
        </div>
        <div class="failure-actions">
          <button class="btn" :disabled="!!status||busy" title="重试可能消耗模型额度"
            @click="client.call('agent.focusManage',{chatId,action:'retry'})">重试分析</button>
          <button v-if="rule.failure?.diagnosticId" class="plain" aria-haspopup="dialog"
            @click="client.diagnostics={id:rule.failure.diagnosticId}">查看诊断</button>
        </div>
      </div>
      <p v-if="failed" class="idle-note">动态未能加载。<button class="plain" @click="load()">重新加载</button></p>
      <div v-if="!loading&&!failed&&!items.length&&!rule?.failed" class="empty">
        <template v-if="!chatId&&!day&&failedGroups">
          <Icon name="warning"/>
          <strong>{{failedGroups}} 个群有消息未完成分析</strong>
          <p>选择对应的群查看分析状态。</p>
        </template>
        <template v-else>
          <Icon name="messages"/>
          <strong>{{focus?.rules.length?'暂无关注动态':'还没有关注群聊'}}</strong>
          <p>{{focus?.rules.length?'有重要进展时会显示在这里。':'从左下角添加关注群，即使没有 @ 你，也能看到重要进展。'}}</p>
        </template>
      </div>
      <article v-for="x in items" :key="x.itemId" :class="{muted:x.ignored}" class="focus-item">
        <div class="meta">
          <span :class="['priority',x.level]">{{labels[x.level]}}</span>
          <span v-if="!chatId" class="ellipsis">{{names.get(x.chatId)}}</span>
          <span v-if="x.status==='resolved'" class="resolved">已解决</span>
          <span v-else-if="x.tracking">跟踪中</span>
          <span v-if="!day&&x.seen">{{x.ignored?'已忽略':'已知悉'}}</span>
          <time>{{timeLabel(x.at,true)}}</time>
        </div>
        <h3>{{x.title}}</h3>
        <p>{{x.summary}}</p>
        <details v-if="!x.ignored">
          <summary>关注原因与建议</summary>
          <p>{{x.reason}}</p><p>{{x.suggestion}}</p>
        </details>
        <button v-for="other in x.related" :key="other.itemId" class="relation" @click="original(other.itemId,'')">相关群 · {{names.get(other.chatId)}}　{{other.title}}</button>
        <div class="focus-actions">
          <button class="plain" @click="original(x.itemId)">查看原文 · {{x.sources.length}}</button>
          <template v-if="!day&&!x.ignored">
            <button v-if="!x.seen" class="plain" :disabled="busy" @click="act(x,'seen')">已知悉</button>
            <span v-if="ownerReplies.has(x.chatId)">由你回复</span>
            <button v-else-if="pendingReply(x)" class="plain" @click="emit('pending',x.chatId,pendingReply(x))">查看待处理</button>
            <button v-else class="plain" :disabled="busy||client.busyFor('chat',x)||!!status||!client.inReplyScope('group')||!focus?.rules.find(r=>r.chatId===x.chatId)?.active" @click="act(x,'draft')">起草回复</button>
            <button class="plain more-actions" :aria-expanded="expanded===x.itemId" @click="expanded=expanded===x.itemId?'':x.itemId">更多<Icon name="down"/></button>
          </template>
          <button v-else-if="!day" class="plain" :disabled="busy" @click="act(x,'restore')">恢复关注</button>
        </div>
        <div v-if="!day&&!x.ignored&&expanded===x.itemId" class="focus-actions feedback">
          <button :disabled="busy" @click="act(x,'track')">{{x.tracking?'停止跟踪':'继续关注'}}</button>
          <button :disabled="busy || client.busyFor('chat', x)" @click="capture(x)">加入任务</button>
          <button v-for="k in (['useful','irrelevant'] as const)" :key="k" :aria-pressed="x.feedback===k" :disabled="busy" @click="act(x,k)">{{k==='useful'?'有用':'不相关'}}</button>
          <button :disabled="busy" @click="act(x,'ignore')">忽略此类动态</button>
        </div>
      </article>
      <button v-if="more" class="plain" :disabled="loading" @click="load(true)">显示更多</button>
    </div>
    <Modal v-if="source" :open="true" wide :title="source.item.title" :description="names.get(source.item.chatId)" @update:open="closeSource">
      <div class="focus-sources">
        <p v-if="source.messages.length<source.item.sources.length">部分原文已撤回或删除。</p>
        <article v-for="m in source.messages" :key="m.messageId">
          <time>{{m.sender}} · {{timestamp(m.createTimeMs)}}</time><p><MessageText :text="m.text" :preview="m.truncated"/>{{m.truncated?"…（原文较长，仅展示前 2400 字）":""}}</p>
        </article>
      </div>
    </Modal>
  </section>
</template>
<style scoped>
.focus-feed .briefs {width:170px;flex-shrink:0}
.focus-feed .identity small {display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
#vesivo-ui .focus-feed .briefs :deep(.choose) {height:35px}
.feed-scroll {overflow:auto;padding:0 var(--g) 32px;flex:1;min-height:0;scrollbar-width:thin}
.feed-scroll:has(.empty) {display:flex;flex-direction:column}
.feed-scroll .empty {min-height:260px}
.focus-failure {display:flex;align-items:center;flex-wrap:wrap;gap:9px 16px;margin:14px 0;padding:13px 15px;background:var(--vs-amber-tint);border-radius:10px;font-size:13px}
.failure-info {flex:1 1 230px;min-width:0;overflow-wrap:anywhere}
.failure-info strong {display:flex;align-items:center;gap:7px;font-size:14px;font-weight:600;color:var(--focus-warning)}
#vesivo-ui .failure-info p {margin-top:5px;color:var(--secondary);line-height:1.6}
.failure-actions {display:flex;align-items:center;flex-wrap:wrap;gap:6px}
#vesivo-ui .focus-failure .btn,#vesivo-ui .focus-failure .plain {color:var(--blue);height:32px}
.focus-item {padding:22px 0;border-bottom:1px solid var(--line);overflow-wrap:anywhere}
.focus-item.muted {opacity:.68}
#vesivo-ui .focus-item h3 {margin:8px 0 5px;font-size:16px;font-weight:600;color:var(--ink)}
#vesivo-ui .focus-item p,.focus-sources p,.feed-scroll .empty p {font-size:14px;line-height:1.7;color:var(--secondary);white-space:pre-wrap;margin:4px 0}
.meta,.focus-actions {display:flex;align-items:center;gap:10px;color:var(--muted);font-size:12px}
.meta>*:not(.ellipsis) {flex-shrink:0}
.meta time {margin-left:auto}
.priority,.resolved {color:var(--blue);font-weight:600}
.priority.urgent {color:var(--vs-danger,#c04437)}
.priority.important {color:var(--gold)}
.resolved {color:var(--green)}
.focus-item details {margin-top:9px;font-size:13px;color:var(--secondary)}
.focus-item summary {cursor:pointer}
#vesivo-ui .focus-item details p {font-size:13px}
.focus-actions {flex-wrap:wrap;margin-top:12px;gap:5px 14px}
#vesivo-ui .focus-item .plain {color:var(--blue);font-size:13px;padding:3px 0}
#vesivo-ui .focus-item .more-actions {gap:2px;color:var(--secondary)}
#vesivo-ui .focus-item .more-actions svg {height:14px;width:14px}
.more-actions[aria-expanded=true] svg {transform:rotate(180deg)}
.feedback {padding:8px 12px;background:var(--soft);border-radius:8px;gap:5px 18px}
.feedback button,.relation {font-size:12px;color:var(--muted);background:transparent;border:0;padding:0;text-align:left}
.feedback button[aria-pressed=true],.feedback button:hover,.relation {color:var(--strong)}
.feedback button[aria-pressed=true] {font-weight:650;text-decoration:underline}
.relation {display:block;margin-top:12px}
.focus-sources {max-height:52vh;overflow:auto;overflow-wrap:anywhere}
.focus-sources article {border-top:1px solid var(--line);padding:12px 0}
.focus-sources time {font-size:12px;color:var(--muted)}
@media(max-width:1020px){.focus-feed .briefs {width:142px}}
</style>
