#!/usr/bin/env node
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync, mkdirSync, realpathSync, lstatSync, chmodSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { bindingKey } from '../src/contracts.js';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PRIVATE = path.join(ROOT, '.local');
const digest = value => createHash('sha256').update(value).digest('hex');
const json = file => JSON.parse(readFileSync(file, 'utf8'));
const print = value => process.stdout.write(`${JSON.stringify(value, null, 2)}\n`);

// Resolve ancestors as well as the leaf: a .local symlink must never redirect private
// configuration or credentials into another project or a system directory.
export function privatePath(value) {
  if (typeof value !== 'string' || !value) throw new Error('Private path required');
  const target = path.resolve(ROOT, value);
  if (!target.startsWith(PRIVATE + path.sep)) throw new Error('Private paths must be below this worktree .local/');
  let ancestor = target;
  const entryExists = name => { try { lstatSync(name); return true; } catch (error) { if (error.code === 'ENOENT') return false; throw error; } };
  while (!entryExists(ancestor)) ancestor = path.dirname(ancestor);
  const resolved = realpathSync(ancestor);
  const rootReal = realpathSync(ROOT);
  if (!(ancestor === ROOT && resolved === rootReal) && !resolved.startsWith(path.join(rootReal, '.local') + path.sep) && resolved !== path.join(rootReal, '.local')) {
    throw new Error('Private path symlink escapes this worktree');
  }
  return target;
}

export function writePrivate(file, data) {
  const target = privatePath(file);
  mkdirSync(path.dirname(target), { recursive: true, mode: 0o700 });
  writeFileSync(target, JSON.stringify(data, null, 2) + '\n', { mode: 0o600 });
  chmodSync(target, 0o600);
}

function parse(argv) {
  const [command = 'help', ...rest] = argv;
  const flags = {};
  for (let i = 0; i < rest.length; i += 2) {
    if (!/^--[a-z-]+$/.test(rest[i]) || rest[i + 1] === undefined || flags[rest[i].slice(2)] !== undefined) throw new Error('Use --name value arguments');
    flags[rest[i].slice(2)] = rest[i + 1];
  }
  return { command, flags };
}

function loadProfile(flags) {
  const profile = json(privatePath(flags.profile || '.local/profile.json'));
  profile.binaryPath = privatePath(profile.binaryPath);
  profile.configDir = privatePath(profile.configDir);
  profile.statePath = privatePath(profile.statePath);
  if (!profile.configInstance || !profile.pseudonymSalt) throw new Error('Missing config instance or pseudonym salt');
  const lock = json(path.join(ROOT, 'config/cli-lock.json'));
  if (digest(readFileSync(profile.binaryPath)) !== lock.binary.sha256) throw new Error('CLI binary checksum differs from locked artifact');
  return { profile, lock };
}

function alias(profile, kind, id) {
  return `${kind}-${digest(`${profile.pseudonymSalt}\0${kind}\0${id}`).slice(0, 12)}`;
}

export function requireReadPermit(profile, discovery = false) {
  const p = profile.readPermit;
  if (!p || p.approvedBy !== 'user' || !p.authorizationRef || !p.approvedAt || p.allowKeychainWrites !== true || p.allowTokenRefresh !== true || p.allowIdentityRead !== true || (discovery && p.allowChatDiscovery !== true)) {
    throw new Error('Record explicit owner permission for this config, Keychain writes/refresh and requested real reads first');
  }
  if (!Number.isFinite(Date.parse(p.approvedAt)) || Date.parse(p.approvedAt) > Date.now() || (p.expiresAt && (!Number.isFinite(Date.parse(p.expiresAt)) || Date.parse(p.expiresAt) <= Date.now()))) throw new Error('Read permission dates invalid or expired');
  if (profile.binding && p.accountKey !== bindingKey(profile.binding)) throw new Error('Read permission belongs to a different account binding');
  return p;
}

async function adapterFor(profile) {
  const { FeishuCli } = await import('../src/cli/adapter.js');
  return new FeishuCli({ binaryPath: profile.binaryPath, configDir: profile.configDir, configInstance: profile.configInstance, timeoutMs: 20_000 });
}

