<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue';
import {
  DialogDescription, DropdownMenuContent, DropdownMenuItem, DropdownMenuPortal,
  DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuRoot, DropdownMenuSeparator, DropdownMenuTrigger,
} from 'reka-ui';
import type { FocusAction, FocusItem, FocusPage, FocusSource } from '../../shared/agent';
import { useClientStore } from '../stores/client';
import { day as messageDay, timeLabel } from '../conversation-history';
import ChoiceMenu from './ChoiceMenu.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import Modal from './Modal.vue';
import MessageText from './MessageText.vue';
import Icon from './Icon.vue';

const props=defineProps<{chatId:string}>();
const emit=defineEmits<{configure:[chatId:string];pending:[chatId:string,taskId?:string];delegate:[item:FocusItem]}>();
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
const feedId=useId();
const expanded=ref(new Set<string>());
const detailLabel=(itemId:string)=>expanded.value.has(itemId)?'收起详情':'展开详情';
let revealFirst=true;
function toggleDetails(itemId:string, event:MouseEvent) {
  if (expanded.value.delete(itemId)) return;
  const card=(event.currentTarget as HTMLElement).closest('article');
  expanded.value.add(itemId);
  nextTick(()=>card?.scrollIntoView({block:'nearest'}));
}
const source=ref<FocusSource>(), failed=ref(false);
const deleting=ref<FocusItem>(), deleteError=ref('');
const deleteCurrent=computed(()=>!loading.value && !failed.value && items.value.some(
  x=>x.itemId===deleting.value?.itemId && x.version===deleting.value.version && !x.ignored));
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
  // Only open the first card on entry, never undo a reader's choice on refresh or pagination.
  if(revealFirst){
    const first=items.value.find(x=>!x.ignored);
    if(first){expanded.value.add(first.itemId);revealFirst=false;}
  }
  more.value=result.more;
}
function closeSource(){sourceGeneration++;source.value=undefined;}
watch(()=>props.chatId,()=>{day.value='';});
watch([()=>client.snapshot?.connection.accountAlias,()=>client.feishuReady,()=>props.chatId,day],()=>{
  deleting.value=undefined;
  expanded.value.clear();
  revealFirst=true;
});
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
  if(action==='delete'&&!deleteCurrent.value)return;
  const result=await client.call('agent.focusAction',{itemId:x.itemId,version:x.version,action},{focusChatId:x.chatId});
  if(!result){
    if(action==='delete')deleteError.value=client.error||'未能删除这条动态，请稍后重试。';
    return;
  }
  if(action==='draft'){client.notify('正在起草，发送前需逐条确认。');emit('pending',x.chatId,pendingReply(x));}
  else if(action==='delete'){
    deleting.value=undefined;
    expanded.value.delete(x.itemId);
    client.notify('已删除这条动态。');
  }
  else if(action==='useful'||action==='irrelevant')client.notify('反馈将用于该群后续分析。');
}
async function capture(x:FocusItem){
  const title=Array.from(x.title).slice(0,60).join('');
  if(await client.call('tasks.capture',{chatId:x.chatId,messageId:x.sources.at(-1)!,title}))client.notify('已加入任务。');
}
</script>
<template>
  <section class="vc-thread focus-feed">
    <header class="detail-title" :data-tauri-drag-region="client.macDragRegion ?? ''">
      <div class="identity"><h2 class="ellipsis">{{chatId?names.get(chatId):'全部关注'}}</h2>
        <small v-if="day">每日简报 · 当天各事项的最新进展</small>
        <small v-else-if="focus?.rules.length">{{chatId ? rule?.instruction || '综合关注' : '按重要程度排列'}}</small>
      </div>
      <ChoiceMenu v-if="day || days.length" v-model="day" class="briefs" label="查看每日简报"
        :options="dayOptions" :search="days.length>7?'搜索简报日期':undefined">
        <template #trigger><Icon name="calendar"/><span>{{day || dayOptions[0].label}}</span></template>
      </ChoiceMenu>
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
      <div v-if="items.length" class="focus-cards">
        <article v-for="(x,index) in items" :key="x.itemId" class="focus-item" :class="{expanded:expanded.has(x.itemId)&&!x.ignored, ignored:x.ignored}"
          :aria-labelledby="feedId+'-title-'+index">
          <div class="focus-meta">
            <span v-if="!chatId" class="origin">
              <ConversationAvatar :seed="x.chatId" group :size="24"/>
              <span class="ellipsis" :title="names.get(x.chatId)">{{names.get(x.chatId)}}</span>
            </span>
            <span :class="['priority',x.level]">{{labels[x.level]}}</span>
            <span v-if="x.ignored" class="state">已忽略</span>
            <span v-else-if="x.status==='resolved'" class="state resolved"><Icon name="verified"/>已解决</span>
            <span v-else-if="x.tracking" class="state tracking"><Icon name="eye"/>跟踪中</span>
            <time>{{timeLabel(x.at,true)}}</time>
            <DropdownMenuRoot v-if="!day&&!x.ignored" :modal="false">
              <DropdownMenuTrigger class="more-actions" aria-label="更多" title="更多"><Icon name="moreh"/></DropdownMenuTrigger>
              <DropdownMenuPortal to="#vesivo-ui">
                <DropdownMenuContent class="focus-menu" align="end" :side-offset="6" :collision-padding="10" hide-when-detached>
                  <DropdownMenuItem :disabled="busy||client.busyFor('chat',x)" @select="capture(x)">
                    <Icon name="addTask"/>加入任务
                  </DropdownMenuItem>
                  <DropdownMenuItem :disabled="busy||client.busyFor('chat',x)" @select="emit('delegate',x)">
                    <Icon name="spark"/>交给青雀
                  </DropdownMenuItem>
                  <DropdownMenuSeparator/>
                  <DropdownMenuRadioGroup :model-value="x.feedback??''" aria-label="反馈">
                    <DropdownMenuRadioItem v-for="k in (['useful','irrelevant'] as const)" :key="k" :value="k" :disabled="busy" @select="act(x,k)">
                      <Icon name="thumb" :class="{downvote:k==='irrelevant'}"/>{{k==='useful'?'有用':'不相关'}}
                      <Icon v-if="x.feedback===k" class="tick" name="check"/>
                    </DropdownMenuRadioItem>
                  </DropdownMenuRadioGroup>
                  <DropdownMenuSeparator/>
                  <DropdownMenuItem :disabled="busy" @select="act(x,'ignore')"><Icon name="eyeOff"/>忽略此类动态</DropdownMenuItem>
                  <DropdownMenuSeparator/>
                  <DropdownMenuItem class="delete-update" :disabled="busy" aria-haspopup="dialog" @select="deleting=x;deleteError=''">
                    <Icon name="trash"/>删除这条动态
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
          <!-- Share the native button so both text blocks stay selectable without extra tab stops. -->
          <h3 :id="feedId+'-title-'+index"><label :for="x.ignored?undefined:feedId+'-toggle-'+index">{{x.title}}</label></h3>
          <p class="focus-summary"><label :for="x.ignored?undefined:feedId+'-toggle-'+index">{{x.summary}}</label></p>
          <dl v-if="!x.ignored" v-show="expanded.has(x.itemId)" :id="feedId+'-details-'+index" class="focus-details">
            <div><dt><Icon name="target"/>关注原因</dt><dd>{{x.reason}}</dd></div>
            <div><dt><Icon name="light"/>处理建议</dt><dd>{{x.suggestion}}</dd></div>
            <div v-if="x.related?.length" class="related">
              <dt><Icon name="link"/>相关群聊</dt>
              <dd>
                <button v-for="other in x.related" :key="other.itemId" @click="original(other.itemId,'')">
                  <span>{{names.get(other.chatId)}} · {{other.title}}</span><Icon name="right"/>
                </button>
              </dd>
            </div>
          </dl>
          <footer class="focus-actions">
            <div class="inspect">
              <button v-if="!x.ignored" :id="feedId+'-toggle-'+index" class="detail-toggle" :aria-expanded="expanded.has(x.itemId)" :aria-controls="feedId+'-details-'+index"
                :aria-label="detailLabel(x.itemId)" @click="toggleDetails(x.itemId,$event)">{{detailLabel(x.itemId)}}<Icon name="down"/></button>
              <button class="original" aria-haspopup="dialog" :aria-label="'查看原文，共 '+x.sources.length+' 条'" @click="original(x.itemId)">
                <Icon name="messageText"/>{{x.sources.length}} 条原文
              </button>
            </div>
            <div v-if="!day" class="handle">
              <button v-if="x.ignored" :disabled="busy" @click="act(x,'restore')"><Icon name="undo"/>恢复关注</button>
              <template v-else>
                <span v-if="x.seen"><Icon name="check"/>已知悉</span>
                <button v-else :disabled="busy" @click="act(x,'seen')"><Icon name="check"/>标为知悉</button>
                <button :disabled="busy" @click="act(x,'track')"><Icon name="eye"/>{{x.tracking?'停止跟踪':'继续关注'}}</button>
                <span v-if="ownerReplies.has(x.chatId)"><Icon name="hand"/>由你回复</span>
                <button v-else-if="pendingReply(x)" class="compose" @click="emit('pending',x.chatId,pendingReply(x))"><Icon name="reply"/>查看待处理</button>
                <button v-else class="compose" :disabled="busy||client.busyFor('chat',x)||!!status||!client.inReplyScope('group')||!focus?.rules.find(r=>r.chatId===x.chatId)?.active"
                  @click="act(x,'draft')"><Icon name="edit"/>起草回复</button>
              </template>
            </div>
          </footer>
        </article>
      </div>
      <button v-if="more" class="plain focus-more" :disabled="loading" @click="load(true)">显示更多</button>
    </div>
    <Modal v-if="deleting" surface :open="true" title="删除这条动态？"
      @update:open="open=>{if(!open&&!busy)deleting=undefined;}">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion">
        <h2 aria-hidden="true">删除这条动态？</h2>
        <button type="button" class="cross" aria-label="关闭" :disabled="busy" @click="deleting=undefined"><Icon name="x"/></button>
      </header>
      <div class="focus-delete">
        <div class="focus-delete-title">
          <small>{{names.get(deleting.chatId)}} · {{timeLabel(deleting.at,true)}}</small>
          <strong>{{deleting.title}}</strong>
        </div>
        <DialogDescription>只从关注列表和当天简报中删除这条动态。不会作为反馈，后续分析和提醒照常。</DialogDescription>
        <p v-if="!busy&&!loading&&!deleteCurrent" role="alert">动态已变化或无法核对，请关闭后重新查看。</p>
        <p v-else-if="!busy&&deleteError" role="alert">{{deleteError}}</p>
      </div>
      <footer class="actions">
        <button type="button" class="btn" :disabled="busy" @click="deleting=undefined">取消</button>
        <button type="button" class="btn danger fill" :disabled="busy||!deleteCurrent" @click="act(deleting,'delete')">确认删除</button>
      </footer>
    </Modal>
    <Modal v-if="source" :open="true" wide :title="source.item.title" @update:open="closeSource">
      <template #beforeTitle>
        <DialogDescription as="div" class="focus-source-title">
          <ConversationAvatar :seed="source.item.chatId" group :size="24"/>
          <span class="ellipsis">{{names.get(source.item.chatId)}}</span> · {{source.messages.length}} 条原文
        </DialogDescription>
      </template>
      <div class="focus-sources">
        <p v-if="source.messages.length<source.item.sources.length" class="missing">{{source.messages.length?'部分原文已撤回或删除。':'原文已撤回或删除。'}}</p>
        <article v-for="m in source.messages" :key="m.messageId">
          <ConversationAvatar :seed="m.sender" :size="34"/>
          <div>
            <div class="author"><span class="ellipsis" :title="m.sender">{{m.sender}}</span><time>{{messageDay(m.createTimeMs)}} {{timeLabel(m.createTimeMs)}}</time></div>
            <p><MessageText :text="m.text" :preview="m.truncated"/>{{m.truncated?"…（原文较长，仅展示前 2400 字）":""}}</p>
          </div>
        </article>
      </div>
    </Modal>
  </section>
</template>
<style src="../focus.css"></style>
