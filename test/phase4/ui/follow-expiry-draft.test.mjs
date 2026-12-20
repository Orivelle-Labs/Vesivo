import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { compileTemplate, parse } from 'vue/compiler-sfc';
import ts from 'typescript';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { componentScript } from './component-script-fixture.mjs';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/pages/ConversationManager.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const template = compileTemplate({ source: descriptor.template.content, id: 'follow-expiry-fixture', filename: 'ConversationManager.vue',
  compilerOptions: { expressionPlugins: ['typescript'] } });
assert.deepEqual(template.errors, []);
const templateModule = {};
new Function('require', 'exports', ts.transpileModule(template.code, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS } }).outputText)(
  name => { assert.equal(name, 'vue'); return Vue; }, templateModule);
const { render } = templateModule;
const future = '2099-01-02T10:30', later = '2099-01-03T11:45';
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
function node(kind, value = '') {
  const listeners = new Map();
  return { kind, tagName: kind.toUpperCase(), text: value, value: '', defaultValue: '', validity: { badInput: false }, props: {}, children: [], parent: null,
    getRootNode() { return this.parent ? this.parent.getRootNode() : this; },
    addEventListener(event, listener) { const list = listeners.get(event) ?? []; list.push(listener); listeners.set(event, list); },
    removeEventListener(event, listener) { listeners.set(event, (listeners.get(event) ?? []).filter(item => item !== listener)); },
    fire(event) { for (const listener of listeners.get(event) ?? []) listener({ target: this, currentTarget: this }); },
  };
}
const chat = (chatId, name, expiresAtMs = null) => ({ chatId, name, chatType: 'group', selectable: true,
  selected: true, paused: false, marker: false, actions: { read_context: true }, decision: 'allowed', permissionRevision: 1, expiresAtMs });

