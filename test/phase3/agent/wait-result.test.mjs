import { confirmReply } from '../confirm-reply.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';

const CHAT = 'oc_wait_fixture', QUESTION = 'om_wait_question', ACK = 'om_wait_ack';
const OLD = '上一轮请求不兼容，未发送协调消息。';
const WAIT = '协调消息已核对，等待对方确认选时；尚未完成会议安排。';
const tool = (name, args, id = randomUUID()) => ({ role: 'assistant', content: null, toolCalls: [{ id, name, arguments: args }] });
const final = content => ({ role: 'assistant', content });

async function fixture(t) {
  let clock = Date.parse('2026-11-24T10:00:00Z');
  const db = new DatabaseSync(':memory:');
  const context = { accountKey: 'a'.repeat(64), verified: true, paused: false, sleeping: false, epoch: 0,
    chats: [{ chatId: CHAT, selected: true, selectable: true, paused: false, decision: 'allowed', expiresAtMs: clock + 3600000, permissionRevision: 1, marker: false }],
    model: { fingerprint: 'f'.repeat(64), protocol: 'codex-app-server', ready: true, hardOutputTokenLimit: false, requiresReportedUsage: true } };
  const grant = { grantId: 'grant_wait_fixture', chatIds: [CHAT], decision: 'allowed', expiresAtMs: clock + 3600000,
    earliestReadSec: clock / 1000 - 300, maxWindowsPerChat: 1, minIntervalMs: 1000,
    usage: [{ chatId: CHAT, windowsUsed: 1, requestsUsed: 1, lastStartedAtMs: clock }] };
  const messages = [], state = { queue: [], requests: [], writes: 0, bindings: 0, reads: 0, beforeWait: null };
  let agent;
  const policy = maxTokens => ({ chatId: CHAT, enabled: true, expiresAtMs: clock + 3500000, readGrantId: grant.grantId,
    modelConsent: true, actions: ['reply', 'create_tasks', 'follow_up'], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [],
    budget: { ...DEFAULT_BUDGET, maxTokens, maxWrites: 1, activeHoursStart: 0, activeHoursEnd: 24 } });
  const task = () => agent.storage.tasks(context.accountKey, CHAT)[0];
  const operations = () => db.prepare('SELECT * FROM agent_operations ORDER BY operation_id').all();
  const host = { context: () => context, listMessages: () => structuredClone(messages), readGrants: () => [grant],
    readWindow: async () => { state.reads++; assert.fail('No platform read window remains in this fixture'); },
    assertBinding: async signal => { assert.equal(signal.aborted, false); state.bindings++; },
    tools: { messages_reply: async (args, ctx) => {
      ctx.assertAuthorized(); state.writes++;
      assert.equal(args.chatId, CHAT); assert.equal(args.parentMessageId, QUESTION);
      return { ok: true, status: 'verified', data: { operationId: ctx.operationId, platformMessageId: 'om_wait_sent' },
        evidence: { operationId: ctx.operationId, platformMessageId: 'om_wait_sent', level: 'platform_readback' } };
    } },
  };
  const model = { complete: async request => {
    state.requests.push(structuredClone(request));
    const next = state.queue.shift(); assert.ok(next, 'Every model response must be a supplied synthetic fixture');
    const message = typeof next === 'function' ? next(request) : next;
    if (message.ok === false) return { ...message, callId: request.callId };
    return { callId: request.callId, modelFingerprint: request.modelFingerprint, ok: true, message,
      usage: { promptTokens: 120, completionTokens: 30, totalTokens: 150 } };
  } };
  const onChange = () => {
    const current = agent && task();
    if (current?.steps.at(-1)?.name === 'tasks_wait' && current.steps.at(-1).status === 'running') {
      state.beforeWait = { task: structuredClone(current), policy: agent.storage.policy(context.accountKey, CHAT), operations: operations(),
        calls: db.prepare('SELECT * FROM agent_calls ORDER BY created_ms,call_id').all() };
    }
  };
  const open = () => new AgentRuntime({ db, host, model, now: () => clock, onChange });
  agent = open();
  t.after(async () => { await agent.close(); db.close(); assert.equal(state.reads, 0); });
  const peer = async (id, text) => {
    messages.push({ messageId: id, chatId: CHAT, createTimeMs: clock, firstSeenMs: clock, msgType: 'text', text,
      source: 'peer', eligibleForReply: true, baseline: false, sender: { id: 'ou_wait_peer', type: 'user' } });
    agent.kick(); await agent.settle();
  };
  await agent.handle('agent.policy.save', policy(20000)); await agent.settle();
  await agent.handle('agent.configure', { enabled: true }); await agent.settle();
  return { db, state, context, task, operations, get agent() { return agent; }, now: () => clock,
    resume: async () => { await agent.handle('tasks.control', { taskId: task().taskId, action: 'resume' }); await agent.settle(); },
    begin: async (response = final(OLD)) => { state.queue.push(response); await peer(QUESTION, 'Please coordinate a permitted meeting after checking the facts.'); },
    allowAfterFailure: async () => { context.paused = true; await agent.handle('agent.policy.save', policy(80000)); await agent.settle(); context.paused = false; },
    peerAck: async () => { clock += 1000; await peer(ACK, 'The agreed meeting arrangement has actually been received and confirmed.'); },
    reopen: async () => { await agent.close(); agent = open(); },
  };
}

