import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { renderToString } from 'vue/server-renderer';
import { parse } from 'vue/compiler-sfc';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { componentScript } from './component-script-fixture.mjs';
import { canCancelFeishuConnection } from '../../../client/external-state.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
const attemptId = '11111111-1111-4111-8111-111111111111';
const anotherId = '22222222-2222-4222-8222-222222222222';
const storageMessage = '无法安全保存本机数据，请检查存储权限。';
const permissionMessage = '操作受限，请检查授权范围和期限。';
const unknownMessage = '结果暂时无法确认，请先核对现有状态。';
const privateMessage = '/Users/synthetic-owner/private/config.json token=synthetic-secret';
const localRefusals = [
  '本次准备已保存过内部配置，不能归档或重新创建。当前配置与旧恢复材料均保留待核对。',
  '当前独立配置已经存在，请恢复已有连接，不归档准备。',
  '本次准备已取得应用凭据，请恢复同一准备；不会归档或重新创建。',
];

// Actual store and SFC script/template; the only native port is an in-memory
// failed reply. No initialize(), native service, profile, SDK or network loads.
function fixture(t) {
  const previousWindow = globalThis.window, calls = [], scope = Vue.effectScope();
  globalThis.window = { crypto: globalThis.crypto };
  const port = { respond: async () => ({ kind: 'storage', message: privateMessage }) };
  let client;
  mockIPC(async (command, payload) => {
    assert.equal(command, 'vesivo_call');
    calls.push(payload.request);
    const error = await port.respond(payload.request);
    return { requestId: payload.request.requestId, revision: client.snapshot.revision, ok: false, error };
  });
  setActivePinia(createPinia()); client = useClientStore(); client.nativeAvailable = true;
  client.snapshot = { schemaVersion: 2, phase: 3, revision: 7,
    connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, configState: 'recovery_required', identityState: 'unverified', oauthState: 'cancelled', attemptId, sessionId: '33333333-3333-4333-8333-333333333333', assetState: 'verified', scopeMissing: [], refresh: {} },
    runtime: { paused: true, externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } },
    model: { protocol: 'openai-chat-completions', ready: true }, preferences: {}, data: {}, chats: [],
    agent: { enabled: false, tasks: [], memories: [], policies: [], approvals: [] }, localHistory: { used: 7080, frozen: 11200 },
  };
  client.connectionOpen = true;
  const Modal = { props: ['open'], emits: ['update:open'], setup: (props, { slots }) => () => props.open ? Vue.h('div', { role: 'dialog' }, slots.default?.()) : null };
  const Icon = { setup: () => () => Vue.h('span') };
  const component = componentScript(descriptor, { vue: Vue, './MentionInboxSettings.vue':{default:()=>null}, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const html = () => renderToString(Vue.createSSRApp({ components: { Modal, Icon, ConnectionArt:Icon, ConversationAvatar:Icon, MentionInboxSettings:Icon }, setup: () => ({ ...ui }), render }));
  t.after(() => { scope.stop(); client.dispose(); clearMocks(); if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; });
  return { client, ui, calls, port, html };
}

test('reaction access stays out of optional tools and a refused grant leaves other scope details intact', async t => {
  const f = fixture(t);
  f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection,
    configState:'ready', identityState:'verified', oauthState:'partial', readReady:true,
    scopeMissing:['im:message.reactions:read','calendar:calendar:read'], scopeGranted:['im:chat:read'],
  } };
  f.ui.panel.value = 'tools';
  const tools = await f.html();
  assert.match(tools, /会同时申请读取表情回应/);
  assert.doesNotMatch(tools, /value="reactions"|im:message\.reactions/);
  assert.deepEqual(f.ui.toolCapabilities.value, []);
  f.ui.back();
  f.port.respond = async () => ({ kind:'permission', message:privateMessage });
  await f.ui.authorizeReactions();
  const account = await f.html();
  assert.ok(account.includes(permissionMessage));
  assert.match(account, /calendar:calendar:read/);
  assert.match(account, /前往飞书授权/);
  assert.doesNotMatch(account, /im:message\.reactions|synthetic-secret/);
  assert.equal(f.client.feishuReady, true);
  assert.equal(f.calls.length, 1);
});

