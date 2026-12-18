<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue';
import { RouterLink, RouterView, useRoute } from 'vue-router';
import Icon from './components/Icon.vue';
import ConversationAvatar from './components/ConversationAvatar.vue';
import ConversationManager from './pages/ConversationManager.vue';
import ConnectionDialog from './components/ConnectionDialog.vue';
import { useClientStore } from './stores/client';

const client = useClientStore();
const route = useRoute();
const conversations = computed(() => route.name === 'conversations');
const routes = [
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
          <RouterLink v-for="item in routes" :key="item.name" :to="item.path" class="vs-nav-item" :class="{ 'is-active': route.name === item.name }" :aria-current="route.name === item.name ? 'page' : undefined"><Icon :name="item.icon" /><span>{{ item.label }}</span><span v-if="item.name === 'conversations' && client.queue.count" class="vs-nav-count">{{ client.queue.count }}</span><span v-if="item.name === 'tasks'" class="vs-nav-count">{{ client.snapshot?.data.workCount ?? 0 }}</span></RouterLink>
        </nav>
        <div class="vs-side-bottom">
          <div class="vc-state">
            <button type="button" class="vc-state-head" @click="client.conversationPanel={kind:'global'}">收集与处理<Icon name="more" /></button>
            <button v-if="!client.feishuReady" class="vc-switch" @click="client.connectionOpen=true">开始连接</button>
            <button v-else-if="client.snapshot?.runtime.paused" class="vc-switch" :disabled="client.isPending('runtime.pause')" @click="client.call('runtime.pause',{paused:false})"><Icon name="play"/>继续活动</button>
            <template v-else-if="!client.snapshot?.runtime.paused">
              <button v-if="client.snapshot?.agent.policies?.length && (client.snapshot.agent.enabled || client.modelReady)" class="vc-switch"
                :disabled="client.isPending('agent.configure') || (!client.snapshot.agent.enabled && !client.canRunAgent)"
                @click="client.call('agent.configure', { enabled: !client.snapshot.agent.enabled })">
                <Icon :name="client.snapshot.agent.enabled ? 'pause' : 'play'"/>{{ client.snapshot.agent.enabled ? '暂停处理' : '继续处理' }}
              </button>
              <RouterLink v-else-if="client.snapshot?.agent.policies?.length && !client.modelReady" to="/settings" class="vc-switch">核对模型</RouterLink>
              <button v-else-if="!client.snapshot?.readGrants.some(g => g.scope==='global' && g.decision==='allowed')" class="vc-switch" @click="client.conversationPanel={kind:'inbox'}">开启收信</button>
            </template>
          </div>
          <RouterLink to="/settings" class="vs-nav-item" :class="{ 'is-active': route.name === 'settings' }" :aria-current="route.name === 'settings' ? 'page' : undefined"><Icon name="settings" /><span>设置</span></RouterLink>
          <button class="vs-connection vc-self" type="button" @click="client.connectionOpen = true">
            <ConversationAvatar seed="owner" :size="34"/>
            <span><strong>{{ client.feishuReady ? displayName : '飞书' }}</strong><small>{{ client.feishuReady ? '飞书 · 已连接' : client.connectionLabel }}</small></span>
          </button>
        </div>
      </aside>
      <div class="vs-main">
        <header v-if="!conversations" class="vs-toolbar" data-tauri-drag-region><div class="vs-breadcrumb"><span>个人工作空间</span><Icon name="chevron" /><strong>{{ route.meta.title }}</strong></div></header>
        <main id="vs-content" class="vs-content" :class="{'vc-content':conversations}">
          <div v-if="!client.nativeAvailable" class="vs-inline-notice vs-native-notice" role="status"><Icon name="info" /><span>请在 Vesivo 客户端中连接飞书或查看本机数据。</span></div>
          <div v-if="client.error" class="vs-error-banner" role="alert"><Icon name="info" /><span>{{ client.error }}</span><button class="vs-text-action" type="button" @click="client.error = null">关闭</button></div>
          <div v-if="client.notice" class="vs-notice-banner" role="status"><Icon name="check" /><span>{{ client.notice }}</span><button class="vs-text-action" type="button" @click="client.notice = null">关闭</button></div>
          <RouterView :key="client.snapshot?.connection.accountAlias ?? undefined" />
        </main>
        <footer class="vs-statusbar">
          <span>飞书 · {{ client.connectionLabel }}</span>
          <div class="vs-runtime-states" role="status" aria-label="运行状态">
            <span :title="client.runtimeLabel"><i class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.autonomousEnabled }"></i>自主代理 <strong>{{ client.agentState }}</strong></span>
            <span :title="client.snapshot?.runtime.inbox?.error || undefined"><i class="vs-dot" :class="{ 'is-inactive': !client.collecting, 'is-warning': client.collectionState === '异常' }"></i>自动收集 <strong>{{ client.collectionState }}</strong></span>
          </div>
        </footer>
      </div>
      <ConversationManager v-if="client.conversationPanel" />
      <ConnectionDialog />
    </div>
  </div>
</template>