async function verifiedSendThenWait(f, dueAtMs) {
  // Unknown usage predates the later assistant's failure explanation. The
  // unknown reply itself correctly clears result; the later final supplies OLD.
  await f.begin({ ok: false, error: { kind: 'protocol', message: 'Private fixture detail must not propagate' } });
  assert.equal(f.task().status, 'waiting_owner');
  assert.equal(f.task().result, null);
  assert.equal(f.task().steps.at(-1).status, 'failed');
  const failedStep = structuredClone(f.task().steps.at(-1));
  const frozen = f.agent.storage.policy(f.context.accountKey, CHAT).reservedTokens;
  assert.ok(frozen > 0);
  await f.allowAfterFailure();
  f.state.queue.push(final(OLD)); await f.resume();
  assert.equal(f.task().result.summary, OLD);
  assert.equal(f.task().status, 'waiting_owner');
  f.state.queue.push(
    tool('messages_reply', { chatId: CHAT, text: 'Synthetic coordination message sent for review.', parentMessageId: QUESTION, sourceDocumentIds: [] }, 'fixture_verified_send'),
    request => {
      const receipt = request.messages.find(message => message.role === 'tool' && message.toolCallId === 'fixture_verified_send');
      assert.equal(JSON.parse(receipt.content).status, 'verified', 'The real local tool receipt must reach the next model round');
      return tool('tasks_wait', { reason: WAIT, dueAtMs }, 'fixture_current_wait');
    },
  );
  await f.resume();
  await confirmReply(f.agent);
  return { failedStep, frozen };
}

