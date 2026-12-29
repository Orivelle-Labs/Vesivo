<script setup lang="ts">
import ChoiceMenu from '../components/ChoiceMenu.vue';
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { AgentAction, AgentPolicyInput } from '../../shared/agent';
import type { WikiDocumentResolution } from '../../shared/ipc';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';
import { actionLabels, createWikiSourceResolver, dateLabel, localDateInput, parseDocumentLinks, parseDocumentSources, parseIds } from '../agent';
const props = defineProps<{ open: boolean; chatId: string }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const client = useClientStore();
const busy = computed(() => client.busyFor('policies', {chatId:props.chatId}));
const enabled = ref(true), expiry = ref(''), grantId = ref(''), modelConsent = ref(false), reviewed = ref(false);
const actions = ref<AgentAction[]>([]), documentLinks = ref(''), disclosed = ref<string[]>([]), calendarId = ref(''), attendees = ref('');
const resolvedWiki = shallowRef<WikiDocumentResolution | null>(null), savedDocumentSources = ref<Record<string, string>>({});
const contextChanged = ref(false);
const chat = computed(() => client.snapshot?.chats.find(chat => chat.chatId === props.chatId));
const policy = computed(() => client.snapshot?.agent.policies.find(policy => policy.chatId === props.chatId && !policy.revoked));
const grants = computed(() => (client.snapshot?.readGrants ?? []).filter(grant => grant.chatIds.includes(props.chatId) && grant.decision === 'allowed' && (grant.expiresAtMs === null || grant.expiresAtMs > client.now)));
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
  modelConsent.value = !!p?.modelConsent && !!p.modelFingerprint
    && p.modelFingerprint === client.snapshot?.model?.fingerprint;
  actions.value = [...(p?.actions ?? [])];
  documentLinks.value = Object.values(p?.documentSources ?? {}).join('\n');
  savedDocumentSources.value = { ...(p?.documentSources ?? {}) };
  disclosed.value = [...(p?.disclosureDocumentIds ?? [])];
  calendarId.value = p?.calendarId ?? ''; attendees.value = p?.attendeeIds.join('\n') ?? '';
}, { flush: 'sync', immediate: true });
watch([() => client.snapshot?.connection.accountAlias, () => props.chatId], () => { invalidateWiki(); savedDocumentSources.value = {}; if (props.open) { contextChanged.value = true; documentLinks.value = ''; attendees.value = ''; } }, { flush: 'sync' });
watch([() => client.snapshot?.connection.sessionId, () => policy.value?.policyId, () => policy.value?.version,
  () => chat.value?.permissionRevision], () => {
  if (!props.open) return;
  contextChanged.value = true;
  modelConsent.value = reviewed.value = false;
}, {flush:'sync'});
watch(() => client.snapshot?.model?.fingerprint, () => { if (props.open) { modelConsent.value = false; reviewed.value = false; } }, {flush:'sync'});
watch(() => [documentLinks.value, actions.value.join(','), expiry.value, modelConsent.value, enabled.value, calendarId.value, attendees.value, grantId.value, disclosed.value.join(',')], () => { reviewed.value = false; });
onBeforeUnmount(() => wikiResolver.invalidate());
async function resolveWiki() {
  if (busy.value || contextChanged.value || !wikiSourceUrl.value) return;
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
  if (busy.value || !reviewed.value || contextChanged.value || !chat.value?.selected
    || !client.modelReady || (enabled.value && (!modelConsent.value || !client.canRunAgent))) return;
  const expiresAtMs = new Date(expiry.value).getTime();
  if (!Number.isFinite(expiresAtMs) || expiresAtMs <= Date.now()) { client.error = '策略到期时间须晚于现在。'; return; }
  const g = grants.value.find(grant => grant.grantId === grantId.value);
  if (!g || (g.expiresAtMs !== null && (g.expiresAtMs <= Date.now() || expiresAtMs > g.expiresAtMs))) { client.error = '策略不能晚于读取许可到期。'; return; }
  let documentSources: Record<string, string>;
  try { documentSources = parseDocumentSources(documentLinks.value, { wikiResolution: resolvedWiki.value, savedDocumentSources: savedDocumentSources.value }); } catch (e) { client.error = e instanceof Error ? e.message : '文档范围不完整。'; return; }
  const documentIds = Object.keys(documentSources);
  if (documentIds.length > 10) { client.error = '每个会话最多选择 10 份资料。'; return; }
  const attendeeIds = actions.value.includes('calendar_invite') ? parseIds(attendees.value) : [];
  if (attendeeIds.length > 20 || attendeeIds.some(id => !/^ou_[A-Za-z0-9_-]{1,156}$/.test(id))) { client.error = '请填写有效的参会人 Open ID，最多 20 位。'; return; }
  const input: Omit<AgentPolicyInput, 'chatId'> = { enabled: enabled.value, expiresAtMs, readGrantId: grantId.value,
    modelConsent: modelConsent.value, actions: [...actions.value], documentIds, documentSources,
    disclosureDocumentIds: disclosed.value.filter(id => documentIds.includes(id)), calendarId: calendarsUsed.value ? calendarId.value.trim() || null : null,
    attendeeIds };
  const alias = client.snapshot?.connection.accountAlias;
  const result = await client.call('agent.policy.save', { ...input, chatId: props.chatId });
  if (alias !== client.snapshot?.connection.accountAlias) return;
  if (result) { emit('update:open', false); client.notify('会话策略已保存。'); await client.refresh(); }
}
</script>
<template>
  <Modal :open="open" :title="`自动执行范围 · ${chat?.name || '关联会话'}`" description="仅调整当前会话。" wide @update:open="updateOpen">
    <form @submit.prevent="save">
      <div v-if="contextChanged" class="vs-inline-notice">账号或会话授权已变化，请关闭后重新审阅。</div>
      <div class="vs-two-columns"><div class="vs-field"><label class="vs-label" for="policy-grant">读取权限</label><ChoiceMenu id="policy-grant" v-model="grantId" :disabled="contextChanged" label="读取授权" placeholder="请先设置读取权限" :options="grants.map(g=>({value:g.grantId,label:g.expiresAtMs===null?'持续收信':dateLabel(g.expiresAtMs)+' 到期 · 最多读取 '+g.maxWindowsPerChat+' 次'}))"/></div><div class="vs-field"><label class="vs-label" for="policy-expiry">策略到期时间</label><input id="policy-expiry" v-model="expiry" class="vs-input" type="datetime-local" :disabled="contextChanged" required></div></div>
      <div class="vs-field"><span class="vs-label">允许的操作</span><div class="vs-permission-grid"><label v-for="(label, action) in actionLabels" :key="action" class="vs-permission"><input v-model="actions" type="checkbox" :value="action" :disabled="contextChanged"><span>{{ label }}</span></label></div></div>
      <p class="vs-field-help">回复和跟进沿用概览中的发送方式。</p>
      <div v-if="actions.includes('search_documents')" class="vs-field"><label class="vs-label" for="policy-documents">飞书文档或知识库链接（每行一个）</label><textarea id="policy-documents" v-model="documentLinks" class="vs-input" rows="3" placeholder="https://你的组织.feishu.cn/docx/文档标识" :disabled="contextChanged"></textarea><p class="vs-field-help">仅查找所选资料，最多 10 份，其中知识库链接限 1 个。引用保留原链接，移除分享参数。</p><div v-if="wikiSourceUrl" class="vs-form-actions"><button class="vs-button" type="button" :disabled="busy || contextChanged || !client.snapshot?.connection.accountAlias" @click="resolveWiki">{{ client.isPending('documents.resolveWiki') ? '正在解析知识库链接…' : '解析知识库链接' }}</button></div><p v-if="wikiSourceUrl" class="vs-field-help">解析只核对文档 ID。访问节点和读取正文需分别授权。</p><p v-if="resolvedWiki" class="vs-field-help vs-break-anywhere">已解析 {{ resolvedWiki.title || '所选文档' }} · {{ resolvedWiki.documentId }}。读取前会再次核对。</p><p v-else-if="savedWikiVisible" class="vs-field-help">沿用上次解析结果，读取前会再次核对。</p><p v-if="documentState.error" class="vs-field-help">{{ documentState.error }}</p><span v-if="documents.length" class="vs-label vs-gap-top">允许在此会话分享的资料</span><label v-for="[id, url] in documents" :key="id" class="vs-consent"><input v-model="disclosed" type="checkbox" :value="id" :disabled="contextChanged"><span class="vs-break-anywhere">{{ url }}</span></label><p v-if="documents.length" class="vs-field-help">回复只能引用勾选的资料。修改链接后需重新勾选。</p></div>
      <template v-if="calendarsUsed"><div class="vs-field"><label class="vs-label" for="policy-calendar">本人主日历 ID</label><input id="policy-calendar" v-model="calendarId" class="vs-input" spellcheck="false" :disabled="contextChanged" required><p class="vs-field-help">请填写实际 ID，不能填 primary 或共享日历。仅查询必要的空闲时段。</p></div><div v-if="actions.includes('calendar_invite')" class="vs-field"><label class="vs-label" for="policy-attendees">参会人 Open ID（每行一位，最多 20 位）</label><textarea id="policy-attendees" v-model="attendees" class="vs-input" rows="2" spellcheck="false" :disabled="contextChanged"></textarea><p class="vs-field-help">创建日程和发送邀请需分别授权。参会人仍需接受邀请。</p></div></template>
      <label class="vs-consent vs-gap-top"><input v-model="modelConsent" type="checkbox" :disabled="contextChanged"><span class="vs-break-anywhere">允许将必要的文字、图片、你的表情回应、记忆和所选文档片段发给{{ client.snapshot?.model ? ' ' + client.modelLabel : '所选模型' }}<template v-if="client.snapshot?.model?.protocol==='openai-responses'">（{{client.snapshot.model.endpoint}}）</template>，用于规划任务和调用工具。{{ client.snapshot?.model ? '更换接入方式、模型、程序或账号后需重新审阅。' : '请先在「设置」中连接模型。' }}</span></label>
      <label class="vs-consent"><input v-model="enabled" type="checkbox" :disabled="contextChanged"><span>允许在上述范围内自动执行。</span></label>
      <p v-if="client.error" role="alert" class="vs-inline-notice">{{ client.error }}</p>
      <p v-else-if="!client.modelReady" class="vs-inline-notice">请先在「设置」中连接模型。</p>
      <p v-else-if="!client.snapshot?.agent.enabled" class="vs-field-help">保存后可在「概览」启用自主代理。</p>
      <label class="vs-consent vs-gap-top"><input v-model="reviewed" type="checkbox" :disabled="contextChanged || !!documentState.error"><span>我已核对会话、操作、模型传输、分享范围和期限。</span></label>
      <div class="vs-form-actions"><button class="vs-button vs-primary" type="submit" :disabled="busy || contextChanged || !!documentState.error || !reviewed || !grantId || !client.modelReady || (enabled && (!modelConsent || !client.canRunAgent))">保存会话策略</button><button class="vs-button" type="button" @click="updateOpen(false)">取消</button></div>
    </form>
  </Modal>
</template>
