<script setup lang="ts">
import { computed } from 'vue';
import { DialogDescription } from 'reka-ui';
import { taskDate, taskTitle, type TaskRow } from '../tasks';
import Icon from './Icon.vue';
import Modal from './Modal.vue';

const props = defineProps<{
  rows:TaskRow[]; all:boolean; today:string; locked:boolean; busy:boolean; error:string;
}>();
const emit = defineEmits<{close:[]; apply:[]}>();
const count = computed(()=>props.rows.length);
const single = computed(()=>!props.all && count.value===1 ? props.rows[0] : undefined);
const title = computed(()=>props.all ? '清空已完成任务？' : single.value ? '删除这项任务？' : '删除所选的 '+count.value+' 项任务？');
const button = computed(()=>props.all ? '清空 '+count.value+' 项' : single.value ? '确认删除' : '删除 '+count.value+' 项');
</script>

<template>
  <Modal :open="true" :title="title" @update:open="open=>{if (!open && !busy) emit('close')}">
    <template #beforeTitle><span class="vt-delete-icon"><Icon name="trash"/></span></template>
    <div v-if="single" class="vt-delete-scope">
      <strong>{{taskTitle(single.task)}}</strong>
      <small>{{single.room}} · {{taskDate(single.task,today)}}</small>
    </div>
    <ul v-else-if="!all" class="vt-delete-scope">
      <li v-for="{task} in rows" :key="task.taskId">{{taskTitle(task)}}</li>
    </ul>
    <DialogDescription v-if="all">将删除当前账号的全部 <strong>{{count}} 项</strong>已完成任务。待办、待确认任务和会话消息都会保留。清空后无法恢复。</DialogDescription>
    <DialogDescription v-else>只删除任务记录，保留会话消息。删除后无法恢复。</DialogDescription>
    <p v-if="error" role="alert">{{error}}</p>
    <div class="vs-form-actions">
      <button class="vs-button" type="button" :disabled="busy" @click="emit('close')">取消</button>
      <button class="vs-button vt-danger" type="button" :disabled="locked || busy" @click="emit('apply')">{{busy ? '正在删除…' : button}}</button>
    </div>
  </Modal>
</template>
