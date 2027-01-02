import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { surface } from './surface-fixture.mjs';
import { menuStubs } from './component-script-fixture.mjs';
import { parse } from 'vue/compiler-sfc';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { componentScript } from './component-script-fixture.mjs';
import * as model from '../../../client/model-state.ts';
import { createModelLoginFlow } from '../../../client/model-login.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ModelSettings.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
const fingerprint = 'a'.repeat(64), secret = 'synthetic-private-key-path-account-service-never-render';
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
const api = () => ({ protocol: 'openai-responses', endpoint: 'https://model.invalid/v1', model: 'fixture-model', fingerprint,
  keyConfigured: true, keyHint: '••••', ready: true, hardOutputTokenLimit: false, requiresReportedUsage: true });
function node(kind, value = '') {
  const listeners = new Map();
  return { kind, tagName: kind.toUpperCase(), text: value, value: '', defaultValue: '', props: {}, children: [], parent: null,
    get options() { return this.children.filter(item=>item.kind==="option"); },
    getRootNode() { return this.parent ? this.parent.getRootNode() : this; },
    addEventListener(event, listener) { const list = listeners.get(event) ?? []; list.push(listener); listeners.set(event, list); },
    removeEventListener(event, listener) { listeners.set(event, (listeners.get(event) ?? []).filter(item => item !== listener)); },
    fire(event) { for (const listener of listeners.get(event) ?? []) listener({ target: this, currentTarget: this }); },
  };
}

// Actual ModelSettings setup/render, Vue v-model and Pinia call path. Only the
// native IPC port and presentation components are replaced. No initialize(),
// real credential, native process, browser, SDK or network is used.
function fixture(t, saved = api()) {
  const globals = new Map(['window', 'Document', 'ShadowRoot'].map(key => [key, globalThis[key]]));
  globalThis.window = { crypto: globalThis.crypto }; globalThis.Document = class {}; globalThis.ShadowRoot = class {};
  const calls = [], warnings = []; let client, mounted = true, disposed = false;
  const port = { respond: async request => {
    throw Error('unexpected IPC method: ' + request.method);
  } };
  mockIPC(async (command, payload) => {
    assert.equal(command, 'vesivo_call'); const request = JSON.parse(JSON.stringify(payload.request)); calls.push(request);
    return { requestId: request.requestId, revision: client.snapshot.revision, ...await port.respond(request) };
  });
  setActivePinia(createPinia()); client = useClientStore(); client.nativeAvailable = true;
  client.snapshot = { schemaVersion: 2, phase: 3, revision: 7,
    connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, accountAlias: 'fixture-account', identityState: 'verified', readReady: true },
    runtime: { paused: true, externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } }, preferences: {}, data: {}, chats: [], readGrants: [], model: saved,
    agent: { enabled: false, tasks: [], memories: [], policies: [], approvals: [], usage: { modelCalls: 5, unknownTokenReservations: 57833 } },
  };
  const initial = structuredClone(client.snapshot), Icon = { setup: () => () => Vue.h('span') };
  const Modal = { props: ['open'], setup: (props, { slots }) => () => props.open ? Vue.h('div', slots.default?.()) : null };
  const DialogHeader = surface('DialogHeader', Icon);
  const component = componentScript(descriptor, { vue: Vue, 'reka-ui':menuStubs, '../components/ChoiceMenu.vue':{default:Icon}, './Icon.vue': { default: Icon }, './DialogHeader.vue': { default: DialogHeader }, './Modal.vue': { default: Modal },
    '../agent': { dateLabel: () => '合成日期' }, '../model-state': model, '../model-login': { createModelLoginFlow }, '../stores/client': { useClientStore: () => client } });
  let ui;
  const root = node('root'), renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; },
    patchProp: (target, key, _old, value) => { target.props[key] = value; if (['value', 'type', 'checked'].includes(key)) target[key] = value; },
    insert(child, parent, anchor) {
      if (child.parent) { const index = child.parent.children.indexOf(child); if (index >= 0) child.parent.children.splice(index, 1); }
      child.parent = parent; const index = parent.children.indexOf(anchor); if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child);
    },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); child.parent = null; },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const app = renderer.createApp({ components: { Icon, Modal, DialogHeader, ChoiceMenu: Icon, ...menuStubs }, setup(props, context) { ui = component.setup(props, context); return { ...ui }; }, render });
  app.config.warnHandler = message => warnings.push(message); app.mount(root);
  const find = predicate => { const target = descendants(root).find(predicate); assert.ok(target, 'rendered control exists'); return target; };
  const button = label => find(target => target.kind === 'button' && text(target) === label);
  const settle = async () => { await new Promise(resolve => setImmediate(resolve)); await Vue.nextTick(); };
  const click = async label => { const control = button(label); assert.ok(!control.props.disabled, label + ' is enabled'); control.props.onClick(); await Vue.nextTick(); };
  const edit = async (id, value) => { const target = find(item => item.props.id === id); target.value = value; target.fire('input'); await Vue.nextTick(); };
  const unmount = () => { if (mounted) { app.unmount(); mounted = false; } };
  const dispose = () => {
    if (disposed) return; disposed = true; unmount(); client.dispose(); clearMocks();
    for (const [key, value] of globals) { if (value === undefined) delete globalThis[key]; else globalThis[key] = value; }
    assert.deepEqual(warnings, []);
  };
  t.after(dispose);
  return { client, initial, ui, port, calls, text: () => text(root), button, click, edit, settle, unmount, dispose };
}

