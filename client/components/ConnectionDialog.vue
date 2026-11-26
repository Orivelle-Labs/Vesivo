<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue';
import type { AuthNavigationDiagnostics, MethodMap } from '../../shared/ipc';
import { useRouter } from 'vue-router';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { canCancelFeishuConnection } from '../external-state';
import { decodeAuthNavigationDiagnostics, describeAuthNavigationRejection } from '../auth-navigation-diagnostics';

const client = useClientStore();
const router = useRouter();
const consent = ref(false);
const toolsConsent = ref(false);
const archiveConsent = ref(false);
const toolCapabilities = ref<MethodMap['connection.authorizeTools']['capabilities']>([]);
const toolChoices = [{ key: 'documents', label: '读取文档内容', effect: '允许读取本人可访问的文档；实际使用仍限于本人选定的资料。' }, { key: 'wiki_nodes', label: '解析知识库节点', effect: '仅核对本人指定链接对应的文档标识，不遍历知识库或读取正文；正文读取仍需另选文档权限。' }, { key: 'reply', label: '以本人身份发送与回复', effect: '获准后可在原会话发送消息，外部人员可能收到通知。' }, { key: 'calendar_read', label: '读取日历空闲', effect: '用于在指定日历内协调会议，不读取他人完整日历。' }, { key: 'calendar_create', label: '创建日程', effect: '在本人指定的日历写入事件。' }, { key: 'calendar_invite', label: '邀请参会人并通知', effect: '向明确的参会人创建邀请，可能发送通知。' }];
const connection = computed(() => client.snapshot?.connection);
const connectionContext = computed(() => JSON.stringify([connection.value?.attemptId, connection.value?.sessionId,
  connection.value?.profile, connection.value?.independentStorageAccepted]));
const diagnosticsContext = computed(() => JSON.stringify([connectionContext.value, connection.value?.accountAlias,
  connection.value?.configState, connection.value?.oauthState, connection.value?.identityState,
  client.externalProfileReady, client.nativeAvailable]));
const authDiagnostics = shallowRef<AuthNavigationDiagnostics | null>(null);
const diagnosticsLoading = ref(false);
const diagnosticsError = ref<string | null>(null);
let diagnosticsGeneration = 0;
function clearAuthDiagnostics() {
  diagnosticsGeneration++;
  authDiagnostics.value = null;
  diagnosticsLoading.value = false;
  diagnosticsError.value = null;
}
watch([() => client.connectionOpen, diagnosticsContext], clearAuthDiagnostics, { flush: 'sync' });
onScopeDispose(clearAuthDiagnostics);
const diagnosticEntries = computed(() => authDiagnostics.value?.first && authDiagnostics.value.latest
  ? [{ label: '首次拒绝', description: describeAuthNavigationRejection(authDiagnostics.value.first) },
    { label: '最近拒绝', description: describeAuthNavigationRejection(authDiagnostics.value.latest) }] : []);
