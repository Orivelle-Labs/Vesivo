import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { canCancelFeishuConnection } from '../../../client/external-state.ts';

const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
function node(kind, value = '') { return { kind, text: value, props: {}, children: [], parent: null, addEventListener() {}, removeEventListener() {} }; }
function fixture(t, configState, options = {}) {
  const calls = [];
  const connection = Vue.reactive({ configState, profile: 'vesivo-owned-v1', independentStorageAccepted: true, identityState: 'unverified', assetState: 'verified', scopeMissing: [], oauthState: 'disconnected', refresh: {}, ...options.connection });
  const client = Vue.reactive({ connectionOpen: true, selectedChats: [], nativeAvailable: true, externalProfileReady: options.externalReady !== false, get ownedFeishuProfile() { return this.externalProfileReady && connection.profile === 'vesivo-owned-v1' && connection.independentStorageAccepted; }, busy: !!options.busy, connectionLabel: '尚未连接', isPending: () => false, call: (...args) => calls.push(args) });
  const root = node('root');
  const renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; },
    patchProp: (target, key, _previous, value) => { target.props[key] = value; },
    insert(child, parent, anchor) { child.parent = parent; const index = parent.children.indexOf(anchor); if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child); },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const Modal = { setup: (_props, { slots }) => () => Vue.h('div', slots.default?.()) };
  const Icon = { setup: () => () => Vue.h('span') };
  const consent = Vue.ref(false);
  const app = renderer.createApp({ components: { Modal, Icon }, setup: () => ({ client, connection, preparationDone: Vue.computed(() => client.ownedFeishuProfile && connection.assetState === 'verified'), identityDone: Vue.computed(() => client.ownedFeishuProfile && connection.identityState === 'verified'), activeFlow: false, cancellableFlow: Vue.computed(() => canCancelFeishuConnection({ connection }) && (['waiting_browser', 'polling'].includes(connection.oauthState) || connection.configState === 'preparing')), archivablePreparation: false, archiveConsent: false, archivePreparation() {}, authDiagnostics: null, diagnosticsLoading: false, diagnosticsError: null, diagnosticEntries: [], readAuthDiagnostics() {}, onDiagnosticsToggle() {}, configLabels: {}, oauthLabels: {}, toolChoices: [], toolCapabilities: [], toolsConsent: false, consent, close() {}, prepare() { if (consent.value && client.externalProfileReady) client.call('connection.prepare', { acceptIndependentStorage: true }); }, manageChats() {}, authorizeTools() {}, formatCredentialTime() {} }), render });
  app.mount(root); t.after(() => app.unmount());
  return { calls, connection, client, consent, text: () => text(root), buttons: () => descendants(root).filter(target => target.kind === 'button') };
}

test('a new configuration offers first connection as the primary action and makes no automatic connection call', t => {
  const f = fixture(t, 'missing');
  assert.deepEqual(f.calls, []);
  const first = f.buttons().find(button => text(button).startsWith('首次连接'));
  assert.ok(first.props.class.includes('vs-primary'));
  assert.ok(!f.buttons().some(button => /恢复以前/.test(text(button))));
  first.props.onClick();
  assert.deepEqual(f.calls, [['connection.start', { mode: 'create' }]]);
});

test('pending local save and recovery states expose only the existing-attempt recovery action', t => {
  for (const state of ['remote_created_local_pending', 'recovery_required']) {
    const f = fixture(t, state);
    assert.deepEqual(f.calls, []);
    assert.ok(!f.buttons().some(button => /首次连接|重新授权/.test(text(button))));
    const restore = f.buttons().find(button => text(button) === '恢复本次独立连接准备');
    assert.ok(restore.props.class.includes('vs-primary'));
    restore.props.onClick();
    assert.deepEqual(f.calls, [['connection.start', { mode: 'restore' }]]);
  }
});

test('first connection retains the native asset and busy barriers across live state changes', async t => {
  const f = fixture(t, 'missing', { connection: { assetState: 'blocked' } });
  const first = () => f.buttons().find(button => text(button).startsWith('首次连接'));
  assert.equal(first(), undefined);
  assert.equal(f.buttons().find(button => text(button) === '准备独立连接环境').props.disabled, true);
  f.connection.assetState = 'verified'; await Vue.nextTick();
  assert.equal(first().props.disabled, false);
  f.client.busy = true; await Vue.nextTick();
  assert.equal(first().props.disabled, true);
  assert.deepEqual(f.calls, []);
});

test('legacy shared state has no restore action and independent preparation cannot start while protection is blocked', async t => {
  const f = fixture(t, 'ready', { externalReady: false, connection: { profile: 'reconnect-required', independentStorageAccepted: false, sharedStorageAccepted: true, identityState: 'verified', readReady: true } });
  assert.deepEqual(f.calls, []);
  assert.match(f.text(), /旧共享接入不会自动恢复/);
  assert.ok(!f.buttons().some(button => /恢复|重新授权|首次连接/.test(text(button))));
  f.consent.value = true; await Vue.nextTick();
  const prepare = () => f.buttons().find(button => text(button) === '准备独立连接环境');
  assert.equal(prepare().props.disabled, true);
  f.client.externalProfileReady = true; await Vue.nextTick();
  assert.equal(prepare().props.disabled, false);
  prepare().props.onClick();
  assert.deepEqual(f.calls, [['connection.prepare', { acceptIndependentStorage: true }]]);
});

test('blocked protection still renders local cancel for the current owned flow and hides it for legacy state', async t => {
  const f = fixture(t, 'preparing', { externalReady: false, connection: { oauthState: 'waiting_browser', sessionId: 'fixture-session' } });
  assert.deepEqual(f.calls, []);
  const cancel = f.buttons().find(button => text(button) === '取消本次引导');
  assert.ok(cancel); assert.ok(!f.buttons().some(button => /打开独立认证窗口|核对授权结果/.test(text(button))));
  cancel.props.onClick(); assert.deepEqual(f.calls, [['connection.cancel', {}]]);
  f.connection.profile = 'reconnect-required'; await Vue.nextTick();
  assert.ok(!f.buttons().some(button => text(button) === '取消本次引导'));
  assert.equal(f.calls.length, 1);
});