function must(result) {
  if (!result?.ok) {
    const error = new Error('CLI operation failed');
    // Never pass through arbitrary upstream message/hint/body text in terminal logs.
    error.safeResult = { ok: false, kind: result?.kind || 'protocol', code: result?.code, resultUnknown: !!result?.resultUnknown, retryAfterMs: result?.retryAfterMs };
    throw error;
  }
  if (result.identity !== 'user') throw new Error('Explicit user identity required');
  return result.data;
}

async function checkedIdentity(profile, adapter, { first = false } = {}) {
  requireReadPermit(profile);
  const identity = must(await adapter.identify());
  const binding = { platform: 'feishu', tenantId: identity.tenantId, appId: identity.appId, userOpenId: identity.userOpenId, configInstance: profile.configInstance };
  const key = bindingKey(binding);
  if (profile.binding && key !== bindingKey(profile.binding)) throw new Error('Account/app/tenant changed; use a new profile, state and approval');
  if (!profile.binding && !first) throw new Error('Run identify and explicitly bind the returned identity in the private profile first');
  return { binding, key, identity };
}

async function stateFor(profile, adapter) {
  await checkedIdentity(profile, adapter);
  const { StateStore } = await import('../src/state/store.js');
  return new StateStore({ dbPath: profile.statePath, binding: profile.binding });
}

function selectionFor(profile) {
  const selected = json(privatePath('.local/selection.json'));
  const discovered = json(privatePath('.local/discovery.json'));
  return validateSelection(profile, selected, discovered);
}

export function validateSelection(profile, selected, discovered) {
  if (!Array.isArray(selected) || selected.length !== 2 || !['p2p', 'group'].every(type => selected.filter(c => c?.chatType === type).length === 1) || selected[0].chatId === selected[1].chatId) throw new Error('Select exactly one p2p and one group for this phase');
  if (discovered.accountKey !== bindingKey(profile.binding)) throw new Error('Discovery belongs to a different account');
  const permit = requireReadPermit(profile);
  if (!Number.isSafeInteger(permit.historyStartSec) || permit.historyStartSec <= 0 || permit.historyStartSec >= Math.floor(Date.now() / 1000)) throw new Error('Owner permission needs an explicit positive earliest history second');
  if (!Array.isArray(permit.selectedChatIds) || permit.selectedChatIds.some(id => typeof id !== 'string' || !id.trim())) throw new Error('Owner-selected stable chat IDs must be an array');
  for (const chat of selected) {
    if (!Number.isSafeInteger(chat.historyStartSec) || chat.historyStartSec < permit.historyStartSec || chat.historyStartSec >= Math.floor(Date.now() / 1000)) throw new Error('Selected history window exceeds permission or is invalid');
    const observed = discovered.items.find(c => c.chatId === chat.chatId && c.chatType === chat.chatType);
    if (!observed) throw new Error('Selected chat was not discovered under this account');
    if (observed.chatMode !== chat.chatType) throw new Error('Phase-one test requires observed p2p or ordinary group mode; topic and unverified modes are out of scope');
    if (chat.chatType === 'p2p' && (observed.p2pTargetType !== 'user' || typeof observed.p2pTargetId !== 'string' || !/^ou_[A-Za-z0-9_-]+$/.test(observed.p2pTargetId))) throw new Error('Selected p2p requires a verified user target and stable open_id from discovery');
    if (!permit.selectedChatIds?.includes(chat.chatId)) throw new Error('Selected history chat needs explicit owner permission');
  }
  return selected;
}

