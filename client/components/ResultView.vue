<script setup lang="ts">
import { computed } from 'vue';
import Icon from './Icon.vue';
import { stepLabels } from '../agent';
const props = defineProps<{ value: unknown }>();
const result = computed(() => props.value && typeof props.value === 'object' && !Array.isArray(props.value) ? props.value as Record<string, unknown> : null);
const summary = computed(() => typeof props.value === 'string' ? props.value : typeof result.value?.summary === 'string' ? result.value.summary : '');
const evidence = computed(() => {
  const data = result.value?.evidence;
  const fields = data && typeof data === 'object' && !Array.isArray(data) ? { ...data as Record<string, unknown> } : {};
  if (result.value?.operationIds) fields.operationIds = result.value.operationIds;
  const names: Record<string, string> = { documentId: '来源文档', sourceUrl: '来源链接', revision: '来源版本', platformMessageId: '平台消息', eventId: '日程记录', calendarId: '目标日历', operationId: '操作记录', operationIds: '关联操作', timeZone: '时区', startTime: '开始时间', endTime: '结束时间', attendeeIds: '日程邀请对象', messageIds: '依据消息' };
  return Object.entries(fields).filter(([key, value]) => key in names && (typeof value === 'string' || key === 'revision' && typeof value === 'number' || Array.isArray(value) && value.every(v => typeof v === 'string'))).map(([key, value]) => ({ label: names[key], value: Array.isArray(value) ? value.join('、') : String(value) }));
});
</script>
<template><div v-if="summary || result?.status || evidence.length" class="vs-result-view"><p v-if="summary" class="vs-preserve-text">{{ summary }}</p><p v-if="typeof result?.status === 'string'" class="vs-field-help">{{ stepLabels[result.status] || '已有执行记录' }}</p><details v-if="evidence.length" class="vs-field-help vs-gap-top"><summary><Icon name="document" />查看结果依据与来源</summary><dl class="vs-evidence-list"><template v-for="item in evidence" :key="item.label"><dt>{{ item.label }}</dt><dd class="vs-preserve-text">{{ item.value }}</dd></template></dl></details></div></template>
