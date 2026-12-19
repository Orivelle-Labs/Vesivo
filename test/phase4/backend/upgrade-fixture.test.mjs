import test from 'node:test';
import { compareIndependentUpgradeSnapshots } from './upgrade-fixture.mjs';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { ClientService } from '../../../src/client/service.mjs';
import { ROOT, seedUpgradeFixture, snapshotUpgradeFixture, compareUpgradeSnapshots, comparePausedLifecycleSnapshots, prepareInactiveApiBaseline } from './upgrade-fixture.mjs';
const name = () => 'case-' + randomUUID();
async function fixture(t) { const run = name(); const seeded = await seedUpgradeFixture(run, { now: 1795600000000 }); t.after(() => rmSync(join(ROOT, '.local/self-signed-upgrade', run), { recursive: true, force: true })); return { run, seeded, data: join(ROOT, seeded.dataDirectory) }; }

test('upgrade preparation seeds representative 0.3.0 rows and credential references without credential material or external calls', async t => {
  const f = await fixture(t), captured = snapshotUpgradeFixture(f.run, 'before');
  assert.deepEqual(captured.snapshot.schemas, { client: 2, native: 4, messages: 0 });
  assert.equal(captured.snapshot.keychain.createdBySeeder, false); assert.equal(captured.snapshot.keychain.accessedBySeeder, false);
  assert.match(captured.snapshot.keychain.service, /^app\.vesivo\.client\.[a-f0-9]{24}$/);
  assert.equal(captured.snapshot.databaseContents.native.model_config[0].key_account, captured.snapshot.keychain.accountReferences[0]);
  assert.equal(captured.snapshot.databaseContents.native.active_model[0].protocol, 'codex-app-server');
  assert.equal(captured.snapshot.databaseContents.client.agent_tasks.length, 4);
  assert.deepEqual(captured.snapshot.databaseContents.messages.operations.map(x => x.status), ['accepted', 'verified', 'unknown']);
  assert.equal(captured.snapshot.databaseContents.client.agent_memory_tombstones.length, 1);
  assert.equal(captured.snapshot.databaseContents.client.agent_memory_source_tombstones.length, 1);
  assert.equal(statSync(join(f.data, 'native.sqlite')).mode & 0o777, 0o600);
  await assert.rejects(seedUpgradeFixture(f.run), /already exists/);
  await assert.rejects(seedUpgradeFixture('../outside'), /run name/);
});

test('the explicit independent-profile comparison accepts only the reviewed identity and authorization migration', async t => {
  const f = await fixture(t), before = snapshotUpgradeFixture(f.run, 'before').snapshot;
  let attempted = 0;
  const service = new ClientService({ dataDir: f.data, cliPath: '/synthetic-not-executable', runner: async () => { attempted++; throw Error('No CLI calls in fixture upgrade'); } });
  await service.handle({ requestId: randomUUID(), method: 'native.modelChanged', params: { model: { protocol: 'codex-app-server', fingerprint: 'f'.repeat(64), ready: false, hardOutputTokenLimit: false, requiresReportedUsage: true } } }, { internal: true });
  service.snapshot(); await service.shutdown();
  const after = snapshotUpgradeFixture(f.run, 'after').snapshot;
  assert.equal(after.schemas.messages, 1); assert.equal(compareUpgradeSnapshots(before, after).ok, false);assert.equal(compareIndependentUpgradeSnapshots(before, after).ok, true);
  assert.equal(attempted, 0); const oldPolicy=JSON.parse(before.databaseContents.client.agent_policies[0].policy_json),policy=JSON.parse(after.databaseContents.client.agent_policies[0].policy_json);assert.deepEqual(policy.usage,oldPolicy.usage);assert.equal(policy.reservedTokens,oldPolicy.reservedTokens);assert.equal(policy.revoked,true);
  assert.equal(after.keychainAccessed, false);
});

