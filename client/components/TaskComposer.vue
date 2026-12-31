<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { AgentTask } from '../../shared/agent';
import type { PersonalTaskFields } from '../../shared/ipc';
import ChoiceMenu from './ChoiceMenu.vue';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { localDateInput, withinTextLimit } from '../agent';
import { localDay, participationReview, timeName } from '../tasks';
import { resourceTaskOptions } from '../delegation';

const props = defineProps<{ task?: AgentTask | null; resources?:boolean; stale:boolean; locked:boolean }>();
const emit = defineEmits<{ close: []; pause: []; saved: [taskId:string]; personal:[fields:PersonalTaskFields] }>();
const client = useClientStore();
const task = props.task;
const review = task && participationReview(task);
const resources = !task && !!props.resources;
const delegated = resources || !!task && !task.localOnly;
const chatId=ref(''), instruction=ref(''), permissionChanged=ref(false);
const options=computed(()=>resources ? resourceTaskOptions(client.snapshot,client.now) : []);
const selected=computed(()=>options.value.find(o=>o.value===chatId.value));
watch(options,(available,prior)=>{
  if (!chatId.value) return;
  if (available.find(o=>o.value===chatId.value)?.version!==prior.find(o=>o.value===chatId.value)?.version) {
    chatId.value='';
    permissionChanged.value=true;
  }
});
const title = ref(task?.title ?? ''), note = ref(task?.note ?? '');
const day = ref(task?.dueAtMs ? localDay(task.dueAtMs) : task?.dueDay || '');
const time = ref(task?.dueAtMs ? timeName(task.dueAtMs) : '');
const criteria = ref(task?.completionCriteria ?? '');
const due = ref(task?.dueAtMs ? localDateInput(task.dueAtMs) : '');
watch(day, v=>{ if (!v) time.value = ''; });
const currentChat = computed(()=>client.snapshot?.chats.find(c=>c.chatId===task?.chatId)?.name || '关联会话');
const dueMs = computed(()=>delegated ? (due.value ? new Date(due.value).getTime() : null)
  : day.value && time.value ? new Date(day.value+'T'+time.value).getTime() : null);
const pauseAvailable = computed(()=>!review && task?.localOnly && task.localVersion && task.status==='waiting_information'
  && title.value===task.title && note.value===(task.note ?? '') && day.value===(task.dueAtMs ? localDay(task.dueAtMs) : task.dueDay || '')
  && time.value===(task.dueAtMs ? timeName(task.dueAtMs) : ''));
const issue = computed(()=>{
  if (props.stale) return '任务已变化，请关闭后重新编辑。';
  if (!withinTextLimit(title.value.trim(),240)) return '标题最多 240 字节，约 80 个汉字。';
  if (delegated) {
    if (resources && !options.value.length) return '已无可用的资料或日程授权，请先核对会话和模型设置。';
    if (resources && permissionChanged.value) return '会话授权已变化，请重新选择并核对。';
    if (resources && !withinTextLimit(instruction.value.trim(),4000)) return '具体要求最多 4000 字节。';
    if (!withinTextLimit(criteria.value.trim(),4000)) return '完成条件最多 4000 字节。';
    if (dueMs.value!=null && (!Number.isFinite(dueMs.value) || dueMs.value<=client.now)) return '请选择未来的跟进时间，或留空。';
  } else {
    if (!withinTextLimit(note.value.trim(),4000)) return '备注最多 4000 字节，请精简。';
    if (dueMs.value!=null && (!Number.isFinite(dueMs.value) || localDateInput(dueMs.value)!==day.value+'T'+time.value)) return '请核对本地日期和时间。';
  }
  return '';
});
const disabled = computed(()=>props.locked || !!issue.value || !title.value.trim()
  || (resources && (!selected.value || !instruction.value.trim() || client.busyFor('chat',{chatId:chatId.value})))
  || (delegated && !criteria.value.trim()));
async function save() {
  if (disabled.value) return;
  const fields = {title:title.value.trim(),dueAtMs:dueMs.value};
  if (!delegated) {
    emit('personal', {...fields, dueDay:fields.dueAtMs==null && day.value ? day.value : null,note:note.value.trim()});
    return;
  }
  const data = {...fields,completionCriteria:criteria.value.trim()};
  if (resources && selected.value) {
    const result=await client.call('tasks.create',{...data,chatId:selected.value.value,instruction:instruction.value.trim()}) as
      {taskChange?:{taskId?:string;existing?:boolean}}|undefined;
    if (!result?.taskChange?.taskId) return;
    client.notify(result.taskChange.existing?'已找到相同的任务。':'已创建任务。');
    emit('saved',result.taskChange.taskId);
  } else if (task && await client.call('tasks.update',{...data,taskId:task.taskId})) {
    client.notify('任务已更新。');
    emit('saved',task.taskId);
  }
}
</script>
<template>
  <Modal :open="true" :title="resources ? '查资料或安排日程' : review ? '编辑并加入待办' : task ? '编辑任务' : '新建待办'"
    :description="resources ? '确认后按会话授权查资料或安排日程，已授权的日程和邀请可能直接创建。发消息前会核对正文。' : delegated ? '青雀按关联会话的授权执行。' : task?.participation ? '保存后由你自己跟进，青雀停止核对群内进展。群聊原文会保留。' : task ? '修改标题和备注不会改动会话原文。' : '创建一条自己跟进的待办，保存在本机。'"
    @update:open="v=>{if(!v) emit('close')}">
    <form class="vt-form" @submit.prevent="save">
      <div v-if="resources" class="vs-field">
        <label for="task-chat" class="vs-label">关联会话</label>
        <ChoiceMenu id="task-chat" v-model="chatId" label="关联会话" placeholder="选择已授权会话" search="搜索会话" icon="messages"
          :options="options" :disabled="locked || !options.length" @update:model-value="permissionChanged=false"/>
        <p v-if="selected" class="vs-field-help">允许{{selected.detail}}</p>
      </div>
      <div v-else-if="delegated" class="vs-field">
        <span class="vs-label">关联会话</span>
        <p>{{ currentChat }}</p>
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
        <label v-if="resources" class="vs-field">具体要求<textarea id="task-instruction" v-model="instruction" class="vs-input"
          maxlength="4000" rows="3" required placeholder="写明要查找的资料，或要安排的时间和参会人"></textarea></label>
        <label class="vs-field">完成条件<textarea id="task-completion" v-model="criteria" class="vs-input" maxlength="4000" rows="2" required placeholder="怎样算完成？"></textarea></label>
        <label class="vs-field">下次跟进（选填）<input id="task-due" v-model="due" class="vs-input" type="datetime-local"></label>
        <p v-if="due">到时只检查进展，不会自动完成任务。</p>
      </template>
      <p v-if="issue || client.error" role="alert" class="vs-inline-notice">{{ issue || client.error }}</p>
      <div class="vs-form-actions">
        <button v-if="pauseAvailable" class="vs-button vs-ghost vt-pause" type="button" :disabled="locked || stale" @click="emit('pause')">暂停跟进</button>
        <button class="vs-button" type="button" @click="emit('close')">取消</button>
        <button class="vs-button vs-primary" type="submit" :disabled="disabled">{{ resources ? '确认创建任务' : review ? '加入待办' : task ? '保存' : '新建待办' }}</button>
      </div>
    </form>
  </Modal>
</template>
