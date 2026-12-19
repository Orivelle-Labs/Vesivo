<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { dateLabel } from '../agent';
const client=useClientStore();
const current=computed(()=>client.snapshot?.agent.learning);
const open=ref(false),consent=ref(false),hour=ref(22),weekDay=ref(0),monthDay=ref(1),limit=ref(5);
const samples=ref<string[]>([]);
let formVersion=0;
watch([open,consent,hour,weekDay,monthDay,limit],()=>{formVersion++;},{flush:'sync'});
onBeforeUnmount(()=>{formVersion++;});
const days=['周日','周一','周二','周三','周四','周五','周六'];
const legacy=computed(()=>client.snapshot?.agent.tasks.filter(t=>t.review&&!t.bodyDeleted&&(t.status==='waiting_owner'||t.status==='paused'))??[]);
const name=(id:string)=>client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
const model=computed(()=>client.snapshot?.model);
const mismatch=computed(()=>current.value?.enabled&&current.value.modelFingerprint!==model.value?.fingerprint);
watch([()=>client.snapshot?.connection.accountAlias,()=>model.value?.fingerprint],()=>{open.value=false;samples.value=[];});
const paused=computed(()=>!client.snapshot?.agent.enabled || client.snapshot.runtime.paused || client.snapshot.runtime.sleeping);
const unavailable=computed(()=>{
 if(!current.value?.enabled || mismatch.value || !client.canRunAgent)return '请先核对账号和学习模型';
 if(paused.value)return '请先在概览恢复处理';
 if(current.value.running)return '正在总结';
 if(!current.value.ready)return '暂无待总结样本';
 if(current.value.used>=current.value.limit)return '今日额度已用完';
 return '';
});
async function learnNow(){
 if(unavailable.value||!model.value?.fingerprint||client.busy)return;
 if(await client.call('agent.learnNow',{modelFingerprint:model.value.fingerprint}))client.notify('已安排本次总结。');
}
function edit(){
 const cfg=current.value;if(!cfg)return;
 hour.value=cfg.hour;weekDay.value=cfg.weekDay;monthDay.value=cfg.monthDay;limit.value=cfg.limit;
 consent.value=false;open.value=true;
}
async function save(enabled:boolean){
 if(!current.value||enabled&&(!consent.value||!model.value?.fingerprint))return;
 const cfg=enabled?{hour:hour.value,weekDay:weekDay.value,monthDay:monthDay.value,limit:limit.value}:current.value;
 const version=formVersion;
 const result=await client.saveLearning({
  enabled,hour:cfg.hour,weekDay:cfg.weekDay,monthDay:cfg.monthDay,limit:cfg.limit,
  modelFingerprint:enabled?model.value!.fingerprint:null,
 },()=>version===formVersion);
 if(result){open.value=false;samples.value=[];client.notify(enabled?'定期学习已开启。':'定期学习已停止。');}
}
async function attest(confirm:boolean){
 if(await client.call('memory.samples',{sampleIds:[...samples.value],confirm}))samples.value=[];
}
</script>
<template>
  <section v-if="current" class="vs-panel vs-learning-panel">
    <div class="vs-row-title">
      <div><strong>定期学习</strong>
        <p v-if="mismatch">模型已变更，待确认</p>
        <p v-else-if="current.enabled">已开启 · 每天 {{String(current.hour).padStart(2,'0')}}:00 · 今日 {{current.used}} / {{current.limit}} 次 · {{current.ready}} 条待总结</p>
        <p v-else>从实际回复中积累知识、经验与风格</p>
      </div>
      <div class="vs-default-actions">
        <button v-if="current.enabled && !mismatch" class="vs-button vs-primary" :disabled="client.busy || !!unavailable" :title="unavailable || '总结一批样本，计入今日额度'" @click="learnNow">{{current.running?'总结中…':'立即学习'}}</button>
        <button v-if="current.enabled" class="vs-text-action" :disabled="client.busy" @click="save(false)">关闭学习</button>
        <button v-if="!client.feishuReady" class="vs-button" @click="client.connectionOpen = true">连接飞书</button>
        <RouterLink v-else-if="!client.modelReady" class="vs-button" to="/settings">核对模型</RouterLink>
        <button v-else class="vs-button" :disabled="client.busy" @click="edit">{{mismatch?'确认学习模型':current.enabled?'调整周期':'开启学习'}}</button>
      </div>
    </div>
    <p class="vs-field-help" v-if="current.enabled && !mismatch && paused">处理已暂停，回复仅保存在本机。</p>
    <p v-if="current.error && !current.running && current.enabled" class="vs-field-help" role="alert">{{current.error}}</p>
    <p v-if="current.last" class="vs-field-help">上次总结 {{dateLabel(current.last.at)}} · {{current.last.count}} 条</p>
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
  </section>
  <Modal :open="open" title="定期学习" @update:open="open=$event">
    <div class="vs-learning-grid">
      <label>每日总结<select v-model.number="hour" aria-label="每日总结" class="vs-input"><option v-for="n in 24" :key="n" :value="n-1">{{ String(n-1).padStart(2,'0') }}:00</option></select></label>
      <label>每日模型调用上限<input class="vs-input" v-model.number="limit" aria-label="每日模型调用上限" type="number" min="1" max="20"></label>
      <label>每周合并<select v-model.number="weekDay" class="vs-input"><option v-for="(d,i) in days" :key="i" :value="i">{{d}}</option></select></label>
      <label>每月整理<select v-model.number="monthDay" class="vs-input"><option v-for="n in 28" :key="n" :value="n">{{n}} 日</option></select></label>
    </div>
    <p class="vs-field-help">暂停处理时仅在本机积累，恢复后按授权总结。</p>
    <label class="vs-consent vs-gap-top"><input v-model="consent" type="checkbox" aria-label="允许模型定期总结"><span>允许 {{model?.models?.learning || model?.model}} 总结开启后的本人回复、必要上下文和任务结果。</span></label>
    <p v-if="client.error" role="alert" class="vs-inline-notice">{{client.error}}</p>
    <div class="vs-form-actions"><button class="vs-button" @click="open=false">取消</button><button class="vs-button vs-primary" :disabled="client.busy || !consent || !Number.isInteger(limit) || limit<1 || limit>20" @click="save(true)">{{mismatch?'确认并启用':'保存学习设置'}}</button></div>
  </Modal>
</template>