// Actual page setup/render, Vue's native v-model directive and Pinia IPC path.
// Only presentation components and the in-memory native port are substituted.
// No store.initialize(), browser, native process, profile, credentials or network.
function fixture(t, expiry = null) {
  const savedGlobals = new Map(['window', 'Document', 'ShadowRoot'].map(key => [key, globalThis[key]]));
  globalThis.window = { crypto: globalThis.crypto };
  globalThis.Document = class {};
  globalThis.ShadowRoot = class {};
  const calls = [], warnings = [], port = { respond: () => { throw Error('unexpected IPC'); } }; let client;
  mockIPC(async (command, payload) => {
    assert.equal(command, 'vesivo_call');
    const request = JSON.parse(JSON.stringify(payload.request)); calls.push(request);
    return { requestId: request.requestId, revision: client.snapshot.revision, ...await port.respond(request) };
  });
  setActivePinia(createPinia()); client = useClientStore(); client.nativeAvailable = true; client.conversationPanel = { kind: 'directory' };
  client.snapshot = { schemaVersion: 2, phase: 3, revision: 7,
    connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, accountAlias: 'synthetic-account', identityState: 'verified', readReady: true },
    runtime: { paused: true, sleeping: false, externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } },
    preferences: {}, data: { bodyCount: 0 }, chats: [chat('chat-a', '合成会话 A', expiry), chat('chat-b', '合成会话 B', new Date(later).getTime())],
    readGrants: [], model: null, agent: { enabled: false, tasks: [], memories: [], policies: [], approvals: [] },
  };
  const Icon = { setup: () => () => Vue.h('span') };
  const EmptyState = { setup: () => () => null };
  const Modal = { props: ['open'], setup: (props, { slots }) => () => props.open ? Vue.h('div', slots.default?.()) : null };
  const Toggle = { props: ['modelValue', 'label', 'disabled'], emits: ['update:modelValue'], setup: (props, { emit }) => () => Vue.h('button', {
    'aria-label': props.label, disabled: props.disabled, onClick: () => emit('update:modelValue', !props.modelValue),
  }, props.label) };
  const component = componentScript(descriptor, { vue: Vue, '../components/Icon.vue': { default: Icon }, '../components/Toggle.vue': { default: Toggle },
    '../components/Modal.vue': { default: Modal }, '../components/EmptyState.vue': { default: EmptyState }, '../components/FocusDialog.vue': { default: EmptyState }, '../components/PolicyDialog.vue': { default: EmptyState }, '../components/ConversationAvatar.vue': { default: EmptyState },
    '../agent': { actionLabels: {}, tokenUsageLabels: () => [] }, '../stores/client': { useClientStore: () => client },
  });
  const root = node('root'), renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; },
    patchProp: (target, key, _old, value) => { target.props[key] = value; if (['value', 'type', 'checked'].includes(key)) target[key] = value; },
    insert(child, parent, anchor) {
      if (child.parent) { const index = child.parent.children.indexOf(child); if (index >= 0) child.parent.children.splice(index, 1); }
      child.parent = parent; const index = parent.children.indexOf(anchor);
      if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child);
    },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); child.parent = null; },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const app = renderer.createApp({ components: { Icon, Toggle, Modal, EmptyState, FocusDialog: EmptyState, PolicyDialog: EmptyState, ConversationAvatar: EmptyState },
    setup: (props, context) => ({ ...component.setup(props, context) }), render });
  app.config.warnHandler = message => warnings.push(message); app.mount(root);
  const find = predicate => { const target = descendants(root).find(predicate); assert.ok(target, 'rendered control exists'); return target; };
  const button = label => find(target => target.kind === 'button' && (target.props['aria-label'] === label || text(target) === label));
  const input = () => find(target => target.props.id === 'action-expiry');
  const click = async label => { const target = button(label); assert.ok(!target.props.disabled, 'control is enabled'); target.props.onClick(); await Vue.nextTick(); };
  const settle = async () => { await new Promise(resolve => setImmediate(resolve)); await Vue.nextTick(); };
  const edit = async (value, event = 'input') => {
    const target = input(); assert.ok(!target.props.disabled); target.value = value;
    target.fire(event);
    for (const handler of [target.props['on' + event[0].toUpperCase() + event.slice(1)]].flat().filter(Boolean)) handler({ target, currentTarget: target });
    await Vue.nextTick();
  };
  const snapshot = (id, patch) => {
    const value = structuredClone(client.snapshot); value.revision++;
    Object.assign(value.chats.find(item => item.chatId === id), patch);
    value.chats.find(item => item.chatId === id).permissionRevision++;
    return value;
  };
  t.after(() => {
    app.unmount(); client.dispose(); clearMocks();
    for (const [key, value] of savedGlobals) { if (value === undefined) delete globalThis[key]; else globalThis[key] = value; }
    assert.deepEqual(warnings, []);
  });
  return { client, calls, port, input, edit, click, settle, snapshot, find,
    select: async name => {
      const groups = find(item => item.kind === 'button' && item.props.class?.includes('vs-tab') && text(item).startsWith('群聊'));
      if (!groups.props['aria-pressed']) { groups.props.onClick(); await Vue.nextTick(); }
      const target = find(item => item.kind === 'button' && item.props.class?.includes('vs-chat-choice') && text(item).includes(name));
      target.props.onClick(); await Vue.nextTick();
    },
    save: () => click('保存读取设置与期限'),
  };
}

test('an unfollowed expired conversation requires an explicit future expiry and saves follow paused', async t => {
  const expired = new Date('2000-01-02T10:30').getTime(), f = fixture(t, expired);
  f.client.snapshot = f.snapshot('chat-a', { selected: false, paused: true, decision: 'expired' });
  await f.select('合成会话 A');
  assert.equal(f.input().props.disabled, false, 'expired_unfollowed_expiry_must_be_editable');
  assert.equal(f.find(target => target.props['aria-label'] === '排除此会话').props.disabled, true);
  assert.deepEqual(f.calls, []);
  await f.edit(''); await f.click('保存并解除排除'); await f.settle();
  assert.deepEqual(f.calls, []); assert.ok(f.client.error.includes('未来到期时间'));
  assert.equal(f.client.snapshot.chats[0].expiresAtMs, expired);
  await f.edit('2000-01-02T10:30'); await f.click('保存并解除排除'); await f.settle();
  assert.deepEqual(f.calls, []);
  await f.edit(future, 'change');
  const read = f.find(target => target.kind === 'input' && target.props.type === 'checkbox');
  assert.equal(read.props.disabled, false); read.checked = false; read.fire('change'); await Vue.nextTick();
  assert.deepEqual(f.calls, []); assert.equal(f.client.snapshot.chats[0].selected, false);
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.click('保存并解除排除'); await f.settle();
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].method, 'chats.update');
  assert.deepEqual(f.calls[0].params, { chatId: 'chat-a', selected: true, paused: true, marker: false,
    actions: { read_context: false }, expiresAtMs: new Date(future).getTime(), decision: 'allowed' });
  assert.equal(f.calls[0].expectedRevision, 8);
  assert.equal(f.client.snapshot.chats[0].selected, true); assert.equal(f.client.snapshot.chats[0].paused, true);
  assert.equal(f.client.snapshot.runtime.paused, true); assert.equal(f.client.snapshot.agent.enabled, false);
  assert.deepEqual(f.client.snapshot.readGrants, []);
});

