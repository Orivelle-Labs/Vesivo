<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { MethodMap } from '../../shared/ipc';
import { useRouter } from 'vue-router';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { canCancelFeishuConnection } from '../external-state';

const client = useClientStore();
const router = useRouter();
const consent = ref(false);
const revokeRead = ref(false);
const disconnecting = ref(false);
watch([() => client.connectionOpen, () => client.snapshot?.connection.accountAlias, () => client.snapshot?.connection.sessionId],
  () => { disconnecting.value = false; });
async function disconnect() {
  if (await client.call('connection.disconnect', {})) {
    client.connectionOpen = false;
    client.notify('已断开连接，数据已保留。');
  }
}
watch([() => client.connectionOpen, () => client.globalRead?.grantId], () => { revokeRead.value = false; });
async function updateGrant(extend: boolean) {
  const grant = client.globalRead;
  if (!grant || client.busy || !client.feishuReady) return;
  const result = extend
    ? await client.call('reading.inbox', {confirm:true, drafts:false, modelFingerprint:null, extendGrantId:grant.grantId})
    : await client.call('reading.revoke', {grantId:grant.grantId});
  if (result) client.notify(extend ? '已改为持续收信。' : '已撤销收信。');
}
const toolsConsent = ref(false);
const archiveConsent = ref(false);
const toolCapabilities = ref<MethodMap['connection.authorizeTools']['capabilities']>([]);
const toolChoices = [{ key: 'documents', label: '读取文档内容', effect: '只读取你选定且有权访问的文档。' }, { key: 'wiki_nodes', label: '解析知识库节点', effect: '只核对链接对应的文档 ID，读取正文需另行授权。' }, { key: 'reply', label: '以本人身份发送与回复', effect: '仅在原会话发送，对方可能收到通知。' }, { key: 'calendar_read', label: '读取日历空闲', effect: '仅查看指定日历的空闲时段。' }, { key: 'calendar_create', label: '创建日程', effect: '写入你指定的日历。' }, { key: 'calendar_invite', label: '邀请参会人并通知', effect: '指定的参会人可能收到通知。' }];
const connection = computed(() => client.snapshot?.connection);
const connectionContext = computed(() => JSON.stringify([connection.value?.attemptId, connection.value?.sessionId,
  connection.value?.profile, connection.value?.independentStorageAccepted]));
watch([() => client.connectionOpen, connectionContext], ([open]) => {
  if (open) client.error = null;
}, { flush: 'sync' });
const preparationDone = computed(() => client.ownedFeishuProfile && connection.value?.assetState === 'verified');
const identityDone = computed(() => preparationDone.value && connection.value?.identityState === 'verified');
// A saved CLI configuration alone cannot restore a user login. In particular,
// an unsuccessful restore must lead to authorization, never another identical check.
const canRestoreLogin = computed(() => {
  const c = connection.value;
  if (c?.configState !== 'ready') return false;
  if (['complete', 'partial'].includes(c.oauthState)) return true;
  return ['network_error', 'disconnected', 'cancelled', 'security_confirmation_required'].includes(c.oauthState)
    && !!(c.accountAlias || c.refresh?.status === 'reported' || c.refresh?.status === 'local_metadata');
});
const activeFlow = computed(() => client.ownedFeishuProfile && (['waiting_browser', 'polling'].includes(connection.value?.oauthState ?? '') || connection.value?.configState === 'preparing'));
const cancellableFlow = computed(() => canCancelFeishuConnection(client.snapshot) && (['waiting_browser', 'polling'].includes(connection.value?.oauthState ?? '') || connection.value?.configState === 'preparing'));
const archivablePreparation = computed(() => {
  const current = connection.value;
  return current?.profile === 'vesivo-owned-v1' && current.independentStorageAccepted === true
    && typeof current.attemptId === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(current.attemptId)
    && current.configState === 'recovery_required' && current.identityState === 'unverified'
    && ['cancelled', 'expired', 'network_error', 'needs_authorization', 'organization_blocked', 'capability_limited', 'security_confirmation_required', 'declined_by_owner'].includes(current.oauthState);
});
watch(() => JSON.stringify([connection.value?.attemptId, connection.value?.sessionId, connection.value?.profile,
  connection.value?.independentStorageAccepted, connection.value?.configState, connection.value?.oauthState,
  connection.value?.identityState, connection.value?.assetState, client.externalProfileReady, client.nativeAvailable,
  client.connectionOpen]), () => { archiveConsent.value = false; }, { flush: 'sync' });
