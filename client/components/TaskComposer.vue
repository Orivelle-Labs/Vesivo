<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { AgentTask } from '../../shared/agent';
import type { PersonalTaskFields } from '../../shared/ipc';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { localDateInput, withinTextLimit } from '../agent';
import { localDay, timeName } from '../tasks';

const props = defineProps<{ task?: AgentTask | null; stale:boolean; locked:boolean }>();
const emit = defineEmits<{ close: []; pause: []; created: [taskId:string]; personal:[fields:PersonalTaskFields] }>();
const client = useClientStore();
const task = props.task;
const delegated = ref(!!task && !task.localOnly);
const available = computed(() => client.selectedChats.filter(c=>c.selectable));
const chatId = ref(task?.chatId ?? available.value[0]?.chatId ?? '');
const title = ref(task?.title ?? ''), note = ref(task?.note ?? '');
const day = ref(task?.dueAtMs ? localDay(task.dueAtMs) : task?.dueDay || '');
const time = ref(task?.dueAtMs ? timeName(task.dueAtMs) : '');
const instruction = ref(task?.instruction ?? ''), criteria = ref(task?.completionCriteria ?? '');
const due = ref(task?.dueAtMs ? localDateInput(task.dueAtMs) : '');
watch(day, v=>{ if (!v) time.value = ''; });
const currentChat = computed(()=>client.snapshot?.chats.find(c=>c.chatId===chatId.value)?.name || '关联会话');
const dueMs = computed(()=>delegated.value ? (due.value ? new Date(due.value).getTime() : null)
  : day.value && time.value ? new Date(day.value+'T'+time.value).getTime() : null);
const pauseAvailable = computed(()=>task?.localOnly && task.localVersion && task.status==='waiting_information'
  && title.value===task.title && note.value===(task.note ?? '') && day.value===(task.dueAtMs ? localDay(task.dueAtMs) : task.dueDay || '')
  && time.value===(task.dueAtMs ? timeName(task.dueAtMs) : ''));
const issue = computed(()=>{
  if (props.stale) return '任务已变化，请关闭后重新编辑。';
  if (!withinTextLimit(title.value.trim(),240)) return '标题最多 240 字节，约 80 个汉字。';
  if (delegated.value) {
    if (!withinTextLimit(instruction.value.trim(),4000) || !withinTextLimit(criteria.value.trim(),4000)) return '要求和完成条件各限 4000 字节。';
    if (dueMs.value!=null && (!Number.isFinite(dueMs.value) || dueMs.value<=client.now)) return '请选择未来的跟进时间，或留空。';
  } else {
    if (!withinTextLimit(note.value.trim(),4000)) return '备注最多 4000 字节，请精简。';
    if (dueMs.value!=null && (!Number.isFinite(dueMs.value) || localDateInput(dueMs.value)!==day.value+'T'+time.value)) return '请核对本地日期和时间。';
  }
  return '';
});
const disabled = computed(()=>props.locked || !!issue.value || !title.value.trim()
  || (delegated.value && (!criteria.value.trim() || !instruction.value.trim() || (!task && !available.value.some(c=>c.chatId===chatId.value)))));
async function save() {
  if (disabled.value) return;
  const fields = {title:title.value.trim(),dueAtMs:dueMs.value};
  if (!delegated.value) {
    emit('personal', {...fields, dueDay:fields.dueAtMs==null && day.value ? day.value : null,note:note.value.trim()});
    return;
  }
  const data = {...fields,completionCriteria:criteria.value.trim()};
  const result = (task ? await client.call('tasks.update',{...data,taskId:task.taskId})
    : await client.call('tasks.create',{...data,chatId:chatId.value,instruction:instruction.value.trim()})) as {taskChange?:{taskId:string;existing?:boolean}} | undefined;
  if (result) {
    client.notify(task ? '任务已更新。' : result.taskChange?.existing ? '已找到相同的委托。' : '已创建委托。');
    emit('created',task?.taskId || result.taskChange?.taskId || '');
  }
}
</script>
<template>
  <Modal :open="true" :title="task ? '编辑任务' : '新建任务'"
    :description="delegated ? '青雀按关联会话的授权执行。' : task ? '修改标题和备注不会改动会话原文。' : '创建一条自己跟进的待办，保存在本机。'"
    @update:open="v=>{if(!v) emit('close')}">
    <form class="vt-form" @submit.prevent="save">
      <div v-if="!task" class="vt-options" role="group" aria-label="由谁跟进">
        <button type="button" :aria-pressed="!delegated" @click="delegated=false">我来跟进</button>
        <button type="button" :aria-pressed="delegated" @click="delegated=true">交给青雀</button>
      </div>
      <div v-if="delegated" class="vs-field">
        <label for="task-chat" class="vs-label">关联会话</label>
        <ChoiceMenu v-if="!task" id="task-chat" v-model="chatId" label="任务会话" placeholder="指定任务会话" search="搜索会话" icon="messages" :options="available.map(c=>({label:c.name,value:c.chatId}))"/>
        <p v-else>{{ currentChat }}</p>
        <p v-if="!task && !available.length">请先选择可用的飞书会话。</p>
      </div>
      <label class="vs-field">任务标题
        <input id="task-title" v-model="title" class="vs-input" required maxlength="240" placeholder="写下要办的事" autocomplete="off">
      </label>
      <template v-if="!delegated">
        <div class="vt-date">
          <label class="vs-field">截止日期<input v-model="day" class="vs-input" type="date" min="1970-01-02" max="9999-12-31"></label>
          <label v-if="day" class="vs-field">时间（选填）<input v-model="time" class="vs-input" type="time"></label>
        </div>
        <div class="vt-quick">
          <button type="button" @click="day=localDay(client.now)">今天</button>
          <button type="button" @click="day=localDay(client.now,1)">明天</button>
          <button type="button" @click="day=''">未设日期</button>
        </div>
        <label class="vs-field">备注<textarea v-model="note" class="vs-input" maxlength="4000" rows="3" placeholder="补充说明（可选）"></textarea></label>
      </template>
      <template v-else>
        <label v-if="!task" class="vs-field">具体要求<textarea id="task-instruction" v-model="instruction" class="vs-input" maxlength="4000" rows="3" required placeholder="需要做什么？"></textarea></label>
        <label class="vs-field">完成条件<textarea id="task-completion" v-model="criteria" class="vs-input" maxlength="4000" rows="2" required placeholder="怎样算完成？"></textarea></label>
        <label class="vs-field">下次跟进（选填）<input id="task-due" v-model="due" class="vs-input" type="datetime-local"></label>
        <p v-if="due">到时只检查进展，不会自动完成任务。</p>
      </template>
      <p v-if="issue || client.error" role="alert" class="vs-inline-notice">{{ issue || client.error }}</p>
      <div class="vs-form-actions">
        <button v-if="pauseAvailable" class="vs-button vs-ghost vt-pause" type="button" :disabled="locked || stale" @click="emit('pause')">暂停跟进</button>
        <button class="vs-button" type="button" @click="emit('close')">取消</button>
        <button class="vs-button vs-primary" type="submit" :disabled="disabled">{{ task ? '保存' : delegated ? '创建委托' : '新建任务' }}</button>
      </div>
    </form>
  </Modal>
</template>
