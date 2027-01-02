<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { MethodMap } from '../../shared/ipc';
import { useRouter } from 'vue-router';
import ConnectionArt from './ConnectionArt.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import MentionInboxSettings from './MentionInboxSettings.vue';
import Modal from './Modal.vue';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';
import { canCancelFeishuConnection } from '../external-state';

const client = useClientStore();
const router = useRouter();
const panel = ref<'main'|'read'|'tools'|'expiry'>('main');
const preparing = ref(false);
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
const searchPermissionOnly = ref(false);
const archiveConsent = ref(false);
const toolCapabilities = ref<MethodMap['connection.authorizeTools']['capabilities']>([]);
const toolChoices: { key:typeof toolCapabilities.value[number]; label:string; effect:string; document?: boolean }[] = [
  { key: 'documents', document: true, label: '读取文档内容', effect: '读取选定或来信中的飞书文档。' },
  { key: 'wiki_nodes', document: true, label: '解析知识库节点', effect: '核对链接对应的文件，读取正文需另行授权。' },
  { key: 'document_media', document: true, label: '读取文档图片', effect: '下载来信文档内的插图。' },
  { key: 'legacy_docs', document: true, label: '读取旧版文档', effect: '提取旧版飞书文档正文。' },
  { key: 'spreadsheets', document: true, label: '读取电子表格', effect: '读取工作表或指定区域。' },
  { key: 'bases', document: true, label: '读取多维表格', effect: '读取数据表中的字段和记录。' },
  { key: 'cloud_files', document: true, label: '读取云盘文件', effect: '临时下载并解析来信中的文件。' },
  { key: 'presentations', document: true, label: '读取演示文稿', effect: '逐页读取幻灯片文字。' },
  { key: 'presentation_images', document: true, label: '查看幻灯片截图', effect: '识别幻灯片上的图片和图表。' },
  { key: 'message_search', label: '搜索消息', effect: '用于在已授权的群聊中补收新发的 @我。搜索本机话题无需此权限。' },
  { key: 'reply', label: '以本人身份发送与回复', effect: '仅在原会话发送，对方可能收到通知。' },
  { key: 'calendar_read', label: '读取日历空闲', effect: '仅查看指定日历的空闲时段。' },
  { key: 'calendar_create', label: '创建日程', effect: '写入你指定的日历。' },
  { key: 'calendar_invite', label: '邀请参会人并通知', effect: '指定的参会人可能收到通知。' },
];
const connection = computed(() => client.snapshot?.connection);
const grantedTools = computed(() => new Set<string>(connection.value?.grantedCapabilities ?? []));
const documentChoices = toolChoices.filter(item => item.document).map(item => item.key);
const missingDocuments = computed(() => documentChoices.filter(key => !grantedTools.value.has(key)));
const visibleTools = computed(()=>searchPermissionOnly.value ? toolChoices.filter(c=>c.key==='message_search') : toolChoices);
const missingTools = computed(() => visibleTools.value.filter(choice => !grantedTools.value.has(choice.key)).map(choice => choice.key));
const allDocuments = computed(() => missingDocuments.value.every(key => toolCapabilities.value.includes(key)));
function toggleDocuments() {
  if (blocked.value || searchPermissionOnly.value || !missingDocuments.value.length) return;
  const rest = toolCapabilities.value.filter(key => !documentChoices.includes(key));
  toolCapabilities.value = allDocuments.value ? rest : [...missingDocuments.value, ...rest];
}
const tokenType = computed(() => {
  switch (connection.value?.refresh?.tokenType?.toLowerCase()) {
    case 'dpop': return 'DPoP';
    case 'bearer': return 'Bearer';
    default: return '未确认';
  }
});
const bearer = computed(() => tokenType.value === 'Bearer');
const connectionContext = computed(() => JSON.stringify([connection.value?.attemptId, connection.value?.sessionId,
  connection.value?.profile, connection.value?.independentStorageAccepted]));
