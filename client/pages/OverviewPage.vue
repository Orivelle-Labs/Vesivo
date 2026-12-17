<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
import ApprovalCard from '../components/ApprovalCard.vue';
import TaskComposer from '../components/TaskComposer.vue';
import { useClientStore } from '../stores/client';
import { dateLabel, needsAttention, taskActivity } from '../agent';
const client = useClientStore();
const instruction = ref(''), composerOpen = ref(false);
const date = new Intl.DateTimeFormat('zh-CN', { month: 'long', day: 'numeric', weekday: 'long' }).format(new Date());
const greeting = computed(() => client.snapshot?.connection.displayName ? `你好，${client.snapshot.connection.displayName}` : '你好');
const recentTasks = computed(() => [...(client.snapshot?.agent.tasks ?? [])].sort((a, b) => b.updatedAtMs - a.updatedAtMs).slice(0, 5));
const attentionTasks = computed(() => client.currentTasks.filter(task => needsAttention(task.status) && !client.pendingApprovals.some(approval => approval.taskId === task.taskId)));
const validPolicies = computed(() => (client.snapshot?.agent.policies ?? []).filter(policy => policy.enabled && !policy.readBlocked && !policy.revoked && !policy.takenOver && policy.expiresAtMs > client.now && policy.modelFingerprint === client.snapshot?.model?.fingerprint));
const showPolicySetup = computed(() => client.feishuReady && !validPolicies.value.length && !client.pendingApprovals.length && !attentionTasks.value.length);
watch(() => client.snapshot?.connection.accountAlias, () => { instruction.value = ''; composerOpen.value = false; });
watch(() => client.snapshot?.data.bodyCount, (count, previous) => { if (typeof count === 'number' && typeof previous === 'number' && count < previous) { instruction.value = ''; composerOpen.value = false; } });
function compose() { if (instruction.value.trim() && client.selectedChats.length) composerOpen.value = true; }
function chatName(chatId: string) { return client.snapshot?.chats.find(chat => chat.chatId === chatId)?.name || '关联会话'; }
</script>
<template>
  <div class="vs-page-heading"><div><div class="vs-eyebrow">{{ date }}</div><h1>{{ greeting }}</h1></div><span class="vs-chip" :class="{ neutral: !client.snapshot?.autonomousEnabled }"><span class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.autonomousEnabled }"></span>{{ client.runtimeLabel }}</span></div>
  <div class="vs-home-layout">
    <div class="vs-home-primary">
      <div v-if="client.pendingApprovals.length || attentionTasks.length" class="vs-section-heading"><h2>待处理<span class="vs-section-counter">{{ client.pendingApprovals.length + attentionTasks.length }}</span></h2></div>
      <ApprovalCard v-for="approval in client.pendingApprovals" :key="approval.approvalId" :approval="approval" />
      <section v-for="task in attentionTasks.slice(0, 3)" :key="task.taskId" class="vs-attention"><span class="vs-attention-icon"><Icon name="info" /></span><div><h3>{{ task.title || '任务需要处理' }}</h3><p>{{ task.reason || taskActivity(task) }}</p><RouterLink :to="{ path: '/tasks', query: { task: task.taskId } }" class="vs-button">查看任务<Icon name="chevron" /></RouterLink></div></section>
      <section v-if="!client.feishuReady" class="vs-attention"><span class="vs-attention-icon"><Icon name="shield" /></span><div><h3>连接飞书</h3><p>确认账号后查看会话新动态。</p><button class="vs-button vs-primary" type="button" @click="client.connectionOpen = true">开始连接<Icon name="external" /></button></div></section>
      <section v-else-if="showPolicySetup" class="vs-attention"><span class="vs-attention-icon"><Icon name="shield" /></span><div><h3>设置全局权限</h3><p>统一设置读取和执行策略，发送前逐条确认。</p><RouterLink to="/conversations" class="vs-button">查看会话<Icon name="chevron" /></RouterLink></div></section>
      <div class="vs-section-heading"><h2>近期任务</h2><RouterLink to="/tasks" class="vs-text-action">全部任务<Icon name="chevron" /></RouterLink></div>
      <div v-if="client.currentTasks.length" class="vs-work-list"><RouterLink v-for="task in client.currentTasks.slice(0, 5)" :key="task.taskId" :to="{ path: '/tasks', query: { task: task.taskId } }" class="vs-work-row"><span class="vs-work-icon"><Icon :name="task.status === 'unknown' ? 'info' : 'tasks'" /></span><span class="vs-work-copy"><strong>{{ task.title || '任务正文已删除' }}</strong><small>{{ chatName(task.chatId) }}<template v-if="task.reason"> · {{ task.reason }}</template></small></span><span class="vs-row-end"><span class="vs-chip" :class="{ waiting: needsAttention(task.status), neutral: task.status === 'paused' }">{{ taskActivity(task) }}</span></span></RouterLink></div>
      <div v-else class="vs-work-list"><EmptyState icon="tasks" title="暂无进行中的任务" compact /></div>
      <section v-if="recentTasks.length" class="vs-recent"><div class="vs-section-heading"><h2>最近进展</h2></div><div v-for="task in recentTasks" :key="task.taskId" class="vs-activity"><time :title="dateLabel(task.updatedAtMs)">{{ new Date(task.updatedAtMs).toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' }) }}</time><span class="vs-dot"></span><p><RouterLink :to="{ path: '/tasks', query: { task: task.taskId } }"><strong>{{ task.title || '任务正文已删除' }}</strong></RouterLink> · {{ taskActivity(task) }}<span class="vs-field-help"> · {{ new Date(task.updatedAtMs).toLocaleDateString('zh-CN') }}</span></p></div></section>
      <form class="vs-composer" @submit.prevent="compose"><Icon name="sparkle" /><input v-model="instruction" aria-label="任务指令" maxlength="6000" :disabled="!client.snapshot || !client.selectedChats.length" :placeholder="client.selectedChats.length ? '输入任务…' : '暂无可用会话'"><button class="vs-send" type="submit" :disabled="!instruction.trim() || !client.selectedChats.length || !client.snapshot" aria-label="创建任务"><Icon name="arrow" /></button></form>
    </div>
    <aside class="vs-home-secondary"><section class="vs-summary-panel"><div class="vs-summary-top"><Icon name="waypoints" /><span>自主代理</span></div><div class="vs-summary-numbers"><div><strong>{{ client.newChats.length || client.recentChats.length }}</strong><small>{{ client.newChats.length ? '会话新动态' : '最近活跃' }}</small></div><div><strong>{{ client.snapshot?.data.taskCount ?? 0 }}</strong><small>本机任务</small></div></div><div class="vs-pair"><span>已启用策略</span><span>{{ validPolicies.length }} 个</span></div><div class="vs-pair"><span>外部动作</span><span>{{ client.canRunAgent && client.snapshot?.writesEnabled ? '受策略限制' : '已关闭' }}</span></div><div class="vs-form-actions"><button class="vs-button" type="button" :disabled="!client.snapshot || client.busy || (!client.snapshot.agent.enabled && (!validPolicies.length || !client.canRunAgent))" @click="client.call('agent.configure', { enabled: !client.snapshot?.agent.enabled })">{{ client.snapshot?.agent.enabled ? '关闭自主代理' : '启用自主代理' }}</button></div><p v-if="client.feishuReady && client.snapshot?.runtime.paused" class="vs-field-help">点击「继续活动」恢复运行。</p><div class="vs-mini-divider"></div><div class="vs-connection-detail"><span class="vs-platform-symbol"><Icon name="send" /></span><span>飞书<small>{{ client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.feishuReady }"></span></div><RouterLink v-if="!showPolicySetup" to="/conversations" class="vs-text-action">查看会话<Icon name="chevron" /></RouterLink></section><section class="vs-side-note"><RouterLink to="/memory" class="vs-inline-link"><Icon name="brain" />查看记忆<span v-if="client.snapshot?.data.memoryCount">（{{ client.snapshot.data.memoryCount }}）</span><Icon name="external" /></RouterLink></section></aside>
  </div>
  <TaskComposer :open="composerOpen" :initial-instruction="instruction" @update:open="composerOpen = $event" @created="instruction = ''" />
</template>
