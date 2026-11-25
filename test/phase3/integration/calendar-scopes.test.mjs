import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fixtureAdapter, ok } from '../../phase2/fixtures.mjs';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../../', import.meta.url));
const [{ ClientService }, { AgentTools }] = await Promise.all([
  import(pathToFileURL(resolve(productRoot, 'src/client/service.mjs'))),
  import(pathToFileURL(resolve(productRoot, 'src/client/agent-tools.mjs'))),
]);
const READ = ['im:chat:read', 'im:message', 'im:message.p2p_msg:get_as_user', 'im:message.group_msg:get_as_user'];
const REPLY = 'im:message.send_as_user', DOCUMENTS = 'docx:document:readonly';
const METADATA = 'calendar:calendar:read', AVAILABILITY = 'calendar:calendar.free_busy:read';
const EVENT_READ = 'calendar:calendar.event:read', CREATE = 'calendar:calendar.event:create', INVITE = 'calendar:calendar.event:update';
const READONLY = 'calendar:calendar:readonly', FULL = 'calendar:calendar';
const now = () => Date.parse('2026-11-24T10:00:00Z');
const sameScopes = (actual, expected) => assert.deepEqual([...actual].sort(), [...new Set(expected)].sort());

async function authorize(t, currentScopes, capabilities) {
  const parent = resolve('.local/phase3-test');
  mkdirSync(parent, { recursive: true, mode: 0o700 });
  const dataDir = mkdtempSync(resolve(parent, 'calendar-scopes-'));
  const fixture = fixtureAdapter({ now, scopes: currentScopes });
  const logins = [];
  let service;
  t.after(async () => { await service?.shutdown(); rmSync(dataDir, { recursive: true, force: true }); });
  service = new ClientService({
    dataDir, environment:syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic-managed/lark-cli', adapterFactory: fixture.factory, now,
    // Exercise the production ConnectionDriver parser/allowlist, never a process.
    runner: async ({ args, binaryPath }) => {
      assert.equal(binaryPath, '/synthetic-managed/lark-cli');
      assert.deepEqual(args.slice(0, 5), ['auth', 'login', '--no-wait', '--json', '--scope']);
      assert.equal(args.length, 6);
      const scopes = args[5].split(' ');
      logins.push(scopes);
      fixture.state.scopes = [...scopes];
      return { exitCode: 0, stderr: '', stdout: JSON.stringify({
        event: 'authorization_complete', user_open_id: 'ou_fixture_owner', user_name: 'Synthetic owner',
        granted: scopes, missing: [], refresh_token_issued: true, expires_at: new Date(now() + 3600000).toISOString(),
      }) };
    },
  });
  const call = async (method, params = {}) => {
    const reply = await service.handle({ requestId: randomUUID(), method, params, expectedRevision: service.revision });
    assert.equal(reply.ok, true, JSON.stringify(reply));
  };
  service.driver.configuredDpop=()=> 'required'; await call('connection.prepare', { acceptIndependentStorage: true });
  await call('connection.start', { mode: 'restore' });
  await call('connection.confirmIdentity');
  sameScopes(service.snapshot().connection.scopeGranted, currentScopes);
  await call('connection.authorizeTools', { capabilities, confirm: true });
  await service.settle();
  assert.equal(logins.length, 1, 'one explicit consent must reach the managed login runner');
  const snapshot = service.snapshot();
  assert.equal(snapshot.connection.identityState, 'verified');
  assert.equal(snapshot.connection.readReady, true);
  assert.equal(snapshot.runtime.paused, true);
  assert.equal(snapshot.agent.enabled, false);
  assert.equal(fixture.state.reads.length, 0);
  assert.equal(fixture.state.writes, 0);
  return { requested: logins[0], saved: snapshot.connection.scopeGranted };
}

