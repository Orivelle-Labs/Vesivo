import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse, compileScript } from 'vue/compiler-sfc';
import ts from 'typescript';
import { DEFAULT_AGENT_BUDGET } from '../../../shared/agent.ts';
import { modelBudgetDescription } from '../../../client/model-state.ts';

const sfc = parse(readFileSync(new URL('../../../client/components/BudgetFields.vue', import.meta.url), 'utf8'));
assert.deepEqual(sfc.errors, []);
const script = compileScript(sfc.descriptor, { id: 'task_budget_fixture', inlineTemplate: true });
const code = ts.transpileModule(script.content, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
const module = { exports: {} };
const dependencies = { vue: Vue, '../model-state': { modelBudgetDescription } };
new Function('require', 'module', 'exports', code)(name => { assert.ok(Object.hasOwn(dependencies, name), `unexpected budget dependency ${name}`); return dependencies[name]; }, module, module.exports);
const BudgetFields = module.exports.default;

function node(kind, text = '') { return { kind, text, props: {}, children: [], parent: null }; }
function walk(root) { return [root, ...root.children.flatMap(walk)]; }
function fixture(t, budget, prefix = 'policy-budget', disabled = false) {
  const updates = [], props = Vue.reactive({ modelValue: budget, prefix, disabled });
  const renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: text => node('text', text), createComment: text => node('comment', text),
    setText: (target, text) => { target.text = text; }, setElementText: (target, text) => { target.text = text; target.children = []; },
    patchProp: (target, key, _previous, value) => { target.props[key] = value; },
    insert(child, parent, anchor) { child.parent = parent; const index = parent.children.indexOf(anchor); if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child); },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const root = node('root');
  const app = renderer.createApp({ setup: () => () => Vue.h(BudgetFields, { ...props, 'onUpdate:modelValue': value => { updates.push(value); props.modelValue = value; } }) });
  app.mount(root); t.after(() => app.unmount());
  const input = key => walk(root).find(item => item.kind === 'input' && item.props.id === `${prefix}-${key}`);
  const label = key => walk(root).find(item => item.kind === 'label' && item.props.for === `${prefix}-${key}`);
  return { props, updates, input, label };
}

test('legacy settings and policy budgets display eight without changing their persisted fields or usage', t => {
  for (const prefix of ['settings-budget', 'policy-budget']) {
    const original = Object.freeze({ ...DEFAULT_AGENT_BUDGET, maxModelCalls: 2 });
    const usage = Object.freeze({ modelCalls: 2, toolCalls: 1, tokens: 0, writes: 0, unknownTokenReservations: 20000 });
    const policy = Object.freeze({ budget: original, usage, actions: Object.freeze(['create_tasks']) });
    const f = fixture(t, policy.budget, prefix);
    assert.equal(f.input('maxTaskModelCalls').props.value, 8);
    assert.equal(f.label('maxTaskModelCalls').text, '单任务累计推理回合上限');
    assert.equal(f.input('maxModelCalls').props.value, 2, 'the smaller policy limit remains independent');
    assert.equal(f.updates.length, 0, 'opening a form must not save or emit a larger budget');
    assert.equal(Object.hasOwn(original, 'maxTaskModelCalls'), false);
    assert.equal(policy.budget, original);
    assert.equal(policy.usage, usage);
    assert.equal(policy.usage.unknownTokenReservations, 20000);
    assert.deepEqual(policy.actions, ['create_tasks']);
  }
});

test('explicit task limits remain visible with integer input bounds one through twenty-four', t => {
  for (const maxTaskModelCalls of [1, 12, 24]) {
    const f = fixture(t, { ...DEFAULT_AGENT_BUDGET, maxTaskModelCalls });
    const input = f.input('maxTaskModelCalls');
    assert.equal(input.props.value, maxTaskModelCalls);
    assert.equal(input.props.type, 'number');
    assert.equal(input.props.min, 1);
    assert.equal(input.props.max, 24);
    assert.equal(input.props.step, 1);
    assert.ok(Object.hasOwn(input.props, 'required'));
    assert.equal(f.updates.length, 0);
  }
});

test('only explicit input emits a copied task budget and preserves policy and other budget limits', async t => {
  const original = Object.freeze({ ...DEFAULT_AGENT_BUDGET, maxModelCalls: 3, maxWrites: 0, maxTokens: 40000 });
  const f = fixture(t, original);
  for (const maxTaskModelCalls of [1, 24]) {
    f.input('maxTaskModelCalls').props.onInput({ target: { value: String(maxTaskModelCalls) } });
    await Vue.nextTick();
    assert.deepEqual(f.updates.at(-1), { ...original, maxTaskModelCalls });
    assert.notEqual(f.updates.at(-1), original);
    assert.equal(f.input('maxTaskModelCalls').props.value, maxTaskModelCalls);
    assert.equal(f.input('maxModelCalls').props.value, 3);
    assert.equal(f.input('maxWrites').props.value, 0);
  }
  assert.equal(f.updates.length, 2);
  assert.equal(Object.hasOwn(original, 'maxTaskModelCalls'), false);
});

test('the new field follows the existing disabled budget form state', t => {
  const f = fixture(t, { ...DEFAULT_AGENT_BUDGET }, 'settings-budget', true);
  assert.equal(f.input('maxTaskModelCalls').props.disabled, true);
  assert.equal(f.input('maxTaskModelCalls').props.value, 8);
  assert.equal(f.updates.length, 0);
});
