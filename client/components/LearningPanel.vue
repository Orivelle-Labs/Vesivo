<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import ChoiceMenu from './ChoiceMenu.vue';
import Icon from './Icon.vue';
import Toggle from './Toggle.vue';
import Modal from './Modal.vue';
import book from '../assets/learning-book.svg';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';

const client=useClientStore();
const current=computed(()=>client.snapshot?.agent.learning);
const model=computed(()=>client.snapshot?.model);
const modelName=computed(()=>model.value?.models?.learning || model.value?.model);
const open=ref(false),enabled=ref(false),scheduled=ref(true);
const hour=ref(22),weekDay=ref(0),monthDay=ref(1),limit=ref(5);
const samples=ref<string[]>([]);
const once=ref('');
let formVersion=0;
watch([open,enabled,scheduled,hour,weekDay,monthDay,limit],()=>{formVersion++;},{flush:'sync'});
onBeforeUnmount(()=>{formVersion++;});
const timeLabel=(n:number)=>String(n).padStart(2,'0')+':00';
const hours=Array.from({length:24},(_,value)=>({value,label:timeLabel(value)}));
const weekdays=['周一','周二','周三','周四','周五','周六','周日'].map((label,i)=>({label,value:(i+1)%7}));
const dates=Array.from({length:28},(_,i)=>({value:i+1,label:(i+1)+' 日'}));
const legacy=computed(()=>client.snapshot?.agent.tasks.filter(t=>t.review&&!t.bodyDeleted&&(t.status==='waiting_owner'||t.status==='paused'))??[]);
const name=(id:string)=>client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
const mismatch=computed(()=>current.value?.enabled&&current.value.modelFingerprint!==model.value?.fingerprint);
const disabledCycle=computed(()=>!enabled.value||!scheduled.value);
watch([()=>client.snapshot?.connection.accountAlias,()=>client.snapshot?.connection.sessionId,()=>model.value?.fingerprint],()=>{
 open.value=false;once.value='';samples.value=[];
});
watch(()=>current.value?.confirmation,value=>{if(once.value&&value!==once.value)once.value='';});
const unavailable=computed(()=>{
 const c=current.value;
 if(!c?.enabled)return '学习未开启';
 if(mismatch.value||!client.canRunAgent)return '请核对账号和学习模型';
 if(client.snapshot?.runtime.paused||client.snapshot?.runtime.sleeping)return '全部活动已暂停';
 if(c.running)return '学习中…';
 if(c.used>=c.limit)return '已达今日学习上限';
 if(!c.ready)return '暂无待总结内容';
 if(c.manualCount===0)return '暂无获准学习的样本';
 return '';
});
async function learnNow(confirmed=false){
 const fingerprint=model.value?.fingerprint;
 if(unavailable.value||!fingerprint||client.busy)return;
 const confirmation=current.value?.confirmation;
 if(confirmation&&!confirmed){once.value=confirmation;return;}
 if(confirmed&&(!once.value||once.value!==confirmation))return;
 if(await client.call('agent.learnNow',{modelFingerprint:fingerprint,...(confirmation?{confirmation}:{})})){
  once.value='';client.notify('已安排本次学习。');
 }
}
function edit(){
 const cfg=current.value;if(!cfg)return;
 hour.value=cfg.hour;weekDay.value=cfg.weekDay;monthDay.value=cfg.monthDay;limit.value=cfg.limit;
 enabled.value=cfg.enabled;scheduled.value=cfg.scheduled!==false;client.error=null;open.value=true;
}
async function save(){
 const cfg=current.value,version=formVersion;
 if(!cfg||client.busy||enabled.value&&(!client.canRunAgent||!model.value?.fingerprint))return;
 const result=await client.saveLearning({
  enabled:enabled.value,scheduled:scheduled.value,hour:hour.value,weekDay:weekDay.value,
  monthDay:monthDay.value,limit:limit.value,modelFingerprint:enabled.value?model.value!.fingerprint:null,
 },()=>version===formVersion);
 if(result){open.value=false;samples.value=[];}
}
async function attest(confirm:boolean){
 if(await client.call('memory.samples',{sampleIds:[...samples.value],confirm}))samples.value=[];
}
</script>
<template>
  <div class="between head">
    <h1>记忆</h1>
    <div class="btns"><button class="btn" :disabled="!current" @click="edit"><Icon name="config"/>配置</button><slot/></div>
  </div>
  <template v-if="current">
    <section class="study">
      <div class="bookbox"><img :src="book" class="journal" alt=""/></div>
      <div class="learning" aria-live="polite">
        <h2>{{unavailable || current.ready+' 条待总结'}}</h2>
        <p v-if="current.enabled" :title="current.last?'上次总结 '+dateLabel(current.last.at):''">{{current.scheduled===false?'仅手动学习':'定期学习 · 每天 '+timeLabel(current.hour)}}<i/>今日 {{current.used}} / {{current.limit}} 次</p>
        <p v-else>可在配置中开启</p>
      </div>
      <div class="push"/>
      <button class="btn primary" :disabled="client.busy||!!unavailable" :title="unavailable||'总结当前一批样本，计入今日上限'" @click="learnNow()">
        <Icon name="wand"/>{{current.running?'学习中…':'立即学习'}}
      </button>
    </section>
    <p v-if="current.error&&!current.running&&current.enabled" class="vs-field-help" role="alert">{{current.error}}</p>

    <details v-if="current.candidates.length" class="vs-detail-block">
      <summary>核对本人回复 · {{current.candidates.length}}</summary>
      <label v-for="row in current.candidates" :key="row.sampleId" class="vs-consent">
        <input v-model="samples" type="checkbox" :value="row.sampleId" /><span>{{name(row.chatId)}} · {{dateLabel(row.at)}}<br>{{row.text}}</span>
      </label>
      <div class="vs-form-actions"><button class="vs-button" :disabled="!samples.length || client.busy" @click="attest(false)">跳过</button>
        <button class="vs-button vs-primary" :disabled="!samples.length || client.busy" @click="attest(true)">确认是我回复的</button>
      </div>
    </details>
    <article v-for="t in legacy" :key="t.taskId" class="vs-detail-block">
      <strong>{{name(t.chatId)}} · 回复复盘</strong>
      <p class="vs-preserve-text">{{t.review?.actual}}</p>
      <div class="vs-default-actions" v-if="t.review?.candidate">
        <button class="vs-button" :disabled="client.busy || !client.canRunAgent" @click="client.call('tasks.review',{taskId:t.taskId,confirm:true})">确认是我的回复并复盘</button>
        <button class="vs-text-action" :disabled="client.busy" @click="client.call('tasks.control',{taskId:t.taskId,action:'cancel'})">跳过复盘</button>
      </div>
      <button v-else class="vs-button" :disabled="client.busy || !client.canRunAgent" @click="client.call('agent.takeover',{chatId:t.chatId,takenOver:false})">继续此会话</button>
    </article>
  </template>
  <Modal :open="open" surface title="学习配置" @update:open="open=$event">
    <div class="dialog-config">
      <header class="dlg-title"><h2>学习配置</h2><button aria-label="关闭" class="cross" @click="open=false"><Icon name="x"/></button></header>
      <div class="pad config">
        <div class="switchrow">
          <div><h3>回复学习</h3>
            <p v-if="!client.feishuReady"><button class="text" @click="open=false;client.connectionOpen=true">连接飞书</button></p>
            <p v-else-if="!client.modelReady"><RouterLink to="/settings">连接模型</RouterLink></p>
            <p v-else>使用 {{modelName}} 总结我的回复、必要上下文和任务结果。</p>
          </div>
          <Toggle v-model="enabled" label="回复学习" :disabled="!enabled&&!client.canRunAgent"/>
        </div>
        <div class="switchrow">
          <div><h3>定期总结</h3><p>随自主代理运行，手动学习不受影响。</p></div>
          <Toggle label="定期总结" :model-value="scheduled&&enabled" :disabled="!enabled" @update:model-value="scheduled=$event"/>
        </div>
        <div class="cfgrows">
          <div class="setting"><Icon name="clock"/><label for="daily">每日总结</label><ChoiceMenu id="daily" v-model="hour" label="每日总结" :options="hours" :disabled="disabledCycle"/></div>
          <div class="setting"><Icon name="calendar"/><label for="weekly">每周合并</label><ChoiceMenu id="weekly" v-model="weekDay" label="每周合并" :options="weekdays" :disabled="disabledCycle"/></div>
          <div class="setting"><Icon name="calendar"/><label for="monthly">每月整理</label><ChoiceMenu id="monthly" v-model="monthDay" label="每月整理" :options="dates" :disabled="disabledCycle"/></div>
          <div class="setting"><Icon name="wand"/><label>每日学习上限</label><div class="stepper">
            <button :disabled="!enabled||limit<=1" aria-label="减少上限" @click="limit--"><Icon name="mini"/></button>
            <span aria-live="polite">{{limit}} 次</span>
            <button :disabled="!enabled||limit>=20" aria-label="增加上限" @click="limit++"><Icon name="plus"/></button>
          </div></div>
        </div>
        <p v-if="enabled&&mismatch" class="vs-inline-notice">学习模型已变更，仅总结确认后的新样本。</p>
        <p v-if="!enabled&&current?.enabled" class="vs-inline-notice">关闭后停止积累，清除待总结样本，保留已有记忆。</p>
        <p v-if="client.error" role="alert" class="vs-inline-notice">{{client.error}}</p>
      </div>
      <div class="actions">
        <button class="btn" @click="open=false">取消</button>
        <button class="btn primary" :disabled="client.busy||(enabled&&!client.canRunAgent)" @click="save">{{enabled&&mismatch?'确认并启用':enabled&&!current?.enabled?'同意并开启':'保存'}}</button>
      </div>
    </div>
  </Modal>
  <Modal :open="!!once" title="确认本次学习" @update:open="once=''">
    <p>仅将「{{name(current?.manualChatId||'')}}」的 {{current?.manualCount}} 条样本及必要上下文交给 {{modelName}} 总结，不会开启自主代理或发送消息。</p>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
    <div class="vs-form-actions"><button class="vs-button" @click="once=''">取消</button>
      <button class="vs-button vs-primary" :disabled="client.busy||!!unavailable" @click="learnNow(true)">确认本次学习</button>
    </div>
  </Modal>
</template>