export function validateReadRunPermit(profile, { cycles, intervalMs, pageSize, maxPages }) {
  const permit = requireReadPermit(profile);
  for (const key of ['maxPollCycles', 'minPollIntervalMs', 'maxMessagesPerChatPerCycle']) {
    if (!Number.isSafeInteger(permit[key]) || permit[key] <= 0) throw new Error('Explicit owner read-run limits required');
  }
  if (!Number.isSafeInteger(cycles) || cycles < 1 || cycles > 30 || cycles > permit.maxPollCycles ||
      !Number.isSafeInteger(intervalMs) || intervalMs < 5000 || intervalMs > 60_000 || intervalMs < permit.minPollIntervalMs ||
      !Number.isSafeInteger(pageSize) || pageSize < 1 || pageSize > 50 || !Number.isSafeInteger(maxPages) || maxPages < 1 ||
      !Number.isSafeInteger(pageSize * maxPages) || pageSize * maxPages > permit.maxMessagesPerChatPerCycle) {
    throw new Error('Read run exceeds the owner-approved cycle, interval or page-volume limit');
  }
  return { maxPollCycles: permit.maxPollCycles, minPollIntervalMs: permit.minPollIntervalMs,
    maxMessagesPerChatPerCycle: permit.maxMessagesPerChatPerCycle };
}

export function buildSendPlan(profile, selected) {
  const accountKey = bindingKey(profile.binding);
  return { schemaVersion: 1, accountKey, identity: 'user', maxWrites: 4, operations: selected.flatMap(chat => {
    const label = chat.chatType === 'p2p' ? '私聊' : '群聊';
    const operationId = randomUUID();
    return [
      { operationId, chatId: chat.chatId, chatType: chat.chatType, mode: 'send', text: `Vesivo 第一阶段接入验证：本人账号普通发送测试（${label}）。无需回复。`, parentOperationId: null },
      { operationId: randomUUID(), chatId: chat.chatId, chatType: chat.chatType, mode: 'reply', text: `Vesivo 第一阶段接入验证：本人账号原消息回复测试（${label}）。无需回复。`, parentOperationId: operationId }
    ];
  }) };
}

export function validatePlan(plan, profile, selected) {
  if (plan.accountKey !== bindingKey(profile.binding) || plan.identity !== 'user' || plan.maxWrites !== 4 || plan.operations?.length !== 4) throw new Error('Send plan binding or count invalid');
  const ids = new Set();
  for (const c of selected) {
    const ops = plan.operations.filter(o => o.chatId === c.chatId && o.chatType === c.chatType);
    if (ops.length !== 2 || ops.filter(o => o.mode === 'send').length !== 1 || ops.filter(o => o.mode === 'reply').length !== 1) throw new Error('Each selected chat requires exactly one send and one reply');
    const send = ops.find(o => o.mode === 'send');
    if (send.parentOperationId !== null || ops.find(o => o.mode === 'reply').parentOperationId !== send.operationId) throw new Error('Reply must target its approved ordinary-send result');
  }
  for (const op of plan.operations) {
    if (!op.operationId || ids.has(op.operationId) || typeof op.text !== 'string' || !op.text.trim()) throw new Error('Invalid logical operation');
    ids.add(op.operationId);
  }
  return digest(JSON.stringify(plan));
}

async function offlineVerify(profile, lock) {
  const manifest = json(path.join(ROOT, 'design/approved/ink-blue/manifest.json'));
  for (const file of manifest.files) {
    if (digest(readFileSync(path.join(ROOT, 'design/approved/ink-blue', file.file))) !== file.sha256) throw new Error('Approved design checksum mismatch');
  }
  const adapter = await adapterFor(profile);
  // version/help/schema are probed separately by the CLI owner; no auth commands here.
  const result = await new Promise(resolve => {
    const child = spawn(profile.binaryPath, ['--version'], { shell: false, cwd: ROOT, env: { ...process.env, LARKSUITE_CLI_CONFIG_DIR: profile.configDir }, stdio: ['ignore', 'pipe', 'pipe'] });
    let output = '';
    child.stdout.on('data', b => { if (output.length < 1024) output += b; });
    child.stderr.resume();
    const timer = setTimeout(() => child.kill(), 10_000);
    child.on('error', () => { clearTimeout(timer); resolve({ code: -1, output: '' }); });
    child.on('close', code => { clearTimeout(timer); resolve({ code, output }); });
  });
  if (result.code !== 0 || !result.output.includes(lock.version)) throw new Error('Locked CLI version probe failed');
  void adapter;
  return { ok: true, type: 'dry_run', cliVersion: lock.version, binaryChecksumVerified: true, designFilesVerified: manifest.files.length, realAcceptance: 'not_run' };
}

