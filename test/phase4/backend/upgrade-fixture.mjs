import { LEGACY_BUDGET as DEFAULT_BUDGET } from './legacy-policy.mjs';
/** Project-only synthetic upgrade preparation. Never reads Keychain or real profiles. */
import { DatabaseSync } from 'node:sqlite';
import { createHash, randomUUID } from 'node:crypto';
import { chmodSync, existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { ClientService } from '../../../src/client/service.mjs';
import { bindingKey } from '../../../src/contracts.js';
import { digest } from '../../../src/agent/schema.mjs';

export const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const BASE = join(ROOT, '.local/self-signed-upgrade');
const MARKER = 'synthetic-upgrade-fixture.json';
const NAME = /^[a-z0-9][a-z0-9-]{0,63}$/;
const canonical = value => Array.isArray(value) ? value.map(canonical) : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])])) : value;
const stable = value => JSON.stringify(canonical(value));
const hash = value => createHash('sha256').update(typeof value === 'string' || Buffer.isBuffer(value) ? value : stable(value)).digest('hex');
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const json = (path, value) => writeFileSync(path, JSON.stringify(value, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
const must = (condition, message) => { if (!condition) throw Error(message); };
function directory(path, create = false) { if (create && !existsSync(path)) mkdirSync(path, { mode: 0o700 }); const s = lstatSync(path); must(s.isDirectory() && !s.isSymbolicLink(), 'Fixture directories must be real project directories'); return path; }
function runDirectory(run, create = false) {
  must(NAME.test(run ?? ''), 'Use a simple project-local fixture run name');
  directory(ROOT); directory(join(ROOT, '.local'), true); directory(BASE, true);
  const path = join(BASE, run); if (create) must(!existsSync(path), 'Fixture run already exists; preserve it and use a new name');
  return directory(path, create);
}
function regular(base, relative) {
  must(typeof relative === 'string' && !relative.split('/').some(x => !x || x === '.' || x === '..') && !relative.includes('\\') && !relative.startsWith('/'), 'Unsafe fixture file');
  let path = base;
  const parts = relative.split('/'); for (const [i, part] of parts.entries()) { path = join(path, part); const s = lstatSync(path); must(!s.isSymbolicLink() && (i === parts.length - 1 ? s.isFile() && s.nlink === 1 : s.isDirectory()), 'Fixture file must be regular and unaliased'); }
  return path;
}
function stopped(data, accountKey) {
  for (const p of ['client.owner', `accounts/${accountKey}/messages.sqlite.lock`]) must(!existsSync(join(data, p)), 'Fully quit the fixture application before taking a snapshot');
}
function openRead(path) { const db = new DatabaseSync(path, { readOnly: true }); db.exec('PRAGMA query_only=ON;BEGIN;'); return db; }
function finishRead(db) { try { db.exec('COMMIT'); } finally { db.close(); } }
export function upgradeFixtureContext(run) {
  const dir = runDirectory(run), marker = read(regular(dir, MARKER)), data = directory(join(dir, 'data'));
  must(marker.schemaVersion === 1 && marker.kind === 'vesivo-synthetic-upgrade' && marker.dataDirectorySha256 === hash(realpathSync(data)) && marker.accountKey === bindingKey(marker.binding), 'Unmarked or moved fixture data must not be inspected');
  return { dir, data, marker };
}
function tableContents(db) {
  const names = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all().map(x => x.name);
  must(names.every(x => /^[a-z_]+$/.test(x)), 'Unsupported fixture table name');
  return Object.fromEntries(names.map(name => [name, db.prepare(`SELECT * FROM ${name} ORDER BY rowid`).all()]));
}

export async function seedUpgradeFixture(run, { now = Date.now() } = {}) {
  const dir = runDirectory(run, true), data = directory(join(dir, 'data'), true);
  const binding = { platform: 'feishu', tenantId: 'tenant_fixture_upgrade', appId: 'cli_fixture_upgrade', userOpenId: 'ou_fixture_upgrade_owner', configInstance: randomUUID() }, accountKey = bindingKey(binding), chatId = 'oc_fixture_upgrade_chat';
  const apiAccount = 'api-key-' + randomUUID(), oldAccount = 'api-key-' + randomUUID();
  const model = { endpoint: 'http://127.0.0.1:18082/v1', name: 'synthetic-upgrade-retained-api', account: apiAccount };
  const codex = { installationId: 'chatgpt-bundled-codex', executablePath: '/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex', version: '0.171.0-alpha.13', model: 'synthetic-upgrade-not-ready', plannerEffort: 'low', binaryDigest: 'a'.repeat(64), configDigest: 'b'.repeat(64), subjectDigest: 'c'.repeat(64), instructionSources: [] };
  let service;
  try {
    // Construction is offline. The real application must never restore this synthetic identity.
    service = new ClientService({ dataDir: data, cliPath: '/synthetic-managed/not-executable', now: () => now, runner: async () => { throw Error('Synthetic fixture must not launch a CLI'); } });
    const db = service.db, expiry = now + 24 * 3600000;
    service.persistence.set('configInstance', binding.configInstance); service.persistence.set('activeKey', accountKey); service.persistence.set('paused', true); service.persistence.set('revision', 41);
    db.prepare('INSERT INTO accounts VALUES (?,?)').run(accountKey, JSON.stringify(binding));
    service.connection = { ...service.connection, configState: 'ready', oauthState: 'complete', identityState: 'unverified', sharedStorageAccepted: true, attemptId: randomUUID(), sessionId: randomUUID(), scopeGranted: ['im:chat:read', 'im:message', 'im:message.p2p_msg:get_as_user'], accountAlias: 'account-' + accountKey.slice(0, 12) };
    delete service.connection.profile;delete service.connection.independentStorageAccepted;delete service.connection.profileInstance;delete service.connection.pendingIndependentConfirmation;service.db.prepare("DELETE FROM settings WHERE key='externalProfileInstance'").run();
    service.persistence.set('connection', service.connection);
    db.prepare('INSERT INTO discovered VALUES (?,?,?)').run(accountKey, chatId, JSON.stringify({ chatId, chatType: 'p2p', chatMode: 'p2p', p2pTargetType: 'user', p2pTargetId: 'ou_fixture_upgrade_peer', name: 'Synthetic upgrade conversation' }));
    db.prepare('INSERT INTO permissions VALUES (?,?,?)').run(accountKey, chatId, JSON.stringify({ chatId, selected: true, paused: false, marker: false, decision: 'allowed', revision: 7, approvedAtMs: now - 1000, expiresAtMs: expiry, source: 'user_settings', actions: { read_context: true, reply: false, search_documents: false, create_tasks: false } }));
    const grantId = randomUUID(), grant = { grantId, chatIds: [chatId], earliestReadSec: Math.floor(now / 1000) - 3600, expiresAtMs: expiry, maxWindowsPerChat: 3, maxMessagesPerWindow: 10, maxRequestsPerWindow: 2, minIntervalMs: 60000, approvedAtMs: now - 1000, revision: 7, source: 'user_settings' };
    db.prepare('INSERT INTO grants VALUES (?,?,?,?)').run(grantId, accountKey, JSON.stringify(grant), 'allowed'); db.prepare('INSERT INTO usage VALUES (?,?,?,?,?)').run(grantId, chatId, 2, 3, now - 1000);
    const policy = { policyId: randomUUID(), accountKey, chatId, version: 9, source: 'owner_gui', enabled: true, revoked: false, takenOver: true, expiresAtMs: expiry, readGrantId: grantId, modelConsent: true, modelFingerprint: 'f'.repeat(64), chatRevision: 7, actions: [], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [], budget: { ...DEFAULT_BUDGET, maxWrites: 0 }, usage: { modelCalls: 5, toolCalls: 3, tokens: 7080, writes: 0 }, reservedTokens: 6341, createdAtMs: now - 5000, activatedAtMs: now - 5000 };
    service.agent.storage.savePolicy(policy); service.agent.storage.set('enabled', false); service.agent.storage.set('budget', { ...DEFAULT_BUDGET, maxWrites: 0 });
    const tasks = ['paused', 'cancelled', 'completed', 'unknown'].map((status, i) => ({ taskId: randomUUID(), accountKey, chatId, businessKey: 'synthetic-upgrade-task-' + i, status, title: 'Synthetic upgrade ' + status, instruction: 'Synthetic preserved instruction; never run automatically.', completionCriteria: 'Synthetic owner confirmation.', dueAtMs: expiry - 60000, source: { type: 'owner_gui', messageIds: [] }, informationVersion: 1, messageGeneration: 0, followUpGeneration: 0, pendingCalls: [], documentEvidence: {}, contextMessageIds: [], followUps: 0, lastFollowUpAtMs: null, steps: [], usage: { modelCalls: 2, toolCalls: 1, tokens: 1000, writes: 0, unknownTokenReservations: status === 'unknown' ? 6341 : 0 }, createdAtMs: now, updatedAtMs: now }));
    for (const task of tasks) service.agent.storage.saveTask(task);
    db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(randomUUID(), tasks[3].taskId, policy.policyId, 9, 'failed', 6341, JSON.stringify({ known: false, protocol: 'codex-app-server', allowanceFrozen: true, reservedTokens: 6341 }), now);
    db.prepare('INSERT INTO agent_calls VALUES (?,?,?,?,?,?,?,?)').run(randomUUID(), tasks[2].taskId, policy.policyId, 9, 'completed', 0, JSON.stringify({ promptTokens: 120, completionTokens: 30, totalTokens: 150 }), now);
    for (const [i, status] of ['accepted', 'verified', 'unknown'].entries()) { const op = { operationId: randomUUID(), taskId: tasks[3].taskId, accountKey, chatId, businessKey: 'synthetic-tool-' + i, toolName: 'messages_reply', digest: 'd'.repeat(64), arguments: { chatId, text: 'Synthetic past operation ' + i, parentMessageId: null, sourceDocumentIds: [] }, status, policyId: policy.policyId, policyVersion: 9 }; service.agent.storage.saveOperation(op); service.agent.storage.finishOperation(op.operationId, status, { ok: status === 'verified', status, data: { platformMessageId: status === 'unknown' ? null : 'om_fixture_upgrade_tool_' + i } }); }
    const memory = { memoryId: randomUUID(), accountKey, chatId, text: 'Synthetic retained local memory.', kind: 'owner_preference', trust: 'owner', source: { type: 'owner_gui', messageIds: [] }, allowedChatIds: [chatId], expiresAtMs: null, createdAtMs: now, updatedAtMs: now };
    service.agent.storage.saveMemory(memory); db.prepare('INSERT INTO agent_memories VALUES (?,?,?,?,1)').run(randomUUID(), accountKey, chatId, '{}'); db.prepare('INSERT INTO agent_memory_tombstones VALUES (?,?,?)').run(accountKey, digest({ chatId, text: 'Synthetic deleted memory.' }), now); db.prepare('INSERT INTO agent_memory_source_tombstones VALUES (?,?,?)').run(accountKey, chatId, 'om_fixture_upgrade_deleted_source');
    db.prepare('INSERT INTO requests VALUES (?,?,?,?,?,?)').run(randomUUID(), 'data.deleteBodies', 'e'.repeat(64), 'complete', null, now);
    db.prepare('INSERT INTO agent_approvals VALUES (?,?,?,?)').run(randomUUID(), tasks[0].taskId, accountKey, JSON.stringify({ approvalId: 'synthetic-expired-approval', taskId: tasks[0].taskId, chatId, policyId: policy.policyId, policyVersion: 1, status: 'expired', expiresAtMs: now - 1000, arguments: {}, digest: '9'.repeat(64) }));
    const store = service.store(accountKey); store.selectChat({ chatId, chatType: 'p2p' }, { historyStartSec: grant.earliestReadSec });
    store.commitWindow({ chatId, messages: [{ messageId: 'om_fixture_upgrade_baseline', chatId, createTimeMs: now - 20000, msgType: 'text', sender: { id: 'ou_fixture_upgrade_peer', type: 'user' }, bodyDeleted: true, contentSha256: hash('Synthetic deleted message.') }], endTimeSec: Math.floor(now / 1000) - 1, baseline: true, summary: { synthetic: true } });
    for (const [i, status] of ['accepted', 'verified', 'unknown'].entries()) { const op = store.prepareOperation({ operationId: randomUUID(), chatId, text: 'Synthetic historical message ' + i, parentMessageId: null, authorization: { approvalId: randomUUID() } }); store.finishSend(op.operationId, { status, platformMessageId: status === 'unknown' ? null : 'om_fixture_upgrade_message_' + i }); }
    store.db.exec('PRAGMA user_version=0;');
    writeFileSync(join(directory(join(data,'lark-config'),true), 'config.json'), JSON.stringify({ apps: [{ appId: binding.appId, name: 'vesivo', appSecret: { keychain: 'synthetic-reference-only-no-secret' } }] }) + '\n', { mode: 0o600 });
  } finally { await service?.shutdown(); }
  const native = new DatabaseSync(join(data, 'native.sqlite'));
  chmodSync(join(data, 'native.sqlite'), 0o600);
  try {
    native.exec("BEGIN; CREATE TABLE model_config(id INTEGER PRIMARY KEY CHECK(id=1),endpoint TEXT NOT NULL,model TEXT NOT NULL,key_account TEXT NOT NULL);CREATE TABLE model_credentials(account TEXT PRIMARY KEY,state TEXT NOT NULL CHECK(state IN ('pending','current','orphan')));CREATE TABLE native_receipts(request_id TEXT PRIMARY KEY,method TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('started','completed','failed')));CREATE TABLE pending_credentials(attempt_id TEXT PRIMARY KEY);CREATE TABLE model_generation(id INTEGER PRIMARY KEY CHECK(id=1),generation TEXT NOT NULL);CREATE TABLE active_model(id INTEGER PRIMARY KEY CHECK(id=1),protocol TEXT NOT NULL CHECK(protocol IN ('openai-chat-completions','codex-app-server')));CREATE TABLE codex_config(id INTEGER PRIMARY KEY CHECK(id=1),configuration TEXT NOT NULL);PRAGMA user_version=4;");
    native.prepare('INSERT INTO model_config VALUES(1,?,?,?)').run(model.endpoint, model.name, model.account); native.prepare('INSERT INTO model_credentials VALUES(?,?)').run(apiAccount, 'current'); native.prepare('INSERT INTO model_credentials VALUES(?,?)').run(oldAccount, 'orphan'); native.prepare('INSERT INTO model_generation VALUES(1,?)').run(randomUUID()); native.exec("INSERT INTO active_model VALUES(1,'codex-app-server')"); native.prepare('INSERT INTO codex_config VALUES(1,?)').run(JSON.stringify(codex)); native.prepare('INSERT INTO native_receipts VALUES(?,?,?)').run(randomUUID(), 'model.test', 'started'); native.prepare('INSERT INTO pending_credentials VALUES(?)').run(randomUUID()); native.exec('COMMIT;');
  } finally { native.close(); }
  const dataHash = hash(realpathSync(data)), marker = { schemaVersion: 1, kind: 'vesivo-synthetic-upgrade', fixtureId: randomUUID(), baselineVersion: '0.3.0', targetVersion: '1.0.0', targetBuild: '2', dataDirectorySha256: dataHash, accountKey, binding, chatId, model, codex, keychain: { service: 'app.vesivo.client.' + dataHash.slice(0, 24), accountReferences: [apiAccount, oldAccount], createdBySeeder: false, accessedBySeeder: false }, createdAtMs: now };
  json(join(dir, MARKER), marker);
  return { run, dataDirectory: join('.local/self-signed-upgrade', run, 'data'), fixtureId: marker.fixtureId, keychain: marker.keychain, actualExternalCalls: 0 };
}

export function snapshotUpgradeFixture(run, label) {
  must(NAME.test(label ?? ''), 'Use a simple snapshot label'); const { dir, marker, data } = upgradeFixtureContext(run); stopped(data, marker.accountKey);
  const paths = { client: 'client.sqlite', native: 'native.sqlite', messages: `accounts/${marker.accountKey}/messages.sqlite` }, contents = {}, schemas = {};
  for (const [name, relative] of Object.entries(paths)) {
    const db = openRead(regular(data, relative));
    try {
      const version = db.prepare('PRAGMA user_version').get().user_version; must(name === 'client' ? version === 2 : name === 'native' ? version === 4 : [0, 1].includes(version), 'Unsupported future fixture schema; no snapshot written'); schemas[name] = version;
      if (name === 'client') { must(db.prepare('SELECT count(*) n FROM accounts WHERE account_key<>? OR binding_json<>?').get(marker.accountKey, JSON.stringify(marker.binding)).n === 0 && db.prepare('SELECT count(*) n FROM accounts').get().n === 1, 'This fixture now contains a different identity; do not inspect real profiles'); const key = db.prepare("SELECT value FROM settings WHERE key='activeKey'").get(); must(key && JSON.parse(key.value) === marker.accountKey, 'Fixture active identity changed'); }
      if (name === 'native') must(db.prepare('SELECT count(*) n FROM model_config WHERE endpoint<>? OR model<>? OR key_account<>?').get(marker.model.endpoint, marker.model.name, marker.model.account).n === 0 && db.prepare('SELECT count(*) n FROM codex_config WHERE configuration<>?').get(JSON.stringify(marker.codex)).n === 0, 'Model configuration is no longer this synthetic fixture');
      contents[name] = tableContents(db);
    } finally { finishRead(db); }
  }
  const config = readFileSync(regular(data, 'lark-config/config.json')), value = { schemaVersion: 1, kind: marker.kind, fixtureId: marker.fixtureId, dataDirectorySha256: marker.dataDirectorySha256, capturedAt: new Date().toISOString(), schemas, keychain: marker.keychain, databaseContents: contents, configurationSha256: hash(config), keychainAccessed: false };
  directory(join(dir, 'snapshots'), true); const path = join(dir, 'snapshots', label + '.json'); json(path, value);
  return { snapshot: value, relativePath: join('.local/self-signed-upgrade', run, 'snapshots', label + '.json'), sha256: hash(readFileSync(path)), tableCounts: Object.fromEntries(Object.entries(contents).map(([name, tables]) => [name, Object.fromEntries(Object.entries(tables).map(([table, rows]) => [table, rows.length]))])) };
}

/** Synthetic preparation only: restore the already-seeded inactive API scenario. */
export function prepareInactiveApiBaseline(run, probeLabel) {
  must(NAME.test(probeLabel ?? ''), 'Use a simple successful probe label');
  const { dir, data, marker } = upgradeFixtureContext(run); stopped(data, marker.accountKey);
  const out = join(dir, 'prepared-inactive-api-baseline.json'); must(!existsSync(out), 'Inactive baseline preparation already recorded; preserve it');
  const probe = read(regular(dir, 'credential-probe-' + probeLabel + '.json'));
  must(probe.fixtureId === marker.fixtureId && probe.evidenceType === 'local_service_credential_probe' && probe.ok === true && probe.authenticated === true && probe.requests === 1 && probe.realModelAcceptance === false, 'A successful fixed synthetic credential probe is required');
  const client = openRead(regular(data, 'client.sqlite'));
  try {
    must(client.prepare('SELECT count(*) n FROM accounts WHERE account_key<>? OR binding_json<>?').get(marker.accountKey, JSON.stringify(marker.binding)).n === 0 && client.prepare('SELECT count(*) n FROM accounts').get().n === 1, 'Only the original synthetic account is allowed');
    must(client.prepare("SELECT value FROM settings WHERE key='paused'").get()?.value === 'true' && client.prepare("SELECT value FROM agent_settings WHERE key='enabled'").get()?.value === 'false', 'Keep the fixture globally paused and agent disabled');
  } finally { finishRead(client); }
  const native = new DatabaseSync(regular(data, 'native.sqlite'));
  try {
    native.exec('BEGIN IMMEDIATE;');
    must(native.prepare('PRAGMA user_version').get().user_version === 4 && native.prepare('SELECT count(*) n FROM model_config WHERE endpoint=? AND model=? AND key_account=?').get(marker.model.endpoint, marker.model.name, marker.model.account).n === 1 && native.prepare('SELECT count(*) n FROM codex_config WHERE configuration=?').get(JSON.stringify(marker.codex)).n === 1, 'Only the prepared synthetic model configuration is allowed');
    must(native.prepare("SELECT count(*) n FROM native_receipts WHERE method='model.test' AND status='completed'").get().n >= 1, 'The old application fixed test receipt is required');
    must(native.prepare("UPDATE active_model SET protocol='codex-app-server' WHERE id=1 AND protocol='openai-chat-completions'").run().changes === 1, 'Expected the old GUI to have selected the synthetic API first');
    native.exec('COMMIT;');
  } catch (error) { native.exec('ROLLBACK;'); throw error; } finally { native.close(); }
  const result = { schemaVersion: 1, fixtureId: marker.fixtureId, purpose: 'synthetic_inactive_api_upgrade_baseline', priorFixedProbeLabel: probeLabel, changed: ['native.active_model.protocol'], preserved: ['model_generation', 'API credential account references', 'native receipts', 'Codex configuration', 'all client/message rows and allowance freezes'], realCodexInspected: false, keychainAccessed: false, recordedAt: new Date().toISOString() };
  json(out, result); return result;
}

export function compareUpgradeSnapshots(before, after) {
  const errors = []; for (const field of ['schemaVersion', 'kind', 'fixtureId', 'dataDirectorySha256', 'configurationSha256', 'keychain']) if (stable(before[field]) !== stable(after[field])) errors.push('Fixture identity/configuration/credential reference changed: ' + field);
  if (before.schemas.client !== after.schemas.client || before.schemas.native !== after.schemas.native || !([0, 1].includes(before.schemas.messages) && (after.schemas.messages === before.schemas.messages || before.schemas.messages === 0 && after.schemas.messages === 1))) errors.push('Unexpected schema transition');
  const normalize = source => { const result = structuredClone(source); result.client.settings = result.client.settings.filter(row => row.key !== 'revision'); return result; };
  const left = normalize(before.databaseContents), right = normalize(after.databaseContents);
  for (const db of new Set([...Object.keys(left), ...Object.keys(right)])) for (const table of new Set([...Object.keys(left[db] ?? {}), ...Object.keys(right[db] ?? {})])) if (stable(left[db]?.[table]) !== stable(right[db]?.[table])) errors.push('Persistent fixture rows changed: ' + db + '.' + table);
  const revision = value => Number(JSON.parse(value.databaseContents.client.settings.find(row => row.key === 'revision')?.value ?? '0'));
  if (!Number.isSafeInteger(revision(after)) || revision(after) < revision(before)) errors.push('Persistent revision regressed');
  return { ok: errors.length === 0, evidenceType: 'synthetic_upgrade_comparison', fixtureId: before.fixtureId, errors, actualKeychainRead: false, realModelOrFeishuCalls: false };
}

/** Explicit new-profile transition; the original build2 comparison stays strict. */
export function compareIndependentUpgradeSnapshots(before, after) {
  const copy=structuredClone(after),rows=copy.databaseContents.client.settings,old=Object.fromEntries(before.databaseContents.client.settings.map(row=>[row.key,row.value])),next=Object.fromEntries(rows.map(row=>[row.key,row.value])),errors=[];
  const prior=JSON.parse(old.connection),connection=JSON.parse(next.connection),instance=JSON.parse(next.externalProfileInstance);
  const expected={profile:'reconnect-required',profileInstance:instance,pendingIndependentConfirmation:true,independentStorageAccepted:false,assetState:'verified',configState:'missing',oauthState:'disconnected',identityState:'unverified',sessionId:null,attemptId:null,displayName:null,accountAlias:null,scopeGranted:[],scopeMissing:[],refresh:{issued:false,expiresAt:null,status:'not_verified'},readReady:false,sendAvailable:false,reason:connection.reason,canOpenBrowser:false,sharedStorageAccepted:false};
  if(prior.profile!==undefined||typeof connection.reason!=='string'||!connection.reason||stable(connection)!==stable(expected))errors.push('Unexpected independent connection transition');
  if(next.legacySharedConnection!==old.connection||next.legacySharedConfigInstance!==old.configInstance)errors.push('Legacy connection or instance was not preserved exactly');
  if(typeof instance!=='string'||!/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(instance)||next.configInstance!==old.configInstance)errors.push('Owned storage identity or preserved logical identity is invalid');
  if(next.paused!=='true')errors.push('Independent migration did not pause the client');
  copy.databaseContents.client.settings=rows.filter(row=>!['legacySharedConnection','legacySharedConfigInstance','externalProfileInstance'].includes(row.key)).map(row=>['connection','paused'].includes(row.key)?{...row,value:old[row.key]}:row);
  const active=JSON.parse(old.activeKey??'null'),client=before.databaseContents.client;
  const check=(table,expected)=>{if(stable(after.databaseContents.client[table])!==stable(expected))errors.push('Unexpected independent authorization transition: '+table);copy.databaseContents.client[table]=structuredClone(client[table]);};
  check('grants',client.grants.map(row=>({...row,decision:row.account_key===active&&row.decision==='allowed'?'revoked':row.decision})));
  check('permissions',client.permissions.map(row=>{const p=JSON.parse(row.permission_json);Object.assign(p,{selected:false,paused:true,decision:'revoked',revision:(p.revision??0)+1,actions:Object.fromEntries(['read_context','search_documents','reply','create_tasks'].map(name=>[name,false]))});return{...row,permission_json:JSON.stringify(p)};}));
  check('agent_policies',client.agent_policies.map(row=>{const p=JSON.parse(row.policy_json);p.enabled=false;p.revoked=true;p.version++;return{...row,policy_json:JSON.stringify(p)};}));
  const oldEnabled=client.agent_settings.find(row=>row.key==='enabled');if(after.databaseContents.client.agent_settings.find(row=>row.key==='enabled')?.value!=='false')errors.push('Independent migration did not disable agent');
  copy.databaseContents.client.agent_settings=copy.databaseContents.client.agent_settings.filter(row=>oldEnabled||row.key!=='enabled').map(row=>row.key==='enabled'?{...row,value:oldEnabled.value}:row);
  const result=compareUpgradeSnapshots(before,copy);result.errors.push(...errors);result.ok=result.errors.length===0;result.evidenceType='synthetic_independent_profile_upgrade_comparison';return result;
}

/** Checks recorded counters only; the owner must separately evidence real system sleep/wake. */
export function comparePausedLifecycleSnapshots(before, after) {
  const withoutPower = value => { const copy = structuredClone(value); copy.databaseContents.client.settings = copy.databaseContents.client.settings.filter(row => row.key !== 'powerEvents'); return copy; };
  const result = compareUpgradeSnapshots(withoutPower(before), withoutPower(after));
  result.evidenceType = 'synthetic_paused_lifecycle_comparison'; result.provesActualSystemSleep = false;
  if (stable(before.schemas) !== stable(after.schemas)) result.errors.push('Lifecycle check requires identical schemas after upgrade');
  const setting = (value, table, key) => value.databaseContents.client[table].find(row => row.key === key)?.value;
  if ([before, after].some(value => setting(value, 'settings', 'paused') !== 'true' || setting(value, 'agent_settings', 'enabled') !== 'false')) result.errors.push('Lifecycle fixture must remain paused with agent disabled');
  try {
    const prior = JSON.parse(setting(before, 'settings', 'powerEvents') ?? '{"sleepCount":0,"wakeCount":0}'), next = JSON.parse(setting(after, 'settings', 'powerEvents') ?? 'null');
    const start = Date.parse(before.capturedAt), end = Date.parse(after.capturedAt);
    must(Number.isSafeInteger(prior.sleepCount) && prior.sleepCount >= 0 && Number.isSafeInteger(prior.wakeCount) && prior.wakeCount >= 0 && next && stable(Object.keys(next).sort()) === stable(['lastEvent', 'lastEventAtMs', 'sleepCount', 'wakeCount']), 'Invalid power record');
    must(next.sleepCount === prior.sleepCount + 1 && next.wakeCount === prior.wakeCount + 1 && next.lastEvent === 'wake' && Number.isSafeInteger(next.lastEventAtMs) && next.lastEventAtMs >= start && next.lastEventAtMs <= end && Number.isFinite(start) && Number.isFinite(end) && end >= start, 'Expected exactly one recorded sleep/wake pair within the snapshots');
  } catch { result.errors.push('Expected exactly one recorded sleep/wake pair within the snapshots'); }
  result.ok = result.errors.length === 0; return result;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try { const [command, run, first, second] = process.argv.slice(2); let result;
    if (command === 'seed' && run && !first) result = await seedUpgradeFixture(run);
    else if (command === 'snapshot' && run && first && !second) { const { snapshot, ...summary } = snapshotUpgradeFixture(run, first); result = summary; }
    else if (command === 'prepare-inactive-api' && run && first && !second) result = prepareInactiveApiBaseline(run, first);
    else if (['compare', 'compare-lifecycle'].includes(command) && run && NAME.test(first ?? '') && NAME.test(second ?? '')) { const dir = runDirectory(run); result = (command === 'compare' ? compareUpgradeSnapshots : comparePausedLifecycleSnapshots)(read(regular(dir, `snapshots/${first}.json`)), read(regular(dir, `snapshots/${second}.json`))); }
    else throw Error('Usage: upgrade-fixture.mjs seed <run> | snapshot <run> <label> | prepare-inactive-api <run> <probe-label> | compare|compare-lifecycle <run> <before> <after>');
    console.log(JSON.stringify(result, null, 2)); if (result.ok === false) process.exitCode = 1;
  } catch { console.error('Synthetic upgrade preparation failed; original data and snapshots are retained.'); process.exitCode = 1; }
}
