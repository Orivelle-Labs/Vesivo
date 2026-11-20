import test from 'node:test';
import assert from 'node:assert/strict';
import { newAcceptanceReport, validateAcceptance, REQUIREMENTS } from '../../tools/acceptance.mjs';
import { FixtureAdapter, fixtureMessage, fixtureError } from '../fixtures/fixture-adapter.mjs';

test('honest initial report validates format but cannot pass the completion gate', () => {
  const report = newAcceptanceReport();
  assert.equal(validateAcceptance(report).ok, true);
  const gate = validateAcceptance(report, { gate: true });
  assert.equal(gate.ok, false);
  assert.equal(gate.gatePassed, false);
  assert.ok(gate.errors.some(e => e.includes('auth_identity')));
});

test('a real requirement cannot be replaced with simulated or dry-run evidence', () => {
  for (const type of ['local_simulation', 'dry_run']) {
    const report = newAcceptanceReport();
    report.cases.find(c => c.id === 'auth_identity').validationType = type;
    assert.ok(validateAcceptance(report).errors.some(e => e.includes('cannot substitute')));
  }
});

test('all necessary cases are mandatory and cannot be duplicated', () => {
  const missing = newAcceptanceReport();
  missing.cases.pop();
  assert.ok(validateAcceptance(missing).errors.some(e => e.includes('missing required case')));
  const duplicate = newAcceptanceReport();
  duplicate.cases.push({ ...duplicate.cases[0] });
  assert.ok(validateAcceptance(duplicate).errors.some(e => e.includes('duplicate case')));
  assert.ok(REQUIREMENTS.length >= 20);
});

test('passed execution requires version, observed results and evidence', () => {
  const report = newAcceptanceReport();
  report.cases[0].status = 'passed';
  const errors = validateAcceptance(report).errors.join('\n');
  assert.match(errors, /locked CLI version/);
  assert.match(errors, /observed result/);
  assert.match(errors, /concrete evidence/);
});

test('complete status is rejected while real execution or review remains pending', () => {
  const report = newAcceptanceReport();
  report.status = 'complete';
  assert.ok(validateAcceptance(report).errors.some(e => e.includes('complete cannot be claimed')));
});

test('raw identifiers and credential-bearing fields are rejected', () => {
  for (const mutate of [
    report => { report.note = 'oc_12345678abcdef'; },
    report => { report.access_token = 'fixture-secret'; },
    report => { report.cases[0].bindingAlias = 'ou_12345678abcdef'; },
  ]) {
    const report = newAcceptanceReport(); mutate(report);
    assert.ok(validateAcceptance(report).errors.some(e => e.startsWith('privacy:')));
  }
});

test('public evidence pointers cannot reference raw private data or traverse paths', () => {
  for (const path of ['../other.json', '/outside.json', '.local/raw.json']) {
    const report = newAcceptanceReport();
    report.cases[0].evidence.push({ kind: 'public', path, summary: 'Simulated pointer' });
    assert.ok(validateAcceptance(report).errors.some(e => e.includes('public evidence must')));
  }
});

test('malformed evidence and findings return diagnostics rather than throwing', () => {
  const report = newAcceptanceReport();
  report.cases.find(c => c.id === 'send_p2p').evidence = 'invalid';
  report.cases.find(c => c.id === 'send_p2p').status = 'passed';
  report.review.findings = {};
  assert.doesNotThrow(() => validateAcceptance(report));
  assert.equal(validateAcceptance(report).ok, false);
});

test('readback sender/chat evidence alone cannot stand in for reply relation evidence', () => {
  const report = newAcceptanceReport();
  report.cli.version = '1.0.100';
  const c = report.cases.find(c => c.id === 'reply_group');
  Object.assign(c, { status: 'passed', cliVersion: '1.0.100', bindingAlias: 'account-01', chatAlias: 'group-01', actualResult: 'Schema-test-only fabricated object; never retained as real evidence.',
    authorization: { reference: 'approval-01', scopeSummary: 'Test-only checker object' },
    evidence: [{ kind: 'private_ref', path: 'private://checker-only/readback', summary: 'Test-only pointer' }],
    verification: { platformAccepted: true, readbackVerified: true, senderVerified: true, chatVerified: true, messageAlias: 'message-01' },
  });
  assert.ok(validateAcceptance(report).errors.some(e => e.includes('verified relation')));
});

