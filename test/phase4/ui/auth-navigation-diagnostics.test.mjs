import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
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
const attemptId = '11111111-1111-4111-8111-111111111111', anotherId = '22222222-2222-4222-8222-222222222222';
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
const node = (kind, value = '') => ({ kind, text: value, props: {}, children: [], parent: null, addEventListener() {}, removeEventListener() {} });

// Actual SFC setup/render and Pinia call path, with only an in-memory IPC port.
// No initialize(), timer-driven refresh, native service, profile or network.
function fixture(t) {
  const oldWindow = globalThis.window, scope = Vue.effectScope(), calls = [], warnings = [];
  globalThis.window = { crypto: globalThis.crypto };
  const port = { respond: async () => ({ ok: true, data: null }) }; let client;
  mockIPC(async (command, payload) => {
    assert.equal(command, 'vesivo_call'); calls.push(payload.request);
    return { requestId: payload.request.requestId, revision: client.snapshot?.revision ?? 0, ...await port.respond(payload.request) };
  });
  setActivePinia(createPinia()); client = useClientStore(); client.nativeAvailable = true;
  const initial = { schemaVersion: 2, phase: 3, revision: 7,
    connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, configState: 'recovery_required', identityState: 'unverified', oauthState: 'cancelled', attemptId, sessionId: anotherId, accountAlias: 'synthetic-account', assetState: 'verified', scopeMissing: [], refresh: {} },
    runtime: { paused: true, externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } },
    preferences: {}, data: {}, chats: [], model: null, agent: { enabled: false, tasks: [], memories: [], policies: [], approvals: [] }, history: { modelCalls: 1, unknownFrozenTokens: 11200 },
  };
  client.snapshot = structuredClone(initial); client.connectionOpen = true;
  const Modal = { props: ['open'], emits: ['update:open'], setup: (props, { slots }) => () => props.open ? Vue.h('div', slots.default?.()) : null };
  const Icon = { setup: () => () => Vue.h('span') };
  const component = componentScript(descriptor, { vue: Vue, './MentionInboxSettings.vue':{default:()=>null}, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const root = node('root');
  const renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; },
    patchProp: (target, key, _old, value) => { target.props[key] = value; },
    insert(child, parent, anchor) {
      if (child.parent) { const oldIndex = child.parent.children.indexOf(child); if (oldIndex >= 0) child.parent.children.splice(oldIndex, 1); }
      child.parent = parent; const index = parent.children.indexOf(anchor);
      if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child);
    },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); child.parent = null; },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const app = renderer.createApp({ components: { Modal, Icon, ConnectionArt:Icon, ConversationAvatar:Icon, MentionInboxSettings:Icon }, setup: () => ({ ...ui }), render });
  app.config.warnHandler = message => warnings.push(message); app.mount(root);
  const button = label => descendants(root).find(target => target.kind === 'button' && text(target).trim() === label);
  t.after(() => { app.unmount(); scope.stop(); client.dispose(); clearMocks(); if (oldWindow === undefined) delete globalThis.window; else globalThis.window = oldWindow; assert.deepEqual(warnings, []); });
  return { client, ui, port, calls, initial, text: () => text(root), button };
}

test('the connection dialog never offers storage details or diagnostic reads across profile changes and reopen', async t => {
  const f = fixture(t);
  for (const patch of [
    { independentStorageAccepted: false, configState: 'missing' },
    { oauthState: 'cancelled' }, { oauthState: 'waiting_browser' },
    { configState: 'ready', identityState: 'verified', oauthState: 'complete' },
    { profile: 'reconnect-required', independentStorageAccepted: false },
  ]) {
    f.client.connectionOpen = false;
    await Vue.nextTick();
    f.client.snapshot = { ...f.initial, connection: { ...f.initial.connection, ...patch } };
    f.client.connectionOpen = true;
    await Vue.nextTick();
    assert.match(f.text(), /飞书|恢复连接准备/);
    assert.doesNotMatch(f.text(), /存储与权限|授权窗口诊断|查看本机诊断|首次拒绝|最近拒绝/);
    assert.deepEqual(f.calls, []);
  }
});

