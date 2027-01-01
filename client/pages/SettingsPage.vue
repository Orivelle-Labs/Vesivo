<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, onScopeDispose, ref, watch } from 'vue';
import type { Appearance, CloseBehavior } from '../../shared/ipc';
import Icon from '../components/Icon.vue';
import Modal from '../components/Modal.vue';
import ModelSettings from '../components/ModelSettings.vue';
import UpdatePanel from '../components/UpdatePanel.vue';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const eraseAcknowledged = ref(false);
const cleanupBlocked = computed(() => client.isWindows && !client.externalProfileReady);
const unavailable = (id: string | null) => cleanupBlocked.value && (id === 'clear-config' || id === 'erase-all');
const repairHint = '飞书专用服务未就绪。清除配置或彻底清除前，请先修复 Vesivo 安装并重新打开应用。';
const dialog = ref<'manage' | 'reset-counts' | 'delete-bodies' | 'clear-config' | 'erase-all' | null>(null);
// Reka keeps the dialog mounted during its exit animation. Preserve the displayed
// action until it disappears, but only accept submissions for the open dialog.
const dialogKind = computed<typeof dialog.value>(previous => dialog.value ?? previous ?? null);
const scope = ref<'total' | 'period'>('total');
const statistics = computed(() => client.snapshot?.data.counts);
const displayed = computed(() => statistics.value ? statistics.value[scope.value] : client.snapshot?.data);
const canReset = computed(() => !!client.snapshot?.connection.accountAlias && !!statistics.value && !client.busy);
const resetting = computed(() => dialog.value === 'reset-counts' && client.isPending('data.resetCounts'));
const resetFailed = ref(false);
const resetFeedbackUntil = ref(0);
const resetDone = computed(() => resetFeedbackUntil.value > client.now);
const pending = computed(() => client.snapshot?.data.unknownCount ?? 0);
const periodHint = '本期从本月 1 日零点算起。本月重置过计数时，从上次重置算起。';
const countStart = computed(() => scope.value === 'period' ? statistics.value?.periodStartMs : statistics.value?.resetAtMs);
const dateFormat = new Intl.DateTimeFormat('zh-CN', { month:'long', day:'numeric', hour:'2-digit', minute:'2-digit', hour12:false });
watch([() => client.snapshot?.connection.accountAlias, () => client.snapshot?.connection.sessionId], () => {
  dialog.value = null;
  scope.value = 'total';
  resetFeedbackUntil.value = 0;
}, { flush:'sync' });
watch(statistics, value => {
  if (!value) {
    scope.value = 'total';
    resetFeedbackUntil.value = 0;
    if (dialog.value === 'reset-counts') dialog.value = null;
  }
}, { flush:'sync' });
onScopeDispose(() => { dialog.value = null; });
const counts = [
  ['messageCount','消息记录'], ['bodyCount','保存正文'], ['operationCount','发送记录'], ['unknownCount','待核对结果'],
] as const;
const units = ['', 'k', 'M', 'G', 'T', 'P', 'E'];
function formatCount(raw?: number | string) {
  if (raw == null || (typeof raw === 'string' ? !/^\d+$/.test(raw) : raw < 0 || !Number.isInteger(raw))) return { short:'—' };
  // Large counters arrive as decimal strings. Never pass them through Number,
  // even for unit selection: the last digit can decide a rounding carry.
  const value = BigInt(raw);
  const exact = value.toLocaleString('zh-CN');
  if (value < 1000n) return { value, exact, short:exact };
  let unit = 1, step = 100n;
  while (unit < units.length - 1 && (value + step / 2n) / step >= 10_000n) {
    step *= 1000n;
    unit++;
  }
  const tenths = (value + step / 2n) / step;
  const fraction = tenths % 10n;
  const short = String(tenths / 10n) + (fraction ? '.' + fraction : '') + units[unit];
  return { value, exact, short };
}
const countRows = computed(() => counts.map(([key,label]) => ({ key, label, ...formatCount(displayed.value?.[key]) })));
const shownPending = computed(() => countRows.value.find(row => row.key === 'unknownCount')?.value ?? 0n);
const dataActions = [
  { id: 'delete-bodies', title: '删除本机正文', detail: '保留收信统计、去重和核对记录。', label: '删除正文' },
  { id: 'clear-config', title: '清除本地配置', detail: '暂停运行，保留消息和操作记录。', label: '清除配置' },
  { id: 'erase-all', title: '彻底清除本机数据', detail: '永久删除消息、配置和操作记录。', label: '彻底清除' },
] as const;
const dialogInfo = computed(() => {
  switch (dialogKind.value) {
    case 'manage': return { title: '管理数据', description: '' };
    case 'reset-counts': return { title: '重置计数？', description: '当前账号「总数」和「本期新增」里的四项计数都会归零。' };
    case 'delete-bodies': return { title: '删除本机正文', description: '删除消息及其在任务、草稿、模型缓存、工具结果、记忆和索引中的副本与引用。保留收信统计、去重和核对记录。飞书及模型服务中的数据不受影响。' };
    case 'clear-config': return { title: '清除本地配置', description: '暂停运行，清除 Vesivo 的飞书登录、模型凭据、旧版隔离目录和本机授权。保留消息、操作记录和用量记录。不影响其他应用登录或服务端授权。' };
    case 'erase-all': return { title: '彻底清除 Vesivo 本机数据', description: '停止运行并永久删除 Vesivo 的登录凭据、配置、消息、授权、诊断日志和操作记录，包括待核对记录。仅保留必要的去重记录。不影响其他应用登录或服务端授权。' };
    default: return { title: '', description: '' };
  }
});