test('a mismatched receipt offers a fresh explicit login even with a saved account alias', async t => {
  const f = fixture(t);
  const connection = { ...f.client.snapshot.connection, accountAlias:'account-123456789012',
    configState:'ready', identityState:'mismatch', oauthState:'cancelled', refresh:{status:'reported'} };
  f.client.snapshot = { ...f.client.snapshot, connection };
  const html = await f.html();
  assert.match(html, /重新核对/);
  assert.match(html, />重新授权<\/button>/);
  assert.equal(f.ui.startMode.value, 'restore');
  assert.equal(f.calls.length, 0);
  await f.ui.start('create');
  assert.deepEqual(f.calls.map(({method, params}) => [method, params]), [['connection.start', {mode:'create'}]]);
  f.client.snapshot = { ...f.client.snapshot, connection:{ ...connection, configState:'recovery_required' } };
  assert.doesNotMatch(await f.html(), />重新授权<\/button>/);
});

test('recoverable DPoP errors explain the failing check and leave recheck to the owner', async t => {
  const f=fixture(t);
  const connection={...f.client.snapshot.connection,accountAlias:'account-123456789012',attemptId:null,configState:'ready',
    oauthState:'needs_authorization',canRecheckDpop:true,reason:'DPoP 签名时间未能与飞书同步。'};
  f.client.snapshot={...f.client.snapshot,connection};
  const html=await f.html();
  assert.match(html,/DPoP 签名时间/);
  assert.match(html,/重新核对连接/);
  assert.match(html,/重新授权/);
  assert.equal(f.ui.stage.value,'restore');
  assert.equal(f.calls.length,0);
  f.client.snapshot={...f.client.snapshot,connection:{...connection,canRecheckDpop:undefined,reason:'飞书登录与本机 DPoP 密钥不匹配。'}};
  assert.equal(f.ui.stage.value,'start');
  assert.doesNotMatch(await f.html(),/重新核对连接/);
  assert.equal(f.calls.length,0);
});

test('DPoP recovery distinguishes an old login, issuance and readback without reopening authorization on its own', async t => {
  const f=fixture(t);
  const connection={...f.client.snapshot.connection,configState:'ready',oauthState:'needs_authorization',accountAlias:null};
  for(const [dpopFailure,reason,heading] of [
    ['saved','已保存的登录未绑定 DPoP 密钥。','飞书登录需要更新'],
    ['issuance','本次授权未取得绑定本机的登录凭据（DPoP）。','飞书授权未完成'],
    ['readback','本机仍未读到绑定 DPoP 密钥的登录。','未能验证本机登录'],
    ['unknown','未能确认 DPoP 保护。','飞书登录需要更新'],
  ]){
    f.client.snapshot={...f.client.snapshot,connection:{...connection,dpopFailure,reason}};
    const html=await f.html();
    assert.ok(html.includes(heading));
    assert.ok(html.includes('<p role="alert">'+reason+'</p>'));
    assert.equal(html.split(reason).length,2);
    assert.doesNotMatch(html,/前往飞书授权|重新核对连接|归档这次/);
    if(dpopFailure==='issuance')assert.match(html,/知道了.*重新申请授权/s);
    else assert.match(html,/重新授权飞书/);
    assert.equal(f.ui.startMode.value,'reauthorize');
    assert.equal(f.calls.length,0);
  }
  await f.ui.start(f.ui.startMode.value);
  assert.deepEqual(f.calls.map(({method,params})=>[method,params]),[['connection.start',{mode:'reauthorize'}]]);
  f.client.snapshot={...f.client.snapshot,connection:{...connection,oauthState:'cancelled',dpopFailure:'issuance'}};
  await f.ui.start('reauthorize');
  assert.equal(f.calls.length,1);
  assert.doesNotMatch(await f.html(),/重新申请授权/);
});

