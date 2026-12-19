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
import * as diagnostics from '../../../client/auth-navigation-diagnostics.ts';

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
const secret = 'https://private.invalid/path?code=synthetic-private-code#private-fragment';
const hash = '0123456789abcdef'.repeat(4);
const rejection = patch => ({ schemeClass: 'https', hostClass: 'other', hostSha256: hash, reason: 'host', frame: 'not_exposed', ...patch });
const data = patch => ({ schemaVersion: 1, purpose: 'feishu', rejectedCount: 1, countSaturated: false, first: rejection(), latest: rejection(), ...patch });
const empty = () => data({ rejectedCount: 0, first: null, latest: null });
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
const node = (kind, value = '') => ({ kind, text: value, props: {}, children: [], parent: null, addEventListener() {}, removeEventListener() {} });

// Actual SFC setup/render and Pinia call path, with only an in-memory IPC port.
// No initialize(), timer-driven refresh, native service, profile or network.
function fixture(t) {
  const oldWindow = globalThis.window, scope = Vue.effectScope(), calls = [], warnings = [];
  globalThis.window = { crypto: globalThis.crypto };
  const port = { respond: async () => ({ ok: true, data: empty() }) }; let client;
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
  const component = componentScript(descriptor, { vue: Vue, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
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
  const app = renderer.createApp({ components: { Modal, Icon }, setup: () => ({ ...ui }), render });
  app.config.warnHandler = message => warnings.push(message); app.mount(root);
  const button = label => descendants(root).find(target => target.kind === 'button' && text(target) === label);
  t.after(() => { app.unmount(); scope.stop(); client.dispose(); clearMocks(); if (oldWindow === undefined) delete globalThis.window; else globalThis.window = oldWindow; assert.deepEqual(warnings, []); });
  return { client, ui, port, calls, initial, text: () => text(root), button };
}

test('decoder accepts only bounded native records and returns fresh data with explicit frame-unavailable semantics', () => {
  assert.deepEqual(diagnostics.decodeAuthNavigationDiagnostics(empty()), empty());
  const value = data(), decoded = diagnostics.decodeAuthNavigationDiagnostics(value);
  assert.deepEqual(decoded, value); assert.notEqual(decoded, value); assert.notEqual(decoded.first, value.first);
  value.first.hostSha256 = secret; assert.equal(decoded.first.hostSha256, hash);
  for (const hostClass of ['open_feishu', 'accounts_feishu', 'passport_feishu', 'login_feishu', 'accounts_doubao', 'none']) {
    const record = rejection({ hostClass, hostSha256: null });
    assert.deepEqual(diagnostics.decodeAuthNavigationDiagnostics(data({ first: record, latest: record })).first, record);
  }
  assert.equal(diagnostics.decodeAuthNavigationDiagnostics(data({ rejectedCount: 65535, countSaturated: true })).countSaturated, true);
});

test('decoder rejects unknown schema, raw fields, inconsistent counts, host digests and exposed-frame guesses', () => {
  const invalid = [null, [], secret, { ...data(), url: secret }, data({ schemaVersion: 2 }), data({ purpose: 'codex' }),
    data({ rejectedCount: -1 }), data({ rejectedCount: 1.5 }), data({ rejectedCount: 65536 }), data({ rejectedCount: NaN }),
    data({ countSaturated: true }), data({ rejectedCount: 65535, countSaturated: false }), data({ rejectedCount: 0 }),
    data({ first: null }), data({ latest: null }), data({ latest: rejection({ reason: 'scheme' }) }),
  ];
  for (const patch of [
    { url: secret }, { error: secret }, { frame: 'main' }, { frame: 'unknown' }, { schemeClass: secret }, { hostClass: secret },
    { reason: secret }, { hostSha256: secret }, { hostSha256: hash.toUpperCase() }, { hostSha256: null }, { hostClass: 'none', hostSha256: hash },
  ]) invalid.push(data({ first: rejection(patch), latest: rejection(patch) }));
  for (const value of invalid) assert.equal(diagnostics.decodeAuthNavigationDiagnostics(value), null);
  const getter = data(); Object.defineProperty(getter, 'first', { get() { throw Error(secret); }, enumerable: true });
  assert.equal(diagnostics.decodeAuthNavigationDiagnostics(getter), null, 'accessors are rejected before reading values');
});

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
    assert.match(f.text(), /准备连接/);
    assert.doesNotMatch(f.text(), /存储与权限|授权窗口诊断|查看本机诊断|首次拒绝|最近拒绝/);
    assert.deepEqual(f.calls, []);
  }
});