async function saveAppearance(value: Appearance) {
  await client.call('preferences.save', { appearance: value, defaultMarker: client.snapshot?.preferences.defaultMarker ?? false });
}
async function saveCloseBehavior(closeBehavior: CloseBehavior) {
  const prefs = client.snapshot?.preferences;
  if (prefs) await client.call('preferences.save', { appearance: prefs.appearance, defaultMarker: prefs.defaultMarker, closeBehavior });
}
function openDialog(value: typeof dialog.value) {
  dialog.value = value;
  eraseAcknowledged.value = resetFailed.value = false;
  resetFeedbackUntil.value = 0;
}
function closeDialog(open: boolean) { if (!open && !resetting.value) dialog.value = null; }
async function confirm() {
  if (unavailable(dialog.value)) return;
  let result: unknown;
  switch (dialog.value) {
    case 'reset-counts': {
      if (!canReset.value || !client.snapshot) return;
      const { accountAlias, sessionId } = client.snapshot.connection;
      const current = () => client.snapshot?.connection.accountAlias === accountAlias
        && client.snapshot.connection.sessionId === sessionId;
      resetFailed.value = false;
      const updated = await client.call('data.resetCounts', { confirm:'RESET_DATA_COUNTS' }, { isCurrent:current });
      // The receipt already contains the updated snapshot. Stay on the selected scope.
      if (!current() || dialog.value !== 'reset-counts') return;
      if (updated) {
        dialog.value = null;
        resetFeedbackUntil.value = Date.now() + 3000;
      } else resetFailed.value = true;
      return;
    }
    case 'delete-bodies': result = await client.call('data.deleteBodies', {}); if (result) client.notify('已删除本机正文和副本。'); break;
    case 'clear-config': result = await client.call('data.clearConfiguration', { confirm: 'CLEAR_LOCAL_CONFIGURATION' }); if (result) { client.notify('本地配置已清除，运行已暂停。'); } break;
    case 'erase-all': if (!eraseAcknowledged.value) return; result = await client.call('data.eraseAll', { confirm: 'ERASE_ALL_LOCAL_DATA' }); if (result) { client.notify('已停止运行并清除本机数据。'); } break;
  }
  if (result) { dialog.value = null; await client.refresh(); }
}
</script>

