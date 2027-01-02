<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router';
import Icon from './components/Icon.vue';
import BrandMark from './components/BrandMark.vue';
import ConversationAvatar from './components/ConversationAvatar.vue';
import ConversationManager from './pages/ConversationManager.vue';
import AgentDialog from './components/AgentDialog.vue';
import PolicyDialog from './components/PolicyDialog.vue';
import ConnectionDialog from './components/ConnectionDialog.vue';
import DiagnosticsDialog from './components/DiagnosticsDialog.vue';
import { useUpdates } from './stores/updates';
import { useClientStore } from './stores/client';
import { useMenubar } from './menubar';
import { useLaunch } from './composables/useLaunch';
import { observeCompletions } from './completion-feedback';
import { useSelectionIndicator } from './composables/useSelectionIndicator';

const client = useClientStore();
const route = useRoute();
const { launching, canvas: launchMark } = useLaunch();
const watchCompletions = (done: () => void) => observeCompletions(client, done);
const sidebar = useSelectionIndicator(() => route.name);
const router = useRouter();
const updates = useUpdates();
const updateLabel = computed(() => {
  if (updates.status === 'major') return '新主版本';
  if (updates.operation === 'install') return updates.waitingForIdle ? '等待中' : '安装中';
  if (updates.operation === 'download') return '下载中';
  return updates.ready ? '可安装' : '有新版本';
});
const updateHint = computed(() => updates.offered ? `${updateLabel.value} · v${updates.target}` : undefined);
const conversations = computed(() => route.name === 'conversations');
const taskCount = computed(() => client.snapshot?.agent.overview?.openCount ?? client.snapshot?.data.workCount ?? 0);
const participationHint = computed(() => {
  const pending = client.snapshot?.agent.overview?.participationPending;
  return pending ? `${pending} 条群聊事项待确认` : undefined;
});
const routes = [
  { name: 'overview', path: '/overview', label: '概览', icon: 'overview' },
  { name: 'conversations', path: '/conversations', label: '会话', icon: 'messages' },
  { name: 'tasks', path: '/tasks', label: '任务', icon: 'tasks' },
  { name: 'memory', path: '/memory', label: '记忆', icon: 'brain' }];
const displayName = computed(() => client.snapshot?.connection.displayName || '本机用户');
const colorScheme = computed(() => client.snapshot?.preferences.appearance ?? 'system');
const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
const dark = ref(false);
async function goToUpdates() {
  if (route.name !== 'settings') await router.push('/settings');
  await nextTick();
  const section = document.getElementById('software-updates');
  section?.focus({ preventScroll: true });
  section?.scrollIntoView({ block: 'center' });
}
function applyAppearance() {
  dark.value = colorScheme.value === 'system' ? systemTheme.matches : colorScheme.value === 'dark';
  document.documentElement.dataset.vsTheme = dark.value ? 'dark' : 'light';
}
watch(colorScheme, applyAppearance, { immediate: true });
useMenubar(client, router, dark);
systemTheme.addEventListener('change', applyAppearance);
watch(() => route.path, client.clearPageFeedback, { flush: 'sync' });
onMounted(() => { void client.initialize(); updates.start(); });
onBeforeUnmount(() => { systemTheme.removeEventListener('change', applyAppearance); updates.dispose(); client.dispose(); });
</script>

