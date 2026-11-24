import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse, compileScript } from 'vue/compiler-sfc';
import ts from 'typescript';
import * as agent from '../../../client/agent.ts';
import { DEFAULT_AGENT_BUDGET } from '../../../shared/agent.ts';

const WIKI = 'https://fixture.feishu.cn/wiki/node_fixture';
const resolution = { documentId: 'doc_actual_token', sourceUrl: WIKI, sourceType: 'wiki', nodeToken: 'node_fixture', title: 'Synthetic document' };
function deferred() { let resolve; const promise = new Promise(done => { resolve = done; }); return { promise, resolve }; }
const sfc = parse(readFileSync(new URL('../../../client/components/PolicyDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(sfc.errors, []);
const script = compileScript(sfc.descriptor, { id: 'wiki_policy_fixture' });
const code = ts.transpileModule(script.content, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;

async function fixture(t, saved = false) {
  const pending = deferred(), calls = [];
  const client = Vue.reactive({
    busy: false, now: 1, modelReady: true, modelLabel: 'Synthetic model', error: null,
    snapshot: { connection: { accountAlias: 'account_fixture' }, chats: [{ chatId: 'oc_fixture', name: 'Synthetic chat', selected: true }], readGrants: [], model: { fingerprint: 'model_fixture' }, agent: { budget: { ...DEFAULT_AGENT_BUDGET }, policies: saved ? [{ chatId: 'oc_fixture', revoked: false, actions: ['search_documents'], documentSources: { doc_actual_token: WIKI }, disclosureDocumentIds: ['doc_actual_token'], attendeeIds: [], budget: { ...DEFAULT_AGENT_BUDGET } }] : [] } },
    isPending: () => false, notify: () => {}, refresh: async () => {},
    call: async (method, params, options) => { assert.equal(method, 'documents.resolveWiki'); calls.push({ method, params, options }); return pending.promise; },
  });
  const modules = { vue: Vue, '../../shared/agent': { DEFAULT_AGENT_BUDGET }, './Modal.vue': {}, './BudgetFields.vue': {}, '../stores/client': { useClientStore: () => client }, '../agent': agent };
  const module = { exports: {} };
  new Function('require', 'module', 'exports', code)(name => { assert.ok(Object.hasOwn(modules, name), `unexpected component dependency ${name}`); return modules[name]; }, module, module.exports);
  const component = module.exports.default;
  component.render = () => null;
  // An in-memory Vue renderer mounts only the compiled setup; no DOM/native app.
  const renderer = Vue.createRenderer({ createElement: () => ({}), createText: () => ({}), createComment: () => ({}), setText() {}, setElementText() {}, patchProp() {}, insert() {}, remove() {}, parentNode: () => null, nextSibling: () => null });
  const props = Vue.reactive({ open: false, chatId: 'oc_fixture' }), child = Vue.ref();
  const app = renderer.createApp({ setup: () => () => Vue.h(component, { ...props, ref: child, 'onUpdate:open': open => { props.open = open; } }) });
  app.mount({}); t.after(() => app.unmount());
  props.open = true; await Vue.nextTick();
  const state = child.value.$.setupState;
  if (!saved) { state.actions = ['search_documents']; state.documentLinks = WIKI; }
  return { client, props, state, calls, pending };
}

test('saved wiki mapping is labelled saved-only and explicit re-resolution never auto-selects disclosure', async t => {
  const f = await fixture(t, true);
  assert.equal(f.calls.length, 0, 'opening a saved policy does not resolve or request scopes');
  assert.equal(f.state.resolvedWiki, null);
  assert.equal(f.state.savedWikiVisible, true);
  assert.deepEqual(f.state.documentState.sources, { doc_actual_token: WIKI });
  assert.deepEqual([...f.state.disclosed], ['doc_actual_token']);
  f.state.reviewed = true;
  const operation = f.state.resolveWiki();
  assert.deepEqual(f.calls[0].params, { sourceUrl: WIKI, confirm: true });
  assert.equal(f.state.reviewed, false);
  assert.deepEqual([...f.state.disclosed], []);
  f.pending.resolve(resolution); await operation;
  assert.equal(f.state.resolvedWiki.documentId, 'doc_actual_token');
  assert.equal(f.state.savedWikiVisible, false);
  assert.deepEqual([...f.state.disclosed], []);
  assert.equal(f.calls.length, 1, 'resolution does not save policy or apply for platform permissions');
});

test('the actual policy component clears review, resolution and disclosure and ignores stale responses', async t => {
  for (const [name, change] of [
    ['edit links', f => { f.state.documentLinks = WIKI + '?share=changed'; }],
    ['switch account', f => { f.client.snapshot.connection.accountAlias = 'account_other'; }],
    ['close and reopen', async f => { f.state.updateOpen(false); await Vue.nextTick(); f.props.open = true; await Vue.nextTick(); }],
  ]) await t.test(name, async t => {
    const f = await fixture(t);
    const operation = f.state.resolveWiki();
    f.state.reviewed = true; f.state.disclosed = ['doc_actual_token']; f.state.resolvedWiki = resolution;
    await change(f);
    assert.equal(f.state.reviewed, false);
    assert.equal(f.state.resolvedWiki, null);
    assert.deepEqual([...f.state.disclosed], []);
    assert.equal(f.calls[0].options.isCurrent(), false);
    f.pending.resolve(resolution); await operation;
    assert.equal(f.state.resolvedWiki, null);
    assert.deepEqual([...f.state.disclosed], []);
  });
});