test('pending pause reply preserves an entered expiry without silently submitting the draft', async t => {
  const f = fixture(t); await f.select('合成会话 A'); let finish;
  f.port.respond = () => new Promise(resolve => { finish = resolve; });
  await f.click('暂停这个会话'); await f.edit(future);
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].params.expiresAtMs, null);
  assert.equal(f.calls[0].params.paused, true); assert.equal(f.calls[0].expectedRevision, 7);
  finish({ ok: true, data: f.snapshot('chat-a', { paused: true }) }); await f.settle();
  assert.equal(f.input().value, future);
  assert.equal(f.client.snapshot.chats[0].paused, true); assert.equal(f.calls.length, 1);
});

test('clearing an expiry remains an unsaved draft across a permission update and saves null only on click', async t => {
  const f = fixture(t, new Date(future).getTime()); await f.select('合成会话 A'); await f.edit('');
  f.client.snapshot = f.snapshot('chat-a', { marker: true }); await Vue.nextTick();
  assert.equal(f.input().value, ''); assert.deepEqual(f.calls, []);
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.save(); await f.settle();
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].params.expiresAtMs, null);
  assert.equal(f.client.snapshot.chats[0].expiresAtMs, null);
});

test('explicit successful save uses the confirmed snapshot and resumes clean snapshot synchronization', async t => {
  const f = fixture(t); await f.select('合成会话 A'); await f.edit(future);
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', { ...request.params, expiresAtMs: new Date(later).getTime() }) });
  await f.save(); await f.settle();
  assert.equal(f.calls[0].params.expiresAtMs, new Date(future).getTime());
  assert.equal(f.calls[0].params.decision, 'allowed'); assert.deepEqual(f.calls[0].params.actions, { read_context: true });
  assert.equal(f.input().value, later); assert.ok(f.client.notice.includes('会话设置已保存'));
  f.client.snapshot = f.snapshot('chat-a', { expiresAtMs: null }); await Vue.nextTick();
  assert.equal(f.input().value, ''); assert.equal(f.calls.length, 1);
});

test('failed save preserves the draft and reports no successful save, including a later unrelated revision', async t => {
  const f = fixture(t); await f.select('合成会话 A'); await f.edit(future);
  f.port.respond = async () => ({ ok: false, error: { kind: 'storage', message: 'private synthetic diagnostic' } });
  await f.save(); await f.settle();
  assert.equal(f.client.notice, null); assert.equal(f.client.error, '无法安全保存本机数据，请检查存储权限。');
  f.client.snapshot = f.snapshot('chat-a', { marker: true }); await Vue.nextTick();
  assert.equal(f.input().value, future); assert.equal(f.client.snapshot.chats[0].expiresAtMs, null); assert.equal(f.calls.length, 1);
});

test('editing during an explicit save keeps the newer draft until a separate successful save', async t => {
  const f = fixture(t); await f.select('合成会话 A'); await f.edit(future); let finish;
  f.port.respond = () => new Promise(resolve => { finish = resolve; });
  await f.save(); await f.edit(later);
  finish({ ok: true, data: f.snapshot('chat-a', f.calls[0].params) }); await f.settle();
  assert.equal(f.input().value, later); assert.equal(f.client.snapshot.chats[0].expiresAtMs, new Date(future).getTime());
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.save(); await f.settle();
  assert.equal(f.calls.length, 2); assert.equal(f.calls[1].params.expiresAtMs, new Date(later).getTime());
  assert.equal(f.calls[1].expectedRevision, 8); assert.equal(f.input().value, later);
});

