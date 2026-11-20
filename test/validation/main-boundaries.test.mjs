import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, symlinkSync, rmSync } from 'node:fs';
import { resolve, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fixtureBinding } from '../fixtures/fixture-adapter.mjs';

// The override permits independent review before the main implementation is merged.
const reviewRoot = process.env.VESIVO_REVIEW_ROOT || fileURLToPath(new URL('../..', import.meta.url));
const { ROOT, requireReadPermit, validateSelection, buildSendPlan, validatePlan, privatePath } = await import(pathToFileURL(resolve(reviewRoot, 'tools/phase1.mjs')));
const { bindingKey } = await import(pathToFileURL(resolve(reviewRoot, 'src/contracts.js')));

function inputs() {
  const historyStartSec = Math.floor(Date.now() / 1000) - 600;
  const selected = [
    { chatId: 'fixture-chat-p2p', chatType: 'p2p', historyStartSec },
    { chatId: 'fixture-chat-group', chatType: 'group', historyStartSec },
  ];
  const profile = {
    binding: { ...fixtureBinding },
    readPermit: {
      approvedBy: 'user', authorizationRef: 'approval-fixture', approvedAt: new Date(Date.now() - 1000).toISOString(),
      allowKeychainWrites: true, allowTokenRefresh: true, allowIdentityRead: true,
      allowChatDiscovery: true, historyStartSec, selectedChatIds: selected.map(c => c.chatId), accountKey: bindingKey(fixtureBinding),
    },
  };
  return { profile, selected, discovered: { accountKey: bindingKey(profile.binding), items: structuredClone(selected) } };
}

test('read permission rejects incomplete, expired, invalid and future approval dates', () => {
  const { profile } = inputs();
  assert.equal(requireReadPermit(profile).approvedBy, 'user');
  for (const fields of [
    { allowKeychainWrites: false }, { allowTokenRefresh: false }, { allowIdentityRead: false },
    { approvedAt: 'invalid' }, { approvedAt: new Date(Date.now() + 3600_000).toISOString() },
    { expiresAt: 'invalid' }, { expiresAt: new Date(Date.now() - 3600_000).toISOString() },
  ]) {
    assert.throws(() => requireReadPermit({ ...profile, readPermit: { ...profile.readPermit, ...fields } }), undefined, JSON.stringify(fields));
  }
});

test('selected history cannot exceed an explicit approved positive time boundary', () => {
  const { profile, selected, discovered } = inputs();
  assert.equal(validateSelection(profile, selected, discovered), selected);
  for (const value of [undefined, null, 0, -1, Number.NaN, 1.5, Math.floor(Date.now() / 1000) + 60]) {
    const changed = { ...profile, readPermit: { ...profile.readPermit, historyStartSec: value } };
    assert.throws(() => validateSelection(changed, selected, discovered));
  }
  const older = structuredClone(selected);
  older[0].historyStartSec--;
  assert.throws(() => validateSelection(profile, older, discovered));
});

test('conversation selection requires exact stable IDs and matching discovery binding', () => {
  const { profile, selected, discovered } = inputs();
  const otherBinding = { ...profile.binding, tenantId: 'fixture-other-tenant' };
  assert.throws(() => requireReadPermit({ ...profile, binding: otherBinding }));
  assert.throws(() => validateSelection(profile, selected, { ...discovered, accountKey: bindingKey(otherBinding) }));
  assert.throws(() => validateSelection({ ...profile, readPermit: { ...profile.readPermit, selectedChatIds: [selected[0].chatId] } }, selected, discovered));
  assert.throws(() => validateSelection({ ...profile, readPermit: { ...profile.readPermit, selectedChatIds: selected.map(c => c.chatId).join(',') } }, selected, discovered));
  const notDiscovered = { ...discovered, items: discovered.items.slice(0, 1) };
  assert.throws(() => validateSelection(profile, selected, notDiscovered));
});

test('approved send plan binds account, count, original reply target and exact content digest', () => {
  const { profile, selected } = inputs();
  const plan = buildSendPlan(profile, selected);
  const originalDigest = validatePlan(plan, profile, selected);
  assert.equal(plan.operations.length, 4);
  assert.throws(() => validatePlan(plan, { ...profile, binding: { ...profile.binding, userOpenId: 'fixture-other-user' } }, selected));
  const changedText = structuredClone(plan);
  changedText.operations[0].text += ' Additional content';
  assert.notEqual(validatePlan(changedText, profile, selected), originalDigest);
  const crossChatReply = structuredClone(plan);
  crossChatReply.operations[1].parentOperationId = crossChatReply.operations[2].operationId;
  assert.throws(() => validatePlan(crossChatReply, profile, selected));
  assert.throws(() => validatePlan({ ...plan, maxWrites: 5 }, profile, selected));
});

test('private files cannot escape through traversal or symlinks into tracked repository paths', () => {
  assert.throws(() => privatePath('../outside.json'));
  mkdirSync(resolve(ROOT, '.local'), { recursive: true });
  const dir = mkdtempSync(resolve(ROOT, '.local/test-review-boundary-'));
  try {
    // Create only a project-internal link; never write to the escaping destination.
    symlinkSync(ROOT, resolve(dir, 'redirect'), 'dir');
    const target = `${relative(ROOT, dir)}/redirect/fixture-private-probe.json`;
    assert.throws(() => privatePath(target), /escap|private/i);
    symlinkSync(resolve(ROOT, 'fixture-nonexistent-directory'), resolve(dir, 'dangling'), 'dir');
    assert.throws(() => privatePath(`${relative(ROOT, dir)}/dangling/private.json`));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