watch([() => client.connectionOpen, connectionContext], ([open]) => {
  if (open) client.error = null;
}, { flush: 'sync' });
const preparationDone = computed(() => client.ownedFeishuProfile && connection.value?.assetState === 'verified');
const identityDone = computed(() => preparationDone.value && connection.value?.identityState === 'verified');
const needsReactions = computed(() => client.missingFeishuPermissions?.reactions);
const restoring = computed(() => connection.value?.identityState === 'restoring');
// Only an interrupted grant enters polling while rechecking the original login.
// A normal startup restore keeps its prior OAuth state and can still be cancelled.
const checkingOriginal = computed(() => restoring.value && connection.value?.oauthState === 'polling');
const dpopFailure = computed(() => {
  const c = connection.value;
  if (!preparationDone.value || c?.configState !== 'ready' || c.oauthState !== 'needs_authorization'
      || c.identityState !== 'unverified') return;
  return c.dpopFailure;
});
const replacing = computed(() => connection.value?.replacingApp === true);
const bearerRecovery = computed(() => dpopFailure.value === 'issuance' && !replacing.value
  ? connection.value?.bearerRecovery : undefined);
// The worker selects the login policy. Only a pinned connection needs app recovery.
const compatibleRetry = computed(() => !!bearerRecovery.value && !connection.value?.dpopPinned);
const canRestoreOriginal = computed(() => !!bearerRecovery.value && !!connection.value?.dpopPinned
  && !!connection.value.accountAlias && connection.value.canRestoreOriginal === true);
const canReplace = computed(() => !canRestoreOriginal.value && connection.value?.dpopPinned
  && ['single', 'same', 'failed'].includes(bearerRecovery.value ?? ''));
const blocked = computed(() => preparing.value || client.busy || !client.nativeAvailable
  || !client.externalProfileReady || connection.value?.assetState !== 'verified');
const dpopRecheck = computed(()=>connection.value?.canRecheckDpop===true && connection.value.configState==='ready'
  && connection.value.oauthState==='needs_authorization' && connection.value.identityState==='unverified' && !!connection.value.accountAlias);
// A saved CLI configuration alone cannot restore a user login. In particular,
// an unsuccessful restore must lead to authorization, never another identical check.
const canRestoreLogin = computed(() => {
  const c = connection.value;
  if (c?.configState !== 'ready') return false;
  if (dpopRecheck.value) return true;
  if (['complete', 'partial'].includes(c.oauthState)) return true;
  return ['network_error', 'disconnected', 'cancelled', 'security_confirmation_required'].includes(c.oauthState)
    && !!(c.accountAlias || c.refresh?.status === 'reported' || c.refresh?.status === 'local_metadata');
});
const activeFlow = computed(() => client.ownedFeishuProfile && (['waiting_browser', 'polling'].includes(connection.value?.oauthState ?? '') || connection.value?.configState === 'preparing'));
const canAuthorizeTools = computed(() => client.connectionOpen && panel.value === 'tools' && identityDone.value
  && !blocked.value && !replacing.value && connection.value?.configState === 'ready'
  && ['complete', 'partial'].includes(connection.value.oauthState) && toolsConsent.value
  && toolCapabilities.value.length > 0 && toolCapabilities.value.every(key => missingTools.value.includes(key)));
const cancellableFlow = computed(() => !checkingOriginal.value && canCancelFeishuConnection(client.snapshot)
  && (['waiting_browser', 'polling'].includes(connection.value?.oauthState ?? '') || connection.value?.configState === 'preparing'));
const archivablePreparation = computed(() => {
  const current = connection.value;
  return !replacing.value && current?.profile === 'vesivo-owned-v1' && current.independentStorageAccepted === true
    && typeof current.attemptId === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(current.attemptId)
    && current.configState === 'recovery_required' && current.identityState === 'unverified'
    && ['cancelled', 'expired', 'network_error', 'needs_authorization', 'organization_blocked', 'capability_limited', 'security_confirmation_required', 'declined_by_owner'].includes(current.oauthState);
});
watch(() => JSON.stringify([connection.value?.attemptId, connection.value?.sessionId, connection.value?.profile,
  connection.value?.independentStorageAccepted, connection.value?.configState, connection.value?.oauthState,
  connection.value?.identityState, connection.value?.assetState, client.externalProfileReady, client.nativeAvailable,
  client.connectionOpen]), () => { archiveConsent.value = false; }, { flush: 'sync' });