test('snapshots expose budget refunds, cancelled-task revival and UUID changes without allowing overwritten evidence', async t => {
  const f = await fixture(t), before = snapshotUpgradeFixture(f.run, 'before').snapshot;
  for (const mutate of [
    s => { const p = JSON.parse(s.databaseContents.client.agent_policies[0].policy_json); p.reservedTokens = 0; s.databaseContents.client.agent_policies[0].policy_json = JSON.stringify(p); },
    s => { const r = s.databaseContents.client.agent_tasks.find(x => x.status === 'cancelled'); r.status = 'queued'; const task = JSON.parse(r.task_json); task.status = 'queued'; r.task_json = JSON.stringify(task); },
    s => { s.databaseContents.messages.operations[0].uuid = randomUUID(); },
  ]) { const changed = structuredClone(before); mutate(changed); assert.equal(compareUpgradeSnapshots(before, changed).ok, false); }
  assert.throws(() => snapshotUpgradeFixture(f.run, 'before'), /EEXIST/);
  writeFileSync(join(f.data, 'client.owner'), 'synthetic active owner');
  assert.throws(() => snapshotUpgradeFixture(f.run, 'while-running'), /Fully quit/);
  assert.ok(readFileSync(join(ROOT, '.local/self-signed-upgrade', f.run, 'snapshots/before.json')).length > 0);
});

test('inactive API baseline preparation is confined to the stopped synthetic fixture after its fixed probe receipt', async t => {
  const f = await fixture(t), first = snapshotUpgradeFixture(f.run, 'seed').snapshot;
  assert.throws(() => prepareInactiveApiBaseline(f.run, 'before'));
  const dir = join(ROOT, '.local/self-signed-upgrade', f.run);
  writeFileSync(join(dir, 'credential-probe-before.json'), JSON.stringify({ fixtureId: first.fixtureId, evidenceType: 'local_service_credential_probe', ok: true, authenticated: true, requests: 1, realModelAcceptance: false }));
  let native = new DatabaseSync(join(f.data, 'native.sqlite'));
  native.exec("UPDATE active_model SET protocol='openai-chat-completions';"); native.prepare('INSERT INTO native_receipts VALUES(?,?,?)').run(randomUUID(), 'model.test', 'completed'); native.close();
  const before = snapshotUpgradeFixture(f.run, 'after-local-gui-test').snapshot;
  const preparation = prepareInactiveApiBaseline(f.run, 'before'); assert.deepEqual(preparation.changed, ['native.active_model.protocol']);
  const after = snapshotUpgradeFixture(f.run, 'inactive-baseline').snapshot;
  assert.equal(after.databaseContents.native.active_model[0].protocol, 'codex-app-server');
  for (const table of Object.keys(before.databaseContents.native).filter(x => x !== 'active_model')) assert.deepEqual(after.databaseContents.native[table], before.databaseContents.native[table]);
  assert.deepEqual(after.databaseContents.client, before.databaseContents.client); assert.deepEqual(after.databaseContents.messages, before.databaseContents.messages);
  assert.throws(() => prepareInactiveApiBaseline(f.run, 'before'), /already recorded/);
});

test('the paused lifecycle comparison admits one recorded sleep/wake pair while preserving all budget and operation rows', async t => {
  const f = await fixture(t);
  let service = new ClientService({ dataDir: f.data, cliPath: '/synthetic-not-executable', runner: async () => { throw Error('No real lifecycle fixture CLI'); } });
  service.snapshot(); await service.shutdown(); const before = snapshotUpgradeFixture(f.run, 'before-sleep').snapshot;
  service = new ClientService({ dataDir: f.data, cliPath: '/synthetic-not-executable', runner: async () => { throw Error('No real lifecycle fixture CLI'); } });
  await service.sleep(); await service.wake(); await service.shutdown();
  const after = snapshotUpgradeFixture(f.run, 'after-wake').snapshot;
  assert.equal(compareUpgradeSnapshots(before, after).ok, false);
  const result = comparePausedLifecycleSnapshots(before, after); assert.equal(result.ok, true, JSON.stringify(result)); assert.equal(result.provesActualSystemSleep, false);
  const changed = structuredClone(after); changed.databaseContents.messages.operations[0].status = 'verified'; assert.equal(comparePausedLifecycleSnapshots(before, changed).ok, false);
  const extra = structuredClone(after), row = extra.databaseContents.client.settings.find(x => x.key === 'powerEvents'), value = JSON.parse(row.value); value.sleepCount++; row.value = JSON.stringify(value); assert.equal(comparePausedLifecycleSnapshots(before, extra).ok, false);
});
