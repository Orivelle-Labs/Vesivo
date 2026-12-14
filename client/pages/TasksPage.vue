<script setup lang="ts">
import { ref } from 'vue';
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
const filter = ref('全部');
</script>
<template><div class="vs-page-heading"><div><h1>任务</h1><p>从一句话开始，持续推进到有结果。</p></div><button class="vs-button vs-primary" disabled type="button"><Icon name="plus" />新任务</button></div><div class="vs-tabs" aria-label="任务筛选"><button v-for="tab in ['全部', '进行中', '待确认', '已完成']" :key="tab" class="vs-tab" :class="{ 'is-active': filter === tab }" type="button" :aria-pressed="filter === tab" @click="filter = tab">{{ tab }}</button></div><div class="vs-split"><section class="vs-panel"><EmptyState icon="tasks" title="还没有任务" detail="任务引擎将在第三阶段开放。" compact /></section><section class="vs-panel"><EmptyState icon="calendar" title="尚未启用自主推进" detail="授权文档查找、承诺跟进和会议协调将在后续阶段接入。这里不会用示例任务表示真实执行。" /></section></div></template>
