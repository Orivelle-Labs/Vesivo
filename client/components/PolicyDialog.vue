<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { AgentAction, AgentBudget, AgentPolicyInput } from '../../shared/agent';
import type { WikiDocumentResolution } from '../../shared/ipc';
import { DEFAULT_AGENT_BUDGET } from '../../shared/agent';
import Modal from './Modal.vue';
import BudgetFields from './BudgetFields.vue';
import { useClientStore } from '../stores/client';
import { actionLabels, createWikiSourceResolver, dateLabel, localDateInput, parseDocumentLinks, parseDocumentSources, parseIds } from '../agent';
const props = defineProps<{ open: boolean; chatId: string }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const client = useClientStore();
const enabled = ref(true), expiry = ref(''), grantId = ref(''), modelConsent = ref(false), reviewed = ref(false);
const actions = ref<AgentAction[]>([]), documentLinks = ref(''), disclosed = ref<string[]>([]), calendarId = ref(''), attendees = ref('');
const resolvedWiki = shallowRef<WikiDocumentResolution | null>(null), savedDocumentSources = ref<Record<string, string>>({});
const budget = ref<AgentBudget>({ ...DEFAULT_AGENT_BUDGET });
const contextChanged = ref(false);
const chat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === props.chatId));
const policy = computed(() => client.snapshot?.agent.policies.find(policy => policy.chatId === props.chatId && !policy.revoked));
const grants = computed(() => (client.snapshot?.readGrants ?? []).filter(grant => grant.chatIds.includes(props.chatId) && grant.decision === 'allowed' && grant.expiresAtMs > Date.now()));
const wikiResolver = createWikiSourceResolver(() => ({ open: props.open && actions.value.includes('search_documents'), accountAlias: client.snapshot?.connection.accountAlias, chatId: props.chatId, links: documentLinks.value }));
const wikiSourceUrl = computed(() => { try { return parseDocumentLinks(documentLinks.value).wikiSourceUrl; } catch { return null; } });
const documentState = computed(() => {
  try { return { sources: parseDocumentSources(documentLinks.value, { wikiResolution: resolvedWiki.value, savedDocumentSources: savedDocumentSources.value }), error: null }; }
  catch (e) { return { sources: {} as Record<string, string>, error: e instanceof Error ? e.message : '资料来源不完整。' }; }
});
const documents = computed(() => Object.entries(documentState.value.sources));
const savedWikiVisible = computed(() => !resolvedWiki.value && wikiSourceUrl.value && documents.value.some(([, url]) => url === wikiSourceUrl.value));
const calendarsUsed = computed(() => actions.value.some(action => ['calendar_read', 'calendar_create', 'calendar_invite'].includes(action)));
function invalidateWiki() { wikiResolver.invalidate(); resolvedWiki.value = null; disclosed.value = []; reviewed.value = false; }
function updateOpen(open: boolean) {
  if (!open) { invalidateWiki(); savedDocumentSources.value = {}; documentLinks.value = ''; attendees.value = ''; }
  emit('update:open', open);
}
watch(documentLinks, invalidateWiki, { flush: 'sync' });
watch(() => props.open, open => {
  invalidateWiki(); savedDocumentSources.value = {};
  if (!open) { documentLinks.value = ''; attendees.value = ''; return; }
  const p = policy.value;
  contextChanged.value = false; reviewed.value = false;
  enabled.value = p?.enabled ?? true;
  const g = grants.value.find(grant => grant.grantId === p?.readGrantId) ?? grants.value[0];
  expiry.value = localDateInput(Math.min(p?.expiresAtMs && p.expiresAtMs > Date.now() ? p.expiresAtMs : Date.now() + 30 * 60_000, g?.expiresAtMs ?? Number.MAX_SAFE_INTEGER));
  grantId.value = g?.grantId ?? '';
  modelConsent.value = p?.modelConsent ?? false;
  actions.value = [...(p?.actions ?? [])];
  documentLinks.value = Object.values(p?.documentSources ?? {}).join('\n');
  savedDocumentSources.value = { ...(p?.documentSources ?? {}) };
  disclosed.value = [...(p?.disclosureDocumentIds ?? [])];
  calendarId.value = p?.calendarId ?? ''; attendees.value = p?.attendeeIds.join('\n') ?? '';
  budget.value = { ...(p?.budget ?? client.snapshot?.agent.budget ?? DEFAULT_AGENT_BUDGET) };
}, { flush: 'sync' });
watch([() => client.snapshot?.connection.accountAlias, () => props.chatId], () => { invalidateWiki(); savedDocumentSources.value = {}; if (props.open) { contextChanged.value = true; documentLinks.value = ''; attendees.value = ''; } }, { flush: 'sync' });
watch(() => client.snapshot?.model?.fingerprint, () => { if (props.open) { modelConsent.value = false; reviewed.value = false; } });
watch(() => [documentLinks.value, actions.value.join(','), expiry.value, modelConsent.value, enabled.value, calendarId.value, attendees.value, grantId.value, disclosed.value.join(','), JSON.stringify(budget.value)], () => { reviewed.value = false; });
onBeforeUnmount(() => wikiResolver.invalidate());
async function resolveWiki() {
  if (client.busy || contextChanged.value || !wikiSourceUrl.value) return;
  invalidateWiki(); savedDocumentSources.value = {};
  const pending = wikiResolver.resolve(async (sourceUrl, isCurrent) => {
    const result = await client.call('documents.resolveWiki', { sourceUrl, confirm: true }, { isCurrent });
    if (result && isCurrent()) await client.refresh();
    return result;
  });
  const revision = wikiResolver.revision;
  try {
    const result = await pending;
    if (revision !== wikiResolver.revision || !props.open) return;
    if (result) resolvedWiki.value = result;
  } catch (e) {
    if (revision === wikiResolver.revision && props.open) client.error = e instanceof Error ? e.message : '知识库解析未完成。';
  }
}
async function save() {
  if (!reviewed.value || contextChanged.value || !chat.value?.selected) return;
  const expiresAtMs = new Date(expiry.value).getTime();
  if (!Number.isFinite(expiresAtMs) || expiresAtMs <= Date.now()) { client.error = '请填写未来的策略到期时间。'; return; }
  const g = grants.value.find(grant => grant.grantId === grantId.value);
  if (!g || expiresAtMs > g.expiresAtMs) { client.error = '策略到期时间不能晚于所绑定的有限读取许可。'; return; }
  if (budget.value.activeHoursStart >= budget.value.activeHoursEnd) { client.error = '跟进时段的结束小时须晚于起始小时。'; return; }
  let documentSources: Record<string, string>;
  try { documentSources = parseDocumentSources(documentLinks.value, { wikiResolution: resolvedWiki.value, savedDocumentSources: savedDocumentSources.value }); } catch (e) { client.error = e instanceof Error ? e.message : '文档范围不完整。'; return; }
  const documentIds = Object.keys(documentSources);
  if (documentIds.length > 10) { client.error = '单个会话策略最多选择 10 份必要资料。'; return; }
  const attendeeIds = actions.value.includes('calendar_invite') ? parseIds(attendees.value) : [];
  if (attendeeIds.length > 20 || attendeeIds.some(id => !/^ou_[A-Za-z0-9_-]{1,156}$/.test(id))) { client.error = '请填写最多 20 位已核对的参会人 Open ID，不能用姓名猜测接收人。'; return; }
  const input: AgentPolicyInput = { chatId: props.chatId, enabled: enabled.value, expiresAtMs, readGrantId: grantId.value,
    modelConsent: modelConsent.value, actions: [...actions.value], documentIds, documentSources,
    disclosureDocumentIds: disclosed.value.filter(id => documentIds.includes(id)), calendarId: calendarsUsed.value ? calendarId.value.trim() || null : null,
    attendeeIds, budget: { ...budget.value } };
  const alias = client.snapshot?.connection.accountAlias;
  const result = await client.call('agent.policy.save', input);
  if (alias !== client.snapshot?.connection.accountAlias) return;
  if (result) { emit('update:open', false); client.notify('会话策略已保存。有效范围内由代理自主执行，超出范围时会停下。'); await client.refresh(); }
}
</script>
<template>
  <Modal :open="open" :title="`自动执行范围 · ${chat?.name || '关联会话'}`" description="此策略由你在客户端委托。保存后仍需启用自主代理，并满足读取许可、平台权限、期限和预算。" wide @update:open="updateOpen">
    <form @submit.prevent="save">
      <div v-if="contextChanged" class="vs-inline-notice">当前账号已变化。请关闭后重新审阅新账号的范围。</div>
      <div class="vs-two-columns"><div class="vs-field"><label class="vs-label" for="policy-grant">绑定有限读取许可</label><select id="policy-grant" v-model="grantId" class="vs-input" :disabled="contextChanged" required><option value="" disabled>请先批准此会话的有限读取</option><option v-for="grant in grants" :key="grant.grantId" :value="grant.grantId">{{ dateLabel(grant.expiresAtMs) }} 到期 · 最多 {{ grant.maxWindowsPerChat }} 窗</option></select></div><div class="vs-field"><label class="vs-label" for="policy-expiry">策略到期时间</label><input id="policy-expiry" v-model="expiry" class="vs-input" type="datetime-local" :disabled="contextChanged" required></div></div>
      <div class="vs-field"><span class="vs-label">允许自动执行的动作</span><div class="vs-permission-grid"><label v-for="(label, action) in actionLabels" :key="action" class="vs-permission"><input v-model="actions" type="checkbox" :value="action" :disabled="contextChanged"><span>{{ label }}</span></label></div></div>
      <div v-if="actions.includes('search_documents')" class="vs-field"><label class="vs-label" for="policy-documents">本人选定的飞书文档或知识库链接（每行一项）</label><textarea id="policy-documents" v-model="documentLinks" class="vs-input" rows="3" placeholder="https://你的组织.feishu.cn/docx/文档标识，或一个 /wiki/节点标识 链接" :disabled="contextChanged"></textarea><p class="vs-field-help">合计最多 10 份文档，包含最多一个知识库来源。只查找选定资料，不搜索整个组织；分享参数会去除，引用保留原文档或知识库链接。</p><div v-if="wikiSourceUrl" class="vs-form-actions"><button class="vs-button" type="button" :disabled="client.busy || contextChanged || !client.snapshot?.connection.accountAlias" @click="resolveWiki">{{ client.isPending('documents.resolveWiki') ? '正在解析知识库链接…' : '解析知识库链接' }}</button></div><p v-if="wikiSourceUrl" class="vs-field-help">点击只核对该节点对应的 docx 标识，不读取正文；需要知识库节点权限，正文读取仍需另行授予文档权限。</p><p v-if="resolvedWiki" class="vs-field-help vs-break-anywhere">本次已解析：{{ resolvedWiki.title || '所选文档' }} · 文档标识 {{ resolvedWiki.documentId }}。读取正文前仍会核对节点目标。</p><p v-else-if="savedWikiVisible" class="vs-field-help">仅使用已保存的知识库映射，本次未重新解析；读取正文前仍会核对节点目标。</p><p v-if="documentState.error" class="vs-field-help">{{ documentState.error }}</p><span v-if="documents.length" class="vs-label vs-gap-top">允许向此会话披露内容的资料</span><label v-for="[id, url] in documents" :key="id" class="vs-consent"><input v-model="disclosed" type="checkbox" :value="id" :disabled="contextChanged"><span class="vs-break-anywhere">{{ url }}</span></label><p class="vs-field-help">解析不自动批准披露。未勾选的资料不能用于自动回复此会话；编辑链接会清除原披露选择，须重新审阅。</p></div>
      <template v-if="calendarsUsed"><div class="vs-field"><label class="vs-label" for="policy-calendar">本人主日历的稳定标识</label><input id="policy-calendar" v-model="calendarId" class="vs-input" spellcheck="false" :disabled="contextChanged" required><p class="vs-field-help">首版仅支持本人主日历，后端会核对主日历类型与本人所有者身份。只查询必要空闲，不读取他人完整日历；不能填 primary 占位值或共享日历。</p></div><div v-if="actions.includes('calendar_invite')" class="vs-field"><label class="vs-label" for="policy-attendees">允许邀请的参会人 Open ID（每行一项，最多 20 位）</label><textarea id="policy-attendees" v-model="attendees" class="vs-input" rows="2" spellcheck="false" :disabled="contextChanged"></textarea><p class="vs-field-help">创建日程和邀请通知分别授权；姓名不能代替稳定 ID。事件创建成功不代表参会人已接受。</p></div></template>
      <details class="vs-field"><summary class="vs-label">累计预算与跟进时段</summary><BudgetFields v-model="budget" prefix="policy-budget" :protocol="client.snapshot?.model?.protocol" :disabled="contextChanged" /></details>
      <label class="vs-consent vs-gap-top"><input v-model="modelConsent" type="checkbox" :disabled="contextChanged"><span>允许将此任务必要的消息、相关记忆及所选文档片段发送给当前接入 {{ client.modelLabel }}，用于理解、计划和工具调用。本机 Codex 仍会将必要上下文发送到其连接的服务。接入方式、模型、程序内容或登录主体更改后需重新审阅策略。</span></label>
      <label class="vs-consent"><input v-model="enabled" type="checkbox" :disabled="contextChanged"><span>在有效范围内自动推进，不逐步重复询问我。</span></label>
      <div class="vs-inline-notice">范围外的读取、向未覆盖的接收人披露资料、邀请额外参会人，以及暂停、撤销或到期后均不可自动执行。原会话中的消息不能修改这些安全设置。</div>
      <label class="vs-consent vs-gap-top"><input v-model="reviewed" type="checkbox" :disabled="contextChanged || !!documentState.error"><span>我已审阅会话、读取范围、资料披露、模型传输、外部影响、期限和预算。</span></label>
      <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="client.busy || contextChanged || !!documentState.error || !reviewed || !grantId || (enabled && (!modelConsent || !client.canRunAgent))">保存会话策略</button><button class="vs-button" type="button" @click="updateOpen(false)">取消</button></div>
    </form>
  </Modal>
</template>
