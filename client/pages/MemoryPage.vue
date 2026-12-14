<script setup lang="ts">
import Icon from '../components/Icon.vue';
import EmptyState from '../components/EmptyState.vue';
</script>
<template><div class="vs-page-heading"><div><h1>记忆</h1><p>记住重要的事，也始终由你掌握。</p></div><span class="vs-chip neutral">第三阶段开放</span></div><div class="vs-memory-grid"><section class="vs-memory-card"><div class="vs-memory-card-top"><span><Icon name="brain" />偏好</span><span class="vs-chip neutral">0 条</span></div><EmptyState icon="brain" title="尚无长期偏好" detail="当前不会从聊天中自动提炼或保存长期记忆。" compact /></section><section class="vs-memory-card"><div class="vs-memory-card-top"><span><Icon name="document" />事实与关系</span><span class="vs-chip neutral">0 条</span></div><EmptyState icon="document" title="尚无长期事实" detail="记忆引擎接入后，可在这里查看、修改和删除。" compact /></section></div><div class="vs-empty-note"><Icon name="shield" />本机消息记录与长期记忆不同。消息数据可在设置中查看和删除。</div></template>
