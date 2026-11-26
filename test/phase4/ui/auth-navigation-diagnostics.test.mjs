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
  const component = componentScript(descriptor, { vue: Vue, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection }, '../auth-navigation-diagnostics': diagnostics });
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
  const button = () => descendants(root).find(target => target.kind === 'button' && text(target) === '查看本机诊断');
  t.after(() => { app.unmount(); scope.stop(); client.dispose(); clearMocks(); if (oldWindow === undefined) delete globalThis.window; else globalThis.window = oldWindow; assert.deepEqual(warnings, []); });
  return { client, ui, port, calls, scope, initial, text: () => text(root), button, click: () => button().props.onClick() };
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

test('actual diagnostic button alone sends one empty read without CAS, initialization, polling or connection side effects', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  assert.ok(f.text().includes('授权窗口诊断')); assert.deepEqual(f.calls, []);
  f.ui.onDiagnosticsToggle({ currentTarget: { open: true } }); await Vue.nextTick(); assert.deepEqual(f.calls, []);
  f.port.respond = async () => ({ ok: true, data: data() }); await f.click(); await Vue.nextTick();
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].method, 'connection.authDiagnostics'); assert.deepEqual(f.calls[0].params, {});
  assert.equal(Object.hasOwn(f.calls[0], 'expectedRevision'), false); assert.equal(JSON.stringify(f.client.snapshot), before);
  assert.ok(f.text().includes('首次拒绝')); assert.ok(f.text().includes('最近拒绝')); assert.ok(f.text().includes('当前接口不提供页面层级信息'));
  assert.ok(f.text().includes(hash.slice(0, 12))); assert.ok(!f.text().includes(hash)); assert.ok(f.text().includes('不能作为放行依据'));
  assert.ok(f.text().includes('退出应用后记录即丢弃')); assert.equal(f.client.busy, false);
});

test('a later explicit read immediately clears prior output and supersedes an older success or error', async t => {
  const f = fixture(t); f.port.respond = async () => ({ ok: true, data: data() }); await f.click();
  let first, second; f.port.respond = () => new Promise(resolve => { if (!first) first = resolve; else second = resolve; });
  const old = f.click(); assert.equal(f.ui.authDiagnostics.value, null);
  const newer = f.click(); assert.equal(f.calls.length, 3);
  second({ ok: true, data: empty() }); await newer;
  first({ ok: false, error: { kind: 'auth', message: secret } }); await old; await Vue.nextTick();
  assert.equal(f.ui.authDiagnostics.value.rejectedCount, 0); assert.equal(f.client.error, null); assert.equal(f.ui.diagnosticsError.value, null);
  assert.equal(f.client.busy, false); assert.ok(!f.text().includes(secret));
});

test('connection context, folding, close state and scope disposal clear immediately and invalidate late replies without another read', async t => {
  const f = fixture(t);
  for (const patch of [{ attemptId: anotherId }, { sessionId: attemptId }, { accountAlias: 'different-synthetic-account' },
    { profile: 'reconnect-required' }, { independentStorageAccepted: false }, { configState: 'ready' },
    { oauthState: 'expired' }, { identityState: 'awaiting_confirmation' }]) {
    f.client.snapshot = structuredClone(f.initial); let finish;
    f.port.respond = () => new Promise(resolve => { finish = resolve; }); const pending = f.click();
    f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection, ...patch } };
    assert.equal(f.ui.authDiagnostics.value, null); assert.equal(f.ui.diagnosticsLoading.value, false);
    finish({ ok: true, data: data() }); await pending; assert.equal(f.ui.authDiagnostics.value, null);
  }
  f.client.snapshot = structuredClone(f.initial);
  for (const change of [() => { f.client.connectionOpen = false; }, () => { f.client.nativeAvailable = false; },
    () => { f.client.snapshot = { ...f.client.snapshot, runtime: { ...f.client.snapshot.runtime, externalProfile: { profile: 'vesivo-owned-v1', state: 'blocked' } } }; },
    () => f.ui.onDiagnosticsToggle({ currentTarget: { open: false } }), () => f.scope.stop()]) {
    f.client.connectionOpen = true; f.client.nativeAvailable = true; f.client.snapshot = structuredClone(f.initial); await Vue.nextTick(); let finish;
    f.port.respond = () => new Promise(resolve => { finish = resolve; }); const pending = f.click(); change();
    assert.equal(f.ui.diagnosticsLoading.value, false); finish({ ok: true, data: data() }); await pending;
    assert.equal(f.ui.authDiagnostics.value, null);
  }
  assert.ok(f.calls.every(call => call.method === 'connection.authDiagnostics'));
});