test('an unbound grant offers only authorization or dismissal, including after a legacy strict attempt', async t => {
  const f=fixture(t);
  const base={...f.client.snapshot.connection,configState:'ready',oauthState:'needs_authorization',
    dpopFailure:'issuance',accountAlias:null,reason:'飞书仅返回 Bearer，缺少设备绑定（DPoP）。'};
  for (const bearerRecovery of ['single','multiple','same','failed']) {
    const legacy = bearerRecovery==='same' || bearerRecovery==='failed';
    f.client.snapshot={...f.client.snapshot,connection:{...base,bearerRecovery,
      dpopMode:legacy?'required':undefined,diagnosticId:bearerRecovery==='single'?null:anotherId}};
    const html=await f.html();
    assert.match(html,/<h2 data-tauri-drag-region="deep">飞书授权未完成<\/h2><p role="alert">请重新授权以连接飞书。<\/p>/);
    assert.match(html,/class="btn primary broad">前往飞书授权.*class="text">稍后再说<\/button>/s);
    assert.equal(html.match(/<button\b/g)?.length,3, 'close, authorize and later');
    assert.doesNotMatch(html,/应用|凭据|登录保护|设备绑定|诊断|更多选项|Bearer|DPoP|<input|<details/);
    await f.ui.start('replaceApp');
  }
  await f.ui.close(false);
  assert.equal(f.client.connectionOpen,false);
  await f.ui.start('reauthorize');
  assert.deepEqual(f.calls,[]);
  f.client.connectionOpen=true;
  await f.ui.start(f.ui.startMode.value);
  assert.deepEqual(f.calls.map(({method,params,expectedRevision})=>[method,params,expectedRevision]),
    [['connection.start',{mode:'reauthorize'},7]]);
});

test('a pinned login can retry the same app first and only offers app selection after an explicit bearer result', async t => {
  const f = fixture(t);
  const base = { ...f.client.snapshot.connection, attemptId:null, sessionId:null,
    independentStorageAccepted:false, configState:'missing', oauthState:'disconnected' };
  f.client.snapshot = { ...f.client.snapshot, connection:base };
  assert.match(await f.html(), /使用本人的飞书账号登录，连接后再开启收信。/);
  assert.doesNotMatch(await f.html(), /专用应用|重新选择飞书应用|使用原应用重试|登录保护|仅接受设备绑定|<input/);
  await f.ui.start('replaceApp');
  assert.equal(f.calls.length, 0);
  const failed = { ...f.client.snapshot.connection, independentStorageAccepted:true, configState:'ready',
    oauthState:'needs_authorization', dpopFailure:'issuance', bearerRecovery:'single', diagnosticId:anotherId,
    sessionId:attemptId, reason:'旧版提示', accountAlias:'account-original', dpopPinned:true };
  f.client.snapshot = { ...f.client.snapshot, connection:failed };
  const html = await f.html();
  assert.match(html, /飞书授权未完成/);
  assert.doesNotMatch(html,/登录保护|本次仅接受设备绑定|诊断|前往飞书授权/);
  assert.match(html, /请使用原应用重新授权，无需新建应用。/);
  assert.doesNotMatch(html, /建议为青雀创建|专用应用|未能完成安全登录/);
  assert.match(html, /class="btn primary broad">使用原应用重试.*class="text">重新选择飞书应用.*稍后处理/s);
  assert.equal(f.ui.startMode.value, 'reauthorize');
  assert.doesNotMatch(html, /已保留|配置已保留|旧版提示|知道了|重新申请授权|归档这次/);
  assert.equal(f.calls.length, 0);
  await f.ui.start('replaceApp');
  assert.deepEqual(f.calls.map(({method,params,expectedRevision})=>[method,params,expectedRevision]),
    [['connection.start',{mode:'replaceApp'},7]]);
  await f.ui.start('reauthorize');
  assert.deepEqual(f.calls.at(-1).params, {mode:'reauthorize'});
  await f.ui.close(false);
  assert.equal(f.calls.length, 2);
  assert.equal(f.client.connectionOpen, false);
});

test('a regular Bearer login keeps the account confirmation uncluttered and an app switch names the new protection',async t=>{
  const f=fixture(t);
  const c={...f.client.snapshot.connection,configState:'ready',oauthState:'complete',identityState:'awaiting_confirmation',
    refresh:{tokenType:'Bearer',status:'local_metadata'},accountAlias:'account-owner',dpopMode:'preferred'};
  f.client.snapshot={...f.client.snapshot,connection:c};
  assert.match(await f.html(),/确认并连接/);
  assert.doesNotMatch(await f.html(),/Bearer|DPoP/);
  f.client.snapshot={...f.client.snapshot,connection:{...c,replacingApp:true}};
  assert.match(await f.html(),/新应用使用普通凭据（Bearer），未绑定设备.*确认并切换/s);
  assert.deepEqual(f.calls,[]);
});

