import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';

const CHAT = 'oc_fixture_task_budget';
const final = () => ({ role: 'assistant', content: 'Synthetic task still requires evidence.' });
const tool = (name, args) => ({ role: 'assistant', content: null, toolCalls: [{ id: randomUUID(), name, arguments: args }] });

function fixture(t, { respond = final } = {}) {
  let clock = Date.parse('2026-11-24T10:00:00Z');
  const db = new DatabaseSync(':memory:');
  const context = {
    accountKey: 'a'.repeat(64),
    binding: { platform: 'feishu', tenantId: 'tenant_fixture', appId: 'app_fixture', userOpenId: 'ou_fixture_owner', configInstance: 'config_fixture' },
    verified: true, paused: false, sleeping: false, epoch: 0,
    chats: [{ chatId: CHAT, chatType: 'group', chatMode: 'group', selectable: true, selected: true, paused: false,
      marker: false, permissionRevision: 1, decision: 'allowed', expiresAtMs: clock + 3600000 }],
    scopeGranted: [],
    model: { fingerprint: 'f'.repeat(64), protocol: 'codex-app-server', ready: true, hardOutputTokenLimit: false, requiresReportedUsage: true },
  };
  const grant = { grantId: 'grant_fixture', chatIds: [CHAT], decision: 'allowed', expiresAtMs: clock + 3600000,
    earliestReadSec: clock / 1000 - 300, maxWindowsPerChat: 1, minIntervalMs: 1000,
    usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: clock }] };
  const state = { calls: [], reads: 0, identity: 0, external: 0, messages: [] };
  const host = {
    context: () => context, listMessages: () => structuredClone(state.messages), readGrants: () => [grant],
    readWindow: async () => { state.reads++; assert.fail('This isolated budget test has no remaining platform-read window'); },
    assertBinding: async () => { state.identity++; assert.fail('Only local synthetic tools are permitted in this fixture'); },
    tools: Object.fromEntries(['documents_search', 'documents_read', 'messages_reply', 'messages_reconcile', 'calendar_free_busy', 'calendar_create', 'calendar_reconcile']
      .map(name => [name, async () => { state.external++; assert.fail(`Unexpected synthetic external tool: ${name}`); }])),
  };
  const model = { complete: async request => {
    state.calls.push(structuredClone(request));
    const message = await respond(request, state.calls.length);
    if (message?.ok === false) return { ...message, callId: request.callId };
    return { callId: request.callId, ok: true, modelFingerprint: request.modelFingerprint, message,
      usage: { promptTokens: 10, completionTokens: 5, totalTokens: 15 } };
  } };
  let agent = new AgentRuntime({ db, host, model, now: () => clock });
  const policy = () => ({ chatId: CHAT, enabled: true, expiresAtMs: clock + 3500000,
    readGrantId: grant.grantId, modelConsent: true, actions: ['create_tasks', 'follow_up'],
    documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [] });
  const task = () => agent.snapshot().tasks[0];
  const savedPolicy = () => agent.snapshot().policies[0];
  const save = async () => { await agent.handle('agent.policy.save', policy()); await agent.settle(); };
  const start = async () => {
    await save(); await agent.handle('agent.configure', { enabled: true }); await agent.settle();
    await agent.handle('tasks.create', { chatId: CHAT, title: 'Synthetic bounded task', instruction: 'Wait for actual evidence.',
      dueAtMs: null, completionCriteria: 'Actual delivery evidence or owner confirmation.' });
    await agent.settle(); return task().taskId;
  };
  const resume = async () => { await agent.handle('tasks.control', { taskId: task().taskId, action: 'resume' }); await agent.settle(); };
  t.after(async () => {
    await agent.close(); db.close();
    assert.equal(state.reads, 0); assert.equal(state.identity, 0); assert.equal(state.external, 0);
  });
  return { db, context, state, task, policy, savedPolicy, save, start, resume,
    get agent() { return agent; },
    restart: async () => { await agent.close(); agent = new AgentRuntime({ db, host, model, now: () => clock }); },
    addPeer: async () => {
      clock += 1000;
      state.messages.push({ mentionOpenIds:['ou_fixture_owner'], messageId: `om_fixture_peer_${state.messages.length}`, chatId: CHAT, createTimeMs: clock, firstSeenMs: clock,
        msgType: 'text', text: 'Synthetic new information, without permission to change a budget.', source: 'peer',
        eligibleForReply: true, baseline: false, sender: { id: 'ou_fixture_peer', type: 'user' } });
      agent.kick(); await agent.settle();
    },
  };
}

