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
  const component = componentScript(descriptor, { vue: Vue, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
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
  const app = renderer.createApp({ components: { Modal, Icon, ConnectionArt:Icon, ConversationAvatar:Icon }, setup: () => ({ ...ui }), render });
  app.config.warnHandler = message => warnings.push(message); app.mount(root);
  const button = label => descendants(root).find(target => target.kind === 'button' && text(target) === label);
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