test('switching conversations loads their saved expiry and an earlier save reply cannot replace another draft', async t => {
  const f = fixture(t); await f.select('合成会话 A'); await f.edit(future); let finish;
  f.port.respond = () => new Promise(resolve => { finish = resolve; }); await f.save();
  await f.select('合成会话 B'); assert.equal(f.input().value, later); await f.edit('');
  finish({ ok: true, data: f.snapshot('chat-a', f.calls[0].params) }); await f.settle();
  assert.equal(f.input().value, '');
  await f.select('合成会话 A'); assert.equal(f.input().value, future);
  await f.select('合成会话 B'); assert.equal(f.input().value, later); assert.equal(f.calls.length, 1);
});

test('change-committed expiry survives unpausing and is sent by the separate explicit save', async t => {
  const f = fixture(t); f.client.snapshot = f.snapshot('chat-a', { paused: true }); await f.select('合成会话 A');
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.edit(future, 'change'); assert.equal(f.input().value, future);
  await f.click('暂停这个会话'); await f.settle(); await f.save(); await f.settle();
  assert.equal(f.calls.length, 2); assert.equal(f.calls[0].params.paused, false);
  assert.equal(f.calls[0].params.expiresAtMs, null, 'pause uses only the saved permission; it must not approve the draft');
  assert.equal(f.calls[1].params.expiresAtMs, new Date(future).getTime());
  assert.equal(f.client.snapshot.chats[0].expiresAtMs, new Date(future).getTime());
});

test('pause and save capture the actual committed control value even without a model input event', async t => {
  const f = fixture(t); f.client.snapshot = f.snapshot('chat-a', { paused: true }); await f.select('合成会话 A');
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  // Native control value/blur and rendered button events, never direct draft-ref assignment.
  // This is a synthetic event boundary, not a claim about the observed WebKit trace.
  await f.edit(future, 'blur'); await f.click('暂停这个会话'); await f.settle();
  assert.equal(f.input().value, future); assert.equal(f.calls[0].params.expiresAtMs, null);
  await f.edit(later, 'blur'); await f.save(); await f.settle();
  assert.equal(f.calls[1].params.expiresAtMs, new Date(later).getTime());
});

test('an existing saved expiry is preserved by unpause and save without an expiry edit', async t => {
  const f = fixture(t, new Date(future).getTime()); f.client.snapshot = f.snapshot('chat-a', { paused: true }); await f.select('合成会话 A');
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.click('暂停这个会话'); await f.settle(); await f.save(); await f.settle();
  assert.deepEqual(f.calls.map(request => request.params.expiresAtMs), [new Date(future).getTime(), new Date(future).getTime()]);
});

test('change-committed clearing stays nullable and only the explicit save removes the stored expiry', async t => {
  const f = fixture(t, new Date(future).getTime()); f.client.snapshot = f.snapshot('chat-a', { paused: true }); await f.select('合成会话 A');
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  await f.edit('', 'change'); await f.click('暂停这个会话'); await f.settle(); await f.save(); await f.settle();
  assert.deepEqual(f.calls.map(request => request.params.expiresAtMs), [new Date(future).getTime(), null]);
  assert.equal(f.client.snapshot.chats[0].expiresAtMs, null);
});

test('an incomplete native date does not silently save null after unpausing', async t => {
  const f = fixture(t); f.client.snapshot = f.snapshot('chat-a', { paused: true }); await f.select('合成会话 A');
  f.port.respond = async request => ({ ok: true, data: f.snapshot('chat-a', request.params) });
  f.input().validity.badInput = true; await f.edit('', 'change');
  await f.click('暂停这个会话'); await f.settle(); await f.save(); await f.settle();
  assert.equal(f.calls.length, 1, 'an invalid expiry must not produce a save request');
  assert.equal(f.calls[0].params.paused, false, 'the original pause action remains available');
  assert.equal(f.client.notice, null); assert.match(f.client.error, /完整填写.*清空/);
});
