<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, ref, watch } from 'vue';
import type { AgentTask } from '../../shared/agent';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { localDateInput, withinTextLimit } from '../agent';
const props = defineProps<{ open: boolean; initialInstruction?: string; task?: AgentTask | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean]; created: [taskId?: string] }>();
const client = useClientStore();
const chatId = ref(''), title = ref(''), instruction = ref(''), completionCriteria = ref(''), due = ref('');
const contextChanged = ref(false);
const availableChats = computed(() => client.selectedChats.filter(chat => chat.selectable));
const currentChatName = computed(() => client.snapshot?.chats.find(chat => chat.chatId === chatId.value)?.name || '关联会话');
watch(() => props.open, open => {
  if (!open) { instruction.value = ''; return; }
  contextChanged.value = false;
  chatId.value = props.task?.chatId ?? availableChats.value[0]?.chatId ?? '';
  title.value = props.task?.title ?? props.initialInstruction?.trim().split('\n')[0]?.slice(0, 80) ?? '';
  instruction.value = props.task?.instruction ?? props.initialInstruction ?? '';
  completionCriteria.value = props.task?.completionCriteria ?? '';
  due.value = props.task?.dueAtMs ? localDateInput(props.task.dueAtMs) : '';
});
watch(() => client.snapshot?.connection.accountAlias, () => { if (props.open) { contextChanged.value = true; chatId.value = ''; title.value = ''; instruction.value = ''; completionCriteria.value = ''; due.value = ''; } });
async function save() {
  if (contextChanged.value || !chatId.value || !title.value.trim()) return;
  if (!withinTextLimit(title.value.trim(), 240) || !withinTextLimit(instruction.value.trim(), 4000) || !withinTextLimit(completionCriteria.value.trim(), 4000)) { client.error = '标题、要求或完成条件过长，请精简。'; return; }
  const dueAtMs = due.value ? new Date(due.value).getTime() : null;
  if (dueAtMs !== null && (!Number.isFinite(dueAtMs) || dueAtMs <= Date.now())) { client.error = '请选择未来的跟进时间，或留空。'; return; }
  const alias = client.snapshot?.connection.accountAlias;
  const result = props.task
    ? await client.call('tasks.update', { taskId: props.task.taskId, title: title.value.trim(), dueAtMs, completionCriteria: completionCriteria.value.trim() })
    : await client.call('tasks.create', { chatId: chatId.value, title: title.value.trim(), instruction: instruction.value.trim(), dueAtMs, completionCriteria: completionCriteria.value.trim() });
  if (alias !== client.snapshot?.connection.accountAlias) return;
  if (result) { emit('update:open', false); emit('created', typeof result === 'object' && 'taskId' in result && typeof result.taskId === 'string' ? result.taskId : undefined); client.notify(props.task ? '任务已更新。' : '任务已保存。'); await client.refresh(); }
}
</script>
<template><Modal :open="open" :title="task ? '修改任务' : '新任务'" description="任务保存在本机，按会话授权执行。" @update:open="$emit('update:open', $event)"><form @submit.prevent="save"><div v-if="contextChanged" class="vs-inline-notice">账号已切换，请关闭后重新编辑。</div><div class="vs-field"><label class="vs-label" for="task-chat">关联会话</label><ChoiceMenu v-if="!task" id="task-chat" v-model="chatId" :disabled="contextChanged" label="任务会话" placeholder="指定任务会话" search="搜索会话" icon="messages" :options="availableChats.map(c=>({label:c.name,value:c.chatId}))"/><p v-else class="vs-field-help">{{ currentChatName }}</p></div><div class="vs-field"><label class="vs-label" for="task-title">任务名称</label><input id="task-title" v-model="title" class="vs-input" maxlength="240" :disabled="contextChanged" required></div><div v-if="!task" class="vs-field"><label class="vs-label" for="task-instruction">具体要求</label><textarea id="task-instruction" v-model="instruction" class="vs-input" rows="4" maxlength="4000" :disabled="contextChanged" required placeholder="需要做什么？"></textarea></div><div class="vs-field"><label class="vs-label" for="task-completion">完成条件</label><textarea id="task-completion" v-model="completionCriteria" class="vs-input" rows="2" maxlength="4000" :disabled="contextChanged" required placeholder="怎样算完成？"></textarea></div><div class="vs-field"><label class="vs-label" for="task-due">下次跟进（选填）</label><input id="task-due" v-model="due" class="vs-input" type="datetime-local" :disabled="contextChanged"><p v-if="due" class="vs-field-help">到时只检查进展，不会自动完成任务。</p></div><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || contextChanged || !chatId || !title.trim() || !completionCriteria.trim() || (!task && !instruction.trim())">{{ task ? '保存修改' : '创建任务' }}</button><button class="vs-button" type="button" @click="$emit('update:open', false)">取消</button></div></form></Modal></template>
