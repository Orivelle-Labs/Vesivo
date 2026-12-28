import test from 'node:test';
import assert from 'node:assert/strict';
import { createModelDraftGuard } from '../../../client/model-state.ts';

// ModelSettings itself exercises snapshot changes in owned-model-template.test.mjs.
test('a new draft supersedes prior work and a closed editor never accepts another request', () => {
  const guard = createModelDraftGuard();
  const first = guard.begin(), next = guard.begin();
  assert.equal(guard.accepts(first), false);
  assert.equal(guard.accepts(next), true);
  guard.invalidate();
  assert.equal(guard.accepts(next), false);
  const reopened = guard.begin();
  assert.equal(guard.accepts(reopened), true);
  guard.close();
  assert.equal(guard.accepts(reopened), false);
  assert.equal(guard.accepts(guard.begin()), false);
});