export async function main(argv = process.argv.slice(2)) {
  const { command, flags } = parse(argv);
  if (!['help', 'init-private', 'verify', 'identify', 'discover', 'history', 'poll', 'status', 'send-plan', 'send-dry-run', 'send-execute', 'reconcile'].includes(command)) throw new Error('Unknown command; run help');
  if (command === 'help') {
    print({ usage: 'node tools/phase1.mjs <command> [--profile .local/profile.json] [--operation id]', commands: ['init-private', 'verify', 'identify', 'discover', 'history', 'poll', 'status', 'send-plan', 'send-dry-run', 'send-execute', 'reconcile'], default: 'No real account operation without owner permission recorded in private profile. Read docs/phase1/runbook.md first.' });
    return;
  }
  if (command === 'init-private') {
    const file = privatePath(flags.profile || '.local/profile.json');
    if (existsSync(file)) throw new Error('Refusing to overwrite existing private profile');
    writePrivate(file, { binaryPath: '.local/cli/lark-cli', configDir: '.local/lark-config', statePath: '.local/state/messages.sqlite', configInstance: randomUUID(), pseudonymSalt: randomBytes(32).toString('hex'), binding: null, readPermit: null });
    print({ ok: true, profile: path.relative(ROOT, file), permissionGranted: false });
    return;
  }
  const { profile, lock } = loadProfile(flags);
  if (command === 'verify') { print(await offlineVerify(profile, lock)); return; }
  if (command === 'send-plan') {
    const planPath = privatePath('.local/send-plan.json');
    if (existsSync(planPath)) throw new Error('Review existing plan; refusing to silently replace its logical IDs');
    const plan = buildSendPlan(profile, selectionFor(profile));
    writePrivate(planPath, plan);
    print({ ok: true, type: 'dry_run', planDigest: validatePlan(plan, profile, selectionFor(profile)), maxWrites: 4, operations: plan.operations.map(op => ({ operationId: op.operationId, chatAlias: alias(profile, 'chat', op.chatId), mode: op.mode, text: op.text, parentOperationId: op.parentOperationId })), permissionGranted: false });
    return;
  }
  const adapter = await adapterFor(profile);
  if (command === 'send-dry-run') {
    const plan = json(privatePath('.local/send-plan.json'));
    validatePlan(plan, profile, selectionFor(profile));
    for (const op of plan.operations) {
      // Replies use a clearly synthetic message ID in offline preview; actual parent ID
      // only exists after the approved ordinary send has been verified.
      must(await (op.mode === 'send' ? adapter.sendText({ chatId: op.chatId, text: op.text, uuid: op.operationId, dryRun: true }) : adapter.replyText({ messageId: 'om_vesivo_dry_run_parent', text: op.text, uuid: op.operationId, dryRun: true, replyInThread: false })));
    }
    print({ ok: true, type: 'dry_run', operations: plan.operations.length, realWrites: 0, replyParent: 'synthetic_preview_only' });
    return;
  }
  requireReadPermit(profile, command === 'discover');
  if (command === 'identify') {
    const { binding, key, identity } = await checkedIdentity(profile, adapter, { first: true });
    writePrivate('.local/identified-binding.json', binding);
    writePrivate('.local/identity-observation.json', { cliVersion: lock.version, observedAt: new Date().toISOString(), binding, refreshTokenPresent: identity.refreshTokenPresent, refreshExpiresAt: identity.refreshExpiresAt, scopes: identity.scopes, authorizationRef: profile.readPermit.authorizationRef });
    print({ ok: true, type: 'real_read', accountAlias: alias(profile, 'account', key), bindingFile: '.local/identified-binding.json', next: 'Confirm expected account, then copy binding into the private profile. No chat messages read.' });
    return;
  }
  if (command === 'discover') {
    const { key } = await checkedIdentity(profile, adapter);
    const items = [], summaries = [];
    for (const chatType of ['p2p', 'group']) {
      let pageToken, pageCount = 0, complete = false;
      const seen = new Set();
      for (; pageCount < 100;) {
        const page = must(await adapter.listChats({ chatType, pageSize: 50, pageToken }));
        pageCount++;
        for (const item of page.items) {
          if (item.chatType !== chatType) throw new Error('CLI returned unexpected chat type');
          if (!items.some(x => x.chatId === item.chatId)) items.push(item);
        }
        if (!page.hasMore) { complete = true; break; }
        if (!page.nextPageToken || seen.has(page.nextPageToken)) throw new Error('Invalid or repeated discovery cursor');
        seen.add(page.nextPageToken);
        pageToken = page.nextPageToken;
      }
      summaries.push({ chatType, count: items.filter(c => c.chatType === chatType).length, pageCount, complete });
    }
    writePrivate('.local/discovery.json', { accountKey: key, cliVersion: lock.version, observedAt: new Date().toISOString(), items, summaries });
    print({ ok: summaries.every(s => s.complete), type: 'real_read', summaries, conversations: items.map(c => ({ chatAlias: alias(profile, 'chat', c.chatId), chatType: c.chatType, chatMode: c.chatMode, ...(c.chatType === 'p2p' ? { p2pTargetType: ['user', 'bot', 'app'].includes(c.p2pTargetType) ? c.p2pTargetType : 'unknown' } : {}) })), privateSelectionSource: '.local/discovery.json' });
    return;
  }
  const store = await stateFor(profile, adapter);
  try {
    if (command === 'status') {
      print({ ok: true, chats: store.listChats().map(c => ({ chatAlias: alias(profile, 'chat', c.chatId), chatType: c.chatType, messageCount: store.listMessages(c.chatId).length })), operations: store.listOperations().map(o => ({ operationId: o.operationId, status: o.status, hasMessageId: !!o.platformMessageId })) });
      return;
    }
    if (command === 'history' || command === 'poll') {
      const cycles = command === 'history' ? 1 : Number(flags.cycles || 6);
      const intervalMs = Number(flags['interval-ms'] || 10_000);
      const pageSize = 20, maxPages = 10;
      const permissionLimits = validateReadRunPermit(profile, { cycles, intervalMs, pageSize, maxPages });
      const selected = selectionFor(profile);
      for (const c of selected) store.selectChat({ chatId: c.chatId, chatType: c.chatType }, { historyStartSec: c.historyStartSec });
      const { MessagePoller } = await import('../src/messages/poller.js');
      const poller = new MessagePoller({ adapter, store, overlapSec: 3, pageSize, maxPages, maxRetries: 2 });
      const start = Date.now(), results = [];
      let failed = false;
      const controller = new AbortController();
      const stop = () => controller.abort();
      process.once('SIGINT', stop);
      try {
        // Each invocation has a finite end and an explicit stop; no autonomous replies.
        pollCycles: for (let cycle = 0; cycle < cycles && !controller.signal.aborted; cycle++) {
          for (const c of selected) {
            const result = await poller.syncChat(c.chatId, { signal: controller.signal });
            const safe = result?.ok === false ? { ...summarizePollResult(result), ok: false, kind: result.kind, resultUnknown: !!result.resultUnknown } : summarizePollResult(result);
            results.push({ cycle, chatAlias: alias(profile, 'chat', c.chatId), ...safe });
            if (result?.ok === false) { failed = true; break pollCycles; }
          }
          if (cycle + 1 < cycles && !controller.signal.aborted) await new Promise(resolve => {
            const done = () => { clearTimeout(timer); controller.signal.removeEventListener('abort', done); resolve(); };
            const timer = setTimeout(done, intervalMs);
            controller.signal.addEventListener('abort', done, { once: true });
          });
        }
        const summary = { ok: !failed, type: 'real_read', cliVersion: lock.version, authorizationRef: profile.readPermit.authorizationRef, permissionLimits, chatCount: selected.length, intervalMs, elapsedMs: Date.now() - start, results, stopped: controller.signal.aborted, stopReason: failed ? 'operation_failed' : controller.signal.aborted ? 'owner_stop' : 'bounded_run_completed', listRequestCount: results.reduce((sum, r) => sum + (r.requestCount || 0), 0), observedLatencyMs: results.flatMap(r => r.observedLatencyMs || []), requestCountScope: 'Message-list API calls including retries; excludes one identity user_info call, CLI internal refresh/probes, send and readback calls' };
        writePrivate(`.local/runs/poll-${Date.now()}.json`, summary);
        print(summary);
        if (failed) process.exitCode = 1;
      } finally { process.removeListener('SIGINT', stop); }
      return;
    }
    if (command === 'send-execute' || command === 'reconcile') {
      const plan = json(privatePath('.local/send-plan.json'));
      const planDigest = validatePlan(plan, profile, selectionFor(profile));
      const approval = json(privatePath('.local/send-approval.json'));
      if (approval.approvedBy !== 'user' || !approval.approvalId || !Number.isFinite(Date.parse(approval.approvedAt)) || approval.planDigest !== planDigest || (approval.expiresAt && (!Number.isFinite(Date.parse(approval.expiresAt)) || Date.parse(approval.expiresAt) <= Date.now()))) throw new Error('Need owner approval for exact reviewed plan digest');
      const op = plan.operations.find(o => o.operationId === flags.operation);
      if (!op) throw new Error('Choose a single approved operation ID');
      const { SendService } = await import('../src/messages/send-service.js');
      const sends = new SendService({ adapter, store });
      if (command === 'send-execute') {
        const parent = op.parentOperationId ? store.getOperation(op.parentOperationId) : null;
        if (op.parentOperationId && (parent?.status !== 'verified' || !parent.platformMessageId)) throw new Error('Reply parent must be the verified ordinary send from this plan');
        const parentMessageId = parent?.platformMessageId || null;
        sends.prepare({ operationId: op.operationId, chatId: op.chatId, text: op.text, parentMessageId, authorization: { ...approval, source: 'user_config', approvalId: `${approval.approvalId}:${op.operationId}`, accountKey: store.accountKey, identity: 'user', chatId: op.chatId, text: op.text, parentMessageId, maxUses: 1 } });
        await sends.dispatch(op.operationId);
      }
      // If the platform message ID is unknown, this only keeps the operation unknown.
      await sends.reconcile(op.operationId);
      const recorded = store.getOperation(op.operationId);
      print({ ok: recorded.status === 'verified', type: 'real_write', operationId: op.operationId, status: recorded.status, chatAlias: alias(profile, 'chat', op.chatId), messageAlias: recorded.platformMessageId ? alias(profile, 'message', recorded.platformMessageId) : null, receipt: 'Only platform readback verified; no recipient-delivered/read claim' });
      return;
    }
    throw new Error('Unknown command; run help');
  } finally { store.close(); }
}

function summarizePollResult(result) {
  // Explicit allowlist prevents raw message content and real IDs in aggregate logs.
  const value = result?.meta || result?.data || result || {};
  const safe = { ok: result?.ok !== false };
  for (const key of ['baseline', 'insertedCount', 'duplicateCount', 'requestCount', 'pageCount', 'retryCount', 'startTimeSec', 'endTimeSec', 'startedAtMs', 'completedAtMs', 'stopped']) {
    if (typeof value[key] === 'number' || typeof value[key] === 'boolean') safe[key] = value[key];
  }
  if (Array.isArray(value.observedLatencyMs) && value.observedLatencyMs.every(v => Number.isFinite(v) && v >= 0)) safe.observedLatencyMs = value.observedLatencyMs;
  return safe;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main().catch(error => {
    print(error.safeResult || { ok: false, kind: 'validation', message: error.message.startsWith('CLI') ? 'CLI operation failed; inspect sanitized adapter result' : error.message });
    process.exitCode = 1;
  });
}
