<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { planIssue, resourceTaskOptions, type DelegationPlan, type DelegationSeed } from '../delegation';
import { withinTextLimit } from '../agent';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';

const props=defineProps<{seed:DelegationSeed; locked:boolean; stale:boolean; planning:boolean}>();
const emit=defineEmits<{close:[];plan:[plan:DelegationPlan];resources:[]}>();
const client=useClientStore();
const {source}=props.seed;
const instruction=ref(props.seed.instruction || ''), field=ref<HTMLTextAreaElement>();
const room=computed(()=>client.snapshot?.chats.find(c=>c.chatId===source?.chatId)?.name);
const canUseResources=computed(()=>!source && !props.seed.context && !instruction.value.trim()
  && resourceTaskOptions(client.snapshot,client.now).length>0);
const examples=[
  '帮我跟王总请个假，明天下午有点私事。',
  '帮我盯一下退款对账，周五要提测。如果有变化，问清原因和新的时间。',
  '请帮我和客户端项目组协调一下，看看明天下午三点能不能开评审会。',
];
const issue=computed(()=>{
  if (props.stale) return '来源或任务已变化，请返回后重新查看。';
  if (!withinTextLimit(instruction.value.trim(),4000)) return '委托内容最多 4000 字节，请精简。';
  return planIssue(client.snapshot,source,client.now);
});
const disabled=computed(()=>props.locked || !!issue.value || !instruction.value.trim());
function submit() {
  if (!disabled.value) emit('plan',{action:'plan',...source,instruction:instruction.value.trim()});
}
onMounted(()=>field.value?.focus());
</script>

<template>
  <section class="right delegation" aria-label="委托编辑器">
    <div class="details">
      <div class="delegate-heading">
        <h2>{{source?.taskId?'修改委托':'交给青雀'}}</h2>
        <span class="grow"></span>
        <button type="button" class="textbtn sub" aria-label="关闭委托编辑器" @click="emit('close')"><Icon name="x"/></button>
      </div>
      <div v-if="seed.context" class="delegate-origin">
        <strong>{{source?.sourceTaskId?'来自本机待办':source?.suggestionId?'跟进建议':source?.focusItemId?'来自重点关注':'来自会话'}}{{room?' · '+room:''}}</strong>
        <p class="copy">{{seed.context}}</p>
      </div>
      <label class="delegate-label" for="delegation-instruction">你希望青雀帮你做什么？</label>
      <textarea id="delegation-instruction" ref="field" v-model="instruction" class="vs-input" rows="5"
        :disabled="locked" maxlength="4000" placeholder="说说要办的事，也可以告诉我找谁、什么时候跟进、怎样算办好。"></textarea>
      <p v-if="source?.sourceTaskId" class="delegate-hint">原待办会保留。青雀会根据你的要求另拟一份计划。</p>
      <div v-if="!source" class="delegate-examples">
        <h3>可以这样说</h3>
        <button v-for="example in examples" :key="example" type="button" :disabled="locked"
          @click="instruction=example; field?.focus()"><Icon name="messageText"/><span>{{example}}</span></button>
      </div>
      <button v-if="canUseResources" type="button" class="textbtn sub delegate-tools" :disabled="locked || planning"
        aria-haspopup="dialog" @click="emit('resources')">查资料或安排日程<Icon name="right"/></button>
    </div>
    <div class="foot">
      <p class="delegate-hint" :role="issue?'alert':undefined">{{issue || '先核对收件人和首条消息，确认后才会发送。'}}</p>
      <button type="button" class="btn primary" :disabled="disabled" @click="submit"><Icon name="spark"/>{{planning?'正在拟定计划…':'生成计划'}}</button>
    </div>
  </section>
</template>