test('preparation still requires explicit consent and sends only the approved request', async t => {
  const f = fixture(t);
  f.client.snapshot = { ...f.initial, connection: { ...f.initial.connection, independentStorageAccepted: false, configState: 'missing' } };
  await Vue.nextTick();
  const prepare = () => f.button('前往飞书授权');
  assert.match(f.text(), /继续即同意在本机独立保存飞书登录凭据/);
  assert.deepEqual(f.calls, []);
  assert.equal(prepare().props.disabled, false);
  f.port.respond = async () => ({ ok: true, data: { status: 'prepared' } });
  await prepare().props.onClick();
  assert.equal(f.ui.preparationDone.value,false,'without an owned snapshot no connection can start');
  assert.deepEqual(f.calls.map(({ method, params, expectedRevision }) => ({ method, params, expectedRevision })), [
    { method: 'connection.prepare', params: { acceptIndependentStorage: true }, expectedRevision: 7 },
  ]);
});

const reactionScope = 'im:message.reactions:read';
function partialLogin(f, patch = {}) {
  return { ...f.initial, connection: { ...f.initial.connection, configState:'ready', identityState:'verified',
    oauthState:'partial', readReady:true, scopeGranted:['im:chat:read'], scopeMissing:[reactionScope], ...patch } };
}

test('legacy pinned login prioritizes explicit restoration and keeps its outcome visible', async t => {
  const f = fixture(t);
  const interrupted = { ...f.initial.connection, configState:'ready', oauthState:'needs_authorization',
    dpopFailure:'issuance', dpopPinned:true, canRestoreOriginal:true };
  for (const bearerRecovery of ['single','same']) {
    f.client.snapshot = { ...f.initial, connection:{ ...interrupted, bearerRecovery } };
    await Vue.nextTick();
    assert.equal(f.client.connectionPrompt.action, '恢复原连接');
    assert.equal(f.client.connectionLabel, '待恢复原连接');
    assert.equal(f.client.feishuReady, false);
    assert.match(f.text(), /飞书授权未完成.*未绑定这台设备.*核对原账号.*恢复原连接.*使用原应用重试.*稍后处理/s);
    assert.doesNotMatch(f.text(), /专用应用|重新选择飞书应用|已恢复原连接/);
    assert.match(f.button('恢复原连接').props.class, /primary/);
    await f.ui.start('replaceApp');
    assert.deepEqual(f.calls, []);
  }
  await f.button('稍后处理').props.onClick();
  assert.equal(f.client.connectionOpen, false);
  assert.deepEqual(f.calls, []);
  f.client.connectionOpen = true;
  await Vue.nextTick();
  f.port.respond = async () => ({ ok:true, data:partialLogin(f, { oauthState:'complete', scopeMissing:[],
    grantedCapabilities:['reply'], extensionNotice:'飞书授权未完成，已恢复原连接。' }) });
  await f.button('恢复原连接').props.onClick();
  await Vue.nextTick();
  assert.deepEqual(f.calls.map(({method,params}) => [method,params]), [['connection.start',{mode:'restore'}]]);
  assert.equal(f.client.connectionOpen, true);
  assert.equal(f.client.feishuReady, true);
  assert.match(f.text(), /飞书授权未完成，已恢复原连接。.*已连接.*查看会话/s);
  assert.doesNotMatch(f.text(), /授权成功|使用原应用重试/);
});

test('a failed original login check replaces the recovery action with the current error', async t => {
  const f = fixture(t);
  const base = { ...f.initial.connection, configState:'ready', oauthState:'needs_authorization', dpopPinned:true };
  f.client.snapshot = { ...f.initial, connection:{ ...base, dpopFailure:'issuance', bearerRecovery:'same', canRestoreOriginal:true } };
  await Vue.nextTick();
  const restore = f.button('恢复原连接');
  f.port.respond = async () => ({ ok:true, data:{ ...f.initial, connection:{ ...base,
    identityState:'restoring', oauthState:'polling', canOpenBrowser:false } } });
  await restore.props.onClick();
  await Vue.nextTick();
  assert.match(f.text(), /正在核对原飞书账号/);
  assert.doesNotMatch(f.text(), /取消登录|取消连接|打开授权窗口/);
  f.client.snapshot = { ...f.initial, connection:{ ...base, dpopFailure:'readback', reason:'未能核对原账号。' } };
  await Vue.nextTick();
  assert.equal(f.client.feishuReady, false);
  assert.equal(f.client.connectionPrompt.action, '重新授权');
  assert.match(f.text(), /未能核对原账号。.*重新授权飞书/s);
  assert.doesNotMatch(f.text(), /恢复原连接|已连接/);
  await restore.props.onClick();
  assert.deepEqual(f.calls.map(({method,params}) => [method,params]), [['connection.start',{mode:'restore'}]]);
});

