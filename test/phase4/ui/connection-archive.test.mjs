import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import { canCancelFeishuConnection } from '../../../client/external-state.ts';

const attemptId = '11111111-1111-4111-8111-111111111111';
const anotherId = '22222222-2222-4222-8222-222222222222';
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
const archiveTitle = '归档这次未完成的本地准备';
const archiveButton = html => html.match(/<button([^>]*)>归档本次本地准备<\/button>/)?.[1];

// Actual SFC script/template, in-memory store and Node SSR only. The synthetic
// port accepts public snapshots; no native API, SDK, credential or browser loads.
function fixture(t, options = {}) {
  const scope = Vue.effectScope(), calls = [];
  const connection = { profile: 'vesivo-owned-v1', independentStorageAccepted: true, configState: 'recovery_required', identityState: 'unverified', oauthState: 'cancelled', attemptId, sessionId: '33333333-3333-4333-8333-333333333333', assetState: 'verified', scopeMissing: [], refresh: {}, ...options.connection };
  const client = Vue.reactive({ replies:{delivery:'review'}, snapshot: { schemaVersion: 2, revision: 7, connection, model: { protocol: 'openai-responses', ready: true }, localModels: { api: 'synthetic-api-configuration', codex: 'synthetic-codex-configuration' }, localHistory: { used: 7080, frozen: 11200 } }, externalProfileReady: options.externalReady !== false, nativeAvailable: true, connectionOpen: true, busy: false, selectedChats: [], connectionLabel: '尚未连接',
    get ownedFeishuProfile() { return this.externalProfileReady && this.snapshot.connection.profile === 'vesivo-owned-v1' && this.snapshot.connection.independentStorageAccepted; },
    isPending: () => false,
    call: async (method, params) => {
      calls.push({ method, params }); client.busy = true;
      try {
        const reply = options.reply ? await options.reply(client.snapshot) : client.snapshot;
        if (reply?.schemaVersion === 2 && reply.revision >= client.snapshot.revision) client.snapshot = reply;
        return reply;
      } finally { client.busy = false; }
    },
  });
  const Modal = { setup: (_props, { slots }) => () => Vue.h('div', slots.default?.()) }, Icon = { setup: () => () => Vue.h('span') };
  const component = componentScript(descriptor, { vue: Vue, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const html = () => renderToString(Vue.createSSRApp({ components: { Modal, Icon, ConnectionArt:Icon, ConversationAvatar:Icon }, setup: () => ({ ...ui }), render }));
  t.after(() => scope.stop());
  return { client, ui, calls, html };
}

test('Feishu account keeps only its three authorization pages and hides device key metadata', async t => {
  const f = fixture(t, { connection: { identityState: 'verified', configState: 'ready', oauthState: 'complete', dpopPinned: true,
    refresh: { dpopKeyStatus: 'available', tokenType: 'DPoP', dpopKeyProvider: 'software-file', dpopKeySecurityLevel: 'L3' } } });
  const account = await f.html();
  assert.match(account, /收信授权.*扩展权限.*授权详情<em>DPoP<\/em>/s);
  assert.doesNotMatch(account, /可续期|发送方式|逐条确认|自动发送/);
  f.ui.panel.value = 'expiry';
  const html = await f.html();
  assert.match(html, /授权详情.*当前授权到期.*续期凭据到期.*令牌类型.*DPoP/s);
  assert.doesNotMatch(html, /登录保护|已绑定设备|设备密钥|available|本机存储|software-file|L3/);
  f.ui.back();
  assert.equal(await f.html(), account);
  assert.deepEqual(f.calls, []);
});

test('account details report Bearer without a policy selector and reauthorize with the default policy', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete',
    dpopMode:'preferred', refresh:{issued:false,tokenType:'Bearer',status:'local_metadata'} } });
  const account = await f.html();
  assert.match(account,/授权详情<em>Bearer<\/em>/);
  assert.doesNotMatch(account,/可续期|设备绑定/);
  f.ui.panel.value='tools';
  assert.match(await f.html(),/读取文档内容.*以本人身份发送与回复.*创建日程.*邀请参会人/s);
  f.ui.panel.value='expiry';
  const details=await f.html();
  assert.match(details,/令牌类型.*Bearer.*重新授权/s);
  assert.doesNotMatch(details,/登录保护|未绑定设备|仅接受设备绑定|<input|<details/);
  assert.deepEqual(f.calls,[]);
  await f.ui.start('create');
  assert.deepEqual(f.calls,[{method:'connection.start',params:{mode:'create'}}]);
});