test('successful wait replaces an obsolete failure summary after a verified send and persists without changing history', async t => {
  for (const due of ['no timer', 'future timer']) await t.test(due, async t => {
    const f = await fixture(t), dueAtMs = due === 'no timer' ? null : f.now() + 300000;
    const { failedStep, frozen } = await verifiedSendThenWait(f, dueAtMs);
    const current = f.task(), before = f.state.beforeWait;
    assert.equal(current.status, 'waiting_information');
    assert.equal(current.reason, WAIT);
    assert.deepEqual(current.result, { summary: WAIT });
    assert.equal(current.dueAtMs, dueAtMs);
    assert.notEqual(current.result.summary, OLD);
    assert.deepEqual(current.usage, before.task.usage);
    assert.deepEqual(current.source, before.task.source);
    assert.deepEqual(current.steps.slice(0, -1), before.task.steps.slice(0, -1));
    assert.deepEqual(current.steps.find(step => step.stepId === failedStep.stepId), failedStep);
    assert.deepEqual(f.operations(), before.operations);
    assert.deepEqual(f.db.prepare('SELECT * FROM agent_calls ORDER BY created_ms,call_id').all(), before.calls);
    assert.equal(f.agent.storage.policy(f.context.accountKey, CHAT).reservedTokens, frozen);
    assert.deepEqual(f.agent.storage.policy(f.context.accountKey, CHAT).usage, before.policy.usage);
    assert.equal(current.steps.at(-1).status, 'completed');
    assert.equal(current.steps.find(step => step.stepId === 'fixture_verified_send').status, 'completed');
    assert.equal(current.steps.find(step => step.stepId === 'fixture_verified_send').result.status, 'verified');
    assert.equal(f.state.writes, 1);
    const transcript = f.agent.storage.context(current.taskId);
    assert.equal(transcript.find(message => message.role === 'assistant' && message.toolCalls?.[0]?.id === 'fixture_current_wait').toolCalls[0].arguments.reason, WAIT);
    assert.deepEqual(JSON.parse(transcript.find(message => message.role === 'tool' && message.toolCallId === 'fixture_current_wait').content),
      { ok: true, data: { status: 'waiting_information', dueAtMs } });
    const savedTask = JSON.stringify(current), savedContext = JSON.stringify(transcript), requests = f.state.requests.length;
    await f.reopen();
    assert.equal(JSON.stringify(f.task()), savedTask);
    assert.equal(JSON.stringify(f.agent.storage.context(current.taskId)), savedContext);
    assert.equal(f.state.requests.length, requests);
    assert.equal(f.state.writes, 1);
    assert.equal(f.task().status, 'waiting_information');
  });
});

test('invalid wait parameters do not overwrite an earlier result or fabricate a successful waiting step', async t => {
  const f = await fixture(t); await f.begin();
  f.state.queue.push(tool('tasks_wait', { reason: ' ', dueAtMs: null })); await f.resume();
  assert.equal(f.task().status, 'waiting_owner');
  assert.deepEqual(f.task().result, { summary: OLD });
  assert.equal(f.task().steps.some(step => step.name === 'tasks_wait'), false);
  assert.equal(f.task().usage.toolCalls, 0);
  assert.equal(f.state.writes, 0);
});

test('a later self-update retains peer completion evidence and settles its canonical step after the new wait result', async t => {
  const f = await fixture(t); await verifiedSendThenWait(f, null);
  const taskId = f.task().taskId;
  f.state.queue.push(request => tool('tasks_update', {
    taskId: request.taskId, title: f.task().title, dueAtMs: null, completionCriteria: f.task().completionCriteria,
    status: 'completed', completionMessageIds: [ACK],
  }, 'fixture_self_complete'));
  await f.peerAck();
  const current = f.task();
  assert.equal(current.taskId, taskId);
  assert.equal(current.status, 'completed');
  assert.deepEqual(current.result.evidence, { messageIds: [ACK] });
  assert.notEqual(current.result.summary, WAIT);
  assert.equal(current.steps.find(step => step.stepId === 'fixture_current_wait').status, 'completed');
  const update = current.steps.find(step => step.stepId === 'fixture_self_complete');
  assert.equal(update.status, 'completed');
  assert.deepEqual(update.result.evidence, { messageIds: [ACK] });
  assert.equal(current.steps.some(step => step.status === 'running'), false);
  assert.deepEqual(current.pendingCalls, []);
  assert.equal(JSON.parse(f.agent.storage.context(taskId).find(message => message.role === 'tool' && message.toolCallId === update.stepId).content).data.status, 'completed');
  const before = JSON.stringify(current), requests = f.state.requests.length;
  await f.reopen(); await assert.rejects(f.agent.handle('tasks.control', { taskId, action: 'resume' }), /不能继续/);
  assert.equal(JSON.stringify(f.task()), before);
  assert.equal(f.state.requests.length, requests);
  assert.equal(f.state.writes, 1);
});