test('an original-account check survives stale cancel clicks and closing the dialog without another handoff', async t => {
  const f = fixture(t);
  const pending = partialLogin(f, { sessionId:'extension', identityState:'unverified', oauthState:'waiting_browser',
    readReady:false, canOpenBrowser:true });
  // Even if the previous browser flag lingers, recovery is a local check.
  const checking = partialLogin(f, { sessionId:'recovery', identityState:'restoring', oauthState:'polling',
    readReady:false, canOpenBrowser:true });
  const restored = partialLogin(f, { sessionId:'recovery', oauthState:'complete', scopeMissing:[],
    extensionNotice:'扩展权限未完成，已恢复原连接。' });
  f.client.snapshot = partialLogin(f, { oauthState:'complete', scopeMissing:[] });
  f.ui.panel.value = 'tools';
  f.ui.toolCapabilities.value = ['calendar_read'];
  f.ui.toolsConsent.value = true;
  const completion = Promise.withResolvers();
  f.port.respond = async ({method}) => ({ ok:true, data:method==='connection.complete' ? await completion.promise : pending });
  await Vue.nextTick();
  await f.button('前往飞书授权').props.onClick();
  await new Promise(resolve => setImmediate(resolve));
  const cancel = f.button('取消连接');
  assert.ok(cancel);
  assert.match(f.client.notice, /请在飞书确认所选权限/);
  completion.resolve(checking);
  await new Promise(resolve => setImmediate(resolve));
  assert.match(f.text(), /正在核对原飞书账号.*后台继续/s);
  assert.doesNotMatch(f.text(), /取消登录|取消连接|打开授权窗口|已恢复原连接/);
  assert.equal(f.client.notice, null);
  await cancel.props.onClick();
  await f.client.openFeishuWindow();
  await f.ui.close(false);
  assert.equal(f.client.connectionOpen, false);
  f.client.snapshot = restored;
  f.client.connectionOpen = true;
  await Vue.nextTick();
  assert.match(f.text(), /扩展权限未完成，已恢复原连接。.*查看会话/s);
  assert.deepEqual(f.calls.map(c => c.method), ['connection.authorizeTools','connection.openBrowser','connection.complete']);
});

test('a failed extension returning the verified account reports the failure without a new browser handoff', async t => {
  const f = fixture(t);
  f.client.snapshot = partialLogin(f, { oauthState:'complete', scopeMissing:[], grantedCapabilities:['reply'] });
  await Vue.nextTick();
  f.ui.panel.value = 'tools';
  f.ui.toolCapabilities.value = ['calendar_read'];
  f.ui.toolsConsent.value = true;
  await Vue.nextTick();
  f.port.respond = async () => ({ ok:true, data:partialLogin(f, { oauthState:'complete', scopeMissing:[],
    sessionId:attemptId, grantedCapabilities:['reply'], extensionNotice:'扩展权限未完成，已恢复原连接。' }) });
  await f.button('前往飞书授权').props.onClick();
  await Vue.nextTick();
  assert.equal(f.client.feishuReady, true);
  assert.equal(f.client.connectionOpen, true);
  assert.equal(f.ui.toolsConsent.value, false);
  assert.match(f.text(), /扩展权限未完成，已恢复原连接。.*查看会话/s);
  assert.doesNotMatch(f.client.notice ?? '', /请在飞书确认|授权成功/);
  assert.deepEqual(f.calls.map(({method,params}) => [method,params]), [
    ['connection.authorizeTools',{capabilities:['calendar_read'],confirm:true}],
  ]);
});

test('a verified account can add reaction access without interrupting ordinary reading or selecting tools', async t => {
  const f = fixture(t);
  f.client.snapshot = partialLogin(f, { identityState:'awaiting_confirmation', readReady:false });
  await Vue.nextTick();
  assert.doesNotMatch(f.text(), /表情回应|im:message/);
  f.port.respond = async () => ({ ok:true, data:partialLogin(f) });
  await f.button('确认并连接').props.onClick();
  await Vue.nextTick();
  assert.equal(f.client.feishuReady, true);
  assert.equal(f.client.connectionOpen, true);
  assert.match(f.text(), /识别你在消息下的表情回应/);
  assert.doesNotMatch(f.text(), /部分权限未获批|im:message/);
  assert.ok(f.button('查看会话'));
  assert.deepEqual(f.calls.map(c => c.method), ['connection.confirmIdentity']);
  const grant = f.button('前往飞书授权');
  f.port.respond = async () => ({ ok:true, data:partialLogin(f, {
    oauthState:'complete', scopeGranted:['im:chat:read',reactionScope], scopeMissing:[],
  }) });
  await grant.props.onClick();
  await Vue.nextTick();
  assert.equal(f.client.feishuReady, true);
  assert.doesNotMatch(f.text(), /表情回应|前往飞书授权/);
  await grant.props.onClick();
  assert.deepEqual(f.calls.map(({method,params}) => [method,params]), [
    ['connection.confirmIdentity',{}], ['connection.authorizeTools',{capabilities:['reactions'],confirm:true}],
  ]);
});