test('a refresh receipt alone does not establish a token type or promise renewal', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete',
    refresh:{issued:true,status:'reported'} } });
  const account = await f.html();
  assert.match(account,/授权详情<em>未确认<\/em>/);
  assert.doesNotMatch(account,/可续期|DPoP|Bearer/);
  f.ui.panel.value='expiry';
  const details=await f.html();
  assert.match(details,/令牌类型<em>未确认<\/em>/);
  assert.doesNotMatch(details,/登录保护|绑定设备/);
  assert.deepEqual(f.calls,[]);
});

test('archive entry is limited to accepted owned incomplete stopped attempts and never restores a saved or active connection', async t => {
  for (const oauthState of ['cancelled', 'expired', 'declined_by_owner', 'needs_authorization', 'network_error', 'organization_blocked', 'capability_limited', 'security_confirmation_required']) {
    const f = fixture(t, { connection: { oauthState } });
    assert.equal(f.ui.archivablePreparation.value, true, oauthState);
    assert.ok((await f.html()).includes(archiveTitle)); assert.deepEqual(f.calls, []);
  }
  for (const patch of [
    { profile: 'reconnect-required', sharedStorageAccepted: true }, { independentStorageAccepted: false },
    { attemptId: null }, { attemptId: '' }, { attemptId: 'not-an-attempt-uuid' }, { configState: 'missing' }, { configState: 'ready' },
    { configState: 'remote_created_local_pending' }, { configState: 'preparing' },
    { identityState: 'verified' }, { identityState: 'awaiting_confirmation' }, { identityState: 'mismatch' },
    { oauthState: 'waiting_browser' }, { oauthState: 'polling' }, { oauthState: 'complete' },
    { oauthState: 'partial' }, { oauthState: 'disconnected' }, { oauthState: 'unknown-future-state' },
  ]) {
    const f = fixture(t, { connection: patch });
    assert.equal(f.ui.archivablePreparation.value, false, JSON.stringify(patch));
    assert.ok(!(await f.html()).includes(archiveTitle)); f.ui.archiveConsent.value = true;
    await f.ui.archivePreparation(); assert.deepEqual(f.calls, [], JSON.stringify(patch));
  }
  const local = fixture(t, { externalReady: false, connection: { assetState: 'blocked' } });
  assert.ok((await local.html()).includes(archiveTitle), 'local retirement does not require starting the SDK or restoring protection');
  assert.deepEqual(local.calls, []);
});

test('archive needs a checkbox and a separate explicit action, sends only the current attempt and never starts new authorization', async t => {
  const f = fixture(t, { reply: snapshot => ({ ...snapshot, revision: snapshot.revision + 1, connection: { ...snapshot.connection, configState: 'missing', oauthState: 'disconnected', attemptId: null, sessionId: null } }) });
  const before = JSON.stringify({ model: f.client.snapshot.model, localModels: f.client.snapshot.localModels, history: f.client.snapshot.localHistory });
  const initial = await f.html();
  assert.match(archiveButton(initial), /\bdisabled\b/);
  assert.match(initial, /远端结果尚未确认/); assert.match(initial, /保留恢复材料/);
  assert.match(initial, /归档保留恢复材料、模型配置，不撤销飞书授权/); assert.match(initial, /已有应用凭据时，请恢复原连接/);
  assert.match(initial, /系统可能拒绝归档/); assert.match(initial, /归档后不会自动重连或授权/);
  await f.ui.archivePreparation(); assert.deepEqual(f.calls, []);
  f.ui.archiveConsent.value = true; await Vue.nextTick();
  assert.deepEqual(f.calls, [], 'checking alone has no effect');
  assert.doesNotMatch(archiveButton(await f.html()), /\bdisabled\b/);
  await f.ui.archivePreparation(); await Vue.nextTick();
  assert.deepEqual(f.calls, [{ method: 'connection.archivePreparation', params: { attemptId, confirm: true } }]);
  assert.equal(f.ui.archiveConsent.value, false); assert.equal(f.ui.archivablePreparation.value, false);
  const after = await f.html(); assert.ok(!after.includes(archiveTitle)); assert.match(after, /前往飞书授权/);
  assert.equal(JSON.stringify({ model: f.client.snapshot.model, localModels: f.client.snapshot.localModels, history: f.client.snapshot.localHistory }), before);
  assert.equal(f.calls.length, 1, 'rendering the new first-connect button does not click Start');
});

