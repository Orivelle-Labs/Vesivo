<script setup lang="ts">
import type { AgentBudget } from '../../shared/agent';
import type { ModelConfig } from '../../shared/ipc';
import { modelBudgetDescription } from '../model-state';
const props = defineProps<{ modelValue: AgentBudget; prefix: string; disabled?: boolean; protocol?: ModelConfig['protocol'] }>();
const emit = defineEmits<{ 'update:modelValue': [value: AgentBudget] }>();
const fields: {key:keyof AgentBudget;label:string;min:number;max:number;step:number;unit?:number}[] = [
  { key: 'maxModelCalls', label: '累计推理回合上限', min: 1, max: 200, step: 1 },
  { key: 'maxTaskModelCalls', label: '单任务累计推理回合上限', min: 1, max: 24, step: 1 },
  { key: 'maxToolCalls', label: '累计工具调用上限', min: 1, max: 400, step: 1 },
  { key: 'maxTokens', label: '累计 token 预算', min: 2048, max: 2000000, step: 1 },
  { key: 'maxDurationMs', label: '每任务运行上限（秒）', min: 1, max: 600, step: 1, unit: 1000 },
  { key: 'maxWrites', label: '累计外部动作上限', min: 0, max: 100, step: 1 },
  { key: 'maxFollowUps', label: '每任务跟进上限', min: 0, max: 20, step: 1 },
  { key: 'followUpCooldownMs', label: '跟进最小间隔（分钟）', min: 1, max: 43200, step: 1, unit: 60000 },
  { key: 'activeHoursStart', label: '开始跟进（本地时）', min: 0, max: 23, step: 1 },
  { key: 'activeHoursEnd', label: '结束跟进（本地时）', min: 1, max: 24, step: 1 },
];
function fieldValue(key: keyof AgentBudget, unit = 1) { const value = key === 'maxTaskModelCalls' ? props.modelValue.maxTaskModelCalls ?? 8 : props.modelValue[key]; return value / unit; }
function update(key: keyof AgentBudget, event: Event, unit = 1) { const value = Number((event.target as HTMLInputElement).value) * unit; emit('update:modelValue', { ...props.modelValue, [key]: value }); }
</script>
<template><div class="vs-two-columns"><div v-for="field in fields" :key="field.key" class="vs-field"><label class="vs-label" :for="`${prefix}-${field.key}`">{{ field.key === 'maxTokens' && (protocol === 'codex-app-server' || protocol === 'codex-cli') ? '停止下一轮的 token 阈值' : field.label }}</label><input :id="`${prefix}-${field.key}`" class="vs-input" type="number" :value="fieldValue(field.key, field.unit)" :min="field.min" :max="field.max" :step="field.step" :disabled="disabled" required @input="update(field.key, $event, field.unit)"></div></div><p class="vs-field-help">跟进时段不能跨天。任务和会话上限同时生效，取消、失败或重启不重置用量。</p><p class="vs-field-help">{{ modelBudgetDescription(protocol) }}</p></template>
