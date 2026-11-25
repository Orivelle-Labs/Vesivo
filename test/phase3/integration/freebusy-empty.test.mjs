import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentFeishuCli } from '../../../src/cli/agent-adapter.mjs';
import { AgentTools } from '../../../src/client/agent-tools.mjs';
import { TOOLS, validateTool } from '../../../src/agent/schema.mjs';

const now = () => Date.parse('2026-11-24T10:00:00Z');
const owner = 'ou_fixture_owner';
const calendarId = 'fixture@group.calendar.feishu.cn';
const metadataScope = 'calendar:calendar:read';
const availabilityScope = 'calendar:calendar.free_busy:read';
const scopes = [metadataScope, availabilityScope, 'calendar:calendar.event:create', 'calendar:calendar.event:read', 'calendar:calendar.event:update'];
const availability = { userId: owner, startTime: '2026-11-25T10:00:00+08:00', endTime: '2026-11-25T10:30:00+08:00' };
const readArgs = { calendarId, startTime: availability.startTime, endTime: availability.endTime, timeZone: 'Asia/Shanghai' };
const createArgs = { ...readArgs, summary: 'Synthetic owner-primary meeting', attendeeIds: [] };
const emptyForms = [
  ['empty data object', {}],
  ['empty outer list', { freebusy_lists: [] }],
  ['matched owner without items', { freebusy_lists: [{ user_id: owner }] }],
];
const envelope = data => ({ exitCode: 0, stdout: JSON.stringify({ ok: true, identity: 'user', data }), stderr: '' });
const failure = type => ({ exitCode: 1, stdout: '', stderr: JSON.stringify({ ok: false, error: { type } }) });
const makeAdapter = runner => new AgentFeishuCli({ binaryPath: '/synthetic-managed/lark-cli', configDir: '/project/test-data/external/v1/feishu/config', environment: syntheticRuntimeEnvironment('/project/test-data',{prepare:false}), runner });

test('verified owner-primary proof accepts only the three empty-success forms with a bounded source marker', async t => {
  for (const [name, data] of emptyForms) await t.test(name, async () => {
    const calls = [];
    const adapter = makeAdapter(async request => { calls.push(request); return envelope(data); });
    const result = await adapter.freeBusy({ ...availability, verifiedOwnerPrimary: true });
    assert.deepEqual(result, { ok: true, kind: 'success', identity: 'user', data: {
      ...availability, busy: [], source: 'empty_success', scope: 'owner_primary_availability_only',
    } });
    assert.equal(calls.length, 1);
    assert.deepEqual(calls[0].args, ['api', 'POST', '/open-apis/calendar/v4/freebusy/batch', '--as', 'user', '--format', 'json', '--params', '{"user_id_type":"open_id"}', '--data', '-']);
    assert.deepEqual(JSON.parse(calls[0].input), {
      time_min: availability.startTime, time_max: availability.endTime, user_ids: [owner], need_rsvp_status: false,
    });
  });
});

test('default adapters and truthy untrusted flags cannot reinterpret an absent owner list', async () => {
  for (const [, data] of emptyForms) for (const flag of [undefined, false, 'true', 1, {}]) {
    const adapter = makeAdapter(async () => envelope(data));
    const result = await adapter.freeBusy({ ...availability, verifiedOwnerPrimary: flag });
    assert.equal(result.ok, false);
    assert.equal(result.kind, 'protocol');
  }
});

test('null, malformed, extra-field and mismatched-user responses never become empty-success', async t => {
  const cases = [
    ['null data', null], ['array data', []],
    ['unrelated data field', { error: null }],
    ['null outer list', { freebusy_lists: null }],
    ['object outer list', { freebusy_lists: {} }],
    ['empty list with another field', { freebusy_lists: [], error: false }],
    ['missing row identity', { freebusy_lists: [{}] }],
    ['null row', { freebusy_lists: [null] }],
    ['wrong owner', { freebusy_lists: [{ user_id: 'ou_fixture_other' }] }],
    ['duplicate owner', { freebusy_lists: [{ user_id: owner }, { user_id: owner }] }],
    ['additional user', { freebusy_lists: [{ user_id: owner }, { user_id: 'ou_fixture_other' }] }],
    ['owner row with another field', { freebusy_lists: [{ user_id: owner, error: null }] }],
    ['matched row with extra outer field', { freebusy_lists: [{ user_id: owner }], unexpected: true }],
    ['null items', { freebusy_lists: [{ user_id: owner, freebusy_items: null }] }],
    ['object items', { freebusy_lists: [{ user_id: owner, freebusy_items: {} }] }],
    ['string items', { freebusy_lists: [{ user_id: owner, freebusy_items: '' }] }],
    ['invalid interval', { freebusy_lists: [{ user_id: owner, freebusy_items: [{ start_time: availability.endTime, end_time: availability.startTime }] }] }],
  ];
  for (const [name, data] of cases) await t.test(name, async () => {
    const result = await makeAdapter(async () => envelope(data)).freeBusy({ ...availability, verifiedOwnerPrimary: true });
    assert.equal(result.ok, false);
    assert.equal(result.kind, 'protocol');
    assert.equal(result.data, undefined);
  });
});