test('confirmation is synchronously invalidated by attempt session profile storage and connection state changes', async t => {
  const changes = [
    f => { f.client.snapshot.connection.attemptId = anotherId; },
    f => { f.client.snapshot.connection.sessionId = anotherId; },
    f => { f.client.snapshot.connection.profile = 'reconnect-required'; },
    f => { f.client.snapshot.connection.independentStorageAccepted = false; },
    f => { f.client.snapshot.connection.configState = 'ready'; },
    f => { f.client.snapshot.connection.oauthState = 'expired'; },
    f => { f.client.snapshot.connection.identityState = 'verified'; },
    f => { f.client.snapshot.connection.assetState = 'blocked'; },
    f => { f.client.externalProfileReady = false; }, f => { f.client.nativeAvailable = false; },
    f => { f.client.connectionOpen = false; },
  ];
  for (const change of changes) {
    const f = fixture(t); f.ui.archiveConsent.value = true; change(f);
    assert.equal(f.ui.archiveConsent.value, false, 'old consent expires before the next Vue tick');
    await f.ui.archivePreparation(); assert.deepEqual(f.calls, []);
  }
  const unchanged = fixture(t); unchanged.ui.archiveConsent.value = true;
  unchanged.client.snapshot = { ...unchanged.client.snapshot, revision: 8 }; await Vue.nextTick();
  assert.equal(unchanged.ui.archiveConsent.value, true, 'an unrelated revision does not repeatedly erase the same confirmation');
  assert.deepEqual(unchanged.calls, []);
});

test('busy native-unavailable and backend refusal paths never imply archival success or issue another request', async t => {
  const unavailable = fixture(t); unavailable.client.nativeAvailable = false; unavailable.ui.archiveConsent.value = true;
  assert.match(archiveButton(await unavailable.html()), /\bdisabled\b/);
  await unavailable.ui.archivePreparation(); assert.deepEqual(unavailable.calls, []);
  const busy = fixture(t); busy.client.busy = true; busy.ui.archiveConsent.value = true;
  assert.match(archiveButton(await busy.html()), /\bdisabled\b/);
  await busy.ui.archivePreparation(); assert.deepEqual(busy.calls, []);
  let finish;
  const declined = fixture(t, { reply: () => new Promise(resolve => { finish = resolve; }) });
  const before = JSON.stringify(declined.client.snapshot);
  declined.ui.archiveConsent.value = true; const pending = declined.ui.archivePreparation();
  assert.equal(declined.ui.archiveConsent.value, false); assert.equal(declined.client.busy, true);
  await declined.ui.archivePreparation(); assert.equal(declined.calls.length, 1);
  finish(undefined); await pending;
  assert.equal(JSON.stringify(declined.client.snapshot), before); assert.equal(declined.ui.archivablePreparation.value, true);
  assert.match(archiveButton(await declined.html()), /\bdisabled\b/, 'backend refusal requires fresh confirmation');
  assert.deepEqual(declined.calls, [{ method: 'connection.archivePreparation', params: { attemptId, confirm: true } }]);
});

test('mention collection only preselects search and waits for explicit permission confirmation',async t=>{
  const f=fixture(t,{connection:{identityState:'verified',configState:'ready',oauthState:'complete'}});
  f.client.connectionOpen=false;
  await Vue.nextTick();
  f.client.notify=()=>{};
  f.client.showSearchPermission=true;
  f.client.connectionOpen=true;
  await Vue.nextTick();
  assert.equal(f.ui.panel.value,'tools');
  assert.deepEqual(f.ui.toolCapabilities.value,['message_search']);
  assert.equal(f.ui.toolsConsent.value,false);
  assert.match(await f.html(),/搜索消息.*搜索本机话题无需此权限/s);
  assert.doesNotMatch(await f.html(),/云文档|读取日历|发送与回复/);
  await f.ui.authorizeTools();assert.deepEqual(f.calls,[]);
  f.ui.toolsConsent.value=true;
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls,[{method:'connection.authorizeTools',params:{capabilities:['message_search'],confirm:true}}]);
});

