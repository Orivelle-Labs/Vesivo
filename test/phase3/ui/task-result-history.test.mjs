import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';

const source = readFileSync(new URL('../../../client/components/TaskDetails.vue', import.meta.url), 'utf8');
const { descriptor, errors } = parse(source);
assert.deepEqual(errors, []);
function findResultCard(node) {
  if (node.type === 1 && node.props.some(prop => prop.type === 7 && prop.name === 'if' && prop.exp?.content === 'selected.result')) return node;
  for (const child of node.children ?? []) {
    const found = findResultCard(child);
    if (found) return found;
  }
}
const card = findResultCard(descriptor.template.ast);
assert.ok(card, 'compile the saved-result card actually used by the task page');
const render = Vue.compile(card.loc.source);
const notice = '最新进展见上方执行步骤。';
const savedResult = Object.freeze({ summary: '合成的此前说明', evidence: Object.freeze({ platformMessageId: 'fixture_message', operationId: 'fixture_operation' }) });

function node(kind, text = '') { return { kind, text, children: [], parent: null }; }
function text(root) { return root.text + root.children.map(text).join(''); }
function fixture(t, status, result = savedResult) {
  const selected = Vue.reactive({ status, result });
  let received;
  const ResultView = {
    props: ['value'],
    setup(props) { return () => { received = props.value; return Vue.h('div', props.value.summary); }; },
  };
  const renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; },
    patchProp() {},
    insert(child, parent, anchor) { child.parent = parent; const index = parent.children.indexOf(anchor); if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child); },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const root = node('root');
  const app = renderer.createApp({ components: { ResultView }, setup: () => ({ selected }), render });
  app.mount(root); t.after(() => app.unmount());
  return { selected, text: () => text(root), result: () => received };
}

test('running and waiting tasks identify a saved result as earlier information', t => {
  for (const status of ['running', 'waiting_owner', 'waiting_information', 'queued', 'paused', 'failed', 'unknown', 'cancelled']) {
    const f = fixture(t, status);
    assert.ok(f.text().includes('此前保存的说明'), status);
    assert.ok(f.text().includes(notice), status);
    assert.ok(!f.text().includes('结果与依据'), status);
    assert.ok(f.text().includes(savedResult.summary), 'keep the earlier explanation visible');
    assert.equal(f.result(), savedResult, 'forward the complete saved result without rewriting evidence');
  }
});

test('completed tasks retain the result title and original result with evidence', t => {
  const f = fixture(t, 'completed');
  assert.ok(f.text().includes('结果与依据'));
  assert.ok(!f.text().includes('此前保存的说明'));
  assert.ok(!f.text().includes(notice));
  assert.equal(f.result(), savedResult);
  assert.equal(f.result().evidence, savedResult.evidence);
});

test('a live task status change updates only the saved-result framing', async t => {
  const f = fixture(t, 'completed');
  for (const status of ['waiting_owner', 'running', 'waiting_information', 'completed']) {
    f.selected.status = status;
    await Vue.nextTick();
    assert.ok(f.text().includes(status === 'completed' ? '结果与依据' : '此前保存的说明'));
    assert.equal(f.text().includes(notice), status !== 'completed');
    assert.equal(f.result(), savedResult);
    assert.equal(f.selected.result, savedResult);
  }
});

test('tasks without a saved result do not gain a historical-result card', t => {
  for (const status of ['running', 'waiting_owner', 'waiting_information', 'completed']) {
    const f = fixture(t, status, null);
    assert.equal(f.text(), '');
    assert.equal(f.result(), undefined);
  }
});
