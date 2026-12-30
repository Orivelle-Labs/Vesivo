import { createApp } from 'vue';
import { createPinia } from 'pinia';
import { createRouter, createWebHashHistory } from 'vue-router';
import App from './App.vue';
import OverviewPage from './pages/OverviewPage.vue';
import ConversationsPage from './pages/ConversationsPage.vue';
import TasksPage from './pages/TasksPage.vue';
import SettingsPage from './pages/SettingsPage.vue';
import './style.css';
import './conversations.css';
import './overview.css';
import './surfaces.css';
import './topics.css';
import './tasks.css';
import './delegation.css';
import './memory.css';
import './communication.css';
import './settings.css';
import './diagnostics.css';
import './motion.css';
import './launch.css';

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/', redirect: '/overview' },
    { path: '/overview', name: 'overview', component: OverviewPage, meta: { title: '概览' } },
    { path: '/conversations', name: 'conversations', component: ConversationsPage, meta: { title: '会话' } },
    { path: '/tasks', name: 'tasks', component: TasksPage, meta: { title: '任务' } },
    { path: '/memory', name: 'memory', component: () => import('./pages/MemoryPage.vue'), meta: { title: '记忆' } },
    { path: '/settings', name: 'settings', component: SettingsPage, meta: { title: '设置' } },
    { path: '/:pathMatch(.*)*', redirect: '/' },
  ],
});

createApp(App).use(createPinia()).use(router).mount('#app');