async function readAuthDiagnostics() {
  clearAuthDiagnostics();
  if (!client.connectionOpen || !client.nativeAvailable) return;
  const generation = diagnosticsGeneration, context = diagnosticsContext.value;
  const isCurrent = () => generation === diagnosticsGeneration && client.connectionOpen && context === diagnosticsContext.value;
  diagnosticsLoading.value = true;
  try {
    const reply = await client.call('connection.authDiagnostics', {}, { isCurrent });
    if (!isCurrent()) return;
    const decoded = decodeAuthNavigationDiagnostics(reply);
    if (decoded) authDiagnostics.value = decoded;
    else diagnosticsError.value = '本次未取得可显示的本机诊断记录。请保留当前连接状态。';
  } catch {
    if (isCurrent()) diagnosticsError.value = '本次未取得可显示的本机诊断记录。请保留当前连接状态。';
  } finally {
    if (isCurrent()) diagnosticsLoading.value = false;
  }
}
function onDiagnosticsToggle(event: Event) {
  if ((event.currentTarget as HTMLDetailsElement).open === false) clearAuthDiagnostics();
}
watch([() => client.connectionOpen, connectionContext], ([open]) => {
  if (open) client.error = null;
}, { flush: 'sync' });
const preparationDone = computed(() => client.ownedFeishuProfile && connection.value?.assetState === 'verified');
const identityDone = computed(() => preparationDone.value && connection.value?.identityState === 'verified');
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
  disconnected: '等待开始独立本人授权', waiting_browser: '请在独立认证窗口确认账号与访问范围',
  polling: '正在核对飞书确认结果', complete: '本人授权已保存', partial: '本人已连接，部分能力尚未获准',
  cancelled: '已停止本次引导；这不等于飞书服务端撤权', expired: '本次确认请求已过期，请主动重新授权',
  needs_authorization: '需要本人重新确认授权', network_error: '网络暂时不可用，已有配置已保留',
  organization_blocked: '此项能力需要组织允许，已获准能力继续保留',
  capability_limited: '访问能力受限，已有配置和数据仍保留',
  security_confirmation_required: '飞书要求本人安全确认，请完成后恢复连接',
  declined_by_owner: '你已拒绝本次连接准备，当前流程已停止',
};
const configLabels: Record<string, string> = {
  missing: '尚无 Vesivo 连接配置', preparing: '正在准备内部连接配置', ready: '连接配置已保存',
  remote_created_local_pending: '飞书已完成连接准备，本机保存未完成。请恢复既有结果，不要重复创建。',
  recovery_required: '现有配置需要恢复，客户端不会自动重建或重置 Secret。',
};
async function close(open: boolean) {
  if (!open) clearAuthDiagnostics();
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
  if (result) { toolsConsent.value = false; client.notify('已准备所选能力的官方授权流程。请本人核对访问范围并完成确认，平台授权不会自动启用代理策略。'); }
}
async function archivePreparation() {
  const attemptId = connection.value?.attemptId;
  if (!archiveConsent.value || !archivablePreparation.value || !attemptId || !client.nativeAvailable || client.busy) return;
  const context = connectionContext.value;
  archiveConsent.value = false;
  await client.call('connection.archivePreparation', { attemptId, confirm: true }, { isCurrent: () => connectionContext.value === context });
}
function manageChats() { client.connectionOpen = false; void router.push('/conversations'); }
function formatCredentialTime(value: string | null | undefined) {
  const time = value ? Date.parse(value) : NaN;
  return Number.isFinite(time) ? new Date(time).toLocaleString('zh-CN', { hour12: false }) : '未确认';
}
</script>

