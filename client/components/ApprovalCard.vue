<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { AgentApproval } from '../../shared/agent';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { approvalFields, dateLabel, toolLabels } from '../agent';
const props = defineProps<{ approval: AgentApproval }>();
const client = useClientStore();
const open = ref(false), reviewed = ref(false), now = ref(Date.now());
const clock = setInterval(() => { now.value = Date.now(); }, 1000);
onBeforeUnmount(() => clearInterval(clock));
const chatName = (id: string) => client.snapshot?.chats.find(chat => chat.chatId === id)?.name || '未识别会话';
const fields = computed(() => approvalFields(props.approval, chatName, client.snapshot?.agent.policies.find(policy => policy.policyId === props.approval.policyId && policy.version === props.approval.policyVersion)?.documentSources));
const current = computed(() => client.snapshot?.agent.approvals.find(a => a.approvalId === props.approval.approvalId));
const canDecide = computed(() => current.value?.status === 'pending' && current.value.expiresAtMs > now.value && current.value.digest === props.approval.digest && current.value.policyVersion === props.approval.policyVersion);
const source = computed(() => client.snapshot?.agent.tasks.find(task => task.taskId === props.approval.taskId)?.source);
watch([() => props.approval.approvalId, () => props.approval.digest, () => props.approval.policyVersion, () => props.approval.chatId], () => { reviewed.value = false; });
watch(() => client.snapshot?.connection.accountAlias, () => { open.value = false; reviewed.value = false; });
async function decide(decision: 'approve' | 'reject') {
  if (!canDecide.value || (decision === 'approve' && !reviewed.value)) return;
  const result = await client.call('approvals.decide', { approvalId: props.approval.approvalId, decision });
  if (result) { open.value = false; reviewed.value = false; client.notify(decision === 'approve' ? '已批准本次操作，执行前会再核对。' : '已拒绝本次操作。'); await client.refresh(); }
}
</script>
<template><article class="vs-attention"><span class="vs-attention-icon"><Icon name="shield" /></span><div class="vs-flex-copy"><h3>{{ toolLabels[approval.toolName] || '待审批操作' }}</h3><p>{{ approval.reason }}<br>{{ chatName(approval.chatId) }} · 截止 {{ dateLabel(approval.expiresAtMs) }}</p><button class="vs-button vs-primary" type="button" @click="open = true; reviewed = false">查看详情<Icon name="chevron" /></button></div></article><Modal :open="open" title="审阅本次操作" description="仅批准当前策略下的这一次操作，目标和内容如下。" wide @update:open="open = $event"><dl class="vs-review-fields"><template v-for="field in fields" :key="field.label"><dt>{{ field.label }}</dt><dd :class="{ 'vs-preserve-text': field.multiline }">{{ field.value || '未提供' }}</dd></template><dt>任务来源</dt><dd>{{ source?.type === 'owner_gui' ? '本人创建或确认' : '会话消息，待本人确认承诺' }}<span v-if="source?.messageIds.length" class="vs-field-help vs-break-anywhere"> · {{ source.messageIds.join('、') }}</span></dd><dt>操作原因</dt><dd>{{ approval.reason }}</dd><dt>批准期限</dt><dd>{{ dateLabel(approval.expiresAtMs) }}</dd></dl><div v-if="approval.toolName === 'messages_reply'" class="vs-inline-notice">请核对正文、标识和引用。暂停无法保证撤回消息。</div><div v-if="approval.toolName === 'calendar_create'" class="vs-inline-notice">参会人可能收到通知。日程创建后仍需对方接受邀请。</div><p v-if="!canDecide" class="vs-inline-notice">审批已失效，请查看最新任务状态。</p><label class="vs-consent vs-gap-top"><input v-model="reviewed" type="checkbox" :disabled="!canDecide"><span>我已核对目标、内容、来源和对外影响。</span></label><div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="!canDecide || !reviewed || client.busy || !client.canRunAgent" @click="decide('approve')">批准这一次</button><button class="vs-button" type="button" :disabled="!canDecide || client.busy" @click="decide('reject')">拒绝这一次</button><button class="vs-button vs-ghost" type="button" @click="open = false">稍后决定</button></div></Modal></template>