watch([connectionContext, identityDone, replacing, () => connection.value?.accountAlias, () => connection.value?.configState,
  () => connection.value?.oauthState, () => client.connectionOpen, () => client.nativeAvailable], () => {
  toolsConsent.value = false;
  toolCapabilities.value = [];
}, { flush: 'sync' });
watch(() => connection.value?.grantedCapabilities?.join(','), () => {
  toolsConsent.value = false;
  toolCapabilities.value = toolCapabilities.value.filter(key => missingTools.value.includes(key));
}, { flush: 'sync' });
watch([() => toolCapabilities.value.join(','), needsReactions], () => { toolsConsent.value = false; }, { flush: 'sync' });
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
const pending = computed(()=>connection.value?.identityState==='awaiting_confirmation');
const mismatch = computed(()=>connection.value?.identityState==='mismatch');
const recovery = computed(()=>['remote_created_local_pending','recovery_required'].includes(connection.value?.configState??''));
const stage = computed(()=>restoring.value||activeFlow.value?'wait':pending.value?'confirm':canRestoreLogin.value||recovery.value||mismatch.value?'restore':'start');
const alias = computed(()=>connection.value?.accountAlias?.replace(/^account-/,'').slice(-6).toUpperCase());
const heading = computed(()=>checkingOriginal.value?'正在核对原飞书账号':restoring.value?'正在登录飞书':stage.value==='wait'?'等待飞书授权':stage.value==='confirm'?connection.value?.displayName||'确认飞书账号':
 compatibleRetry.value||canRestoreOriginal.value?'飞书授权未完成':
 bearerRecovery.value==='same'?'选中了原飞书应用':bearerRecovery.value==='failed'?'未能切换飞书应用':
 replacing.value?'继续切换飞书应用':
 dpopFailure.value==='issuance'?'飞书授权未完成':dpopFailure.value==='readback'?'未能验证本机登录':dpopFailure.value?'飞书登录需要更新':
 mismatch.value?'核对飞书账号':recovery.value?'恢复连接准备':stage.value==='restore'?'重新连接飞书':'连接飞书');