<template>
  <Modal :open="client.connectionOpen" title="连接你的飞书" description="以本人身份连接原有私聊与群聊，保持你熟悉的沟通方式。" @update:open="close">
    <template #beforeTitle><div class="vs-connection-hero-icon"><span class="vs-platform-symbol"><Icon name="send" /></span></div></template>
    <div class="vs-dialog-steps">
      <div class="vs-dialog-step" :class="{ done: preparationDone }"><span><Icon v-if="preparationDone" name="check" /><template v-else>1</template></span><span>准备独立连接环境<small>{{ !client.externalProfileReady ? '独立运行保护尚未就绪' : connection?.assetState === 'blocked' ? '连接组件校验未通过，已停止使用' : configLabels[connection?.configState ?? 'missing'] || '由 Vesivo 管理官方连接组件' }}</small></span></div>
      <div class="vs-dialog-step" :class="{ done: identityDone }"><span><Icon v-if="identityDone" name="check" /><template v-else>2</template></span><span>授权你的飞书账号<small>{{ !client.ownedFeishuProfile ? '旧共享接入未启用，需重新本人连接' : connection?.displayName && identityDone ? `${connection.displayName} · 本人账号已确认` : oauthLabels[connection?.oauthState ?? 'disconnected'] || client.connectionLabel }}</small></span></div>
      <div class="vs-dialog-step" :class="{ done: identityDone && client.selectedChats.length > 0 }"><span><Icon v-if="identityDone && client.selectedChats.length" name="check" /><template v-else>3</template></span><span>选择联系人、群聊与可执行动作<small>{{ client.selectedChats.length ? identityDone ? `已选择 ${client.selectedChats.length} 个会话；有限读取需另外批准` : `保留 ${client.selectedChats.length} 个历史会话，重新连接后再审阅` : '只关注你选择的会话，自动执行需要另行审阅策略' }}</small></span></div>
    </div>
    <p v-if="client.error" class="vs-inline-notice" role="alert">{{ client.error }}</p>
    <p v-if="!client.externalProfileReady" class="vs-inline-notice">独立运行保护尚未就绪，暂不可连接；旧共享接入不会自动恢复，本地任务、预算与待核对记录保留。</p>
    <p v-else-if="connection?.profile !== 'vesivo-owned-v1'" class="vs-inline-notice">请为 Vesivo 重新本人连接。旧共享登录与配置不会读取、复制或迁入；旧准备和执行记录只作历史保留。</p>
    <template v-if="!preparationDone">
      <label class="vs-consent"><input v-model="consent" type="checkbox" :disabled="!client.externalProfileReady || client.busy"><span>允许本次为 Vesivo 准备自己管理的飞书配置和凭据范围，不使用宿主 CLI 的共享登录或配置。</span></label>
      <details class="vs-storage-details"><summary>查看独立存储与影响</summary><p>只有原生保护明确就绪后才可继续准备。飞书组件使用 Vesivo 自有受保护目录内的本机主密钥与加密凭据文件，以及软件 DPoP，不使用宿主 Keychain/Secure Enclave 项。目录限本人访问，文件限本人读写；备份应按敏感资料保管。</p><p>这不等于官方登录已成功。软件 DPoP 或请求绑定未就绪时保持未连接，不改用 Bearer，不自动重新生成或重试。组件不能在受控环境内工作时停止，不回退宿主凭据。此操作不读取聊天、不批准发送。</p></details>
      <button class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="!consent || !client.nativeAvailable || !client.externalProfileReady || connection?.assetState !== 'verified' || client.busy" @click="prepare">准备独立连接环境</button>
    </template>
    <template v-else>
      <div v-if="connection?.identityState === 'awaiting_confirmation' || connection?.identityState === 'mismatch'" class="vs-inline-notice"><strong>请确认这是你要连接的本人账号</strong><p>{{ connection.displayName || '飞书本人账号' }} · {{ connection.accountAlias || '身份待核对' }}</p><p v-if="connection.identityState === 'mismatch'">账号与原绑定不同，旧会话、游标和许可不会迁移。</p><button v-if="connection.identityState === 'awaiting_confirmation'" class="vs-button vs-primary" type="button" :disabled="client.busy" @click="client.call('connection.confirmIdentity', {})">确认这个本人账号</button><button v-else class="vs-button vs-primary" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'restore' })">核对当前本人账号</button></div>
      <template v-if="identityDone">
        <div class="vs-capability-list"><div><span>本人登录</span><strong>已确认</strong></div><div><span>会话读取</span><strong>{{ connection?.readReady ? '可在本人许可内使用' : '权限或连接受限' }}</strong></div><div><span>自动消息发送</span><strong>{{ connection?.sendAvailable ? '可在有效策略内执行' : '当前关闭或尚无有效策略' }}</strong></div><div><span>续期</span><strong>{{ connection?.refresh.issued ? '可尝试续期，仍可能需要重新登录' : '未确认可续期' }}</strong></div></div>
        <details class="vs-storage-details"><summary>查看续期与本机安全状态</summary><div class="vs-capability-list vs-credential-details"><div><span>当前授权到期</span><strong>{{ formatCredentialTime(connection?.refresh.accessExpiresAt) }}</strong></div><div><span>续期依据到期</span><strong>{{ formatCredentialTime(connection?.refresh.expiresAt) }}</strong></div><div><span>令牌类型</span><strong>{{ connection?.refresh.tokenType || '未确认' }}</strong></div><div><span>DPoP 密钥状态</span><strong>{{ connection?.refresh.dpopKeyStatus || '未确认' }}</strong></div><div><span>本机存储方式</span><strong>{{ [connection?.refresh.dpopKeyProvider, connection?.refresh.dpopKeySecurityLevel].filter(Boolean).join(' / ') || '未确认' }}</strong></div></div><p>本机状态和期限不等于服务端验证。续期仍可能受网络、组织策略、授权失效或密钥不可用影响，不保证永久免登录。</p></details>
        <button class="vs-button vs-primary vs-dialog-wide-button" type="button" @click="manageChats">管理会话与授权</button>
      </template>
      <template v-else-if="!activeFlow && connection?.identityState !== 'awaiting_confirmation' && connection?.identityState !== 'mismatch'">
        <button v-if="connection?.configState === 'missing'" class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy || connection?.assetState !== 'verified'" @click="client.call('connection.start', { mode: 'create' })">首次连接：准备内部配置并授权</button>
        <button v-if="connection?.configState !== 'missing'" class="vs-button vs-primary vs-dialog-wide-button" type="button" :disabled="client.busy || connection?.assetState !== 'verified'" @click="client.call('connection.start', { mode: 'restore' })">{{ ['remote_created_local_pending', 'recovery_required'].includes(connection?.configState ?? '') ? '恢复本次独立连接准备' : '核对当前 Vesivo 独立连接' }}</button>
        <button v-if="connection?.configState === 'ready'" class="vs-button vs-dialog-wide-button vs-gap-top" type="button" :disabled="client.busy" @click="client.call('connection.start', { mode: 'create' })">重新授权此独立连接</button><p v-if="connection?.configState === 'ready'" class="vs-field-help">只使用 Vesivo 自己保存的内部配置，不迁入宿主共享连接。</p><p class="vs-field-help">内部 OAuth 配置只是本人连接的技术前提。你仍在原私聊和普通群中交互，无需输入 App Secret；若组织要求审批，需在受控官方认证流程完成。</p>
      </template>
      <details v-if="identityDone && connection?.configState === 'ready' && !activeFlow" class="vs-storage-details"><summary>添加资料、回复或日历权限</summary><p>只申请你选中的能力所需的最小平台权限。组织仍可能需要管理员处理；平台授权不会启用代理，也不会取代会话策略和单次批准。</p><label v-for="capability in toolChoices" :key="capability.key" class="vs-consent"><input v-model="toolCapabilities" type="checkbox" :value="capability.key" :disabled="client.busy"><span><strong>{{ capability.label }}</strong><small class="vs-field-help vs-capability-effect">{{ capability.effect }}</small></span></label><label class="vs-consent vs-gap-top"><input v-model="toolsConsent" type="checkbox" :disabled="!toolCapabilities.length || client.busy"><span>我理解所选能力与外部影响，允许为当前本人连接发起对应的官方授权流程。</span></label><button class="vs-button" type="button" :disabled="!toolsConsent || !toolCapabilities.length || client.busy" @click="authorizeTools">继续到官方授权<Icon name="external" /></button></details>
      <div v-if="activeFlow" class="vs-form-actions"><button class="vs-button vs-primary" type="button" :disabled="!connection?.canOpenBrowser || client.isPending('connection.openBrowser')" @click="client.call('connection.openBrowser', {})"><Icon name="external" />打开独立认证窗口</button><button class="vs-button" type="button" :disabled="client.isPending('connection.complete') || connection?.oauthState === 'polling' || connection?.configState === 'preparing'" @click="client.call('connection.complete', {})">我已完成，核对结果</button></div>
      <div v-if="connection?.scopeMissing.length" class="vs-inline-notice">部分能力未获准，已经成立的本人登录会保留。<details><summary>查看缺失权限</summary><ul><li v-for="scope in connection.scopeMissing" :key="scope">{{ scope }}</li></ul></details></div>
      <div v-if="connection?.reason" class="vs-field-help">{{ connection.reason }}</div>
    </template>
    <details v-if="archivablePreparation" class="vs-storage-details">
      <summary>归档这次未完成的本地准备</summary>
      <p>远端结果尚未确认。归档只结束本机这次准备，保留旧恢复安全材料，以及 API 和 Codex 配置；不会撤销飞书服务端授权。若已有应用凭据，应恢复既有结果，后端核对后可能拒绝归档。</p>
      <p>归档不会自动发起新准备或授权。之后如需再次连接，请由本人另行操作。</p>
      <label class="vs-consent"><input v-model="archiveConsent" type="checkbox" :disabled="!client.nativeAvailable || client.busy"><span>我理解远端结果仍未确认，同意仅归档本机这次未完成准备，保留旧恢复材料及 API / Codex 配置。</span></label>
      <button class="vs-button" type="button" :disabled="!archiveConsent || !client.nativeAvailable || client.busy" @click="archivePreparation">归档本次本地准备</button>
    </details>
    <details class="vs-storage-details" @toggle="onDiagnosticsToggle">
      <summary>授权窗口诊断</summary>
      <p>仅在点击时读取本进程、本次飞书连接准备的内存记录，不会登录、重试或修改导航规则。退出应用后记录即丢弃，无法恢复此前已退出进程的失败。</p>
      <button class="vs-button" type="button" :disabled="!client.nativeAvailable" @click="readAuthDiagnostics">查看本机诊断</button>
      <p v-if="diagnosticsLoading" class="vs-field-help" role="status">正在读取本进程的内存记录…</p>
      <p v-if="diagnosticsError" class="vs-inline-notice" role="alert">{{ diagnosticsError }}</p>
      <template v-if="authDiagnostics">
        <p v-if="authDiagnostics.rejectedCount === 0" class="vs-field-help">本进程本次没有可用的授权跳转拒绝记录。这不表示连接完成或登录成功。</p>
        <template v-else>
          <p class="vs-field-help">已记录 {{ authDiagnostics.rejectedCount }} 次拒绝{{ authDiagnostics.countSaturated ? '（计数已达上限）' : '' }}。当前接口不提供页面层级信息，不能据此判断主页面或子页面。</p>
          <div v-for="entry in diagnosticEntries" :key="entry.label" class="vs-inline-notice">
            <strong>{{ entry.label }}</strong>
            <div class="vs-capability-list"><div><span>协议分类</span><strong>{{ entry.description.scheme }}</strong></div><div><span>主机分类</span><strong>{{ entry.description.host }}</strong></div><div><span>拒绝分类</span><strong>{{ entry.description.reason }}</strong></div></div>
            <p v-if="entry.description.hostDigestPrefix" class="vs-field-help">主机 SHA-256 摘要前12位：{{ entry.description.hostDigestPrefix }}。摘要仅供定位，不能作为放行依据。</p>
          </div>
        </template>
      </template>
    </details>
    <div v-if="preparationDone || cancellableFlow" class="vs-form-actions vs-centered"><button v-if="cancellableFlow" class="vs-button" type="button" @click="client.call('connection.cancel', {})">取消本次引导</button><button class="vs-button vs-ghost" type="button" @click="close(false)">返回</button></div>
    <p class="vs-field-help vs-connection-footnote">认证窗口不沿用普通浏览器 Cookie，不支持的跳转会停止，不自动回退系统浏览器。取消仅停止本次 Vesivo 专用引导，不注销宿主登录或撤销官方服务端授权。</p>
  </Modal>
</template>
