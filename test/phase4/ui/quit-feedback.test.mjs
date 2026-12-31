import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { renderToString } from 'vue/server-renderer';
import { parse } from 'vue/compiler-sfc';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { QUIT_UNCONFIRMED_EVENT, STATE_EVENT, PAUSE_UNCONFIRMED_EVENT } from '../../../shared/ipc.ts';
import { externalActionBlock, feishuReady, canRunAgent } from '../../../client/external-state.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();
const message = '退出尚未确认。新活动已关闭，请稍后再次退出。';

test('actual store accepts only static pause and quit feedback for main, renders the existing banner, releases listeners and handles repeated menu quit feedback', async t => {
  const previousWindow = globalThis.window, registrations = new Map(), calls = [], unlistened = [];
  let sequence = 0, client;
  globalThis.window = { crypto: globalThis.crypto };
  t.after(() => { client?.dispose(); clearMocks(); if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; });
  const snapshot = { schemaVersion: 2, phase: 3, revision: 1, connection: { accountAlias: 'synthetic-account' }, runtime: { paused: true }, preferences: {}, data: {}, chats: [], agent: { enabled: false, tasks: [], memories: [], policies: [], approvals: [] }, localHistory: { used: 7080, frozen: 11200 } };
  mockIPC((command, payload) => {
    if (command === 'plugin:event|listen') { const id = ++sequence; registrations.set(payload.event, { ...payload, id }); return id; }
    if (command === 'plugin:event|unlisten') { unlistened.push(payload.event); return; }
    assert.equal(command, 'vesivo_call'); calls.push(payload.request);
    assert.equal(payload.request.method, 'snapshot');
    return { requestId: payload.request.requestId, revision: 1, ok: true, data: snapshot };
  });
  setActivePinia(createPinia()); client = useClientStore(); client.nativeAvailable = true;
  await client.initialize();
  const registration = registrations.get(QUIT_UNCONFIRMED_EVENT);
  assert.deepEqual(registration.target, { kind: 'WebviewWindow', label: 'main' });
  const emitTo = (label, payload) => {
    if (registration.target.label === label) window.__TAURI_INTERNALS__.runCallback(registration.handler, { event: QUIT_UNCONFIRMED_EVENT, id: registration.id, payload });
  };
  const before = JSON.stringify(client.snapshot);
  emitTo('vesivo-auth-codex', { message }); assert.equal(client.error, null);
  for (const payload of [null, message, [], { message: 1 }, { message: 'private provider diagnostic' }, { message, token: 'synthetic-secret' }, { message, url: 'https://fixture.invalid' }]) {
    emitTo('main', payload); assert.equal(client.error, null);
  }
  emitTo('main', { message }); assert.equal(client.error, message); assert.equal(client.busy, false);
  assert.equal(JSON.stringify(client.snapshot), before, 'feedback does not invent SDK state or change the local ledger');
  const { descriptor, errors } = parse(readFileSync(new URL('../../../client/App.vue', import.meta.url), 'utf8'));
  assert.deepEqual(errors, []);
  const empty = { render: () => null };
  const app = () => Vue.createSSRApp({ components: { Icon: empty, BrandMark: empty, RouterLink: empty, RouterView: empty, ConversationAvatar: empty, ConversationManager: empty, PolicyDialog: empty, AgentDialog: empty, ConnectionDialog: empty, DiagnosticsDialog: empty }, setup: () => ({ client, launching: false, watchCompletions: undefined, updateHint: undefined, updates: { offered: false, version: 'test' }, goToUpdates: () => {}, conversations: false, collectionLabel: "全部暂停", routes: [], displayName: '合成本人', route: { name: 'settings', meta: { title: '设置' } } }), render: Vue.compile(descriptor.template.content) });
  const html = await renderToString(app());
  assert.match(html, /class="vs-error-banner" role="alert"/); assert.ok(html.includes(message));
  client.error = null; emitTo('main', { message }); assert.equal(client.error, message);
  const pause = registrations.get(PAUSE_UNCONFIRMED_EVENT);
  assert.deepEqual(pause.target, { kind: 'WebviewWindow', label: 'main' });
  const pauseFeedback = payload => window.__TAURI_INTERNALS__.runCallback(pause.handler, {
    event: PAUSE_UNCONFIRMED_EVENT, id: pause.id, payload
  });
  client.error = null;
  for (const payload of [null, false, [], { message }, { paused: 1 }, { paused: true, detail: 'not public' }]) {
    pauseFeedback(payload); assert.equal(client.error, null);
  }
  pauseFeedback({ paused: true });
  assert.match(client.error, /尚未确认全部停止.*可能仍在处理来信/);
  assert.ok((await renderToString(app())).includes(client.error));
  pauseFeedback({ paused: false });
  assert.match(client.error, /尚未确认继续活动/);
  assert.deepEqual(calls.map(call => call.method), ['snapshot']);
  assert.equal(JSON.stringify(client.snapshot), before); assert.equal(client.busy, false);
  client.dispose(); await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(unlistened.sort(), [QUIT_UNCONFIRMED_EVENT, STATE_EVENT, PAUSE_UNCONFIRMED_EVENT].sort());
});