test('explicit owner item arrays retain the original empty and busy behavior without special proof', async () => {
  for (const items of [[], [{ start_time: availability.startTime, end_time: availability.endTime, rsvp_status: 'accept' }]]) {
    for (const flag of [undefined, true]) {
      const adapter = makeAdapter(async () => envelope({ freebusy_lists: [{ user_id: owner, freebusy_items: items }] }));
      const result = await adapter.freeBusy({ ...availability, verifiedOwnerPrimary: flag });
      assert.equal(result.ok, true);
      assert.deepEqual(result.data.busy, items.map(item => ({ startTime: item.start_time, endTime: item.end_time })));
      assert.equal(result.data.source, undefined);
    }
  }
});

test('bad parameters and an already cancelled read perform zero runner calls', async () => {
  let calls = 0;
  const adapter = makeAdapter(async () => { calls++; return envelope({}); });
  const aborted = new AbortController(); aborted.abort();
  for (const args of [
    { ...availability, userId: 'oc_fixture_group' },
    { ...availability, endTime: availability.startTime },
    { ...availability, signal: aborted.signal },
  ]) assert.equal((await adapter.freeBusy({ ...args, verifiedOwnerPrimary: true })).ok, false);
  assert.equal(calls, 0);
});

test('successful empty data does not override an API, network or malformed-envelope failure', async t => {
  const cases = [
    ['permission', failure('authorization'), 'permission'],
    ['network', failure('network'), 'network'],
    ['API error', failure('api'), 'business'],
    ['missing data', { exitCode: 0, stdout: JSON.stringify({ ok: true, identity: 'user' }), stderr: '' }, 'protocol'],
    ['wrong identity', { exitCode: 0, stdout: JSON.stringify({ ok: true, identity: 'tenant', data: {} }), stderr: '' }, 'protocol'],
  ];
  for (const [name, response, kind] of cases) await t.test(name, async () => {
    const result = await makeAdapter(async () => response).freeBusy({ ...availability, verifiedOwnerPrimary: true });
    assert.equal(result.ok, false);
    assert.equal(result.kind, kind);
    assert.equal(result.data, undefined);
  });
});