test('removed limits cannot be submitted through policy or default commands', async t => {
  const f=fixture(t);
  for (const budget of [{}, {maxTaskModelCalls:1}, {maxTokens:2048}, {maxWrites:0}, {activeHoursEnd:1}]) {
    await assert.rejects(f.agent.handle('agent.policy.save',{...f.policy(),budget}),e=>e.kind==='validation');
    await assert.rejects(f.agent.handle('agent.budget.save',{budget}));
  }
  assert.equal(f.savedPolicy(),undefined);
  assert.equal('budget' in f.agent.snapshot(),false);
});

test('old exhausted model and tool limits cannot block a new run after restart', async t => {
  const f=fixture(t);
  await f.start();
  const limits={maxTaskModelCalls:1,maxModelCalls:1,maxTokens:1,maxToolCalls:1,maxDurationMs:1,maxWrites:0};
  f.agent.storage.set('budget',limits);
  f.agent.storage.savePolicy({...f.savedPolicy(),budget:limits,reservedTokens:11200});
  await f.restart();
  assert.equal('budget' in f.savedPolicy(),false);
  await f.resume();
  assert.equal(f.state.calls.length,2);
  assert.equal(f.savedPolicy().usage.tokens,30);
  assert.equal(f.savedPolicy().reservedTokens,11200);
  assert.equal(f.db.prepare('SELECT sum(reserved_tokens) n FROM agent_calls').get().n,0);
});

test('manual retries preserve accounting across policy edits without lifetime limits', async t => {
  const f=fixture(t);
  const taskId=await f.start();
  for(let n=1;n<25;n++)await f.resume();
  assert.equal(f.task().taskId,taskId);
  assert.equal(f.task().usage.modelCalls,25);
  assert.equal(f.savedPolicy().usage.tokens,375);
  const usage=structuredClone(f.savedPolicy().usage);
  f.context.paused=true;await f.save();
  assert.deepEqual(f.savedPolicy().usage,usage);
  assert.equal('budget' in f.savedPolicy(),false);
});

test('persistent wait, restart and peer input preserve the original task and accumulated calls', async t => {
  const f = fixture(t, { respond: () => tool('tasks_wait', { reason: 'Waiting for synthetic delivery.', dueAtMs: null }) });
  const taskId = await f.start(); await f.resume();
  assert.equal(f.task().status, 'waiting_information');
  const policyBefore = f.db.prepare('SELECT policy_json FROM agent_policies').get().policy_json;
  const usageBefore = structuredClone(f.task().usage);
  await f.restart();
  assert.equal(f.state.calls.length, 2);
  assert.deepEqual(f.task().usage, usageBefore);
  assert.equal(f.db.prepare('SELECT policy_json FROM agent_policies').get().policy_json, policyBefore);
  await f.addPeer();
  assert.equal(f.task().taskId, taskId);
  assert.equal(f.agent.snapshot().tasks.length, 1);
  assert.equal(f.task().usage.modelCalls, 3);
  assert.equal(f.savedPolicy().usage.modelCalls, 3);
  assert.equal(f.task().usage.toolCalls, 3);
});

test('failed calls remain recorded and never reserve a future turn', async t => {
  const f=fixture(t,{respond:()=>({ok:false,error:{kind:'protocol',message:'Untrusted fixture detail'}})});
  await f.start();
  const before=f.db.prepare('SELECT * FROM agent_calls').get();
  assert.equal(before.reserved_tokens,0);
  assert.equal(f.savedPolicy().usage.unreportedModelCalls,1);
  await f.restart();await f.resume();
  assert.equal(f.state.calls.length,2);
  assert.equal(f.savedPolicy().usage.unreportedModelCalls,2);
  assert.equal(f.savedPolicy().usage.tokens,0);
  assert.deepEqual(f.db.prepare('SELECT * FROM agent_calls WHERE call_id=?').get(before.call_id),before);
});

test('an uninterrupted run remains bounded at eight turns', async t => {
  const f = fixture(t, { respond: () => tool('memory_search', { query: 'Synthetic local lookup' }) });
  await f.start();
  assert.equal(f.state.calls.length, 8);
  assert.equal(f.task().usage.modelCalls, 8);
  assert.equal(f.task().usage.toolCalls, 7);
  assert.equal(f.task().status, 'waiting_owner');
  assert.equal('budget' in f.savedPolicy(),false);
});
