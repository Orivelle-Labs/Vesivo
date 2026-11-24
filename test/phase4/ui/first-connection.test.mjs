import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';

const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
function node(kind, value = '') { return { kind, text: value, props: {}, children: [], parent: null }; }
function fixture(t, configState, options = {}) {
  const calls = [];
  const connection = Vue.reactive({ configState, identityState: 'unverified', assetState: 'verified', scopeMissing: [], oauthState: 'disconnected', refresh: {}, ...options.connection });
  const client = Vue.reactive({ connectionOpen: true, selectedChats: [], nativeAvailable: true, busy: !!options.busy, connectionLabel: '尚未连接', isPending: () => false, call: (...args) => calls.push(args) });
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
  const app = renderer.createApp({ components: { Modal, Icon }, setup: () => ({ client, connection, preparationDone: true, identityDone: false, activeFlow: false, configLabels: {}, oauthLabels: {}, toolChoices: [], toolCapabilities: [], toolsConsent: false, consent: false, close() {}, prepare() {}, manageChats() {}, authorizeTools() {}, formatCredentialTime() {} }), render });
  app.mount(root); t.after(() => app.unmount());
  return { calls, connection, client, buttons: () => descendants(root).filter(target => target.kind === 'button') };
}

test('a new configuration offers first connection as the primary action and makes no automatic connection call', t => {
  const f = fixture(t, 'missing');
  assert.deepEqual(f.calls, []);
  const first = f.buttons().find(button => text(button).startsWith('首次连接'));
  const restore = f.buttons().find(button => text(button) === '恢复以前的本人连接');
  assert.ok(first.props.class.includes('vs-primary'));
  assert.ok(!restore.props.class.includes('vs-primary'));
  first.props.onClick(); restore.props.onClick();
  assert.deepEqual(f.calls, [['connection.start', { mode: 'create' }], ['connection.start', { mode: 'restore' }]]);
});

test('pending local save and recovery states expose only the existing-attempt recovery action', t => {
  for (const state of ['remote_created_local_pending', 'recovery_required']) {
    const f = fixture(t, state);
    assert.deepEqual(f.calls, []);
    assert.ok(!f.buttons().some(button => /首次连接|重新授权/.test(text(button))));
    const restore = f.buttons().find(button => text(button) === '恢复本次连接准备');
    assert.ok(restore.props.class.includes('vs-primary'));
    restore.props.onClick();
    assert.deepEqual(f.calls, [['connection.start', { mode: 'restore' }]]);
  }
});

test('first connection retains the native asset and busy barriers across live state changes', async t => {
  const f = fixture(t, 'missing', { connection: { assetState: 'blocked' } });
  const first = () => f.buttons().find(button => text(button).startsWith('首次连接'));
  assert.equal(first().props.disabled, true);
  f.connection.assetState = 'verified'; await Vue.nextTick();
  assert.equal(first().props.disabled, false);
  f.client.busy = true; await Vue.nextTick();
  assert.equal(first().props.disabled, true);
  assert.deepEqual(f.calls, []);
});