test('model settings retain only the cost-confirmed test and delete actions, without a local credential probe', async t => {
  for (const saved of [api(), {...api(),keyConfigured:false,ready:false}, {...api(),protocol:'chatgpt'}]) {
    const f = fixture(t, saved);
    assert.doesNotMatch(f.text(), /检查本机密钥|停止等待|密钥可读/);
    assert.equal(f.button('发送测试文本').props.disabled, !saved.ready);
    f.button('删除模型配置');
    if (saved.ready) {
      await f.click('发送测试文本');
      assert.equal(f.ui.dialog.value, 'test');
      assert.equal(f.ui.testConsent.value, false);
      await f.ui.confirmDialog();
    }
    f.dispose();
    assert.deepEqual(f.calls, []);
  }
});

test('validation feedback expires in the editor and banner, with a fresh timeout on retry', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const f = fixture(t);
  f.port.respond = async request => request.method === 'model.list'
    ? { ok:true, data:{manual:false,models:[{id:'fixture-model',name:'fixture-model'}]} }
    : { ok:false, error:{kind:'validation',message:'synthetic details'} };
  await f.click('编辑连接'); await f.edit('model-key',secret); await f.click('测试连接'); await f.settle();
  const save = async () => {
    await f.ui.saveApi(); await Vue.nextTick();
    assert.equal(f.client.error, '请检查输入和配置。');
    assert.match(f.text(), /请检查输入和配置。/);
    assert.doesNotMatch(f.text(), /synthetic details/);
  };
  await save(); t.mock.timers.tick(3900);
  await save(); t.mock.timers.tick(3999);
  assert.equal(f.client.error, '请检查输入和配置。');
  t.mock.timers.tick(1); await Vue.nextTick();
  assert.equal(f.client.error, null);
  assert.doesNotMatch(f.text(), /请检查输入和配置。/);
  await save(); f.client.error = '退出尚未确认。';
  f.client.clearPageFeedback();
  t.mock.timers.tick(4000); await Vue.nextTick();
  assert.equal(f.client.error, '退出尚未确认。');
  assert.doesNotMatch(f.text(), /退出尚未确认/);
});

test('a page change clears visible hints and ignores delayed validation from the old page', async t => {
  const f = fixture(t);
  const failure = { ok:false, error:{kind:'validation',message:'synthetic details'} };
  const save = () => f.client.call('preferences.save', {appearance:'dark',defaultMarker:false});
  f.port.respond = async () => failure;
  await save();
  assert.equal(f.client.error, '请检查输入和配置。');
  f.client.clearPageFeedback();
  assert.equal(f.client.error, null);
  let finish;
  f.port.respond = () => new Promise(resolve => { finish = resolve; });
  const old = save();
  f.client.clearPageFeedback();
  finish(failure); await old;
  assert.equal(f.client.error, null);
});

