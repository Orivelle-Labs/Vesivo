<script setup lang="ts">
import { savedModelName } from '../model-state';
import { memoryOrganizationBlock } from '../external-state';
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import type { AgentMemory, MemoryOrganizationRun } from '../../shared/agent';
import { suggestionKind, suggestionKinds, suggestionPairs } from '../memory';
import ChoiceMenu from './ChoiceMenu.vue';
import Icon from './Icon.vue';
import Toggle from './Toggle.vue';
import Modal from './Modal.vue';
import book from '../assets/learning-book.svg';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';

const client=useClientStore();
const busy = computed(() => client.busyFor('memory'));
const props=defineProps<{memories:AgentMemory[]; ready:boolean; collapsed:boolean}>();
const current=computed(()=>client.snapshot?.agent.learning);
const batchChats=computed(()=>{
 const ids=current.value?.manualChatIds??(current.value?.manualChatId?[current.value.manualChatId]:[]);
 const names=new Map(client.snapshot?.chats.map(c=>[c.chatId,c.name]));
 return ids.map(id=>names.get(id)??'未命名会话');
});
const batchName=computed(()=>batchChats.value.length>1?batchChats.value.length+' 个会话':batchChats.value[0]);
const model=computed(()=>client.snapshot?.model);
const modelName=computed(()=>savedModelName(model.value,model.value?.models?.learning));
const open=ref(false),enabled=ref(false),scheduled=ref(true),weekly=ref(true);
const includeImages=ref(false);
const hour=ref(22),weekDay=ref(0),weeklyHour=ref(22);
const run=computed(()=>client.snapshot?.agent.memoryOrganization);
const manualRunId=ref('');
const organizing=computed(()=>client.isPending('memory.organize')||!!run.value?.running);
const organizationBlock=computed(()=>memoryOrganizationBlock(client.snapshot));
const canOrganize=computed(()=>!busy.value&&!organizing.value&&!organizationBlock.value);
const weeklyError=computed(()=>run.value&&!run.value.manual&&!run.value.running?run.value.error:undefined);
const organization=ref<{message:string;failed:boolean;groups?:number}>();
const viewing=ref(false);
const configButton=ref<HTMLButtonElement>(),suggestionsButton=ref<HTMLButtonElement>();
const MemoryOrganization=defineAsyncComponent({
 loader:()=>import('./MemoryOrganization.vue'),
 onError(_error,_retry,fail){
  if(viewing.value){
   viewing.value=false;
   client.notify('无法加载整理建议，请重新打开记忆页。');
  }
  fail();
 },
});
const pairs=computed(()=>suggestionPairs(client.snapshot?.agent.memorySuggestions??[],props.memories,client.now));
const breakdown=computed(()=>suggestionKinds.map(({kind,compact})=>{
 const count=pairs.value.filter(group=>suggestionKind(group)===kind).length;
 return count?count+' 组'+compact:'';
}).filter(Boolean).join(' · '));
function viewSuggestions(){
 if(!props.ready||!pairs.value.length||busy.value)return;
 clearOrganization();
 viewing.value=true;
}
function closeSuggestions(){
 viewing.value=false;
 if(!open.value)void nextTick(()=>(suggestionsButton.value??configButton.value)?.focus({preventScroll:true}));
}
let formVersion=0,dialogSession=0;
let feedbackTimer:ReturnType<typeof setTimeout>|undefined;
function clearOrganization(){
 clearTimeout(feedbackTimer);
 manualRunId.value='';
 organization.value=undefined;
}
function showResult(receipt:MemoryOrganizationRun){
 if(receipt.running)return;
 const {groups,error}=receipt;
 if(error||!Number.isInteger(groups)||groups==null||groups<0){
  organization.value={failed:true,message:error||'未能核对整理结果，请刷新后查看。'};
  return;
 }
 organization.value={message:groups?'发现 '+groups+' 组整理建议。':'已确认记忆暂无新的整理建议。',failed:false,groups};
 if(!groups)feedbackTimer=setTimeout(clearOrganization,4000);
}
// The worker completes asynchronously. Only the run started in this exact
// dialog may display a manual receipt, including when snapshots race the IPC.
watch(run,latest=>{
 if(!manualRunId.value)return;
 if(!latest?.manual||latest.runId!==manualRunId.value)clearOrganization();
 else if(!organization.value)showResult(latest);
},{flush:'sync'});
function endSession(){
 dialogSession++;
 clearOrganization();
}
watch([open,enabled,includeImages,scheduled,hour,weekly,weekDay,weeklyHour],()=>{formVersion++;},{flush:'sync'});
watch(enabled,on=>{if(!on) includeImages.value=false;},{flush:'sync'});
watch(open,endSession,{flush:'sync'});
onBeforeUnmount(()=>{formVersion++;endSession();});
const timeLabel=(n:number)=>String(n).padStart(2,'0')+':00';
const hours=Array.from({length:24},(_,value)=>({value,label:timeLabel(value)}));
const weekdays=['周一','周二','周三','周四','周五','周六','周日'].map((label,i)=>({label,value:(i+1)%7}));
const scheduleLabel=computed(()=>{
 const c=current.value;
 if(!c?.enabled)return '';
 const times=[];
 if(c.scheduled!==false)times.push('每天 '+timeLabel(c.hour)+' 总结');
 if(c.weekly??(c.scheduled!==false)){
  const day=weekdays.find(w=>w.value===c.weekDay)?.label;
  times.push(c.weeklyNeedsConfirmation?'每周整理待确认':'每'+day+' '+timeLabel(c.weeklyHour??c.hour)+' 整理');
 }
 return times.join(' · ')||'仅手动学习';
});
const summary=computed(()=>{
 const c=current.value;
 if(!c?.ready||c.running)return unavailable.value;
 return [c.messages&&c.messages+' 条消息记录',c.outcomes&&c.outcomes+' 个任务结果'].filter(Boolean).join('、')+'待总结';
});
const mismatch=computed(()=>current.value?.enabled&&current.value.modelFingerprint!==model.value?.fingerprint);
const imageNotice=computed(()=>{
 const count=current.value?.deferredImageSamples;
 return count?count+' 条记录超出单轮图片读取额度，已保留。':'';
});
watch([()=>client.snapshot?.connection.accountAlias,()=>client.snapshot?.connection.sessionId,
 ()=>client.snapshot?.connection.identityState,()=>model.value?.fingerprint,()=>current.value?.includeImages],()=>{
 open.value=viewing.value=false;
},{flush:'sync'});
const unavailable=computed(()=>{
 const c=current.value;
 if(!c?.enabled)return '学习未开启';
 if(mismatch.value||!client.canRunAgent)return '请核对账号和学习模型';
 if(client.snapshot?.runtime.paused||client.snapshot?.runtime.sleeping)return '全部活动已暂停';
 if(c.running)return '学习中…';
 if(organizing.value)return '正在整理记忆';
 if(!c.ready)return '暂无待总结内容';
 if(c.manualCount===0)return imageNotice.value||'暂无可学习的记录';
 return '';
});
async function learnNow(confirmation?:string){
 const fingerprint=model.value?.fingerprint;
 if(unavailable.value||!fingerprint||busy.value)return;
 if(confirmation!==current.value?.confirmation)return;
 await client.call('agent.learnNow',{modelFingerprint:fingerprint,...(confirmation?{confirmation}:{})});
}
async function organize(){
 const modelFingerprint=model.value?.fingerprint,memoryVersion=client.snapshot?.data.memoryVersion;
 if(!open.value||viewing.value||!canOrganize.value||!modelFingerprint||!memoryVersion)return;
 clearOrganization();
 const session=dialogSession;
 let error='';
 const result=await client.call('memory.organize',{modelFingerprint,memoryVersion},{
  onMemoryError:message=>{error=message;},
 }) as {memoryOrganization?:MemoryOrganizationRun}|undefined;
 if(session!==dialogSession)return;
 const receipt=result?.memoryOrganization;
 if(!receipt?.manual||!receipt.runId){
  organization.value={message:error||'未能核对整理结果，请刷新后查看。',failed:true};
  return;
 }
 const latest=run.value;
 if(latest&&(!latest.manual||latest.runId!==receipt.runId))return;
 manualRunId.value=receipt.runId;
 showResult(latest??receipt);
}
function edit(){
 const cfg=current.value;if(!cfg)return;
 hour.value=cfg.hour;weekDay.value=cfg.weekDay;weeklyHour.value=cfg.weeklyHour??cfg.hour;
 enabled.value=cfg.enabled;scheduled.value=cfg.scheduled!==false;weekly.value=cfg.weekly??scheduled.value;
 includeImages.value=cfg.enabled&&!mismatch.value&&cfg.includeImages===true;
 client.error=null;open.value=true;
}
async function save(){
 const cfg=current.value,version=formVersion;
 if(!cfg||busy.value||enabled.value&&(!client.canRunAgent||!model.value?.fingerprint))return;
 const result=await client.saveLearning({
  enabled:enabled.value,scheduled:scheduled.value,hour:hour.value,weekly:weekly.value,weekDay:weekDay.value,weeklyHour:weeklyHour.value,
  ...(includeImages.value||cfg.includeImages!==undefined?{includeImages:enabled.value&&includeImages.value}:{}),
  modelFingerprint:enabled.value?model.value!.fingerprint:null,
 },()=>version===formVersion);
 if(result)open.value=false;
}
</script>
<template>
  <div class="between head" :data-tauri-drag-region="client.macDragRegion">
    <h1>记忆</h1>
    <div class="btns"><button ref="configButton" class="btn" :disabled="!current" @click="edit"><Icon name="config"/>配置</button><slot/></div>
  </div>
  <template v-if="current">
    <div class="study-track" :inert="collapsed">
      <section class="study" :class="{'has-suggestions':pairs.length}">
        <div class="bookbox"><img :src="book" class="journal" alt=""/></div>
        <div class="learning" aria-live="polite">
          <h2>{{summary}}</h2>
          <p v-if="current.enabled" :title="current.last?'上次总结 '+dateLabel(current.last.at):''">
            <template v-if="!unavailable && current.manualCount">
              <span :title="batchChats.join('、')">本次学习 {{current.manualCount}} 条{{batchName?' · '+batchName:''}}</span><i/>
            </template>
            {{scheduleLabel}}
          </p>
          <p v-else>可在配置中开启</p>
          <p v-if="imageNotice"><span :title="imageNotice">{{imageNotice}}</span></p>
        </div>
        <div class="push"/>
        <button :key="current.confirmation" class="btn primary" :disabled="busy||!!unavailable"
          :title="unavailable||'分会话学习当前全部可用记录'" @click="learnNow(current.confirmation)">
          <Icon name="wand"/>{{current.running?'学习中…':'立即学习'}}
        </button>
      </section>
    </div>
    <section v-if="pairs.length" class="memory-signal" aria-label="已确认记忆的整理提示">
      <i><Icon name="stack"/></i>
      <div>
        <strong aria-live="polite">{{pairs.length}} 组已确认记忆可整理</strong>
        <span>{{breakdown}}</span>
      </div>
      <button ref="suggestionsButton" class="btn" aria-haspopup="dialog" :disabled="!ready||busy" @click="viewSuggestions">查看建议<Icon name="right"/></button>
    </section>
    <div v-if="current.error&&!current.running&&current.enabled" class="study-error" role="alert">
      <Icon name="info"/><strong>学习未完成</strong><span>{{current.error}}</span>
    </div>
    <div v-if="weeklyError" class="study-error" role="alert">
      <Icon name="info"/><strong>每周整理未完成</strong><span>{{weeklyError}}</span>
    </div>
  </template>
  <MemoryOrganization v-if="viewing" :pairs="pairs" :ready="ready" @close="closeSuggestions"/>
  <Modal :open="open&&!viewing" surface title="学习配置" @update:open="open=$event">
    <div class="dialog-config">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion"><h2>学习配置</h2><button aria-label="关闭" class="cross" @click="open=false"><Icon name="x"/></button></header>
      <div class="pad config">
        <div class="switchrow">
          <div><h3>回复学习</h3>
            <p v-if="!client.feishuReady"><button class="text" @click="open=false;client.connectionOpen=true">连接飞书</button></p>
            <p v-else-if="!client.modelReady"><RouterLink to="/settings">连接模型</RouterLink></p>
            <p v-else>用 {{modelName}} 复盘我的实际回复、关联对话、反馈和任务结果。记忆经我确认后才用于起草。</p>
          </div>
          <Toggle v-model="enabled" label="回复学习" :disabled="!enabled&&!client.canRunAgent"/>
        </div>
        <div v-if="enabled" class="switchrow image-learning">
          <div><h3>图片学习</h3>
            <p>立即学习和定期总结时，允许读取关联图片并交给 {{modelName}}。会话里手动勾选的图片单独授权。</p>
          </div>
          <Toggle v-model="includeImages" label="图片学习" :disabled="busy||!client.canRunAgent"/>
        </div>
        <div class="switchrow">
          <div><h3>定期总结</h3><p>每天用学习模型总结新样本。关闭后仍可手动学习。</p></div>
          <Toggle label="定期总结" :model-value="scheduled&&enabled" :disabled="!enabled" @update:model-value="scheduled=$event"/>
        </div>
        <div v-if="enabled&&scheduled" class="setting">
          <Icon name="clock"/><label for="daily">每日总结</label>
          <ChoiceMenu id="daily" v-model="hour" label="每日总结" :options="hours"/>
        </div>
        <div class="switchrow weekly-row">
          <div>
            <h3>记忆整理</h3>
            <p class="organize-note" :class="{done:organization&&!organization.failed,failed:organization?.failed}"
              :role="organization?.failed?'alert':'status'">
              <Icon v-if="organization&&!organization.failed" name="check"/>
              <template v-if="organization">{{organization.message}}</template>
              <template v-else-if="run?.running&&run.currentBatch&&(run.batchCount??0)>1">正在用 {{modelName}} 整理第 {{run.currentBatch}} / {{run.batchCount}} 批已确认的记忆，逐组确认后生效。</template>
              <template v-else-if="modelName">使用 {{modelName}}（定期学习模型）整理已确认的记忆，不发送原始对话。逐组确认后生效。</template>
              <template v-else>请先配置定期学习模型。只整理已确认的记忆，不发送原始对话，逐组确认后生效。</template>
              <button v-if="organization?.groups" class="text" aria-haspopup="dialog"
                :disabled="!ready||busy||!pairs.length" @click="viewSuggestions">查看建议</button>
            </p>
          </div>
          <button type="button" class="btn organize-once" :disabled="!canOrganize" :aria-busy="organizing"
            :title="organizationBlock??undefined" @click="organize">
            <Icon name="stack"/>{{organizing?'整理中…':'整理一次'}}
          </button>
        </div>
        <div class="setting weekly-plan">
          <Icon name="calendar"/><span>每周自动整理</span>
          <Toggle label="每周自动整理" :model-value="weekly&&enabled" :disabled="!enabled" @update:model-value="weekly=$event"/>
          <div class="push"/>
          <template v-if="enabled&&weekly">
            <ChoiceMenu id="weekly" v-model="weekDay" label="每周整理" :options="weekdays"/>
            <ChoiceMenu id="weekly-hour" v-model="weeklyHour" label="整理时间" :options="hours"/>
          </template>
        </div>
        <p v-if="enabled&&weekly&&current?.weeklyNeedsConfirmation" class="vs-inline-notice">每周自动整理改用定期学习模型。保存配置即同意使用该模型，保存前不会自动整理。</p>
        <p v-if="enabled&&mismatch" class="vs-inline-notice">学习模型已变更，仅总结确认后的新样本。</p>
        <p v-if="!enabled&&current?.enabled" class="vs-inline-notice">关闭后停止积累，清除待总结样本，保留已有记忆。</p>
        <p v-if="client.error" role="alert" class="vs-inline-notice">{{client.error}}</p>
      </div>
      <div class="actions">
        <button class="btn" @click="open=false">取消</button>
        <button class="btn primary" :disabled="busy||(enabled&&!client.canRunAgent)" @click="save">{{enabled&&mismatch?'确认并启用':enabled&&!current?.enabled?'同意并开启':'保存'}}</button>
      </div>
    </div>
  </Modal>
</template>