test('pending execution cannot contain an actual success result', () => {
  const report = newAcceptanceReport();
  report.cases[0].actualResult = 'Passed';
  assert.ok(validateAcceptance(report).errors.some(e => e.includes('must not claim')));
});

test('simulated pagination preserves equal-time messages and excludes exact range boundaries', async () => {
  const adapter = new FixtureAdapter({ messages: [
    fixtureMessage('start-boundary', 1000), fixtureMessage('same-a', 1500),
    fixtureMessage('same-b', 1500), fixtureMessage('end-boundary', 2000),
  ] });
  const params = { chatId: 'fixture-chat-p2p', startTimeSec: 1, endTimeSec: 2, pageSize: 1 };
  const first = await adapter.listMessages(params);
  assert.deepEqual(first.data.items.map(m => m.messageId), ['same-a']);
  assert.equal(first.data.hasMore, true);
  const second = await adapter.listMessages({ ...params, pageToken: first.data.nextPageToken });
  assert.deepEqual(second.data.items.map(m => m.messageId), ['same-b']);
  assert.equal(second.data.hasMore, false);
  const invalid = await adapter.listMessages({ ...params, startTimeSec: 1.5 });
  assert.equal(invalid.kind, 'validation');
});

test('simulated snapshot pagination and subsequent overlap expose additions', async () => {
  let inserted = false;
  const adapter = new FixtureAdapter({ messages: [fixtureMessage('one', 1500), fixtureMessage('two', 1600)], onListPage: (_params, fixture) => {
    if (!inserted) { fixture.messages.push(fixtureMessage('late', 1700)); inserted = true; }
  } });
  const params = { chatId: 'fixture-chat-p2p', startTimeSec: 1, endTimeSec: 2, pageSize: 1 };
  const first = await adapter.listMessages(params);
  const next = await adapter.listMessages({ ...params, pageToken: first.data.nextPageToken });
  assert.deepEqual(next.data.items.map(m => m.messageId), ['two']);
  assert.equal(next.data.hasMore, false);
  const overlap = await adapter.listMessages({ ...params, pageSize: 50 });
  assert.equal(overlap.data.items.length, 3);
});

test('simulated faults remain distinct and structured', async () => {
  const adapter = new FixtureAdapter();
  for (const kind of ['network', 'permission', 'auth', 'rate_limit', 'unknown']) {
    adapter.queue('listMessages', fixtureError(kind, kind === 'rate_limit' ? { retryAfterMs: 25 } : {}));
    const result = await adapter.listMessages({});
    assert.equal(result.ok, false); assert.equal(result.kind, kind);
    if (kind === 'rate_limit') assert.equal(result.retryAfterMs, 25);
  }
  adapter.queue('sendText', fixtureError('unknown', { resultUnknown: true }));
  const result = await adapter.sendText({ chatId: 'fixture-chat-p2p', text: 'Fixture', uuid: 'fixture-uuid' });
  assert.equal(result.resultUnknown, true);
  assert.equal(adapter.messages.length, 0);
});

test('simulated sends preserve original relation, same UUID and self identity', async () => {
  const adapter = new FixtureAdapter({ messages: [fixtureMessage('original', 1500)] });
  const params = { messageId: 'original', text: 'Fixture with "quotes"\nand $(shell) `literal`', uuid: 'fixture-uuid' };
  const reply = await adapter.replyText(params);
  const repeated = await adapter.replyText(params);
  assert.equal(reply.data.message.messageId, repeated.data.message.messageId);
  assert.equal(reply.data.message.parentId, 'original');
  assert.equal(reply.data.message.chatId, 'fixture-chat-p2p');
  assert.equal(reply.data.message.sender.id, adapter.binding.userOpenId);
  const readback = await adapter.getMessage({ messageId: reply.data.message.messageId });
  assert.deepEqual(readback.data.message, reply.data.message);
  assert.equal(adapter.messages.length, 2);
});

test('simulated dry-run never appends a message or consumes an idempotency key', async () => {
  const adapter = new FixtureAdapter();
  const params = { chatId: 'fixture-chat-p2p', text: 'Fixture', uuid: 'fixture-uuid', dryRun: true };
  assert.equal((await adapter.sendText(params)).data.dryRun, true);
  assert.equal(adapter.messages.length, 0);
  assert.equal(adapter.uuidMessages.size, 0);
});
