import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import * as model from '../../../client/model-state.ts';

const now = 1_800_000_000_000;
const source = { path: 'builtin:vesivo-codex-instructions:v1', sha256: 'a'.repeat(64) };
const inspection = { profile: 'vesivo-isolated-local-auth-v1', authenticationSource: { kind: 'local-codex-auth', readOnly: true }, installationId: 'fixture-installation', executablePath: '/controlled/codex-code', version: 'fixture-version', authState: 'chatgpt', compatible: true, models: [{ id: 'fixture-model', name: '合成模型', isDefault: true }], instructionSources: [source], inspectionId: 'fixture-proof', expiresAtMs: now + 30000, reason: null };
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ModelSettings.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);

// Evaluate the actual script with an in-memory store, then render the actual
// template in Node. No native API, browser, SDK or global profile is loaded.
function fixture(t, saved = null) {
  const calls = [], disposers = [], scope = Vue.effectScope();
  const client = Vue.reactive({ snapshot: { model: saved, connection: { accountAlias: 'fixture-account' } }, now, nativeAvailable: true, externalProfileReady: true, busy: false, error: null,
    get modelReady() { return model.modelReady(this.snapshot.model); }, modelLabel: '合成模型', isPending: () => false,
    call: async (method, params) => { calls.push({ method, params }); if (method === 'model.codex.detect') return { installations: [{ installationId: inspection.installationId, displayName: '合成程序', executablePath: inspection.executablePath }] }; if (method === 'model.codex.inspect') return structuredClone(inspection); return {}; },
    refresh: async () => {}, notify: () => {},
  });
  const Modal = { props: ['open'], setup: props => () => props.open ? Vue.h('div') : null }, Icon = { setup: () => () => Vue.h('span') };
  const modules = { vue: { ...Vue, onBeforeUnmount: callback => disposers.push(callback) }, './Modal.vue': { default: Modal }, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../agent': { dateLabel: () => '合成到期' }, '../model-state': model };
  const component = componentScript(descriptor, modules);
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const html = () => renderToString(Vue.createSSRApp({ components: { Modal, Icon }, setup: () => ({ ...ui }), render: Vue.compile(descriptor.template.content) }));
  t.after(() => { for (const dispose of disposers) dispose(); scope.stop(); });
  return { client, calls, ui, html };
}

test('legacy shared saved state renders as reconnect-required without SDK calls or its historical instruction path', async t => {
  const f = fixture(t, { protocol: 'codex-app-server', ready: true, installationId: 'fixture-installation', executablePath: inspection.executablePath, version: 'old-fixture', model: 'fixture-model', instructionSources: [{ path: '/controlled/AGENTS.md', sha256: 'b'.repeat(64) }] });
  const html = await f.html();
  assert.match(html, /旧 Codex 接入需重新核对/); assert.match(html, /需核对本机鉴权/); assert.doesNotMatch(html, /\/controlled\/AGENTS\.md/);
  assert.equal(f.client.modelReady, false); assert.deepEqual(f.calls, []);
});

test('actual model component consumes native builtin metadata and saves only after explicit rules consent', async t => {
  const f = fixture(t); f.ui.selectMode('codex');
  await f.ui.detectCodex(); f.ui.inspectConsent.value = true; await f.ui.inspectCodex();
  const html = await f.html();
  assert.match(html, /builtin:vesivo-codex-instructions:v1/); assert.match(html, /规则版本：v1/); assert.match(html, new RegExp(source.sha256));
  assert.match(html, /只读.*本机.*鉴权/); assert.doesNotMatch(html, /为 Vesivo 独立登录|打开独立认证窗口/); assert.doesNotMatch(html, /允许.*本机全局指令影响推理/);
  assert.equal(f.ui.saveCodexAllowed.value, false);
  f.ui.acceptVesivoRules.value = true; assert.equal(f.ui.saveCodexAllowed.value, true);
  await f.ui.saveCodex();
  assert.deepEqual(f.calls.map(x => x.method), ['model.codex.detect', 'model.codex.inspect', 'model.saveCodex']);
  assert.deepEqual(f.calls.at(-1).params, { inspectionId: 'fixture-proof', model: 'fixture-model', acceptLocalInstructions: true });
  assert.equal(f.ui.saveCodexAllowed.value, false);
});