test('same application, two failures and interrupted selection have distinct recovery actions for pinned logins', async t => {
  const f = fixture(t);
  const base = { ...f.client.snapshot.connection, configState:'ready', oauthState:'needs_authorization',
    dpopFailure:'issuance', diagnosticId:anotherId, accountAlias:'account-original', dpopPinned:true };
  const show = async patch => {
    f.client.snapshot = { ...f.client.snapshot, connection:{...base, ...patch} };
    return f.html();
  };
  assert.match(await show({bearerRecovery:'same'}), /选中了原飞书应用.*使用原应用重试.*重新选择飞书应用/s);
  assert.match(await show({bearerRecovery:'failed'}), /未能切换飞书应用.*已返回原应用/s);
  const multiple = await show({bearerRecovery:'multiple'});
  assert.match(multiple, /两个应用都未完成授权.*无需再创建应用.*使用原应用重试.*稍后处理/s);
  assert.doesNotMatch(multiple, /重新选择飞书应用|专用应用|重新申请授权|诊断/);
  await f.ui.start('replaceApp');
  assert.equal(f.calls.length, 0);
  const interrupted = await show({replacingApp:true, diagnosticId:null, dpopFailure:undefined,
    configState:'recovery_required', oauthState:'cancelled'});
  assert.match(interrupted, /恢复本次连接.*返回原应用/s);
  assert.doesNotMatch(interrupted, /归档这次|重新选择飞书应用/);
  assert.equal(f.ui.startMode.value, 'restore');
  const pending = await show({replacingApp:true, dpopFailure:undefined, diagnosticId:null,
    identityState:'awaiting_confirmation', oauthState:'complete', displayName:'待核对账号', accountAlias:'account-000001'});
  assert.match(pending, /待核对账号.*权限需重新设置.*确认并切换.*返回原应用/s);
  assert.doesNotMatch(pending, /切换账号|确认并连接|归档这次/);
  assert.equal(f.calls.length, 0);
  await f.ui.close(false);
  assert.deepEqual(f.calls.map(r=>r.method), ['connection.cancel']);
  assert.equal(f.client.connectionOpen, true, 'failed cancellation keeps the decision visible');
});

test('an unknown issuance can be dismissed and diagnostics stay scoped to the session outside the dialog', async t => {
  const f = fixture(t);
  const connection = { ...f.client.snapshot.connection, configState:'ready', oauthState:'needs_authorization',
    dpopFailure:'issuance', diagnosticId:anotherId, reason:'旧版提示', accountAlias:null };
  f.client.snapshot = { ...f.client.snapshot, connection };
  const html = await f.html();
  assert.match(html, /<button class="btn primary broad">知道了<\/button>.*class="connection-links".*重新申请授权/s);
  assert.doesNotMatch(html, /旧版提示|诊断|前往飞书授权/);
  f.client.diagnostics = { id:anotherId };
  f.client.snapshot = { ...f.client.snapshot, revision:8 };
  assert.equal(f.client.diagnostics.id, anotherId);
  f.client.snapshot = { ...f.client.snapshot, connection:{ ...connection, diagnosticId:null, sessionId:attemptId } };
  assert.equal(f.client.diagnostics, null);
  assert.doesNotMatch(await f.html(), /查看本次诊断/);
  f.ui.close(false);
  assert.equal(f.client.connectionOpen, false);
  assert.equal(f.calls.length, 0);
});

test('archive storage failure is visible inside the still-open modal, clears confirmation and never starts another flow', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  f.ui.archiveConsent.value = true;
  await f.ui.archivePreparation();
  assert.equal(f.client.connectionOpen, true); assert.equal(f.client.error, storageMessage);
  assert.equal(f.client.busy, false); assert.equal(f.ui.archiveConsent.value, false);
  const html = await f.html();
  assert.match(html, /role="dialog"/);
  assert.ok(html.includes(`<p class="vs-inline-notice" role="alert">${storageMessage}</p>`));
  assert.match(html, /<button class="btn" type="button" disabled>归档本次本地准备<\/button>/);
  assert.ok(!html.includes(privateMessage));
  assert.deepEqual(f.calls.map(({ method, params, expectedRevision }) => ({ method, params, expectedRevision })), [
    { method: 'connection.archivePreparation', params: { attemptId, confirm: true }, expectedRevision: 7 },
  ]);
  await f.ui.archivePreparation(); await f.html();
  assert.equal(f.calls.length, 1, 'failure and rendering never retry archive or Start');
  assert.equal(JSON.stringify(f.client.snapshot), before, 'failed feedback preserves configuration, history and frozen usage');
});

