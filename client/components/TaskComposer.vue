<script setup lang="ts">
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
  if (!withinTextLimit(title.value.trim(), 240) || !withinTextLimit(instruction.value.trim(), 4000) || !withinTextLimit(completionCriteria.value.trim(), 4000)) { client.error = '任务内容较长，请缩短标题、具体要求或完成条件后保存。'; return; }
  const dueAtMs = due.value ? new Date(due.value).getTime() : null;
  if (dueAtMs !== null && (!Number.isFinite(dueAtMs) || dueAtMs <= Date.now())) { client.error = '请填写未来的跟进时间，或留空。'; return; }
  const alias = client.snapshot?.connection.accountAlias;
  const result = props.task
    ? await client.call('tasks.update', { taskId: props.task.taskId, title: title.value.trim(), dueAtMs, completionCriteria: completionCriteria.value.trim() })
    : await client.call('tasks.create', { chatId: chatId.value, title: title.value.trim(), instruction: instruction.value.trim(), dueAtMs, completionCriteria: completionCriteria.value.trim() });
  if (alias !== client.snapshot?.connection.accountAlias) return;
  if (result) { emit('update:open', false); emit('created', typeof result === 'object' && 'taskId' in result && typeof result.taskId === 'string' ? result.taskId : undefined); client.notify(props.task ? '任务已更新。后续动作仍按当前策略核验。' : '任务已保存到本机。代理会在当前授权与预算内推进。'); await client.refresh(); }
}
</script>
<template><Modal :open="open" :title="task ? '修改任务' : '交给代理一件事'" description="任务会保存在本机，外部回复、资料访问与邀请仍遵守关联会话的当前授权。" @update:open="$emit('update:open', $event)"><form @submit.prevent="save"><div v-if="contextChanged" class="vs-inline-notice">当前账号已变化。请关闭后，在新账号下重新创建或编辑。</div><div class="vs-field"><label class="vs-label" for="task-chat">关联会话</label><select v-if="!task" id="task-chat" v-model="chatId" class="vs-input" :disabled="contextChanged" required><option value="" disabled>选择已关注的会话</option><option v-for="chat in availableChats" :key="chat.chatId" :value="chat.chatId">{{ chat.name }}</option></select><p v-else class="vs-field-help">{{ currentChatName }}</p></div><div class="vs-field"><label class="vs-label" for="task-title">任务名称</label><input id="task-title" v-model="title" class="vs-input" maxlength="240" :disabled="contextChanged" required></div><div v-if="!task" class="vs-field"><label class="vs-label" for="task-instruction">具体要求</label><textarea id="task-instruction" v-model="instruction" class="vs-input" rows="4" maxlength="4000" :disabled="contextChanged" required placeholder="说明需要推进的事项、已知背景和约束。"></textarea></div><div class="vs-field"><label class="vs-label" for="task-completion">完成条件</label><textarea id="task-completion" v-model="completionCriteria" class="vs-input" rows="2" maxlength="4000" :disabled="contextChanged" required placeholder="怎样的交付或确认代表事情已完成？"></textarea></div><div class="vs-field"><label class="vs-label" for="task-due">下次跟进时间（可留空）</label><input id="task-due" v-model="due" class="vs-input" type="datetime-local" :disabled="contextChanged"><p class="vs-field-help">到达时间只触发获准的检查，不会自动把任务标为完成。</p></div><div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || contextChanged || !chatId || !title.trim() || !completionCriteria.trim() || (!task && !instruction.trim())">{{ task ? '保存修改' : '创建任务' }}</button><button class="vs-button" type="button" @click="$emit('update:open', false)">取消</button></div></form></Modal></template>