test('cloud document permissions open with no authorization and never select replies or calendar', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete' } });
  f.client.connectionOpen = false;
  await Vue.nextTick();
  f.client.showDocumentPermissions = true;
  f.client.connectionOpen = true;
  await Vue.nextTick();
  assert.equal(f.ui.panel.value, 'tools');
  assert.deepEqual(f.ui.toolCapabilities.value, []);
  assert.match(await f.html(), /全选文档权限.*旧版文档.*多维表格.*云盘文件.*演示文稿/s);
  f.ui.toggleDocuments();
  assert.deepEqual([...f.ui.toolCapabilities.value].sort(), [
    'documents', 'document_media', 'legacy_docs', 'spreadsheets', 'bases', 'wiki_nodes',
    'cloud_files', 'presentations', 'presentation_images',
  ].sort());
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls, []);
  f.ui.toolCapabilities.value.push('calendar_read');
  f.ui.toggleDocuments();
  assert.deepEqual(f.ui.toolCapabilities.value, ['calendar_read']);
});

test('verified grants lock the reply checkbox and document selection submits only missing permissions', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete',
    sendAvailable:false, grantedCapabilities:['reply','documents','wiki_nodes'] } });
  f.ui.panel.value = 'tools';
  const html = await f.html();
  assert.match(html, /<input[^>]*value="reply"[^>]*checked[^>]*disabled[^>]*><span>以本人身份发送与回复.*?已授权<\/small><\/label>/);
  assert.doesNotMatch(html, /我同意为当前账号/);
  f.ui.toolCapabilities.value = ['reply'];
  f.ui.toolsConsent.value = true;
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls, [], 'a stale selection cannot request a verified grant');
  f.ui.toolCapabilities.value = ['calendar_read'];
  f.ui.toggleDocuments();
  const missing = ['document_media','legacy_docs','spreadsheets','bases','cloud_files','presentations','presentation_images'];
  assert.deepEqual(f.ui.toolCapabilities.value, [...missing, 'calendar_read']);
  assert.equal(f.ui.toolsConsent.value, false);
  assert.match(await f.html(), /取消全选/);
  f.ui.toggleDocuments();
  assert.deepEqual(f.ui.toolCapabilities.value, ['calendar_read']);
  f.ui.toggleDocuments();
  f.ui.toolsConsent.value = true;
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls, [{ method:'connection.authorizeTools', params:{ capabilities:[...missing, 'calendar_read'], confirm:true } }]);
  f.client.snapshot.connection.grantedCapabilities = ['reply','documents','wiki_nodes',...missing];
  assert.deepEqual(f.ui.toolCapabilities.value, ['calendar_read']);
  assert.doesNotMatch(await f.html(), /全选文档权限|取消全选/);
});

test('the search shortcut cannot request a granted scope or submit a hidden choice', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete',
    grantedCapabilities:['message_search'] } });
  f.client.connectionOpen = false;
  await Vue.nextTick();
  f.client.showSearchPermission = true;
  f.client.connectionOpen = true;
  await Vue.nextTick();
  assert.deepEqual(f.ui.toolCapabilities.value, []);
  const html = await f.html();
  assert.match(html, /搜索消息.*已授权/s);
  assert.doesNotMatch(html, /云文档|我同意为当前账号|前往飞书授权/);
  f.ui.toggleDocuments();
  assert.deepEqual(f.ui.toolCapabilities.value, []);
  f.ui.toolCapabilities.value = ['reply'];
  f.ui.toolsConsent.value = true;
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls, []);
});

test('a grant or login change expires pending consent before the next click, unrelated refreshes do not', async t => {
  const f = fixture(t, { connection: { identityState:'verified', configState:'ready', oauthState:'complete',
    accountAlias:'account-original', sendAvailable:true, grantedCapabilities:[] } });
  f.ui.panel.value = 'tools';
  const reply = (await f.html()).match(/<input[^>]*value="reply"[^>]*>/)?.[0];
  assert.ok(reply);
  assert.doesNotMatch(reply, /checked|disabled/, 'sendAvailable is not the verified reply grant');
  f.ui.toolCapabilities.value = ['reply','calendar_read'];
  f.ui.toolsConsent.value = true;
  f.client.snapshot = { ...f.client.snapshot, revision:8, connection:{ ...f.client.snapshot.connection, grantedCapabilities:[] } };
  assert.equal(f.ui.toolsConsent.value, true);
  f.client.snapshot.connection.grantedCapabilities = ['reply'];
  assert.deepEqual(f.ui.toolCapabilities.value, ['calendar_read']);
  assert.equal(f.ui.toolsConsent.value, false);
  await f.ui.authorizeTools();
  f.ui.toolsConsent.value = true;
  f.client.snapshot.connection.accountAlias = 'account-other';
  assert.equal(f.ui.toolsConsent.value, false);
  assert.deepEqual(f.ui.toolCapabilities.value, []);
  await f.ui.authorizeTools();
  assert.deepEqual(f.calls, []);
});