test('only exact archive permission refusals survive; other methods, kinds and private diagnostics stay generic', async t => {
  const f = fixture(t);
  for (const message of localRefusals) {
    f.port.respond = async () => ({ kind: 'permission', message });
    await f.client.call('connection.archivePreparation', { attemptId, confirm: true });
    assert.equal(f.client.error, message); assert.ok((await f.html()).includes(message));
    await f.client.call('connection.prepare', { acceptIndependentStorage: true });
    assert.equal(f.client.error, permissionMessage, 'the same bytes are not trusted for another method');
  }
  for (const [kind, message, expected] of [
    ['permission', privateMessage, permissionMessage],
    ['permission', localRefusals[0] + ' ' + privateMessage, permissionMessage],
    ['permission', localRefusals[1] + '\n', permissionMessage],
    ['storage', localRefusals[2], storageMessage],
    ['storage', privateMessage, storageMessage],
    ['unknown', localRefusals[2], unknownMessage],
    ['unknown', '本次准备的恢复项不完整或结果无法确认，未归档。请保留原记录并核对；不会重新发起。', unknownMessage],
  ]) {
    f.port.respond = async () => ({ kind, message, diagnosticCode: privateMessage });
    await f.client.call('connection.archivePreparation', { attemptId, confirm: true });
    assert.equal(f.client.error, expected);
    const html = await f.html(); assert.ok(html.includes(expected));
    assert.ok(!html.includes('synthetic-secret')); assert.ok(!html.includes('/Users/synthetic-owner'));
  }
});

test('new interaction contexts clear old feedback while ordinary state updates and close preserve current failure', async t => {
  const f = fixture(t);
  f.client.error = storageMessage;
  f.client.snapshot = { ...f.client.snapshot, revision: 8, connection: { ...f.client.snapshot.connection, oauthState: 'network_error' } };
  assert.equal(f.client.error, storageMessage, 'ordinary progress in the same attempt must not swallow its failure');
  for (const patch of [
    { attemptId: anotherId }, { sessionId: anotherId }, { profile: 'reconnect-required' }, { independentStorageAccepted: false },
  ]) {
    f.client.error = storageMessage; f.ui.archiveConsent.value = true;
    f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection, ...patch } };
    assert.equal(f.client.error, null); assert.equal(f.ui.archiveConsent.value, false);
  }
  f.client.error = storageMessage; f.client.connectionOpen = false;
  assert.equal(f.client.error, storageMessage, 'closing retains global feedback');
  f.client.connectionOpen = true; assert.equal(f.client.error, null, 'explicit reopening starts a new interaction');
  f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection, profile: 'vesivo-owned-v1', independentStorageAccepted: true, oauthState: 'waiting_browser' } };
  await f.ui.close(false);
  assert.equal(f.calls.at(-1).method, 'connection.cancel'); assert.equal(f.client.connectionOpen, false);
  assert.equal(f.client.error, storageMessage, 'closing cannot discard a just-failed cancellation');
});

test('late archive refusal from an old attempt cannot overwrite a new context error or state', async t => {
  const f = fixture(t); let finish;
  f.port.respond = () => new Promise(resolve => { finish = resolve; });
  f.ui.archiveConsent.value = true; const pending = f.ui.archivePreparation();
  assert.equal(f.client.busy, true); assert.equal(f.ui.archiveConsent.value, false);
  f.client.snapshot = { ...f.client.snapshot, revision: 8, connection: { ...f.client.snapshot.connection, attemptId: anotherId } };
  f.client.error = unknownMessage;
  finish({ kind: 'permission', message: localRefusals[2] }); await pending;
  assert.equal(f.client.error, unknownMessage); assert.equal(f.client.snapshot.connection.attemptId, anotherId);
  assert.equal(f.client.busy, false); assert.equal(f.ui.archiveConsent.value, false);
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].expectedRevision, 7);
  assert.ok((await f.html()).includes(unknownMessage));
});