test('new calendar consent requests granular scopes and retains existing reply, document and message-read grants', async t => {
  const current = [...READ, REPLY, DOCUMENTS];
  const expected = [...current, METADATA, AVAILABILITY, CREATE, EVENT_READ, INVITE];
  const result = await authorize(t, current, ['calendar_read', 'calendar_create', 'calendar_invite']);
  sameScopes(result.requested, expected);
  sameScopes(result.saved, expected);
  assert.equal(result.requested.includes(READONLY), false);
  assert.equal(result.requested.includes(FULL), false);
});

test('tool consent preserves legacy grants and requests only capabilities not already covered', async t => {
  const cases = [
    { name: 'readonly covers metadata and availability', current: [READONLY], capabilities: ['calendar_read'], missing: [] },
    { name: 'readonly plus existing writes covers all requested calendar capabilities', current: [READONLY, CREATE, INVITE], capabilities: ['calendar_read', 'calendar_create', 'calendar_invite'], missing: [] },
    { name: 'full legacy grant covers all requested calendar capabilities', current: [FULL], capabilities: ['calendar_read', 'calendar_create', 'calendar_invite'], missing: [] },
    { name: 'readonly does not imply event creation', current: [READONLY], capabilities: ['calendar_create'], missing: [CREATE] },
    { name: 'existing granular metadata and event reads do not imply availability or creation', current: [METADATA, EVENT_READ], capabilities: ['calendar_read', 'calendar_create'], missing: [AVAILABILITY, CREATE] },
  ];
  for (const c of cases) await t.test(c.name, async t => {
    const current = [...READ, REPLY, ...c.current], expected = [...current, ...c.missing];
    const result = await authorize(t, current, c.capabilities);
    sameScopes(result.requested, expected);
    sameScopes(result.saved, expected);
  });
});

const calendarArgs = {
  calendarId: 'fixture@group.calendar.feishu.cn', summary: 'Synthetic scope-bound meeting',
  startTime: '2026-11-25T10:00:00+08:00', endTime: '2026-11-25T10:30:00+08:00',
  timeZone: 'Asia/Shanghai', attendeeIds: [],
};
function calendarFixture(t, scopes) {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  const calls = [];
  const policy = {
    policyId: 'policy_fixture', version: 1, accountKey: 'account_fixture', chatId: 'oc_fixture',
    enabled: true, revoked: false, takenOver: false, expiresAtMs: now() + 60000,
    modelConsent: true, modelFingerprint: 'model_fixture', actions: ['calendar_read', 'calendar_create', 'calendar_invite'],
    calendarId: calendarArgs.calendarId, attendeeIds: [],
  };
  const context = {
    accountKey: policy.accountKey, binding: { userOpenId: 'ou_fixture_owner' }, verified: true,
    paused: false, sleeping: false, model: { fingerprint: policy.modelFingerprint },
    chats: [{ chatId: policy.chatId, selected: true, selectable: true, paused: false, decision: 'allowed', expiresAtMs: null }],
    scopeGranted: [...scopes],
  };
  const ctx = {
    task: { taskId: 'task_fixture', accountKey: policy.accountKey, chatId: policy.chatId },
    policy, operationId: 'operation_fixture', signal: new AbortController().signal,
    assertAuthorized() {},
  };
  const adapter = {
    async getCalendar({ calendarId }) { calls.push('metadata'); assert.equal(calendarId, calendarArgs.calendarId); return ok({ type: 'primary', role: 'owner' }); },
    async freeBusy({ userId }) { calls.push('availability'); assert.equal(userId, 'ou_fixture_owner'); return ok({ busy: [] }); },
    async createEvent() { calls.push('create'); return ok({ eventId: 'event_fixture' }); },
    async getEvent() {
      calls.push('event-read');
      return ok({ eventId: 'event_fixture', summary: calendarArgs.summary, startTimeSec: Date.parse(calendarArgs.startTime) / 1000,
        endTimeSec: Date.parse(calendarArgs.endTime) / 1000, timeZone: calendarArgs.timeZone, endTimeZone: calendarArgs.timeZone });
    },
    async listAttendees() { calls.push('attendee-read'); return ok({ attendees: [], hasMore: false, nextPageToken: null }); },
    async inviteAttendees() { assert.fail('This fixture does not authorize invitation side effects'); },
  };
  const tools = new AgentTools({ db, adapter, messages: {}, store: () => null, context: () => context, now });
  return { tools, ctx, context, calls };
}
const permission = error => error?.kind === 'permission';