<template>
  <div class="vs-settings vx">
    <div class="head" :data-tauri-drag-region="client.macDragRegion ?? ''">
      <h1 data-tauri-drag-region>设置</h1>
      <button class="btn diagnostics-entry" :disabled="!client.snapshot" @click="client.diagnostics={}"><Icon name="activity"/>诊断日志</button>
    </div>
    <ModelSettings />
    <div class="lowerrow">
      <section class="card lower">
        <header><h3>通用</h3></header>
        <div class="pref">
          <span class="name"><Icon name="monitor"/>外观</span>
          <ChoiceMenu label="外观" :model-value="client.snapshot?.preferences.appearance ?? 'system'"
            :disabled="!client.snapshot || client.busyFor('preferences')"
            :options="[{value:'system',label:'跟随系统'},{value:'light',label:'浅色'},{value:'dark',label:'深色'}]"
            @update:model-value="saveAppearance" />
        </div>
        <div class="pref">
          <span class="name"><Icon name="mini"/>关闭窗口时</span>
          <ChoiceMenu label="关闭窗口时" :model-value="client.snapshot?.preferences.closeBehavior ?? 'keep_running'"
            :disabled="!client.snapshot || client.busyFor('preferences')"
            :options="[{value:'keep_running',label:client.isWindows?'收起到系统托盘':'收起到菜单栏'},{value:'quit',label:'退出 Vesivo'}]"
            @update:model-value="saveCloseBehavior" />
        </div>
      </section>
      <section class="card lower counts-card">
        <header>
          <h3>数据</h3>
          <div class="count-actions">
            <button class="text" :disabled="!canReset" aria-haspopup="dialog" @click="openDialog('reset-counts')"><Icon name="refresh"/>重置计数</button>
            <i aria-hidden="true"></i>
            <button class="text" :disabled="!client.snapshot" @click="openDialog('manage')">管理数据<Icon name="chevron"/></button>
          </div>
        </header>
        <div class="stats" role="group" :aria-label="scope === 'total' ? '总数' : '本期新增'">
          <div v-for="row in countRows" :key="row.key" class="number" :class="{pending:row.key === 'unknownCount' && shownPending > 0}">
            <strong :title="row.exact" :tabindex="(row.value ?? 0) >= 1000 ? 0 : undefined">{{ row.short }}</strong>
            <span>{{ row.label }}</span>
          </div>
        </div>
        <div class="count-footer">
          <div class="count-scope" role="group" aria-label="计数范围">
            <button :aria-pressed="scope === 'total'" @click="scope = 'total'">总数</button>
            <button :aria-pressed="scope === 'period'" :disabled="!statistics" :title="periodHint" @click="scope = 'period'">本期新增</button>
          </div>
          <div v-if="statistics" class="count-context" role="status">
            <small v-if="resetDone" class="count-done"><Icon name="check"/>已重置全部计数</small>
            <small v-else :title="countStart == null ? periodHint : new Date(countStart).toLocaleString('zh-CN', { hour12:false })">
              <Icon name="clock"/>
              <template v-if="countStart != null">{{ scope === 'period' ? '本期起始' : '上次重置' }} {{ dateFormat.format(countStart) }}</template>
              <template v-else>尚未重置</template>
            </small>
            <small v-if="pending > shownPending" class="count-pending">
              <Icon name="info"/>仍有 {{ pending.toLocaleString('zh-CN') }} 条结果待核对
            </small>
          </div>
        </div>
      </section>
    </div>
    <UpdatePanel />
  </div>
  <Modal surface :open="dialog !== null" :title="dialogInfo.title" @update:open="closeDialog">
    <div class="settings-dialog data-dialog">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion">
        <h2 aria-hidden="true">{{ dialogInfo.title }}</h2>
        <button class="cross" aria-label="关闭" :disabled="resetting" @click="closeDialog(false)"><Icon name="x"/></button>
      </header>
      <div v-if="dialogKind === 'manage'" class="inside risk">
        <p>本机聊天记录保留 7 天。学习、待处理事项或未完成任务仍需使用的消息，会在处理结束后自动清理。</p>
        <p v-if="cleanupBlocked" class="warning" role="status">{{repairHint}}</p>
        <div v-for="action in dataActions" :key="action.id" class="op">
          <div><b>{{ action.title }}</b><p>{{ action.detail }}</p></div>
          <button class="btn" :class="{danger: action.id === 'erase-all'}"
            :disabled="client.busy || !client.snapshot || unavailable(action.id)" @click="openDialog(action.id)">{{ action.label }}</button>
        </div>
      </div>
      <template v-else-if="dialogKind === 'reset-counts'">
        <div class="inside">
          <p>{{ dialogInfo.description }}</p>
          <div class="summary count-keep">
            <Icon name="check"/>
            <span>已保存的数据和授权都会保留。<template v-if="pending">仍有 <b>{{ pending.toLocaleString('zh-CN') }} 条结果</b>待核对。</template></span>
          </div>
          <p v-if="resetFailed && client.error" class="warning" role="alert">{{ client.error }}</p>
        </div>
        <div class="actions">
          <button class="btn" :disabled="resetting" @click="closeDialog(false)">取消</button>
          <button class="btn primary" :disabled="!canReset" @click="confirm">{{ resetting ? '重置中…' : '重置计数' }}</button>
        </div>
      </template>
      <template v-else>
        <div class="inside">
          <p>{{ dialogInfo.description }}</p>
          <p v-if="unavailable(dialogKind)" class="warning" role="status">{{repairHint}}</p>
          <template v-if="dialogKind === 'erase-all'">
            <p v-if="client.snapshot?.data.unknownCount" class="warning">{{ client.snapshot.data.unknownCount }} 条待核对结果将失去本机记录，远端操作不会撤销。</p>
            <label class="agree"><input v-model="eraseAcknowledged" type="checkbox">我了解本机数据和操作记录无法恢复。</label>
          </template>
        </div>
        <div class="actions">
          <button class="btn" @click="openDialog('manage')">取消</button>
          <button class="btn danger fill" :disabled="client.busy || !client.snapshot || unavailable(dialogKind) || (dialogKind === 'erase-all' && !eraseAcknowledged)" @click="confirm">确认执行</button>
        </div>
      </template>
    </div>
  </Modal>
</template>