function productFixture(t, { data = {}, calendar = {}, onCall, busyResponse, createResponse } = {}) {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  const policy = {
    policyId: 'policy_fixture', version: 1, accountKey: 'account_fixture', chatId: 'oc_fixture',
    enabled: true, revoked: false, takenOver: false, expiresAtMs: now() + 60000,
    modelConsent: true, modelFingerprint: 'model_fixture', actions: ['calendar_read', 'calendar_create', 'calendar_invite'],
    calendarId, attendeeIds: [],
  };
  const context = {
    accountKey: policy.accountKey,
    binding: { platform: 'feishu', tenantId: 'tenant_fixture', appId: 'app_fixture', userOpenId: owner, configInstance: 'config_fixture' },
    verified: true, paused: false, sleeping: false, model: { fingerprint: policy.modelFingerprint },
    chats: [{ chatId: policy.chatId, selected: true, selectable: true, paused: false, decision: 'allowed', expiresAtMs: null }],
    scopeGranted: [...scopes],
  };
  const controller = new AbortController();
  let authorized = true;
  const ctx = {
    task: { taskId: 'task_fixture', accountKey: policy.accountKey, chatId: policy.chatId },
    policy, operationId: 'operation_fixture', signal: controller.signal,
    assertAuthorized() { if (!authorized) throw Object.assign(Error('Synthetic revocation'), { kind: 'permission' }); },
  };
  const calls = [], proofs = [];
  const fixture = { db, policy, context, ctx, calls, proofs, controller, revoke: () => { authorized = false; } };
  const eventId = 'event_fixture';
  const adapter = makeAdapter(async request => {
    const [method, path] = request.args.slice(1, 3);
    let stage, response;
    if (method === 'GET' && path === `/open-apis/calendar/v4/calendars/${encodeURIComponent(calendarId)}`) {
      stage = 'metadata'; response = envelope({ calendar_id: calendarId, type: 'primary', role: 'owner', ...calendar });
    } else if (method === 'POST' && path === '/open-apis/calendar/v4/freebusy/batch') {
      stage = 'availability'; response = busyResponse ?? envelope(data);
      assert.deepEqual(JSON.parse(request.input).user_ids, [owner]);
    } else if (method === 'POST' && path.endsWith('/events')) {
      stage = 'create'; response = createResponse ?? envelope({ event: { event_id: eventId } });
    } else if (method === 'GET' && path.endsWith(`/events/${eventId}`)) {
      stage = 'event-read'; response = envelope({ event: {
        event_id: eventId, summary: createArgs.summary,
        start_time: { timestamp: String(Date.parse(availability.startTime) / 1000), timezone: readArgs.timeZone },
        end_time: { timestamp: String(Date.parse(availability.endTime) / 1000), timezone: readArgs.timeZone },
      } });
    } else if (method === 'GET' && path.endsWith('/attendees')) {
      stage = 'attendee-read'; response = envelope({ items: [], has_more: false });
    } else assert.fail('Only the synthetic fixed calendar routes may reach this runner');
    calls.push(stage);
    onCall?.(stage, fixture);
    return response;
  });
  const originalFreeBusy = adapter.freeBusy.bind(adapter);
  adapter.freeBusy = args => { proofs.push({ ...args }); return originalFreeBusy(args); };
  const tools = new AgentTools({ db, adapter, messages: {}, store: () => null, context: () => context, now });
  return { ...fixture, tools };
}
const permission = error => error?.kind === 'permission';

test('real AgentTools supplies owner proof only after metadata and returns the scoped empty result', async t => {
  const f = productFixture(t);
  const result = await f.tools.calendar_free_busy(readArgs, f.ctx);
  assert.equal(result.ok, true);
  assert.equal(result.data.source, 'empty_success');
  assert.equal(result.data.scope, 'owner_primary_availability_only');
  assert.deepEqual(result.data.busy, []);
  assert.deepEqual(f.calls, ['metadata', 'availability']);
  assert.equal(f.proofs.length, 1);
  assert.equal(f.proofs[0].verifiedOwnerPrimary, true);
  assert.equal(f.proofs[0].userId, owner);
  assert.equal(f.db.prepare('SELECT count(*) AS n FROM agent_calendar_operations').get().n, 0);
});

test('creation rechecks scoped empty availability before one durable event and platform readback', async t => {
  const f = productFixture(t, { data: { freebusy_lists: [] } });
  const result = await f.tools.calendar_create(createArgs, f.ctx);
  assert.equal(result.status, 'verified');
  assert.equal(result.data.invitationsAcceptedByParticipants, false);
  assert.deepEqual(f.calls, ['metadata', 'availability', 'create', 'event-read', 'attendee-read']);
  assert.equal(f.proofs[0].verifiedOwnerPrimary, true);
  f.ctx.operationId = 'same_business_fixture';
  assert.equal((await f.tools.calendar_create(createArgs, f.ctx)).status, 'verified');
  assert.equal(f.calls.filter(stage => stage === 'create').length, 1);
});

test('missing read scopes or a non-owner primary never grants proof or reaches availability', async t => {
  for (const [name, modify, expectedCalls] of [
    ['metadata scope absent', f => { f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== metadataScope); }, []],
    ['availability scope absent', f => { f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== availabilityScope); }, []],
  ]) await t.test(name, async t => {
    const f = productFixture(t); modify(f);
    await assert.rejects(f.tools.calendar_free_busy(readArgs, f.ctx), permission);
    assert.deepEqual(f.calls, expectedCalls);
    assert.equal(f.proofs.length, 0);
  });
  for (const [name, calendar] of [['shared owner', { type: 'shared' }], ['primary writer', { role: 'writer' }]]) {
    await t.test(name, async t => {
      const f = productFixture(t, { calendar });
      assert.equal((await f.tools.calendar_free_busy({ ...readArgs, verifiedOwnerPrimary: true }, f.ctx)).ok, false);
      assert.equal((await f.tools.calendar_create(createArgs, f.ctx)).notDispatched, true);
      assert.deepEqual(f.calls, ['metadata', 'metadata']);
      assert.equal(f.proofs.length, 0);
    });
  }
});

