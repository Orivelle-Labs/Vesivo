import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, symlinkSync, rmSync } from 'node:fs';
import { resolve, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fixtureBinding } from '../fixtures/fixture-adapter.mjs';

// The override permits independent review before the main implementation is merged.
const reviewRoot = process.env.VESIVO_REVIEW_ROOT || fileURLToPath(new URL('../..', import.meta.url));
const { ROOT, requireReadPermit, validateSelection, validateReadRunPermit, buildSendPlan, validatePlan, privatePath } = await import(pathToFileURL(resolve(reviewRoot, 'tools/phase1.mjs')));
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
  const discovered = { accountKey: bindingKey(profile.binding), items: selected.map(chat => ({
    ...chat, chatMode: chat.chatType,
    ...(chat.chatType === 'p2p' ? { p2pTargetType: 'user', p2pTargetId: 'ou_fixturePeer' } : {}),
  })) };
  return { profile, selected, discovered };
}

function readRunInputs() {
  const { profile } = inputs();
  Object.assign(profile.readPermit, { maxPollCycles: 6, minPollIntervalMs: 10_000, maxMessagesPerChatPerCycle: 200 });
  return { profile, options: { cycles: 6, intervalMs: 10_000, pageSize: 20, maxPages: 10 } };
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
  assert.doesNotThrow(() => validateSelection(profile, selected, discovered));
  for (const value of [undefined, null, 0, -1, Number.NaN, 1.5, Math.floor(Date.now() / 1000) + 60]) {
    const changed = { ...profile, readPermit: { ...profile.readPermit, historyStartSec: value } };
    assert.throws(() => validateSelection(changed, selected, discovered));
  }
  const older = structuredClone(selected);
  older[0].historyStartSec--;
  assert.throws(() => validateSelection(profile, older, discovered));
});

test('read-run authorization accepts the exact owner limits and a one-cycle history baseline', () => {
  const { profile, options } = readRunInputs();
  assert.doesNotThrow(() => validateReadRunPermit(profile, options));
  assert.doesNotThrow(() => validateReadRunPermit(profile, { ...options, cycles: 1 }));
});

test('read-run authorization rejects globally legal settings that exceed the owner-approved limits', () => {
  const { profile, options } = readRunInputs();
  for (const fields of [{ cycles: 7 }, { intervalMs: 9999 }, { maxPages: 11 }]) {
    assert.throws(() => validateReadRunPermit(profile, { ...options, ...fields }), undefined, JSON.stringify(fields));
  }
});

test('read-run authorization fails closed when any required owner limit is missing or invalid', () => {
  const { profile, options } = readRunInputs();
  for (const key of ['maxPollCycles', 'minPollIntervalMs', 'maxMessagesPerChatPerCycle']) {
    for (const value of [undefined, null, 0, -1, 1.5, Number.NaN, Number.MAX_SAFE_INTEGER + 1, '6']) {
      const changed = { ...profile, readPermit: { ...profile.readPermit, [key]: value } };
      assert.throws(() => validateReadRunPermit(changed, options), undefined, `${key}=${String(value)}`);
    }
  }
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

test('phase-one group selection accepts only an observed ordinary group mode', () => {
  const { profile, selected, discovered } = inputs();
  assert.doesNotThrow(() => validateSelection(profile, selected, discovered));
  for (const fields of [
    { chatMode: 'topic' }, { chatMode: 'unknown' }, { chatMode: undefined },
    { chatMode: null }, { chatMode: 'p2p' }, { chatType: 'p2p' },
  ]) {
    const changed = structuredClone(discovered);
    Object.assign(changed.items.find(c => c.chatId === 'fixture-chat-group'), fields);
    assert.throws(() => validateSelection(profile, selected, changed), undefined, JSON.stringify(fields));
  }
});

test('phase-one private selection requires observed p2p mode and an identified user peer', () => {
  const { profile, selected, discovered } = inputs();
  for (const fields of [
    { chatMode: 'topic' }, { chatMode: 'group' }, { chatMode: 'unknown' }, { chatMode: undefined },
    { chatType: 'group' }, { p2pTargetType: 'bot' }, { p2pTargetType: 'app' },
    { p2pTargetType: 'unknown' }, { p2pTargetType: undefined },
    { p2pTargetId: undefined }, { p2pTargetId: null }, { p2pTargetId: '' }, { p2pTargetId: '   ' },
    { p2pTargetId: 'cli_fixtureApp' },
  ]) {
    const changed = structuredClone(discovered);
    Object.assign(changed.items.find(c => c.chatId === 'fixture-chat-p2p'), fields);
    assert.throws(() => validateSelection(profile, selected, changed), undefined, JSON.stringify(fields));
  }
});

test('selection-supplied metadata cannot override unsupported or missing observed conversation metadata', () => {
  const { profile, selected, discovered } = inputs();
  const forgedSelection = selected.map(chat => ({
    ...chat, chatMode: chat.chatType, p2pTargetType: 'user', p2pTargetId: 'ou_fixtureClaimedPeer',
  }));
  for (const [chatId, fields] of [
    ['fixture-chat-group', { chatMode: 'topic' }],
    ['fixture-chat-group', { chatMode: undefined }],
    ['fixture-chat-p2p', { p2pTargetType: 'bot' }],
    ['fixture-chat-p2p', { p2pTargetType: undefined, p2pTargetId: undefined }],
  ]) {
    const changed = structuredClone(discovered);
    Object.assign(changed.items.find(c => c.chatId === chatId), fields);
    assert.throws(() => validateSelection(profile, forgedSelection, changed));
  }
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