test('preparation still requires explicit consent and sends only the approved request', async t => {
  const f = fixture(t);
  f.client.snapshot = { ...f.initial, connection: { ...f.initial.connection, independentStorageAccepted: false, configState: 'missing' } };
  await Vue.nextTick();
  const prepare = () => f.button('准备独立连接环境');
  assert.match(f.text(), /允许 Vesivo 独立保存飞书配置和凭据/);
  assert.equal(prepare().props.disabled, true);
  await f.ui.prepare();
  assert.deepEqual(f.calls, []);
  f.ui.consent.value = true;
  await Vue.nextTick();
  assert.equal(prepare().props.disabled, false);
  f.port.respond = async () => ({ ok: true, data: { status: 'prepared' } });
  await prepare().props.onClick();
  assert.equal(f.ui.consent.value, false);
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

test('an explicit internal diagnostic read remains read-only and its result is never rendered', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  const record = rejection({ schemeClass: 'about_blank', hostClass: 'none', hostSha256: null, reason: 'scheme' });
  for (const value of [empty(), data(), data({ rejectedCount: 65535, countSaturated: true, first: record, latest: record })]) {
    f.port.respond = async () => ({ ok: true, data: value });
    assert.deepEqual(await f.client.call('connection.authDiagnostics', {}), value);
    await Vue.nextTick();
    assert.doesNotMatch(f.text(), /授权窗口诊断|查看本机诊断|暂无跳转拒绝记录|计数已达上限/);
    assert.ok(!f.text().includes(hash.slice(0, 12)));
  }
  assert.equal(f.calls.length, 3);
  for (const call of f.calls) {
    assert.equal(call.method, 'connection.authDiagnostics');
    assert.deepEqual(call.params, {});
    assert.equal(Object.hasOwn(call, 'expectedRevision'), false);
  }
  assert.equal(JSON.stringify(f.client.snapshot), before);
  assert.equal(f.client.busy, false);
});

test('outdated internal diagnostic replies cannot update an open or closed dialog', async t => {
  const f = fixture(t);
  for (const response of [{ ok: true, data: data() }, { ok: false, error: { kind: 'auth', message: secret } }]) {
    let finish;
    f.port.respond = () => new Promise(resolve => { finish = resolve; });
    f.client.connectionOpen = true;
    const pending = f.client.call('connection.authDiagnostics', {}, { isCurrent: () => f.client.connectionOpen });
    await f.ui.close(false);
    finish(response);
    assert.equal(await pending, undefined);
    f.client.connectionOpen = true;
    await Vue.nextTick();
    assert.equal(f.client.error, null);
    assert.equal(f.client.busy, false);
    assert.ok(!f.text().includes(secret) && !f.text().includes(hash.slice(0, 12)));
  }
  assert.deepEqual(f.calls.map(call => call.method), ['connection.authDiagnostics', 'connection.authDiagnostics']);
});

test('invalid or failed diagnostic replies never populate a snapshot, leak raw data or cause conflict refresh/retry', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  const injected = { ...structuredClone(f.initial), revision: 999, connection: { ...f.initial.connection, accountAlias: secret } };
  for (const invalid of [secret, { ...data(), error: secret }, injected, { snapshot: injected }]) {
    f.port.respond = async () => ({ ok: true, data: invalid });
    assert.equal(await f.client.call('connection.authDiagnostics', {}), undefined);
    assert.equal(JSON.stringify(f.client.snapshot), before);
    assert.ok(!f.text().includes('synthetic-private-code'));
  }
  f.port.respond = async () => ({ ok: false, error: { kind: 'conflict', message: secret } });
  assert.equal(await f.client.call('connection.authDiagnostics', {}), undefined);
  assert.equal(f.calls.length, 5);
  assert.ok(f.calls.every(call => call.method === 'connection.authDiagnostics'));
  assert.ok(!f.client.error.includes(secret));
  assert.equal(JSON.stringify(f.client.snapshot), before);
});
