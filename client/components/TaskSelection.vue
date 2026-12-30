<script setup lang="ts">
import { taskDate, taskTitle, type TaskRow } from '../tasks';
import Icon from './Icon.vue';

defineProps<{rows:TaskRow[]; today:string; total:number; filtered:boolean; locked:boolean}>();
const emit = defineEmits<{uncheck:[id:string]; delete:[]}>();
</script>

<template>
  <section class="right" aria-label="已选任务">
    <div class="details">
      <div class="hero">
        <span class="pill"><Icon name="check" class="vt-select-icon"/>批量选择</span>
        <h2>{{rows.length ? '已选 '+rows.length+' 项任务' : '选择已完成的任务'}}</h2>
        <div class="props">{{filtered ? '当前搜索结果共 '+total+' 项' : '共 '+total+' 项已完成任务'}}</div>
      </div>
      <div class="content">
        <ol v-if="rows.length">
          <li v-for="({task,room},i) in rows" :key="task.taskId" class="pick-item">
            <span class="number">{{i+1}}</span>
            <div class="grow">
              <strong>{{taskTitle(task)}}</strong>
              <div class="meta"><span class="time">{{taskDate(task,today)}}</span><span class="vert"></span><span class="clip from">{{room}}</span></div>
            </div>
            <button type="button" :aria-label="'取消选择 '+taskTitle(task)" title="取消选择" @click="emit('uncheck',task.taskId)"><Icon name="x"/></button>
          </li>
        </ol>
        <div v-else class="pick-empty"><Icon name="check" class="vt-select-icon"/>在左侧勾选任务，所选内容会显示在这里。</div>
      </div>
    </div>
    <div class="foot">
      <span class="hint"><Icon name="messages"/>会话消息会保留</span><span class="grow"></span>
      <button type="button" class="btn vt-danger" :disabled="locked || !rows.length" @click="emit('delete')"><Icon name="trash"/>删除所选</button>
    </div>
  </section>
</template>