test('metadata and free-busy waits cannot retain proof after permission or full-binding changes', async t => {
  const changes = [
    ['metadata scope revoked', 'metadata', f => { f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== metadataScope); }],
    ['availability scope revoked', 'metadata', f => { f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== availabilityScope); }],
    ['full binding changed', 'metadata', f => { f.context.binding = { ...f.context.binding, appId: 'different_fixture_app' }; }],
    ['metadata scope revoked after busy', 'availability', f => { f.context.scopeGranted = f.context.scopeGranted.filter(scope => scope !== metadataScope); }],
    ['full binding changed after busy', 'availability', f => { f.context.binding.userOpenId = 'ou_fixture_other'; }],
    ['paused after busy', 'availability', f => { f.context.paused = true; }],
    ['cancelled after busy', 'availability', f => { f.controller.abort(); }],
  ];
  for (const [name, phase, change] of changes) for (const mode of ['read', 'create']) await t.test(`${mode}: ${name}`, async t => {
    const f = productFixture(t, { onCall: (stage, state) => { if (stage === phase) change(state); } });
    if (mode === 'read') await assert.rejects(f.tools.calendar_free_busy(readArgs, f.ctx), permission);
    else {
      const result = await f.tools.calendar_create(createArgs, f.ctx);
      assert.equal(result.ok, false);
      assert.equal(result.notDispatched, true);
    }
    assert.deepEqual(f.calls, phase === 'metadata' ? ['metadata'] : ['metadata', 'availability']);
    assert.equal(f.proofs.length, phase === 'metadata' ? 0 : 1);
    assert.equal(f.calls.includes('create'), false);
  });
});

test('failed or conflicting busy checks keep the durable creation step prepared with zero writes', async t => {
  for (const [name, options] of [
    ['network failure', { busyResponse: failure('network') }],
    ['permission failure', { busyResponse: failure('authorization') }],
    ['API failure', { busyResponse: failure('api') }],
    ['malformed empty success', { data: { freebusy_lists: null } }],
    ['overlapping busy interval', { data: { freebusy_lists: [{ user_id: owner, freebusy_items: [{ start_time: availability.startTime, end_time: availability.endTime }] }] } }],
  ]) await t.test(name, async t => {
    const f = productFixture(t, options);
    const result = await f.tools.calendar_create(createArgs, f.ctx);
    assert.equal(result.ok, false);
    assert.equal(result.notDispatched, true);
    assert.deepEqual(f.calls, ['metadata', 'availability']);
    const row = f.db.prepare('SELECT event_status,invite_status,event_id FROM agent_calendar_operations').get();
    assert.deepEqual({ ...row }, { event_status: 'prepared', invite_status: 'not_started', event_id: null });
  });
});

test('unknown creation after an empty-success check remains unknown without replay', async t => {
  const f = productFixture(t, { createResponse: failure('network') });
  assert.equal((await f.tools.calendar_create(createArgs, f.ctx)).status, 'unknown');
  assert.equal((await f.tools.calendar_create(createArgs, f.ctx)).status, 'unknown');
  assert.deepEqual(f.calls, ['metadata', 'availability', 'create']);
  assert.equal(f.db.prepare('SELECT event_status FROM agent_calendar_operations').get().event_status, 'unknown');
});

test('model schemas do not expose or accept the internal owner-primary proof', () => {
  for (const [name, args] of [['calendar_free_busy', readArgs], ['calendar_create', createArgs]]) {
    assert.equal(Object.hasOwn(TOOLS.find(tool => tool.name === name).parameters.properties, 'verifiedOwnerPrimary'), false);
    assert.throws(() => validateTool(name, { ...args, verifiedOwnerPrimary: true }, now()), error => error.kind === 'validation');
  }
});
