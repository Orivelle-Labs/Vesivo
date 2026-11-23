<script setup lang="ts">
import { computed } from 'vue';
import { RouterLink } from 'vue-router';
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
import { useClientStore } from '../stores/client';
const client = useClientStore();
const date = new Intl.DateTimeFormat('zh-CN', { month: 'long', day: 'numeric', weekday: 'long' }).format(new Date());
const greeting = computed(() => client.snapshot?.connection.displayName ? `你好，${client.snapshot.connection.displayName}。` : '你好。');
</script>
<template>
  <div class="vs-page-heading"><div><div class="vs-eyebrow">{{ date }}</div><h1>{{ greeting }}</h1><p>{{ client.selectedChats.length ? `已选择 ${client.selectedChats.length} 个会话，按本人批准的有限范围读取。` : '从连接你的飞书开始，划定你希望关注的范围。' }}</p></div><span class="vs-chip neutral"><span class="vs-dot is-inactive"></span>自主代理尚未启用</span></div>
  <div class="vs-home-layout">
    <div class="vs-home-primary">
      <div class="vs-section-heading"><h2>需要你决定</h2></div>
      <section class="vs-attention"><span class="vs-attention-icon"><Icon name="shield" /></span><div><h3>{{ client.snapshot?.connection.readReady ? '管理本人授权的范围' : '连接你的飞书本人账号' }}</h3><p>{{ client.snapshot?.connection.readReady ? '选择会话与未来动作边界，再单独批准有期限和累计上限的只读窗口。第二阶段不会自主发送消息。' : '由 Vesivo 管理官方连接组件，在飞书页面确认你的账号与访问范围。' }}</p><div class="vs-attention-actions"><button class="vs-button vs-primary" type="button" @click="client.connectionOpen = true">{{ client.snapshot?.connection.readReady ? '查看连接' : '开始连接' }}<Icon name="external" /></button><RouterLink to="/conversations" class="vs-button">管理会话与授权</RouterLink></div></div></section>
      <div class="vs-section-heading"><h2>客户端准备</h2><RouterLink to="/settings" class="vs-text-action">查看设置<Icon name="chevron" /></RouterLink></div>
      <div class="vs-work-list"><RouterLink to="/conversations" class="vs-work-row"><span class="vs-work-icon"><Icon name="messages" /></span><span class="vs-work-copy"><strong>选择关注的会话</strong><small>联系人和普通群 · 发现列表不会读取消息</small></span><span class="vs-row-end"><span class="vs-chip" :class="{ neutral: !client.selectedChats.length }">{{ client.selectedChats.length ? `${client.selectedChats.length} 个已选择` : '尚未选择' }}</span></span></RouterLink><RouterLink to="/settings" class="vs-work-row"><span class="vs-work-icon"><Icon name="plug" /></span><span class="vs-work-copy"><strong>配置你的模型</strong><small>使用你选择的 OpenAI 兼容接口</small></span><span class="vs-row-end"><span class="vs-chip" :class="{ neutral: !client.snapshot?.model?.keyConfigured }">{{ client.snapshot?.model?.keyConfigured ? '已配置' : '尚未配置' }}</span></span></RouterLink></div>
      <section class="vs-recent"><div class="vs-section-heading"><h2>执行记录</h2></div><EmptyState icon="clock" title="尚无自主执行记录" detail="当前仅提供客户端基础与受控读取。自主任务、长期记忆和人工接管将在第三阶段实现。" compact /></section>
      <div class="vs-composer"><Icon name="sparkle" /><input aria-label="任务指令" disabled placeholder="自主任务将在第三阶段开放"><button class="vs-send" type="button" disabled aria-label="任务指令尚未开放"><Icon name="arrow" /></button></div>
    </div>
    <aside class="vs-home-secondary"><section class="vs-summary-panel"><div class="vs-summary-top"><Icon name="waypoints" /><span>你的代理</span></div><p class="vs-summary-intro">由你选择连接、关注范围和动作许可。当前自主执行保持关闭。</p><div class="vs-summary-numbers"><div><strong>{{ client.selectedChats.length }}</strong><small>已选会话</small></div><div><strong>0</strong><small>自主任务</small></div></div><div class="vs-pair"><span>当前方式</span><span>获准的有限只读</span></div><div class="vs-pair"><span>自主发送</span><span>未开放</span></div><div class="vs-mini-divider"></div><div class="vs-connection-detail"><span class="vs-platform-symbol"><Icon name="send" /></span><span>飞书<small>{{ client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.connection.readReady }"></span></div><RouterLink to="/conversations" class="vs-text-action">管理会话与授权<Icon name="chevron" /></RouterLink></section><section class="vs-side-note"><div class="vs-side-note-title"><Icon name="brain" /><span>记忆由你掌握</span></div><p>消息与许可保存在这台 Mac。长期记忆引擎尚未启用。</p><RouterLink to="/memory" class="vs-inline-link">查看记忆<Icon name="external" /></RouterLink></section></aside>
  </div>
</template>
