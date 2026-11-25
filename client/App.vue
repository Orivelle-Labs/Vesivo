<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue';
import { RouterLink, RouterView, useRoute } from 'vue-router';
import Icon from './components/Icon.vue';
import ConnectionDialog from './components/ConnectionDialog.vue';
import { useClientStore } from './stores/client';

const client = useClientStore();
const route = useRoute();
const routes = [{ name: 'overview', path: '/', label: '代理概览', icon: 'overview' },
  { name: 'conversations', path: '/conversations', label: '会话与授权', icon: 'messages' },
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
onMounted(() => { void client.initialize(); });
onBeforeUnmount(() => { systemTheme.removeEventListener('change', applyAppearance); client.dispose(); });
</script>

<template>
  <div id="vesivo-ui" lang="zh-CN" aria-label="Vesivo macOS 客户端">
    <div class="vs-window">
      <aside class="vs-sidebar">
        <div class="vs-traffic" data-tauri-drag-region aria-hidden="true"></div>
        <div class="vs-brand" data-tauri-drag-region><span class="vs-brand-symbol"><Icon name="waypoints" /></span><span>Vesivo<span class="vs-brand-sub">连接你的数字世界。</span></span></div>
        <nav class="vs-nav" aria-label="主导航">
          <RouterLink v-for="item in routes" :key="item.name" :to="item.path" class="vs-nav-item" :class="{ 'is-active': route.name === item.name }" :aria-current="route.name === item.name ? 'page' : undefined"><Icon :name="item.icon" /><span>{{ item.label }}</span><span v-if="item.name === 'conversations'" class="vs-nav-count">{{ client.selectedChats.length }}</span><span v-if="item.name === 'tasks'" class="vs-nav-count">{{ client.snapshot?.data.taskCount ?? 0 }}</span></RouterLink>
        </nav>
        <div class="vs-side-bottom">
          <button class="vs-connection" type="button" @click="client.connectionOpen = true"><span class="vs-platform-symbol"><Icon name="send" /></span><span><strong>飞书</strong><small>{{ client.feishuReady ? client.snapshot?.connection.displayName || client.connectionLabel : client.connectionLabel }}</small></span><span class="vs-dot" :class="{ 'is-inactive': !client.feishuReady }"></span></button>
          <RouterLink to="/settings" class="vs-nav-item" :class="{ 'is-active': route.name === 'settings' }" :aria-current="route.name === 'settings' ? 'page' : undefined"><Icon name="settings" /><span>设置</span></RouterLink>
          <div class="vs-side-owner"><span class="vs-avatar vs-owner-avatar">{{ displayName.slice(0, 1) }}</span><span>{{ displayName }}<small>个人工作空间</small></span><Icon name="chevrons" /></div>
        </div>
      </aside>
      <div class="vs-main">
        <header class="vs-toolbar" data-tauri-drag-region><div class="vs-breadcrumb"><span>个人工作空间</span><Icon name="chevron" /><strong>{{ route.meta.title }}</strong></div><div class="vs-toolbar-end"><span class="vs-local-status"><Icon name="monitor" />本机运行</span><button class="vs-button vs-button-small" :disabled="!client.snapshot || client.isPending('runtime.pause') || (client.snapshot.runtime.paused && !client.feishuReady)" type="button" @click="client.call('runtime.pause', { paused: !client.snapshot?.runtime.paused })"><Icon :name="client.snapshot?.runtime.paused ? 'play' : 'pause'" /><span>{{ client.snapshot?.runtime.paused ? '继续活动' : '全局暂停' }}</span></button></div></header>
        <main id="vs-content" class="vs-content">
          <div v-if="!client.nativeAvailable" class="vs-inline-notice vs-native-notice" role="status"><Icon name="info" /><span>此窗口未连接原生服务。请运行 Vesivo macOS 客户端；浏览器中不会生成连接成功或示例数据。</span></div>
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