test('testing and keeping an unchanged API connection never interrupts work or renews consent', async t => {
  const f = fixture(t,{...api(),models:{reply:'fixture-model'}});
  f.port.respond = async request => {
    assert.equal(request.method,'model.list');
    return {ok:true,data:{manual:false,models:[{id:'fixture-model',name:'Fixture'}]}};
  };
  await f.click('编辑连接'); await f.click('测试连接'); await f.settle();
  assert.equal(f.ui.allowSave.value,true);
  assert.ok(!f.button('完成').props.disabled);
  await f.ui.saveApi(); await f.settle();
  assert.equal(f.ui.editing.value,false);
  assert.deepEqual(f.calls.map(item=>item.method),['model.list']);
  assert.equal(f.client.snapshot.model.fingerprint,fingerprint);
  assert.doesNotMatch(f.client.notice ?? '',/授权|审阅|策略/);
});

test('saving and opening delete confirmation make only the intended IPC requests', async t => {
  const f = fixture(t);
  f.port.respond = async request => request.method === 'model.list'
    ? { ok:true, data:{manual:false,models:[{id:'fixture-model',name:'fixture-model'}]} }
    : { ok:true, data:structuredClone(f.client.snapshot) };
  await f.click('编辑连接'); await f.click('测试连接'); await f.settle();
  f.ui.setModel('reply','fixture-model'); await Vue.nextTick();
  const form = descendants(f.button('保存连接').parent.parent).find(item => item.kind === 'form'); assert.ok(form);
  form.props.onSubmit({ preventDefault() {} }); await f.settle();
  await f.click('删除模型配置');
  assert.equal(f.ui.dialog.value, 'delete');
  assert.deepEqual(f.calls.map(item => item.method), ['model.list', 'model.save', 'snapshot']);
  assert.deepEqual(f.calls[1].params.models,{reply:'fixture-model'});
});

test('ordinary snapshot acceptance preserves client-generated request IDs', async t => {
  const f = fixture(t);
  f.port.respond = async () => ({ ok: true, data: { ...structuredClone(f.initial), revision: 8 } });
  await f.client.call('snapshot', {}, {requestId: secret});
  assert.equal(f.client.snapshot.revision, 8);
  assert.equal(f.calls.length, 1);
  assert.match(f.calls[0].requestId, /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/);
  assert.notEqual(f.calls[0].requestId, secret);
});

test('periodic catalog refresh uses the bound saved fingerprint, never drafts or inference, and keeps the last list on failure', async t => {
  const f = fixture(t), {client,ui} = f, interval = 30*60_000;
  client.initialized = true;
  client.snapshot = {...client.snapshot, runtime:{...client.snapshot.runtime, paused:false}};
  const advance = async ms => { client.now+=ms; await f.settle(); };
  let models = ['fixture-model','new'];
  f.port.respond = async () => ({ok:true,data:{manual:false,models:models.map(id=>({id,name:id}))}});
  await f.click('编辑连接'); await f.edit('model-key',secret);
  await advance(interval-1); assert.deepEqual(f.calls,[]);
  await advance(1); assert.equal(f.calls.length,1);
  assert.doesNotMatch(f.text(),/保存连接|测试通过/); assert.equal(ui.showModels.value,false);
  assert.deepEqual(f.calls[0].params,{endpoint:api().endpoint,modelFingerprint:fingerprint,background:true});
  await f.edit('model-key','');await f.click('测试连接');await f.settle();
  assert.match(f.text(),/测试通过 · 2 个可用模型/);
  ui.setModel('reply','new');models.push('another');await advance(interval);
  assert.equal(ui.routes.value.reply,'new');assert.match(f.text(),/测试通过 · 3 个可用模型/);
  f.port.respond=async()=>({ok:false,error:{kind:'network',message:'background error'}});
  client.error='other error';await advance(interval);
  assert.equal(client.error,'other error');assert.match(f.text(),/测试通过 · 3 个可用模型/);
  assert.deepEqual(f.calls.map(r=>r.method),Array(4).fill('model.list'));
  assert.deepEqual(f.calls.map(c=>c.params.background),[true,undefined,true,true]);
  assert.ok(!JSON.stringify(f.calls).includes(secret));
  let finish;f.port.respond=()=>new Promise(resolve=>{finish=resolve});await advance(interval);
  client.snapshot={...client.snapshot,model:null};
  finish({ok:true,data:{manual:false,models:[{id:'stale',name:'stale'}]}});await f.settle();
  await advance(interval);assert.equal(f.calls.length,5);
  assert.equal(client.apiCatalog,null);assert.doesNotMatch(f.text(),/默认模型|保存连接|测试通过/); assert.equal(ui.showModels.value,false);
});
