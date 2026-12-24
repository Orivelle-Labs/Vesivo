import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compile } from 'vue';
import { parse } from 'vue/compiler-sfc';

const source = readFileSync(new URL('../../../client/components/TaskDetails.vue', import.meta.url), 'utf8');
const { descriptor, errors } = parse(source);
assert.deepEqual(errors, []);
function sourceExpression(node) {
  if (node.type === 5 && node.content.content.includes('本人确认的会话事项')) return node.content.content;
  for (const child of node.children ?? []) {
    const found = sourceExpression(child);
    if (found) return found;
  }
}
const expression = sourceExpression(descriptor.template.ast);
assert.ok(expression, 'compile the source label actually used by the task page');
const render = compile(`<span>{{ ${expression} }}</span>`);
const label = taskSource => render({ selected: { source: taskSource } }).children;

test('peer references added to an owner-created task do not imply a new owner confirmation', () => {
  const taskSource = { type: 'owner_gui', messageIds: [] };
  assert.equal(label(taskSource), '你在客户端下达');
  taskSource.messageIds.push('om_fixture_peer_one', 'om_fixture_peer_two');
  assert.equal(label(taskSource), '你在客户端下达');
});

test('an actual owner approval receipt retains the confirmed-conversation label independently of references', () => {
  for (const messageIds of [[], ['om_fixture_peer']]) {
    assert.equal(label({ type: 'owner_gui', messageIds, ownerApprovalId: 'approval_fixture_owner' }), '本人确认的会话事项');
  }
  for (const ownerApprovalId of [undefined, null, '', ' ', false]) {
    assert.equal(label({ type: 'owner_gui', messageIds: ['om_fixture_peer'], ownerApprovalId }), '你在客户端下达');
  }
});

test('message-created tasks keep their conversation provenance', () => {
  assert.equal(label({ type: 'message', messageIds: ['om_fixture_peer'] }), '来源于获准会话');
});