test('availability needs both calendar metadata and free-busy grants before any adapter lookup', async t => {
  for (const c of [
    { name: 'free-busy alone cannot read metadata', scopes: [AVAILABILITY] },
    { name: 'metadata alone cannot read free-busy', scopes: [METADATA] },
  ]) await t.test(c.name, async t => {
    const f = calendarFixture(t, c.scopes);
    await assert.rejects(f.tools.calendar_free_busy(calendarArgs, f.ctx), permission);
    assert.deepEqual(f.calls, []);
  });
  await t.test('both granular reads allow owner-primary availability', async t => {
    const f = calendarFixture(t, [METADATA, AVAILABILITY]);
    const result = await f.tools.calendar_free_busy(calendarArgs, f.ctx);
    assert.equal(result.ok, true);
    assert.equal(result.data.scope, 'owner_primary_availability_only');
    assert.deepEqual(f.calls, ['metadata', 'availability']);
  });
});

test('event creation independently gates metadata and free-busy before dispatching a write', async t => {
  for (const c of [
    { name: 'missing metadata stops before getCalendar', scopes: [CREATE, EVENT_READ, AVAILABILITY], calls: [] },
    { name: 'metadata cannot replace free-busy', scopes: [CREATE, EVENT_READ, METADATA], calls: ['metadata'] },
  ]) await t.test(c.name, async t => {
    const f = calendarFixture(t, c.scopes);
    const result = await f.tools.calendar_create(calendarArgs, f.ctx);
    assert.equal(result.ok, false);
    assert.equal(result.kind, 'permission');
    assert.equal(result.notDispatched, true);
    assert.deepEqual(f.calls, c.calls);
  });
});

test('granular metadata cannot replace event-read during durable event reconciliation', async t => {
  const f = calendarFixture(t, [METADATA, AVAILABILITY, CREATE, EVENT_READ]);
  assert.equal((await f.tools.calendar_create(calendarArgs, f.ctx)).status, 'verified');
  assert.deepEqual(f.calls, ['metadata', 'availability', 'create', 'event-read', 'attendee-read']);
  f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== EVENT_READ);
  const before = [...f.calls];
  await assert.rejects(f.tools.calendar_reconcile({ operationId: f.ctx.operationId }, f.ctx), permission);
  assert.deepEqual(f.calls, before, 'metadata authority must not reach the event-read adapter');
  f.context.scopeGranted.push(EVENT_READ);
  assert.equal((await f.tools.calendar_reconcile({ operationId: f.ctx.operationId }, f.ctx)).status, 'verified');
  assert.deepEqual(f.calls, [...before, 'event-read', 'attendee-read']);
  assert.equal(f.calls.filter(call => call === 'create').length, 1, 'scope restoration must not replay creation');
});

test('existing readonly and full grants still support actual owner-primary event creation and readback', async t => {
  for (const [name, scopes] of [['readonly plus explicit create', [READONLY, CREATE]], ['full legacy grant', [FULL]]]) {
    await t.test(name, async t => {
      const f = calendarFixture(t, scopes);
      const result = await f.tools.calendar_create(calendarArgs, f.ctx);
      assert.equal(result.status, 'verified');
      assert.equal(result.evidence.eventId, 'event_fixture');
      assert.deepEqual(f.calls, ['metadata', 'availability', 'create', 'event-read', 'attendee-read']);
    });
  }
});
