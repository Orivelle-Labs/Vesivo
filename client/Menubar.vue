<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import Icon from './components/Icon.vue';
import BrandMark from './components/BrandMark.vue';
import type { MenuAction, MenuSummary } from './menubar';
import { isWindows } from './platform';

const summary = ref<MenuSummary | null>(null);
const opening = ref(0);
const more = ref(false), failed = ref(false);
const trigger = ref<HTMLButtonElement>();
const running = computed(() => summary.value && !summary.value.paused && !summary.value.sleeping);
const state = computed(() => {
  if (failed.value) return '操作失败，请重新打开 Vesivo';
  if (!summary.value) return '等待主窗口就绪';
  if (summary.value.sleeping) return '休眠暂停';
  return summary.value.paused ? '已全部停止' : '后台运行中';
});
const pauseLabel = computed(() => summary.value?.paused ? '继续活动' : '全部停止');
const count = (value: number) => value > 9999 ? '9999+' : String(value);
async function action(value: MenuAction) {
  more.value = false;
  try { await invoke('menubar_action', { action: value }); }
  catch { failed.value = true; }
}
function escape(event: KeyboardEvent) {
  if (event.key !== 'Escape') return;
  if (more.value) { more.value = false; trigger.value?.focus(); }
  else void action('hide');
}
function followFocus(event: FocusEvent) {
  if (event.target instanceof Element && !event.target.closest('.options')) more.value = false;
}
const listeners: UnlistenFn[] = [];
onMounted(async () => {
  window.addEventListener('keydown', escape);
  const target = { kind: 'WebviewWindow', label: 'menubar' } as const;
  try {
    listeners.push(await listen<MenuSummary>('vesivo://menubar-summary', ({payload}) => {
      summary.value = payload;
    }, {target}));
    listeners.push(await listen('vesivo://menubar-opened', () => {
      opening.value++;
      more.value = false;
      failed.value = false;
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    }, {target}));
    await action('ready');
  } catch { failed.value = true; }
});
onBeforeUnmount(() => {
  window.removeEventListener('keydown', escape);
  listeners.forEach(stop => stop());
});
</script>

<template>
  <main class="popover" :class="{ dark: summary?.dark }" :aria-label="isWindows ? 'Vesivo 系统托盘' : 'Vesivo 菜单栏'"
    @click="more = false" @focusin="followFocus" @contextmenu.prevent>
    <header>
      <BrandMark class="logo" :opening="opening" :disabled="summary?.sleeping" />
      <div><h1>Vesivo</h1><p role="status"><i :class="{active:running && !failed}"/>{{ state }}</p></div>
      <button class="tool" :aria-label="pauseLabel" :title="pauseLabel" :disabled="!summary || summary.sleeping"
        @click="action(summary?.paused ? 'resume' : 'pause')"><Icon :name="summary?.paused ? 'play' : 'pause'"/></button>
      <button class="tool" aria-label="设置" title="设置" @click="action('settings')"><Icon name="settings"/></button>
    </header>
    <button class="cover" @click="action('pending')">
      <span class="landscape" :class="{ 'long-counts': summary && (summary.replies > 99 || summary.decisions > 99) }"></span>
      <span class="total"><strong>{{ summary ? count(summary.pending) : '–' }}</strong>个会话待处理<Icon name="right"/></span>
      <span class="detail" v-if="summary">{{ count(summary.replies) }} 条回复待确认 <b>·</b> {{ count(summary.decisions) }} 项待决定</span>
      <span class="detail" v-else>打开主窗口查看</span>
    </button>
    <section aria-label="工作进展">
      <button class="row" @click="action('inbox')"><Icon name="messages"/>未读消息<span>{{ summary ? count(summary.unread) + ' 条未读' : '–' }}</span><Icon name="chevron"/></button>
      <button class="row" @click="action('tasks')"><Icon name="tasks"/>任务<span>{{ summary ? '今天到期 ' + count(summary.due) + ' 项' : '–' }}</span><Icon name="chevron"/></button>
    </section>
    <section class="states" aria-label="运行状态">
      <div class="row"><Icon name="inbox"/>自动收集<span><i :class="{ active:summary?.collection==='收信中', warn:summary?.collection==='异常' }"/>{{ summary?.collection ?? '待就绪' }}</span></div>
      <div class="row"><Icon name="sparkle"/>自主代理<span>{{ summary?.agent ?? '待就绪' }}</span></div>
    </section>
    <footer>
      <button class="primary" @click="action('open')"><Icon name="monitor"/>打开 Vesivo<Icon name="external"/></button>
      <div class="options" @click.stop>
        <button class="more" ref="trigger" aria-label="更多操作" :aria-expanded="more" title="更多操作" @click="more = !more"><Icon name="moreh"/></button>
        <div v-if="more" class="actions">
          <button @click="action('quit')">退出 Vesivo <kbd v-if="!isWindows">⌘Q</kbd></button>
        </div>
      </div>
    </footer>
  </main>
</template>