test('only a verified partial grant needs reaction access, distinct from repair or other missing scopes', async t => {
  const f = fixture(t);
  for (const patch of [
    {identityState:'restoring'}, {identityState:'mismatch'}, {identityState:'unverified'},
    {oauthState:'waiting_browser'}, {oauthState:'expired'}, {oauthState:'network_error'},
    {replacingApp:true}, {assetState:'blocked'}, {configState:'missing'},
    {scopeGranted:[reactionScope],scopeMissing:['calendar:calendar:read']},
  ]) {
    f.client.snapshot = partialLogin(f, patch);
    await Vue.nextTick();
    assert.doesNotMatch(f.text(), /表情回应|im:message\.reactions/);
    await f.ui.authorizeReactions();
  }
  assert.match(f.text(), /calendar:calendar:read/);
  f.client.snapshot = partialLogin(f, {readReady:false,scopeMissing:[reactionScope,'im:chat:read']});
  await Vue.nextTick();
  assert.match(f.text(), /补充读取权限/);
  assert.doesNotMatch(f.text(), /表情回应|im:message\.reactions/);
  assert.deepEqual(f.calls, []);
});

test('restoring an old login leaves the grant in the owner’s hands and reuses the existing browser handoff', async t => {
  const f = fixture(t);
  f.client.snapshot = partialLogin(f, {identityState:'unverified',readReady:false});
  const pending = partialLogin(f, {sessionId:'new-session',identityState:'unverified',oauthState:'waiting_browser',
    readReady:false,canOpenBrowser:true});
  const complete = partialLogin(f, {sessionId:'new-session',oauthState:'complete',
    scopeGranted:['im:chat:read',reactionScope],scopeMissing:[]});
  f.port.respond = async ({method}) => ({ok:true,data:method==='connection.start' ? partialLogin(f)
    : method==='connection.complete' ? complete : pending});
  await Vue.nextTick();
  await f.button('重新连接').props.onClick();
  await Vue.nextTick();
  assert.equal(f.client.connectionOpen,true);
  assert.match(f.text(),/表情回应/);
  assert.deepEqual(f.calls.map(({method,params})=>[method,params]),[['connection.start',{mode:'restore'}]]);
  await f.button('前往飞书授权').props.onClick();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(f.calls.map(c=>c.method),[
    'connection.start','connection.authorizeTools','connection.openBrowser','connection.complete',
  ]);
  assert.ok(f.button('查看会话'));
  assert.doesNotMatch(f.text(),/表情回应|前往飞书授权/);
});

test('closing a pending authorization sends just the original local cancellation', async t => {
  const f = fixture(t);
  f.client.snapshot = { ...f.initial, connection: { ...f.initial.connection, oauthState: 'waiting_browser' } };
  let finishCancel;
  f.port.respond = () => new Promise(resolve => { finishCancel = resolve; });
  const closing = f.ui.close(false);
  assert.equal(f.client.connectionOpen, true);
  finishCancel({ ok: true, data: null });
  await closing;
  assert.equal(f.client.connectionOpen, false);
  assert.deepEqual(f.calls.map(call => call.method), ['connection.cancel']);
  assert.deepEqual(f.calls[0].params, {});
  assert.equal(f.calls[0].expectedRevision, 7);
});

test('no authorization diagnostics channel survives in the client or service protocol', () => {
  for (const file of ['client/stores/client.ts', 'shared/ipc.ts', 'src/client/schema.mjs', 'src-tauri/src/lib.rs']) {
    const source = readFileSync(new URL('../../../' + file, import.meta.url), 'utf8');
    assert.doesNotMatch(source, /authDiagnostics|decodeAuthNavigationDiagnostics/);
  }
});