const note = computed(()=>{
 if(connection.value?.profile==='reconnect-required')return '旧共享接入不会自动恢复，请重新连接。';
 if(!client.externalProfileReady)return client.isWindows
   ? '飞书专用服务未就绪。请重启青雀，若仍无法连接，请使用安装程序修复。'
   : '独立环境未就绪，暂时无法连接。';
 if(connection.value?.assetState!=='verified')return '连接组件校验失败，请重新安装。';
 if(checkingOriginal.value)return '正在尝试恢复原连接。关闭此窗口后，核对会在后台继续。';
 if(restoring.value)return '正在核对已保存的飞书账号。';
 if(activeFlow.value)return '请在飞书窗口中完成授权，随后会自动返回。';
 if(pending.value&&replacing.value)return '飞书账号 · ID '+(alias.value||'待确认')+'\n切换后，收信、发送和代理权限需重新设置。';
 if(pending.value)return (connection.value?.reason?'检测到不同账号，请核对':'飞书账号')+' · ID '+(alias.value||'待确认');
 if(compatibleRetry.value)return '请重新授权以连接飞书。';
 if(canRestoreOriginal.value)return '上次授权返回的凭据未绑定这台设备。\n可先核对原账号，尝试恢复原连接。';
 if(bearerRecovery.value==='single')return '请使用原应用重新授权，无需新建应用。';
 if(bearerRecovery.value==='same')return '你选中了原应用，可以直接重新授权。';
 if(bearerRecovery.value==='multiple')return '两个应用都未完成授权。\n可以用原应用重新授权，无需再创建应用。';
 if(bearerRecovery.value==='failed')return '新应用登录未完成，已返回原应用。\n可以用原应用重新授权。';
 if(replacing.value)return recovery.value?'请恢复本次选择，或返回原应用。':'请继续完成飞书授权，核对账号后再切换。';
 if(mismatch.value)return '账号已更换，不迁移旧会话、读取进度和授权。';
 if(recovery.value)return '本次连接尚未完成，请恢复原配置。';
 if(dpopFailure.value==='issuance'&&connection.value?.diagnosticId)return '未能取得绑定本机的登录凭据。\n本次连接已停止，配置已保留，无需反复授权。';
 if(dpopFailure.value||dpopRecheck.value)return connection.value?.reason || '飞书的 DPoP 请求保护检查未通过。';
 if(canRestoreLogin.value&&connection.value?.oauthState==='security_confirmation_required')return '请先在飞书完成安全确认，再重新连接。';
 if(canRestoreLogin.value&&connection.value?.oauthState==='network_error')return '网络暂时不可用，请检查网络后重试。';
 if(canRestoreLogin.value)return '已找到本机保存的登录配置。';
 if(connection.value?.oauthState==='expired')return '授权已过期';
 return '使用本人的飞书账号登录，连接后再开启收信。';
});
const primary = computed(()=>dpopFailure.value?'重新授权飞书':mismatch.value?'重新核对':recovery.value?'恢复本次连接':dpopRecheck.value?'重新核对连接':canRestoreLogin.value?'重新连接':'前往飞书授权');
const startMode = computed(() => canRestoreOriginal.value ? 'restore' : dpopFailure.value ? 'reauthorize' : stage.value==='restore' ? 'restore' : 'create');
const readLabel=computed(()=>!client.globalRead?'未开启':!client.globalRead.automatic?'按需读取':client.globalRead.expiresAtMs?'限时收信':'持续收信');
watch([() => client.connectionOpen, connectionContext], ([open]) => {
  panel.value = open && client.showDocumentPermissions && identityDone.value ? 'tools' : 'main';
  searchPermissionOnly.value=false;
  if (client.showDocumentPermissions) client.showDocumentPermissions = false;
});
function showSearchPermission() {
  if (client.busy || !identityDone.value || panel.value!=='read') return;
  panel.value='tools';
  searchPermissionOnly.value=true;
  toolsConsent.value=false;
  toolCapabilities.value=grantedTools.value.has('message_search') ? [] : ['message_search'];
}
function back(){
  panel.value=searchPermissionOnly.value ? 'read' : 'main';
  revokeRead.value=toolsConsent.value=searchPermissionOnly.value=false;
  toolCapabilities.value=[];
}
function read(){client.connectionOpen=false;client.conversationPanel={kind:'inbox'};}
function cancelLogin() {
  if (!client.connectionOpen || checkingOriginal.value || !(restoring.value || cancellableFlow.value || replacing.value)) return;
  return client.call('connection.cancel', {});
}
async function close(open: boolean) {
  if (!open && (cancellableFlow.value || replacing.value)) {
    const result = await cancelLogin();
    if (!result && replacing.value) return;
  }
  client.connectionOpen = open;
}
async function start(mode:MethodMap['connection.start']['mode']){
  if(blocked.value||!client.connectionOpen)return;
  if(mode==='restore'&&startMode.value!=='restore')return;
  if(mode==='reauthorize'&&!dpopFailure.value)return;
  if(mode==='replaceApp'&&!canReplace.value)return;
  preparing.value=true;
  try{
    if(!preparationDone.value){
      const done=await client.call('connection.prepare',{acceptIndependentStorage:true});
      if(!done||!client.connectionOpen||!preparationDone.value||activeFlow.value)return;
      // Do not create a second app if preparation discovered a saved login.
      if(canRestoreLogin.value||recovery.value)return;
    }
    const result=await client.call('connection.start', {mode});
    if(mode==='restore'&&result&&client.feishuReady&&!needsReactions.value&&!connection.value?.extensionNotice&&client.connectionOpen){
      client.connectionOpen=false;client.notify('飞书已连接。');
    }
  }finally{preparing.value=false;}
}
async function authorizeReactions() {
  if (!client.connectionOpen || blocked.value || !needsReactions.value) return;
  await client.call('connection.authorizeTools', { capabilities: ['reactions'], confirm: true });
}
const searchHint = '请在飞书确认「搜索消息」权限。';
const toolsHint = '请在飞书确认所选权限。授权后仍需设置会话策略。';
watch([activeFlow, restoring], ([active, checking]) => {
  if ((!active || checking) && (client.notice === searchHint || client.notice === toolsHint)) client.notice = null;
});
async function authorizeTools() {
  if (!canAuthorizeTools.value) return;
  const search=toolCapabilities.value.length===1 && toolCapabilities.value[0]==='message_search';
  toolsConsent.value = false;
  const result = await client.call('connection.authorizeTools', { capabilities: [...toolCapabilities.value], confirm: true });
  if (result && activeFlow.value && !restoring.value && client.connectionOpen) client.notify(search ? searchHint : toolsHint);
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
  if (result && client.connectionOpen && client.feishuReady && !needsReactions.value && !connection.value?.extensionNotice && connection.value?.sessionId === session) {
    client.connectionOpen=false;client.notify('飞书已连接。');void router.push('/overview');
  }
}
function manageChats() { client.connectionOpen = false; void router.push('/conversations'); }
function formatCredentialTime(value: string | null | undefined) {
  const time = value ? Date.parse(value) : NaN;
  return Number.isFinite(time) ? new Date(time).toLocaleString('zh-CN', { hour12: false }) : '未确认';
}
</script>


