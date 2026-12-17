<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue';
import { RouterLink, RouterView, useRoute } from 'vue-router';
import Icon from './components/Icon.vue';
import ConnectionDialog from './components/ConnectionDialog.vue';
import { useClientStore } from './stores/client';

const client = useClientStore();
const route = useRoute();
const routes = [{ name: 'overview', path: '/', label: '收件箱', icon: 'overview' },
  { name: 'conversations', path: '/conversations', label: '会话', icon: 'messages' },
  { name: 'tasks', path: '/tasks', label: '任务', icon: 'tasks' },
  { name: 'memory', path: '/memory', label: '记忆', icon: 'brain' }];
const displayName = computed(() => client.snapshot?.connection.displayName || '本机用户');
const colorScheme = computed(() => client.snapshot?.preferences.appearance ?? 'system');
const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
function applyAppearance() {
  document.documentElement.dataset.vsTheme = colorScheme.value === 'system'
    ? (systemTheme.matches ? 'dark' : 'light') : colorScheme.value;
}
watch(colorScheme, applyAppearance, { immediate: true });
systemTheme.addEventListener('change', applyAppearance);
watch(() => route.path, () => { client.notice = null; });
onMounted(() => { void client.initialize(); });
onBeforeUnmount(() => { systemTheme.removeEventListener('change', applyAppearance); client.dispose(); });
</script>

<template>
  <div id="vesivo-ui" lang="zh-CN" aria-label="Vesivo macOS 客户端">
    <div class="vs-window">
      <aside class="vs-sidebar">
        <div class="vs-traffic" data-tauri-drag-region aria-hidden="true"></div>
        <div class="vs-brand" data-tauri-drag-region><span class="vs-brand-symbol"><Icon name="waypoints" /></span><span>Vesivo</span></div>
        <nav class="vs-nav" aria-label="主导航">
          <RouterLink v-for="item in routes" :key="item.name" :to="item.path" class="vs-nav-item" :class="{ 'is-active': route.name === item.name }" :aria-current="route.name === item.name ? 'page' : undefined"><Icon :name="item.icon" /><span>{{ item.label }}</span><span v-if="item.name === 'overview' && client.pendingApprovals.length" class="vs-nav-count">{{ client.pendingApprovals.length }}</span><span v-if="item.name === 'conversations' && client.newChats.length" class="vs-nav-count">{{ client.newChats.length }}</span><span v-if="item.name === 'tasks'" class="vs-nav-count">{{ client.snapshot?.data.workCount ?? 0 }}</span></RouterLink>
        </nav>
        <div class="vs-side-bottom">
          <button class="vs-connection" type="button" @click="client.connectionOpen = true"><span class="vs-platform-symbol"><Icon name="send" /></span><span><strong>飞书</strong><small>{{ client.feishuReady ? client.snapshot?.connection.displayName || client.connectionLabel : client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.feishuReady }"></span></button>
          <RouterLink to="/settings" class="vs-nav-item" :class="{ 'is-active': route.name === 'settings' }" :aria-current="route.name === 'settings' ? 'page' : undefined"><Icon name="settings" /><span>设置</span></RouterLink>
          <div class="vs-side-owner"><span class="vs-avatar vs-owner-avatar">{{ displayName.slice(0, 1) }}</span><span>{{ displayName }}<small>个人工作空间</small></span><Icon name="chevrons" /></div>
        </div>
      </aside>
      <div class="vs-main">
        <header class="vs-toolbar" data-tauri-drag-region><div class="vs-breadcrumb"><span>个人工作空间</span><Icon name="chevron" /><strong>{{ route.meta.title }}</strong></div><div class="vs-toolbar-end">
          <span v-if="!client.snapshot?.runtime.paused && client.snapshot?.runtime.inbox && client.feishuReady" class="vs-local-status"><span class="vs-dot"></span>{{ client.snapshot.runtime.inbox.error || '收集中' }}</span>
          <RouterLink v-if="client.feishuReady && client.snapshot?.agent.policies?.length && !client.modelReady && route.name !== 'settings'" to="/settings" class="vs-text-action">核对模型</RouterLink>
          <button v-if="!client.snapshot?.runtime.paused && client.snapshot?.agent.policies?.length && (client.snapshot.agent.enabled || client.modelReady)" class="vs-button vs-button-small" :disabled="client.isPending('agent.configure') || (!client.snapshot.agent.enabled && !client.canRunAgent)" type="button" @click="client.call('agent.configure', { enabled: !client.snapshot.agent.enabled })">
            <Icon :name="client.snapshot.agent.enabled ? 'pause' : 'play'"/>{{ client.snapshot.agent.enabled ? '暂停处理' : '继续处理' }}
          </button>
          <button class="vs-button vs-button-small" :disabled="!client.snapshot || client.isPending('runtime.pause') || (client.snapshot.runtime.paused && !client.feishuReady)" type="button" @click="client.call('runtime.pause', { paused: !client.snapshot?.runtime.paused })">
            {{ client.snapshot?.runtime.paused ? '继续活动' : '全部停止' }}
          </button>
        </div></header>
        <main id="vs-content" class="vs-content">
          <div v-if="!client.nativeAvailable" class="vs-inline-notice vs-native-notice" role="status"><Icon name="info" /><span>请在 Vesivo 客户端中连接飞书或查看本机数据。</span></div>
          <div v-if="client.error" class="vs-error-banner" role="alert"><Icon name="info" /><span>{{ client.error }}</span><button class="vs-text-action" type="button" @click="client.error = null">关闭</button></div>
          <div v-if="client.notice" class="vs-notice-banner" role="status"><Icon name="check" /><span>{{ client.notice }}</span><button class="vs-text-action" type="button" @click="client.notice = null">关闭</button></div>
          <RouterView />
        </main>
        <footer class="vs-statusbar"><span><span class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.autonomousEnabled }"></span><span>{{ client.runtimeLabel }}</span><span class="vs-status-separator">·</span>{{ client.connectionLabel }}</span><span><Icon name="drive" />数据保存在本机</span></footer>
      </div>
      <ConnectionDialog />
    </div>
  </div>
</template>