watch(() => client.externalProfileReady, () => { consent.value = false; toolsConsent.value = false; });
watch(() => [connection.value?.profile, connection.value?.independentStorageAccepted, connection.value?.sessionId], () => { consent.value = false; toolsConsent.value = false; toolCapabilities.value = []; });
watch(() => toolCapabilities.value.join(','), () => { toolsConsent.value = false; });
watch(() => client.snapshot?.connection.accountAlias, () => { toolsConsent.value = false; toolCapabilities.value = []; });
watch(() => client.connectionOpen, open => { if (!open) { toolsConsent.value = false; toolCapabilities.value = []; } });
const oauthLabels: Record<string, string> = {
  disconnected: '等待授权', waiting_browser: '请在飞书确认授权',
  polling: '正在连接…', complete: '授权已保存', partial: '部分权限未获批',
  cancelled: '已取消', expired: '授权已过期',
  needs_authorization: '待授权', network_error: '网络不可用，已保留配置',
  organization_blocked: '需组织审批，已有权限保留',
  capability_limited: '访问受限，配置和数据保留',
  security_confirmation_required: '请完成飞书安全确认后恢复连接',
  declined_by_owner: '已拒绝连接',
};
const configLabels: Record<string, string> = {
  missing: '独立环境已就绪', preparing: '正在配置…', ready: '已配置',
  remote_created_local_pending: '待保存配置',
  recovery_required: '请恢复配置，应用不会自动重建或重置密钥。',
};
async function close(open: boolean) {
  if (!open && cancellableFlow.value) await client.call('connection.cancel', {});
  client.connectionOpen = open;
}
async function prepare() {
  if (!consent.value || !client.externalProfileReady || connection.value?.assetState !== 'verified') return;
  const result = await client.call('connection.prepare', { acceptIndependentStorage: true });
  if (result) consent.value = false;
}
async function authorizeTools() {
  if (!identityDone.value || !toolsConsent.value || !toolCapabilities.value.length || activeFlow.value) return;
  const result = await client.call('connection.authorizeTools', { capabilities: [...toolCapabilities.value], confirm: true });
  if (result) { toolsConsent.value = false; client.notify('请在飞书确认所选权限。授权后仍需设置会话策略。'); }
}
async function archivePreparation() {
  const attemptId = connection.value?.attemptId;
  if (!archiveConsent.value || !archivablePreparation.value || !attemptId || !client.nativeAvailable || client.busy) return;
  const context = connectionContext.value;
  archiveConsent.value = false;
  await client.call('connection.archivePreparation', { attemptId, confirm: true }, { isCurrent: () => connectionContext.value === context });
}
async function confirmAccount() {
  const session = connection.value?.sessionId;
  const result = await client.call('connection.confirmIdentity', {});
  if (result && client.connectionOpen && client.feishuReady && connection.value?.sessionId === session) manageChats();
}
function manageChats() { client.connectionOpen = false; void router.push('/conversations'); }
function formatCredentialTime(value: string | null | undefined) {
  const time = value ? Date.parse(value) : NaN;
  return Number.isFinite(time) ? new Date(time).toLocaleString('zh-CN', { hour12: false }) : '未确认';
}
</script>