<template>
  <Modal :open="client.connectionOpen" surface :title="identityDone?'飞书账号':pending?'确认飞书账号':heading" @update:open="close">
    <div v-if="!identityDone || activeFlow" class="connect" :class="[stage, { 'app-selection': replacing || bearerRecovery }]">
      <ConnectionArt :state="stage" :data-tauri-drag-region="client.macDragRegion"/>
      <button type="button" class="cross" aria-label="关闭" @click="close(false)"><Icon name="x"/></button>
      <div class="cbody">
        <h2 :data-tauri-drag-region="client.macDragRegion">{{heading}}</h2><p :role="dpopFailure?'alert':undefined">{{note}}</p>
        <p v-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
        <p v-else-if="connection?.reason && !activeFlow && !pending && !canRestoreLogin && !dpopFailure && connection.oauthState!=='expired'" class="vs-inline-notice" role="status">{{connection.reason}}</p>
        <p v-else-if="!activeFlow&&!pending&&!canRestoreLogin&&connection&&['organization_blocked','network_error','security_confirmation_required','capability_limited'].includes(connection.oauthState)" role="status">{{oauthLabels[connection.oauthState]}}</p>
        <template v-if="restoring">
          <button v-if="!checkingOriginal" class="text stop" :disabled="client.isPending('connection.cancel')" @click="cancelLogin">取消登录</button>
        </template>
        <template v-else-if="activeFlow">
          <button class="btn primary broad" :disabled="client.busy||!connection?.canOpenBrowser" @click="client.openFeishuWindow()">重新打开授权窗口 <Icon name="external"/></button>
          <button v-if="cancellableFlow" class="text stop" :disabled="client.isPending('connection.cancel')" @click="cancelLogin">{{replacing?'返回原应用':'取消连接'}}</button>
        </template>
        <template v-else-if="pending">
          <small v-if="bearer&&replacing" class="private">新应用使用普通凭据（Bearer），未绑定设备</small>
          <button class="btn primary broad" :disabled="client.busy||!preparationDone" @click="confirmAccount">{{replacing?'确认并切换':'确认并连接'}}</button>
          <button v-if="replacing" class="text stop" :disabled="client.busy" @click="cancelLogin">返回原应用</button>
          <button v-else class="text stop" :disabled="client.busy||!preparationDone" @click="start('create')">切换账号</button>
        </template>
        <template v-else>
          <div v-if="canRestoreLogin&&alias&&!mismatch&&!recovery" class="identity">
            <ConversationAvatar seed="owner" :size="42"/>
            <span><b>{{connection?.displayName||'飞书账号'}}</b><small>飞书 · ID {{alias}}</small></span>
            <button class="text" :disabled="client.busy" @click="start('create')">{{dpopRecheck?'重新授权':'切换账号'}}</button>
          </div>
          <template v-if="compatibleRetry">
            <button class="btn primary broad" :disabled="blocked" @click="start('reauthorize')">前往飞书授权 <Icon name="external"/></button>
            <div class="connection-links">
              <button class="text" @click="close(false)">稍后再说</button>
            </div>
          </template>
          <template v-else-if="bearerRecovery">
            <button v-if="canRestoreOriginal" class="btn primary broad" :disabled="blocked" @click="start('restore')">恢复原连接</button>
            <button v-else class="btn primary broad" :disabled="blocked" @click="start('reauthorize')">使用原应用重试 <Icon name="external"/></button>
            <div class="connection-links">
              <button v-if="canRestoreOriginal" class="text" :disabled="blocked" @click="start('reauthorize')">使用原应用重试</button>
              <button v-else-if="canReplace" class="text" :disabled="blocked" @click="start('replaceApp')">重新选择飞书应用</button>
              <button class="text" @click="close(false)">稍后处理</button>
            </div>
          </template>
          <template v-else-if="dpopFailure==='issuance'">
            <button class="btn primary broad" @click="close(false)">知道了</button>
            <div class="connection-links">
              <button class="text" :disabled="blocked" @click="start(startMode)">重新申请授权 <Icon name="external"/></button>
            </div>
          </template>
          <button v-else class="btn primary broad" :disabled="blocked"
            @click="start(startMode)">{{primary}}<Icon v-if="stage==='start'" name="external"/></button>
          <button v-if="replacing" class="text stop" :disabled="client.busy" @click="cancelLogin">返回原应用</button>
          <button v-else-if="connection?.configState==='ready'&&(mismatch||(canRestoreLogin&&!alias))" class="text stop" :disabled="blocked" @click="start('create')">重新授权</button>
          <button v-if="cancellableFlow" class="text stop" @click="cancelLogin">取消连接</button>
          <small v-if="stage==='start'&&!dpopFailure&&!replacing" class="private"><Icon name="lock"/>继续即同意在本机独立保存飞书登录凭据</small>
          <details v-if="archivablePreparation" class="vs-storage-details">
            <summary>归档这次未完成的本地准备</summary>
            <p>远端结果尚未确认。归档保留恢复材料、模型配置，不撤销飞书授权。已有应用凭据时，请恢复原连接，系统可能拒绝归档。</p>
            <p>归档后不会自动重连或授权。</p>
            <label class="vs-consent"><input v-model="archiveConsent" type="checkbox" :disabled="!client.nativeAvailable || client.busy"><span>我同意仅归档本机这次未完成的准备。</span></label>
            <button class="btn" type="button" :disabled="!archiveConsent||!client.nativeAvailable||client.busy" @click="archivePreparation">归档本次本地准备</button>
          </details>
        </template>
      </div>
    </div>
    <div v-else class="account">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion">
        <button v-if="panel!=='main'" class="back" aria-label="返回" @click="back"><Icon name="back"/></button>
        <h2>{{({main:'飞书账号',read:'收信授权',tools:'扩展权限',expiry:'授权详情'})[panel]}}</h2>
        <button class="cross" aria-label="关闭" @click="close(false)"><Icon name="x"/></button>
      </header>
      <p v-if="client.error" class="vs-inline-notice" role="alert">{{client.error}}</p>
      <p v-if="connection?.extensionNotice" class="vs-inline-notice" role="status">{{connection.extensionNotice}}</p>
      <template v-if="panel==='main'">
        <div class="person">
          <ConversationAvatar seed="owner" :size="50"/>
          <div><b>{{connection?.displayName||'飞书账号'}}</b><small><i class="status" :class="{on:client.feishuReady}"/>{{client.feishuReady?'已连接':'权限受限'}}</small></div>
          <span v-if="alias" class="idnum" :title="connection?.accountAlias || undefined">ID {{alias}}</span>
        </div>
        <p v-if="needsReactions" class="vs-inline-notice" role="status">补充授权后，青雀就能识别你在消息下的表情回应。</p>
        <details v-if="client.missingFeishuPermissions?.other.length" class="vs-storage-details">
          <summary>部分权限未获批</summary><ul><li v-for="scope in client.missingFeishuPermissions.other" :key="scope">{{scope}}</li></ul>
        </details>
        <div class="account-rows">
          <button class="line" :disabled="!client.feishuReady" @click="panel='read'"><Icon name="inbox"/>收信授权<em>{{readLabel}}</em><Icon name="right"/></button>
          <button class="line" @click="panel='tools'"><Icon name="shieldcheck"/>扩展权限<em>文档、日历等</em><Icon name="right"/></button>
          <button class="line" @click="panel='expiry'"><Icon name="clock"/>授权详情<em>{{tokenType}}</em><Icon name="right"/></button>
        </div>
        <template v-if="disconnecting">
          <p class="pad">断开后停止运行并撤销本机授权，保留数据和登录配置。</p>
          <div class="actions"><button class="btn" @click="disconnecting=false">取消</button><button class="btn danger" :disabled="client.busy" @click="disconnect">确认断开</button></div>
        </template>
        <div v-else class="actions">
          <button class="text danger" :disabled="client.busy" @click="disconnecting=true">断开连接</button>
          <div class="push"/>
          <button v-if="client.feishuReady" class="btn" :class="{primary:!needsReactions}" @click="manageChats">查看会话</button>
          <button v-else class="btn primary" :disabled="client.busy" @click="start('create')">补充读取权限</button>
          <button v-if="needsReactions" class="btn primary" :disabled="blocked" @click="authorizeReactions">前往飞书授权 <Icon name="external"/></button>
        </div>
      </template>
      <template v-else-if="panel==='read'">
        <div class="pad">
          <div class="line"><Icon name="inbox"/>自动收集<em>{{client.collectionState}}</em></div>
          <div class="line"><Icon name="messages"/>收信范围<em>{{client.globalRead?.automatic?'未排除的私聊、普通群和话题群':'按会话授权'}}</em></div>
          <div class="line"><Icon name="clock"/>有效期<em>{{readLabel}}</em></div>
          <MentionInboxSettings v-if="!revokeRead" @authorize="showSearchPermission"/>
          <p v-if="revokeRead">撤销后停止全局收信和起草，保留已收取的消息。</p>
        </div>
        <div class="actions">
          <button v-if="!client.globalRead" class="btn primary" @click="read">开启收信</button>
          <template v-else>
            <button v-if="!revokeRead&&client.globalRead.automatic&&client.globalRead.expiresAtMs" class="btn" :disabled="client.busy" @click="updateGrant(true)">改为持续收信</button>
            <button v-if="revokeRead" class="btn" @click="revokeRead=false">取消</button>
            <button class="btn danger" :disabled="client.busy" @click="revokeRead?updateGrant(false):revokeRead=true">{{revokeRead?'确认撤销':'撤销收信'}}</button>
          </template>
        </div>
      </template>
      <template v-else-if="panel==='tools'">
        <div class="pad rights">
          <div v-if="searchPermissionOnly" class="permission-group"><strong>@我专项收信</strong></div>
          <div v-else class="permission-group"><strong>云文档</strong>
            <button v-if="missingDocuments.length" class="text" type="button" :disabled="blocked" @click="toggleDocuments">{{ allDocuments ? '取消全选' : '全选文档权限' }}</button>
          </div>
          <div class="permission-list">
          <label v-for="choice in visibleTools" :key="choice.key" class="vs-consent" :class="{ 'other-permissions': !searchPermissionOnly && choice.key === 'message_search' }">
            <input v-if="grantedTools.has(choice.key)" type="checkbox" :value="choice.key" checked disabled/>
            <input v-else v-model="toolCapabilities" type="checkbox" :value="choice.key" :disabled="blocked"/>
            <span>{{choice.label}}<small v-if="toolCapabilities.includes(choice.key)">{{choice.effect}}</small></span>
            <small v-if="grantedTools.has(choice.key)" class="permission-granted">已授权</small>
          </label>
          </div>
          <p v-if="missingTools.length">{{needsReactions ? '会同时申请读取表情回应，不会开启自主代理。' : '飞书可能会一并显示已有权限，授权不会开启自主代理。'}}</p>
          <label v-if="toolCapabilities.length" class="vs-consent"><input v-model="toolsConsent" type="checkbox" :disabled="blocked"/>我同意为当前账号申请所选权限</label>
        </div>
        <div class="actions"><button class="btn" @click="back">返回</button><button v-if="missingTools.length" class="btn primary" :disabled="!canAuthorizeTools" @click="authorizeTools">前往飞书授权<Icon name="external"/></button></div>
      </template>
      <template v-else-if="connection">
        <div class="pad">
          <div class="line">当前授权到期<em>{{formatCredentialTime(connection.refresh.accessExpiresAt)}}</em></div>
          <div class="line">续期凭据到期<em>{{formatCredentialTime(connection.refresh.expiresAt)}}</em></div>
          <div class="line">令牌类型<em>{{tokenType}}</em></div>
        </div>
        <div class="actions"><button class="btn" @click="back">返回</button><button class="btn primary" :disabled="client.busy" @click="start('create')">重新授权</button></div>
      </template>
    </div>
  </Modal>
</template>