test('close intent invalidates diagnostics before existing local cancel completes, without changing that cancellation', async t => {
  const f = fixture(t); f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection, oauthState: 'waiting_browser' } };
  let finishRead, finishCancel;
  f.port.respond = request => new Promise(resolve => { if (request.method === 'connection.authDiagnostics') finishRead = resolve; else { assert.equal(request.method, 'connection.cancel'); finishCancel = resolve; } });
  const pending = f.click(), closing = f.ui.close(false);
  assert.equal(f.ui.diagnosticsLoading.value, false); assert.equal(f.ui.authDiagnostics.value, null);
  finishRead({ ok: true, data: data() }); await pending; assert.equal(f.ui.authDiagnostics.value, null);
  finishCancel({ ok: true, data: null }); await closing;
  assert.equal(f.client.connectionOpen, false); assert.deepEqual(f.calls.map(call => call.method), ['connection.authDiagnostics', 'connection.cancel']);
  assert.deepEqual(f.calls[1].params, {}); assert.equal(f.calls[1].expectedRevision, 7);
});

test('invalid or failed diagnostic replies never populate a snapshot, leak raw data or cause conflict refresh/retry', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  const injected = { ...structuredClone(f.initial), revision: 999, connection: { ...f.initial.connection, accountAlias: secret } };
  for (const invalid of [secret, { ...data(), error: secret }, injected, { snapshot: injected }]) {
    f.port.respond = async () => ({ ok: true, data: invalid }); await f.click(); await Vue.nextTick();
    assert.equal(f.ui.authDiagnostics.value, null); assert.ok(f.ui.diagnosticsError.value.includes('未取得'));
    assert.equal(JSON.stringify(f.client.snapshot), before); assert.ok(!f.text().includes('synthetic-private-code'));
  }
  f.port.respond = async () => ({ ok: false, error: { kind: 'conflict', message: secret } }); await f.click();
  assert.ok(f.calls.every(call => call.method === 'connection.authDiagnostics')); assert.ok(!f.client.error.includes(secret));
  assert.equal(JSON.stringify(f.client.snapshot), before);
});

test('empty and saturated records stay distinct from login success; unavailable or closed UI makes no call', async t => {
  const f = fixture(t); await f.click(); await Vue.nextTick();
  assert.ok(f.text().includes('这不表示连接完成或登录成功')); assert.equal(f.ui.authDiagnostics.value.rejectedCount, 0);
  const record = rejection({ schemeClass: 'about_blank', hostClass: 'none', hostSha256: null, reason: 'scheme' });
  f.port.respond = async () => ({ ok: true, data: data({ rejectedCount: 65535, countSaturated: true, first: record, latest: record }) });
  await f.click(); await Vue.nextTick(); assert.ok(f.text().includes('计数已达上限')); assert.ok(f.text().includes('about:blank（仅分类，未放行）'));
  const count = f.calls.length; f.client.connectionOpen = false; await f.ui.readAuthDiagnostics();
  f.client.connectionOpen = true; f.client.nativeAvailable = false; await Vue.nextTick();
  assert.equal(f.button().props.disabled, true); await f.ui.readAuthDiagnostics(); assert.equal(f.calls.length, count);
});