<style>
* { box-sizing:border-box; margin:0; }
html,body,#app { height:100%; overflow:hidden; background:transparent; }
body { font:14px/1.4 -apple-system,BlinkMacSystemFont,"SF Pro Text","PingFang SC",sans-serif; -webkit-font-smoothing:antialiased; font-variant-numeric:tabular-nums; user-select:none; }
.popover {
  --bg:#fcfdff; --fg:#182b40; --muted:#566a81; --brand:#365d82; --line:#dfe6ee; --fade:#edf4fb; --ok:#269c7d;
  --label:#47647d; --primary:#365d82; --on:white; --secondary:#eaf0f6; --edge:#ffffffed;
  position:relative; height:100%; color:var(--fg); background:var(--bg);
  border-radius:19px; border:1px solid var(--edge); box-shadow:inset 0 0 0 .5px #122a4326; overflow:auto;
}
.popover.dark {
  color-scheme:dark; --bg:#202c3a; --fg:#eef4fa; --muted:#b1c3d7; --brand:#a6c8e6; --line:#39495c;
  --fade:#2b4059; --ok:#59c9ae; --label:#b8d2ee; --primary:#adcfed; --on:#142e46; --secondary:#344457; --edge:#ffffff25;
}
button { appearance:none; background:none; border:0; padding:0; color:inherit; font:inherit; cursor:pointer; text-align:left; border-radius:8px; }
button:disabled { opacity:.45; cursor:default; }
button:focus-visible { outline:2px solid var(--brand); outline-offset:1px; }
button:not(:disabled):active { opacity:.78; }
header,button,section,.row,footer,p,.total,.detail,.row span { display:flex; align-items:center; }
svg { width:18px; height:18px; stroke-width:1.7; flex:none; }
header { padding:16px 15px 15px; gap:7px; }
.logo { width:42px; height:42px; margin:-2px 0 0 -1px; }
.dark .logo { filter:brightness(0) invert(1); }
h1 { font-size:20px; letter-spacing:-.5px; line-height:1.15; font-weight:665; }
header p { color:var(--muted); font-size:11.5px; gap:5px; margin-top:2px; }
i { display:inline-block; background:var(--muted); width:6px; height:6px; border-radius:50%; }
i.active { background:var(--ok); }
i.warn { background:#d88735; }
.tool { width:28px; height:30px; justify-content:center; color:var(--muted); }
.tool:first-of-type { margin-left:auto; }
.tool svg { stroke-width:1.95; }
.cover {
  display:block; width:calc(100% - 28px); position:relative; margin:0 14px; border-radius:12px; padding:15px 16px 17px;
  overflow:hidden; background:var(--fade); isolation:isolate;
}
.landscape {
  /* The shared SVG disables aspect preservation. Crop its viewBox at the card edge. */
  position:absolute; top:0; left:5%; height:100%; aspect-ratio:800 / 190; z-index:-1;
  background:url(./assets/overview-lake.svg) center/cover no-repeat;
  mask-image:linear-gradient(90deg,transparent 16%,#0002 42%,#000 58%);
}
.landscape.long-counts {
  mask-image:radial-gradient(ellipse 75% 85% at left 75%,transparent 5%,#0002 80%,#000);
}
.dark .landscape { filter:brightness(.66) saturate(.9); mix-blend-mode:luminosity; opacity:.9; }
.total { gap:6px; align-items:baseline; font-size:16px; font-weight:565; letter-spacing:-.2px; }
.total strong { font-size:33px; line-height:38px; letter-spacing:-.9px; font-weight:600; }
.total svg { height:13px; width:13px; stroke-width:2.3; margin-left:-3px; }
.detail { margin-top:3px; font-size:12px; gap:6px; color:var(--label); font-weight:480; white-space:nowrap; }
section { flex-direction:column; align-items:stretch; margin:0 19px; padding:8px 2px; }
.row { gap:11px; height:43px; font-weight:510; font-size:14px; }
button.row { margin:0 -8px; padding:0 8px; }
.row>svg { stroke-width:1.8; color:var(--brand); }
.row span { gap:6px; margin-left:auto; color:var(--muted); font-size:13px; font-weight:420; }
.row>svg:last-child { width:15px; height:15px; color:var(--muted); opacity:.78; stroke-width:1.85; margin-left:-5px; }
.states { border-top:1px solid var(--line); padding-bottom:9px; }
.states .row span { padding-right:2px; }
footer { gap:10px; border-top:1px solid var(--line); padding:14px; }
.primary,.more { justify-content:center; gap:7px; font-size:13.5px; font-weight:550; color:var(--on); background:var(--primary); border-radius:9px; height:38px; }
.primary { flex:1; }
.primary svg { width:16px; height:16px; stroke-width:1.9; }
.primary svg:last-child { width:15px; margin-left:-3px; stroke-width:2; }
.more { width:39px; background:var(--secondary); color:var(--brand); }
.more svg { width:20px; height:20px; stroke-width:2.2; }
.options { position:relative; }
.actions { position:absolute; bottom:46px; right:0; padding:5px; background:var(--bg); border:1px solid var(--line); border-radius:11px; box-shadow:0 5px 20px #0a253d33; }
.actions button { gap:32px; padding:7px 10px; white-space:nowrap; font-size:13px; }
kbd { color:var(--muted); font:inherit; }
.tool:enabled:hover,button.row:hover,.actions button:hover { background:var(--secondary); }
.primary:hover,.cover:hover,.more:hover,.more[aria-expanded=true] { filter:brightness(.95); }
.dark .primary:hover,.dark .cover:hover,.dark .more:hover { filter:brightness(1.1); }
@media (prefers-reduced-motion:no-preference) {
  button { transition:background-color 150ms,filter 150ms,scale 100ms ease-out; }
  button:enabled:active { scale:.98; }
  button.row>svg:last-child,.cover .total svg { transition:translate 165ms ease-out; }
  button.row:hover>svg:last-child,.cover:hover .total svg { translate:3px 0; }
  .actions { transform-origin:bottom right;animation:menu-open 150ms ease-out; }
  @keyframes menu-open { from { opacity:0;scale:.97; } }
}
</style>
