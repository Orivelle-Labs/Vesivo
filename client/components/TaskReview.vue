<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import type { AgentTask } from '../../shared/agent';
import type { ReviewDecision } from '../../shared/ipc';
import { withinTextLimit } from '../agent';
import { useClientStore } from '../stores/client';
import Modal from './Modal.vue';
import Icon from './Icon.vue';

const props = defineProps<{ tasks:AgentTask[]; locked:boolean }>();
const emit = defineEmits<{ close:[]; apply:[entries:ReviewDecision[]] }>();
const client = useClientStore();
const choices = {remove:'移出',keep:'保留原话',edit:'改标题'};
type Choice = keyof typeof choices;
// Bind the choices to what the owner actually read. Background refreshes must
// neither replace their edits nor select more rows for the current batch.
const plans = ref(props.tasks.slice(0,50).map(t=>{
  const original = t.instruction.trim(), long = !withinTextLimit(original,240);
  return {taskId:t.taskId,version:t.localVersion!,title:t.title,original,long,
    choice:(long ? 'edit':'keep') as Choice,edit:long ? '' : original};
}));
const stale = computed(()=>plans.value.some(p=>!props.tasks.some(t=>t.taskId===p.taskId && t.localVersion===p.version)));
const removed = computed(()=>plans.value.filter(p=>p.choice==='remove').length);
const disabled = computed(()=>props.locked || stale.value || !plans.value.length ||
  plans.value.some(p=>p.choice==='edit' && (!p.edit.trim() || !withinTextLimit(p.edit.trim(),240))));
function choose(i:number,value:Choice) {
  plans.value[i].choice=value;
  if (value==='edit') void nextTick(()=>document.getElementById('vt-rename-'+i)?.focus());
}
function apply() {
  if (disabled.value) return;
  emit('apply',plans.value.map(({taskId,version,choice,edit})=>choice==='edit'
    ? {taskId,version,choice,title:edit.trim()} : {taskId,version,choice}));
}
</script>
<template>
  <Modal :open="true" title="核对旧任务" wide
    description="以下任务由旧版从你的回复中自动创建。请对照原话，决定哪些还需要跟进。"
    @update:open="v=>{if(!v) emit('close')}">
    <div class="vt-review">
      <p v-if="tasks.length>plans.length">本次核对前 {{plans.length}} 条，其余 {{tasks.length-plans.length}} 条留待下次处理。</p>
      <section v-for="(plan,i) in plans" :key="plan.taskId" class="vt-entry">
        <div class="entry-top"><Icon name="messages"/>我的原话</div>
        <p>{{plan.original}}</p>
        <div class="previous"><span>旧标题</span>{{plan.title}}</div>
        <div class="entry-bottom">
          <span class="hint"><Icon name="light"/>{{plan.choice==='remove'?'只移出待办，保留会话原文。':plan.long?'原话较长，请精简标题。':plan.choice==='edit'?'只改任务标题，原话不变。':'用这句原话作为待办标题。'}}</span>
          <div class="vt-options" role="group" :aria-label="'第 '+(i+1)+' 条的处理方式'">
            <button v-for="(label,key) in choices" :key="key" type="button" :disabled="plan.long && key==='keep'" :aria-pressed="plan.choice===key" @click="choose(i,key)">{{label}}</button>
          </div>
        </div>
        <input v-if="plan.choice==='edit'" :id="'vt-rename-'+i" v-model="plan.edit" class="vs-input" :aria-label="'新标题 '+(i+1)" placeholder="输入简短的待办标题" maxlength="240">
        <small v-if="plan.choice==='edit' && !withinTextLimit(plan.edit.trim(),240)">标题最多 240 字节，请精简。</small>
      </section>
    </div>
    <div class="vt-review-actions">
      <span v-if="stale || client.error" role="alert">{{stale?'待办已变化，请重新打开核对。':client.error}}</span>
      <span v-else>移出 {{removed}} 条，保留 {{plans.length-removed}} 条。会话原文不变。</span>
      <button class="vs-button" type="button" @click="emit('close')">稍后处理</button>
      <button class="vs-button vs-primary" type="button" :disabled="disabled" @click="apply">应用选择</button>
    </div>
  </Modal>
</template>