<template>
  <Modal :open="client.connectionOpen" title="连接飞书" :description="identityDone ? undefined : '请用本人的飞书账号授权。'" @update:open="close">
    <template #beforeTitle><div class="vs-connection-hero-icon"><span class="vs-platform-symbol"><Icon name="send" /></span></div></template>
    <div class="vs-dialog-steps">
      <div class="vs-dialog-step" :class="{ done: preparationDone }"><span><Icon v-if="preparationDone" name="check" /><template v-else>1</template></span><span>准备连接<small>{{ !client.externalProfileReady ? '独立环境未就绪' : connection?.assetState === 'blocked' ? '组件校验失败，已停用' : !preparationDone ? '待准备' : configLabels[connection?.configState ?? 'missing'] || 'Vesivo 独立管理' }}</small></span></div>
      <div class="vs-dialog-step" :class="{ done: identityDone }"><span><Icon v-if="identityDone" name="check" /><template v-else>2</template></span><span>确认账号<small>{{ !client.ownedFeishuProfile ? '等待准备' : connection?.displayName && identityDone ? `${connection.displayName} · 已确认` : connection?.canOpenBrowser ? oauthLabels.waiting_browser : oauthLabels[connection?.oauthState ?? 'disconnected'] || client.connectionLabel }}</small></span></div>
    </div>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
    <p v-if="!client.externalProfileReady" class="vs-inline-notice">暂时无法连接。旧共享接入不会自动恢复，任务和待核对记录保留。</p>
    <p v-else-if="connection?.profile !== 'vesivo-owned-v1'" class="vs-inline-notice">请重新连接。旧共享登录与配置不会读取或迁入，历史记录保留。</p>
    <template v-if="!preparationDone">
      <label class="vs-consent"><input v-model="consent" type="checkbox" :disabled="!client.externalProfileReady || client.busy"><span>允许 Vesivo 独立保存飞书配置和凭据，不使用共享登录。</span></label>
      <button class="vs-button vs-primary vs-dialog-wide-button vs-gap-top" type="button" :disabled="!consent || !client.nativeAvailable || !client.externalProfileReady || connection?.assetState !== 'verified' || client.busy" @click="prepare">准备独立连接环境</button>
    </template>
    <template v-else>
      <div v-if="connection?.identityState === 'awaiting_confirmation' || connection?.identityState === 'mismatch'" class="vs-inline-notice"><strong>请核对本人账号</strong><p>{{ connection.displayName || '飞书本人账号' }} · {{ connection.accountAlias || '身份待核对' }}</p><p v-if="connection.identityState === 'mismatch'">账号已更换，不迁移旧会话、读取进度和授权。</p><button v-if="connection.identityState === 'awaiting_confirmation'" class="vs-button vs-primary" type="button" :disabled="client.busy" @click="confirmAccount">确认账号</button><button v-else class="vs-button vs-primary" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'restore' })">重新核对</button></div>
      <template v-if="identityDone">
        <div class="vs-capability-list"><div><span>本人登录</span><strong>已确认</strong></div><div><span>会话读取</span><strong>{{ connection?.readReady ? '按授权读取' : '权限或连接受限' }}</strong></div><div><span>发送消息</span><strong>{{ client.replies?.delivery === 'auto' ? '自动发送' : '逐条确认' }}</strong></div><div><span>续期</span><strong>{{ connection?.refresh.issued ? '可尝试续期' : '未确认' }}</strong></div></div>
        <details class="vs-storage-details"><summary>续期与安全</summary><div class="vs-capability-list vs-credential-details"><div><span>当前授权到期</span><strong>{{ formatCredentialTime(connection?.refresh.accessExpiresAt) }}</strong></div><div><span>续期凭据到期</span><strong>{{ formatCredentialTime(connection?.refresh.expiresAt) }}</strong></div><div><span>令牌类型</span><strong>{{ connection?.refresh.tokenType || '未确认' }}</strong></div><div><span>DPoP 密钥状态</span><strong>{{ connection?.refresh.dpopKeyStatus || '未确认' }}</strong></div><div><span>本机存储方式</span><strong>{{ [connection?.refresh.dpopKeyProvider, connection?.refresh.dpopKeySecurityLevel].filter(Boolean).join(' / ') || '未确认' }}</strong></div></div><p>以上为本机记录。续期失败时可能需要重新登录。</p></details>
        <button v-if="client.feishuReady" class="vs-button vs-primary vs-dialog-wide-button" type="button" @click="manageChats">查看会话</button>
        <button v-else class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'create' })">补充读取权限</button>
      </template>
      <template v-else-if="!activeFlow && connection?.identityState !== 'awaiting_confirmation' && connection?.identityState !== 'mismatch'">
        <button v-if="connection?.configState === 'missing'" class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy || connection?.assetState !== 'verified'" @click="client.call('connection.start', { mode: 'create' })">首次连接并授权</button>
        <template v-else-if="connection?.configState === 'ready'">
          <button v-if="canRestoreLogin" class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'restore' })">恢复登录</button>
          <button class="vs-button vs-dialog-wide-button" :class="canRestoreLogin ? 'vs-gap-top' : 'vs-primary'" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'create' })">{{ canRestoreLogin ? '重新授权' : '授权飞书账号' }}</button>
        </template>
        <button v-else-if="['remote_created_local_pending', 'recovery_required'].includes(connection?.configState ?? '')" class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'restore' })">恢复本次独立连接准备</button>
      </template>
      <div v-if="client.feishuReady && client.globalRead" class="vs-row-title vs-gap-top">
        <strong>{{ revokeRead ? '撤销后停止全局收信和起草' : !client.globalRead.automatic ? '按需读取' : client.globalRead.expiresAtMs ? '限时收信' : '持续收信' }}</strong>
        <button v-if="!revokeRead && client.globalRead.automatic && client.globalRead.expiresAtMs" class="vs-text-action" :disabled="client.busy" @click="updateGrant(true)">改为持续收信</button>
        <button v-if="revokeRead" class="vs-text-action" @click="revokeRead=false">取消</button>
        <button class="vs-text-action" :disabled="client.busy" @click="revokeRead ? updateGrant(false) : revokeRead=true">{{ revokeRead ? '确认撤销' : '撤销收信' }}</button>
      </div>
      <div v-if="identityDone && !activeFlow" class="vs-form-actions">
        <template v-if="disconnecting">
          <span>停止运行并撤销本机授权，保留数据和登录配置。</span>
          <button class="vs-text-action" @click="disconnecting=false">取消</button>
          <button class="vs-button vs-danger" :disabled="client.busy" @click="disconnect">确认断开</button>
        </template>
        <button v-else class="vs-text-action" :disabled="client.busy" @click="disconnecting=true">断开本机连接</button>
      </div>
      <details v-if="identityDone && connection?.configState === 'ready' && !activeFlow" class="vs-storage-details"><summary>添加资料、回复或日历权限</summary><p>仅申请勾选的权限，可能需管理员审批。授权不会自动启用代理。</p><label v-for="capability in toolChoices" :key="capability.key" class="vs-consent"><input v-model="toolCapabilities" type="checkbox" :value="capability.key" :disabled="client.busy"><span><strong>{{ capability.label }}</strong><small class="vs-field-help vs-capability-effect">{{ capability.effect }}</small></span></label><label class="vs-consent vs-gap-top"><input v-model="toolsConsent" type="checkbox" :disabled="!toolCapabilities.length || client.busy"><span>我了解上述影响，同意为当前账号申请所选权限。</span></label><button class="vs-button" type="button" :disabled="!toolsConsent || !toolCapabilities.length || client.busy" @click="authorizeTools">前往飞书授权<Icon name="external" /></button></details>
      <div v-if="activeFlow && connection?.canOpenBrowser" class="vs-form-actions">
        <button class="vs-button vs-primary" type="button" :disabled="client.busy" @click="client.openFeishuWindow()"><Icon name="external" />重新打开认证窗口</button>
      </div>
      <div v-if="connection?.scopeMissing.length" class="vs-inline-notice">部分权限未获批，登录已保留。<details><summary>查看缺失权限</summary><ul><li v-for="scope in connection.scopeMissing" :key="scope">{{ scope }}</li></ul></details></div>
      <div v-if="!activeFlow && connection?.reason" class="vs-field-help" role="status">{{ connection.reason }}</div>
    </template>
    <details v-if="archivablePreparation" class="vs-storage-details">
      <summary>归档这次未完成的本地准备</summary>
      <p>远端结果尚未确认。归档保留恢复材料、模型配置，不撤销飞书授权。已有应用凭据时，请恢复原连接，系统可能拒绝归档。</p>
      <p>归档后不会自动重连或授权。</p>
      <label class="vs-consent"><input v-model="archiveConsent" type="checkbox" :disabled="!client.nativeAvailable || client.busy"><span>我同意仅归档本机这次未完成的准备。</span></label>
      <button class="vs-button" type="button" :disabled="!archiveConsent || !client.nativeAvailable || client.busy" @click="archivePreparation">归档本次本地准备</button>
    </details>
    <div v-if="preparationDone || cancellableFlow" class="vs-form-actions vs-centered"><button v-if="cancellableFlow" class="vs-button" type="button" @click="client.call('connection.cancel', {})">取消本次引导</button><button class="vs-button vs-ghost" type="button" @click="close(false)">返回</button></div>
    <p v-if="cancellableFlow" class="vs-field-help vs-connection-footnote">认证窗口不共享浏览器登录。取消仅停止引导，不会注销账号或撤销飞书授权。</p>
  </Modal>
</template>
