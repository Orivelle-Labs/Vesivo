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
  if (result) { open.value = false; reviewed.value = false; client.notify(decision === 'approve' ? '本次具体操作已批准，执行前仍会核验当前范围与状态。' : '已拒绝本次操作。'); await client.refresh(); }
}
</script>
<template><article class="vs-attention"><span class="vs-attention-icon"><Icon name="shield" /></span><div class="vs-flex-copy"><h3>{{ toolLabels[approval.toolName] || '一项具体操作需要你决定' }}</h3><p>{{ approval.reason }}<br>{{ chatName(approval.chatId) }} · 截止 {{ dateLabel(approval.expiresAtMs) }}</p><button class="vs-button vs-primary" type="button" @click="open = true; reviewed = false">查看具体影响<Icon name="chevron" /></button></div></article><Modal :open="open" title="审阅本次操作" description="此批准仅绑定下面的目标、最终内容和当前策略版本，不会扩大后续自动执行范围。" wide @update:open="open = $event"><dl class="vs-review-fields"><template v-for="field in fields" :key="field.label"><dt>{{ field.label }}</dt><dd :class="{ 'vs-preserve-text': field.multiline }">{{ field.value || '未提供' }}</dd></template><dt>任务来源</dt><dd>{{ source?.type === 'owner_gui' ? '本人在客户端下达或确认' : '原会话中的信息，需本人确认是否构成承诺' }}<span v-if="source?.messageIds.length" class="vs-field-help vs-break-anywhere"> · {{ source.messageIds.join('、') }}</span></dd><dt>操作原因</dt><dd>{{ approval.reason }}</dd><dt>批准期限</dt><dd>{{ dateLabel(approval.expiresAtMs) }}</dd></dl><div v-if="approval.toolName === 'messages_reply'" class="vs-inline-notice">正文包含最终代回复标识和引用。发送后可能已被对方接收；暂停不能保证撤回已接受的消息。</div><div v-if="approval.toolName === 'calendar_create'" class="vs-inline-notice">创建日程并邀请列出的参会人可能发送通知。创建成功不代表参会人已接受邀请。</div><p v-if="!canDecide" class="vs-inline-notice">这项批准已结束、内容已变化或不再属于当前账号。请查看最新任务状态。</p><label class="vs-consent vs-gap-top"><input v-model="reviewed" type="checkbox" :disabled="!canDecide"><span>我已核对具体目标、正文或日程内容、资料来源与对外影响。</span></label><div class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="!canDecide || !reviewed || client.busy || !client.canRunAgent" @click="decide('approve')">批准这一次</button><button class="vs-button" type="button" :disabled="!canDecide || client.busy" @click="decide('reject')">拒绝这一次</button><button class="vs-button vs-ghost" type="button" @click="open = false">稍后决定</button></div></Modal></template>