<template>
  <div id="vesivo-ui" :class="{ 'vs-launching': launching }" lang="zh-CN" :aria-label="client.isWindows ? 'Vesivo Windows 客户端' : 'Vesivo macOS 客户端'">
    <main v-if="client.transitionRequired" class="vs-transition" aria-labelledby="transition-title" data-tauri-drag-region>
      <section>
        <img class="vs-brand-symbol" src="./assets/vesivo-mark.svg" alt="" draggable="false" />
        <h1 id="transition-title" :data-tauri-drag-region="client.macDragRegion">请先安装并打开 Vesivo 1.1.0</h1>
        <p>检测到旧版数据。完成数据接管后，再安装当前版本 Vesivo {{ updates.version }}。</p>
        <p>下载 1.1.0 安装包后退出当前应用。如已下载，可直接离线安装。打开 1.1.0，等到能正常查看本机数据后再升级。</p>
        <p v-if="client.error" role="alert">{{ client.error }}</p>
        <div>
          <button type="button" class="vs-button vs-primary" @click="client.transitionAction('open')">打开 1.1.0 发行页</button>
          <button type="button" class="vs-button" @click="client.transitionAction('quit')">退出 Vesivo</button>
        </div>
      </section>
    </main>
    <div v-else class="vs-window" :class="{ 'vs-windows': client.isWindows, 'vs-connection-warning': client.connectionInterrupted }" :inert="launching">
      <aside ref="sidebar" class="vs-sidebar" :data-tauri-drag-region="client.macDragRegion">
        <div v-if="!client.isWindows" class="vs-traffic" data-tauri-drag-region aria-hidden="true"></div>
        <div class="vs-brand" :data-tauri-drag-region="client.macDragRegion ?? ''">
          <BrandMark data-tauri-drag-region :disabled="launching || client.snapshot?.runtime.sleeping"
            :observe-completions="watchCompletions" />
          <span>Vesivo</span>
        </div>
        <nav class="vs-nav" aria-label="主导航">
          <RouterLink v-for="item in routes" :key="item.name" :to="item.path" class="vs-nav-item" :class="{ 'is-active': route.name === item.name }" :aria-current="route.name === item.name ? 'page' : undefined"
            :title="item.name === 'tasks' ? participationHint : undefined"
            :aria-label="item.name === 'tasks' && participationHint ? `任务 ${taskCount}，${participationHint}` : undefined"
            @click.exact="conversations && item.name==='conversations' && (client.conversationTarget='列表')">
            <Icon :name="item.icon" /><span :class="{ 'has-review': item.name === 'tasks' && participationHint }">{{ item.label }}</span>
            <span v-if="item.name === 'conversations' && client.queue.badgeCount" class="vs-nav-count">{{ client.queue.badgeCount }}</span>
            <span v-if="item.name === 'tasks'" class="vs-nav-count">{{ taskCount }}</span>
          </RouterLink>
        </nav>
        <div class="vs-side-bottom">
          <RouterLink to="/settings" class="vs-nav-item" :class="{ 'is-active': route.name === 'settings' }"
            :aria-current="route.name === 'settings' ? 'page' : undefined" :title="updateHint" :aria-description="updateHint">
            <Icon name="settings" />
            <span>设置</span>
            <i v-if="updates.offered" class="vs-update-badge" aria-hidden="true"></i>
          </RouterLink>
          <button class="vs-connection vc-self" type="button" @click="client.connectionOpen = true">
            <ConversationAvatar seed="owner" :size="34"/>
            <span><strong>{{ client.feishuReady ? displayName : '飞书' }}</strong><small>{{ client.feishuReady ? '飞书' : client.connectionLabel }}</small></span>
            <Icon class="vs-profile-arrow" name="right"/>
          </button>
        </div>
      </aside>
      <div class="vs-main">
        <main id="vs-content" class="vs-content" :class="{'vc-content':conversations, 'vt-content':route.name==='tasks', 'vo-content':route.name==='overview','vx-content':route.name==='memory' || route.name==='settings'}"
          :data-tauri-drag-region="client.isWindows ? undefined : ''">
          <div v-if="!client.nativeAvailable" class="vs-inline-notice vs-native-notice" role="status"><Icon name="info" /><span>请在 Vesivo 客户端中连接飞书或查看本机数据。</span></div>
          <div v-if="client.error" class="vs-error-banner" role="alert"><Icon name="info" /><span>{{ client.error }}</span><button class="vs-text-action" type="button" @click="client.error = null">关闭</button></div>
          <div v-if="client.notice" class="vs-notice-banner" role="status"><Icon name="check" /><span>{{ client.notice }}</span><button class="vs-text-action" type="button" @click="client.notice = null">关闭</button></div>
          <RouterView :key="client.snapshot?.connection.accountAlias ?? undefined" />
        </main>
        <footer class="vs-statusbar" :data-tauri-drag-region="client.isWindows ? undefined : ''">
          <button class="vs-version-link" type="button" aria-label="软件更新" @click="goToUpdates">
            <span class="vs-version">{{ updates.version }}</span>
            <strong v-if="route.name !== 'settings' && updates.offered">{{ updateLabel }}</strong>
          </button>
          <div class="vs-runtime-states" role="status" aria-label="运行状态">
            <span :title="client.runtimeLabel"><i class="vs-dot" :class="{ 'is-inactive': !client.snapshot?.autonomousEnabled }"></i>自主代理 <strong>{{ client.agentState }}</strong></span>
            <span :title="client.snapshot?.runtime.inbox?.error || undefined"><i class="vs-dot" :class="{ 'is-inactive': !client.collecting, 'is-warning': client.collectionState === '异常' }"></i>自动收集 <strong>{{ client.collectionState }}</strong></span>
          </div>
        </footer>
      </div>
      <ConversationManager v-if="client.conversationPanel?.kind === 'directory'" />
      <PolicyDialog v-else-if="client.conversationPanel?.kind === 'policy'" open :chat-id="client.conversationPanel.chatId"
        @update:open="client.conversationPanel=null" />
      <AgentDialog v-else-if="client.conversationPanel" :key="client.conversationPanel.kind" />
      <DiagnosticsDialog v-if="client.diagnostics" :target="client.diagnostics.id" @close="client.diagnostics=null" />
      <ConnectionDialog v-else />
    </div>
    <canvas v-if="launching" ref="launchMark" class="vs-launch-mark" width="336" height="336" aria-hidden="true"></canvas>
  </div>
</template>

<style scoped>
/* Center the 8px dot in the same 20px column as the navigation counts. */
.vs-update-badge {margin:0 6px 0 auto;flex:none;width:8px;height:8px;border-radius:50%;background:#c94543}
#vesivo-ui .vs-window.vs-windows {border:0;border-radius:0;box-shadow:none}
.vs-transition {height:100%;display:grid;place-items:center;background:var(--vs-canvas);overflow:auto}
.vs-transition section {max-width:480px;padding:32px;display:grid;gap:16px}
.vs-transition h1 {font-size:22px;font-weight:600}
.vs-transition p {font-size:14px;color:var(--vs-sub)}
.vs-transition p[role="alert"] {color:var(--vs-amber)}
.vs-transition section div {display:flex;gap:12px;flex-wrap:wrap}
</style>
