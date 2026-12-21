import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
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
const fingerprint = 'a'.repeat(64), replacementFingerprint = 'b'.repeat(64), secret = 'synthetic-private-key-path-account-service-never-render';
const unconfirmed = '未确认密钥可读。未发送模型请求。';
const text = target => target.text + target.children.map(text).join('');
const descendants = target => [target, ...target.children.flatMap(descendants)];
const api = () => ({ protocol: 'openai-responses', endpoint: 'https://model.invalid/v1', model: 'fixture-model', fingerprint,
  keyConfigured: true, keyHint: '••••', ready: true, hardOutputTokenLimit: true, requiresReportedUsage: true });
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
    if (request.method === 'model.credential.check') return { ok: true, data: { status: 'readable' } };
    if (request.method === 'model.credential.cancel') return { ok: true, data: { status: 'stopping' } };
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
  const component = componentScript(descriptor, { vue: Vue, 'reka-ui':menuStubs, '../components/ChoiceMenu.vue':{default:Icon}, './Icon.vue': { default: Icon }, './Modal.vue': { default: Modal },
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
  const app = renderer.createApp({ components: { Icon, Modal, ChoiceMenu: Icon, ...menuStubs }, setup(props, context) { ui = component.setup(props, context); return { ...ui }; }, render });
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
  return { client, initial, ui, port, calls, text: () => text(root), button, click, edit, settle, unmount, dispose,
    check: () => click('检查本机密钥'), stop: () => click('停止等待') };
}

test('explicit check reads only the active saved API fingerprint and never sends an unsaved key or model request', async t => {
  const f = fixture(t); assert.deepEqual(f.calls, []);
  await f.click('编辑连接'); await f.edit('model-key', secret); await f.edit('model-endpoint', 'https://draft.invalid/v1'); assert.doesNotMatch(f.text(), /测试通过|保存连接/); assert.equal(f.ui.showModels.value,false);
  assert.deepEqual(f.calls, []); const before = JSON.stringify(f.client.snapshot);
  await f.check(); await f.settle();
  assert.equal(f.calls.length, 1); assert.equal(f.calls[0].method, 'model.credential.check');
  assert.deepEqual(f.calls[0].params, { modelFingerprint: fingerprint, confirmLocalAccess: true }); assert.equal(f.calls[0].expectedRevision, 7);
  assert.equal(JSON.stringify(f.calls).includes(secret), false); assert.equal(JSON.stringify(f.client.snapshot), before);
  assert.match(f.text(), /本机密钥可读。尚未验证 API 连通性、密钥有效性或模型权限/);
  assert.match(f.text(), /不读取输入框草稿/); assert.doesNotMatch(f.text(), /始终允许/); assert.equal(f.client.notice, null);
});

test('missing, inactive, malformed or unavailable saved API metadata cannot start a check', async t => {
  for (const saved of [null, { ...api(), keyConfigured: false }, { ...api(), fingerprint: secret },
    { protocol: 'codex-app-server', fingerprint, model: 'codex-model', ready: false, profile: 'reconnect-required', instructionSources: [] }]) {
    const f = fixture(t, saved); f.ui.selectMode('api'); await Vue.nextTick();
    if (!saved || saved.protocol === 'codex-app-server') assert.doesNotMatch(f.text(), /检查本机密钥/);
    else assert.equal(f.button('检查本机密钥').props.disabled, true);
    await f.ui.checkCredential(); assert.deepEqual(f.calls, []); f.dispose();
  }
  const f = fixture(t); f.client.nativeAvailable = false; await Vue.nextTick();
  assert.equal(f.button('检查本机密钥').props.disabled, true); await f.ui.checkCredential(); assert.deepEqual(f.calls, []);
});

test('pending check blocks duplicates but allows one targeted stop while the global store is busy', async t => {
  const f = fixture(t); let finish;
  f.port.respond = request => request.method === 'model.credential.check' ? new Promise(resolve => { finish = resolve; }) : Promise.resolve({ ok: true, data: { status: 'stopping' } });
  await f.check(); assert.equal(f.client.busy, true); assert.equal(f.button('检查本机密钥').props.disabled, true);
  await f.ui.checkCredential(); assert.equal(f.calls.length, 1); assert.equal(f.button('停止等待').props.disabled, false);
  await f.stop(); await f.settle(); await f.ui.stopCredentialCheck();
  assert.deepEqual(f.calls.map(item => item.method), ['model.credential.check', 'model.credential.cancel']);
  assert.deepEqual(f.calls[1].params, { checkRequestId: f.calls[0].requestId });
  assert.equal(f.button('检查本机密钥').props.disabled, true); assert.match(f.text(), /系统可能仍在读取/);
  finish({ ok: true, data: { status: 'readable' } }); await f.settle();
  assert.doesNotMatch(f.text(), /本机密钥可读/); assert.match(f.text(), /后续结果将忽略/); assert.equal(f.calls.length, 2);
  assert.deepEqual(f.client.snapshot, f.initial);
});

test('saved configuration, account or tab changes cancel once, clear output and reject late successes and errors', async t => {
  const changes = [f => f.ui.selectMode('chatgpt'),
    f => { f.client.snapshot = { ...f.client.snapshot, model: { ...api(), fingerprint: replacementFingerprint } }; },
    f => { f.client.snapshot = { ...f.client.snapshot, model: { ...api(), endpoint: 'https://replacement.invalid/v1' } }; },
    f => { f.client.snapshot = { ...f.client.snapshot, model: null }; },
    f => { f.client.snapshot = { ...f.client.snapshot, connection: { ...f.client.snapshot.connection, accountAlias: 'replacement-account' } }; }];
  for (const [index, change] of changes.entries()) {
    const f = fixture(t); let finish;
    f.port.respond = request => request.method === 'model.credential.check' ? new Promise(resolve => { finish = resolve; }) : Promise.resolve({ ok: true, data: { status: 'stopping' } });
    await f.check(); change(f); await f.settle();
    assert.equal(f.ui.credentialMessage.value, null); assert.equal(f.calls.length, 2); assert.equal(f.calls[1].params.checkRequestId, f.calls[0].requestId);
    if (index === 1 || index === 2) { assert.match(f.text(), /后续结果将忽略/); assert.doesNotMatch(f.text(), /正在读取本机密钥/); }
    finish(index % 2 ? { ok: false, error: { kind: 'auth', message: secret } } : { ok: true, data: { status: 'readable' } }); await f.settle();
    assert.equal(f.ui.credentialMessage.value, null); assert.equal(f.client.error, null); assert.equal(f.calls.length, 2); f.dispose();
  }
});

test('unmounting sends only the matching stop and ignores a late error without initializing native services', async t => {
  const f = fixture(t); let finish;
  f.port.respond = request => request.method === 'model.credential.check' ? new Promise(resolve => { finish = resolve; }) : Promise.resolve({ ok: true, data: { status: 'not_active' } });
  await f.check(); f.unmount(); await f.settle();
  assert.deepEqual(f.calls.map(item => item.method), ['model.credential.check', 'model.credential.cancel']);
  assert.equal(f.calls[1].params.checkRequestId, f.calls[0].requestId);
  finish({ ok: false, error: { kind: 'auth', message: secret } }); await f.settle(); assert.equal(f.client.error, null);
  assert.equal(f.ui.credentialMessage.value, null); assert.equal(f.client.initialized, false);
});

test('only closed check results render fixed text; extra fields, raw errors and snapshot-shaped payloads are rejected', async t => {
  const f = fixture(t), before = JSON.stringify(f.client.snapshot);
  for (const reason of ['timeout', 'stopped', 'item_not_found', 'user_cancelled', 'interaction_not_allowed', 'auth_failed', 'unavailable', 'configuration_changed', 'job_failed']) {
    f.port.respond = async () => ({ ok: true, data: { status: 'unconfirmed', reason } }); await f.check(); await f.settle();
    assert.equal(typeof f.ui.credentialMessage.value, 'string'); assert.match(f.ui.credentialMessage.value, /未发送模型请求/);
    assert.doesNotMatch(f.text(), /本机密钥可读/);
  }
  const injected = { ...structuredClone(f.initial), revision: 999, model: { ...api(), model: secret } };
  const getter = {}; Object.defineProperty(getter, 'status', { enumerable: true, get() { throw Error(secret); } });
  for (const data of [secret, null, {}, [], { status: 'readable', key: secret }, { status: 'unconfirmed', reason: 'timeout', error: secret },
    { status: secret }, { status: 'unconfirmed', reason: secret }, injected, { snapshot: injected }, getter]) {
    f.port.respond = async () => ({ ok: true, data }); await f.check(); await f.settle();
    assert.equal(f.ui.credentialMessage.value, unconfirmed); assert.doesNotMatch(f.text(), new RegExp(secret)); assert.equal(JSON.stringify(f.client.snapshot), before);
  }
  f.port.respond = async () => ({ ok: false, error: { kind: 'conflict', message: secret } }); await f.check(); await f.settle();
  assert.equal(f.ui.credentialMessage.value, unconfirmed); assert.equal(f.client.error.includes(secret), false);
  assert.ok(f.calls.every(item => item.method === 'model.credential.check')); assert.equal(JSON.stringify(f.client.snapshot), before);
});

test('invalid stop acknowledgement stays unconfirmed and cannot inject a snapshot or resurrect a late result', async t => {
  const f = fixture(t); let finish;
  f.port.respond = request => request.method === 'model.credential.check' ? new Promise(resolve => { finish = resolve; }) : Promise.resolve({ ok: true, data: { status: 'stopping', snapshot: { ...f.initial, revision: 999 }, error: secret } });
  await f.check(); await f.stop(); await f.settle();
  assert.match(f.text(), /停止等待尚未确认/); assert.doesNotMatch(f.text(), new RegExp(secret)); assert.deepEqual(f.client.snapshot, f.initial);
  finish({ ok: true, data: { status: 'readable' } }); await f.settle(); assert.doesNotMatch(f.text(), /本机密钥可读/);
  assert.equal(f.calls.length, 2);
});

test('validation feedback expires in the editor and banner, with a fresh timeout on retry', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const f = fixture(t);
  f.port.respond = async request => request.method === 'model.list'
    ? { ok:true, data:{manual:false,models:[{id:'fixture-model',name:'fixture-model'}]} }
    : { ok:false, error:{kind:'validation',message:'synthetic details'} };
  await f.click('编辑连接'); await f.click('测试连接'); await f.settle();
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

test('save and delete intents clear earlier local results without starting another check', async t => {
  const f = fixture(t);
  f.port.respond = async request => request.method === 'model.list'
    ? { ok:true, data:{manual:false,models:[{id:'fixture-model',name:'fixture-model'}]} }
    : { ok:true, data:{status:'readable'} };
  await f.click('编辑连接'); await f.click('测试连接'); await f.settle(); await f.check(); await f.settle(); assert.match(f.text(), /本机密钥可读/);
  f.port.respond = async request => {
    assert.ok(['model.save', 'snapshot'].includes(request.method)); return { ok: true, data: structuredClone(f.client.snapshot) };
  };
  const form = descendants(f.button('保存连接').parent.parent).find(item => item.kind === 'form'); assert.ok(form);
  form.props.onSubmit({ preventDefault() {} }); assert.equal(f.ui.credentialMessage.value, null); await f.settle();
  assert.deepEqual(f.calls.map(item => item.method), ['model.list', 'model.credential.check', 'model.save', 'snapshot']);
  f.port.respond = async () => ({ ok: true, data: { status: 'readable' } }); await f.check(); await f.settle();
  await f.click('删除模型配置'); assert.equal(f.ui.credentialMessage.value, null);
  assert.equal(f.calls.filter(item => item.method === 'model.credential.check').length, 2);
});

test('store announces its generated request id before dispatch and preserves ordinary snapshot acceptance', async t => {
  const f = fixture(t); let announced;
  f.port.respond = async request => { assert.equal(announced, request.requestId); return { ok: true, data: { status: 'readable' } }; };
  await f.client.call('model.credential.check', { modelFingerprint: fingerprint, confirmLocalAccess: true }, { requestId: secret, onRequestId: id => { announced = id; } });
  assert.match(announced, /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/); assert.notEqual(announced, secret);
  f.port.respond = async () => ({ ok: true, data: { ...structuredClone(f.initial), revision: 8 } });
  await f.client.call('snapshot', {}); assert.equal(f.client.snapshot.revision, 8); assert.equal(f.calls.length, 2);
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