test('owned Feishu users can resume manual finite reading without a model while autonomous actions stay blocked', async t => {
  const s = { runtime: { paused: true, activeReads: 0, externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } }, connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, identityState: 'verified', readReady: true }, model: { protocol: 'openai-chat-completions', ready: false }, chats: [], data: { taskCount: 0 }, agent: { enabled: false, tasks: [] }, localHistory: { used: 7080, frozen: 11200 } };
  const before = JSON.stringify(s);
  assert.equal(feishuReady(s), true); assert.equal(canRunAgent(s), false);
  assert.equal(externalActionBlock(s, 'runtime.pause', { paused: false }), null);
  assert.equal(externalActionBlock(s, 'reading.run', {}), null);
  for (const [method, params] of [['agent.configure', { enabled: true }], ['agent.policy.save', { enabled: true }], ['approvals.decide', { decision: 'approve' }], ['agent.takeover', { takenOver: false }]]) assert.ok(externalActionBlock(s, method, params), method);
  assert.equal(JSON.stringify(s), before, 'resuming finite reads does not enable the agent or change usage');
  setActivePinia(createPinia()); const client = useClientStore(); t.after(() => client.dispose()); client.snapshot = s;
  const { descriptor, errors } = parse(readFileSync(new URL('../../../client/App.vue', import.meta.url), 'utf8'));
  assert.deepEqual(errors, []);
  const empty = { render: () => null };
  const shell = async (conversations = false) => {
    const app = Vue.createSSRApp({ components: { Icon: empty, BrandMark: empty, RouterLink: empty, RouterView: empty, ConversationAvatar: empty, ConversationManager: empty, PolicyDialog: empty, AgentDialog: empty, ConnectionDialog: empty, DiagnosticsDialog: empty }, setup: () => ({ client, launching: false, watchCompletions: undefined, updateHint: undefined, updates: { offered: false, version: 'test' }, goToUpdates: () => {}, conversations, routes: [], displayName: '合成本人', route: { name: 'settings', meta: { title: '设置' } } }), render: Vue.compile(descriptor.template.content) });
    return renderToString(app);
  };
  const controlsTemplate = parse(readFileSync(new URL('../../../client/components/OverviewControls.vue', import.meta.url),'utf8')).descriptor.template.content;
  const controls = () => renderToString(Vue.createSSRApp({components:{Icon:empty},setup:()=>({client,locked:false,manage:()=>{}}),render:Vue.compile(controlsTemplate)}));
  assert.match(await controls(), /继续活动/, 'a verified owner can resume from overview without a model');
  for (const conversations of [false,true]) {
    const html = await shell(conversations);
    assert.doesNotMatch(html, /继续活动|收集与处理|vc-switch/);
    assert.match(html, /<footer[^>]*>.*自主代理.*已暂停.*自动收集.*已暂停.*<\/footer>/);
    assert.doesNotMatch(html,/全部停止|数据保存在本机/);
  }
  client.snapshot = { ...s, runtime:{...s.runtime,paused:false,inbox:{}},readGrants:[{scope:'global',automatic:true,decision:'allowed',expiresAtMs:null}] };
  assert.match(await shell(true), /自主代理.*已暂停.*自动收集.*运行中/);
  const updateInbox = error => {
    client.snapshot = { ...client.snapshot, runtime: { ...client.snapshot.runtime, inbox: { error } } };
  };
  updateInbox('部分会话暂时无法读取');
  assert.match(await shell(true), /title="部分会话暂时无法读取".*is-warning.*自动收集.*异常/);
  updateInbox(null);
  const resumed = await shell(true);
  assert.match(resumed, /自动收集.*运行中/);
  assert.doesNotMatch(resumed, /部分会话暂时无法读取/);
  client.snapshot = { ...s, runtime: { ...s.runtime, paused: false, activeReads: 1 } };
  assert.equal(client.runtimeLabel, '正在读取消息');
  client.snapshot = { ...s, runtime: { ...s.runtime, paused: false } };
  assert.equal(client.runtimeLabel, '自主代理未启用');
  client.snapshot = { ...s, runtime: { ...s.runtime, paused: false }, agent: { ...s.agent, enabled: true } };
  assert.equal(client.runtimeLabel, '模型未就绪，代理已停止');
  const ready = { ...client.snapshot, autonomousEnabled:false, model:{protocol:'openai-responses', ready:true, fingerprint:'current'},
    readGrants:[{grantId:'inbox',scope:'global',automatic:true,decision:'allowed',expiresAtMs:null,chatIds:[]}] };
  client.snapshot = ready;
  assert.equal(client.agentState, '待就绪');
  assert.equal(client.runtimeLabel, '暂无可处理的会话，请检查会话设置。');
  client.snapshot = { ...ready, readGrants:[] };
  assert.equal(client.agentState, '待授权');
  assert.equal(client.runtimeLabel, '等待会话授权');
  client.snapshot = { ...ready, agent:{...ready.agent,defaultPolicy:{readGrantId:'inbox',enabled:true,draftOnly:true,modelConsent:true,modelFingerprint:'old'}} };
  assert.equal(client.agentState, '待授权');
  assert.equal(client.runtimeLabel, '等待模型授权');
  for (const connection of [{ ...s.connection, profile: 'reconnect-required', sharedStorageAccepted: true }, { ...s.connection, independentStorageAccepted: false }]) {
    assert.ok(externalActionBlock({ ...s, connection }, 'runtime.pause', { paused: false }));
    assert.ok(externalActionBlock({ ...s, connection }, 'reading.run', {}));
    client.snapshot = { ...s, connection }; assert.doesNotMatch(await controls(), /继续活动/);
  }
});
