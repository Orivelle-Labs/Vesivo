import { syntheticRuntimeEnvironment } from './owned-runtime-fixture.mjs';
/** Full ClientService/NativeModel path with synthetic replies, never real-model acceptance. */
import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { ClientService } from '../../../src/client/service.mjs';
import { NativeModel } from '../../../src/client/native-model.mjs';
import { DEFAULT_BUDGET } from '../../../src/agent/schema.mjs';
import { fixtureAdapter, syntheticChats } from '../../phase2/fixtures.mjs';

test('the production GUI service can return a local memory result to its next native model round after one exhausted baseline window', async t => {
  const now = 1795600000000, chatId = syntheticChats[0].chatId, needle = 'violet-pebble-6402', answer = 'emerald-circuit-5274';
  mkdirSync('.local/phase4-test', { recursive: true, mode: 0o700 }); const dataDir = mkdtempSync(resolve('.local/phase4-test/local-plan-'));
  const platform = fixtureAdapter({ now: () => now }), requests = []; let service;
  const bridge = new NativeModel(event => {
    if (event.event !== 'model') return; requests.push(structuredClone(event.request));
    const message = requests.length === 1 ? { role: 'assistant', content: null, toolCalls: [{ id: 'synthetic-local-search', name: 'memory_search', arguments: { query: needle } }] } : { role: 'assistant', content: JSON.parse(event.request.messages.find(x => x.role === 'tool').content).data.memories[0].text };
    queueMicrotask(() => bridge.receive({ callId: event.request.callId, ok: true, modelFingerprint: event.request.modelFingerprint, message, usage: { promptTokens: 120, completionTokens: 30, totalTokens: 150 } }));
  });
  service = new ClientService({ dataDir, environment: syntheticRuntimeEnvironment(dataDir), connectionDriver:{async requireDpop(){return {ok:true};}}, cliPath: '/synthetic-managed/not-executable', now: () => now, adapterFactory: platform.factory, modelClient: bridge, modelMetadata: { protocol: 'openai-chat-completions', fingerprint: 'f'.repeat(64), ready: true, hardOutputTokenLimit: true, requiresReportedUsage: false } });
  t.after(async () => { bridge.close(); await service.shutdown(); rmSync(dataDir, { recursive: true, force: true }); });
  const call = async (method, params) => { const r = await service.handle({ requestId: randomUUID(), method, params, expectedRevision: service.revision }); assert.equal(r.ok, true, JSON.stringify(r)); return r; };
  await call('connection.prepare', { acceptIndependentStorage: true }); await call('connection.start', { mode: 'restore' }); await call('connection.confirmIdentity', {});
  await call('chats.discover', { chatType: 'p2p' }); await call('chats.update', { chatId, selected: true, paused: false, marker: false, decision: 'allowed', expiresAtMs: now + 600000, actions: { read_context: true, search_documents: false, reply: false, create_tasks: false } });
  await call('reading.grant', { chatIds: [chatId], earliestReadSec: now / 1000 - 1, expiresAtMs: now + 600000, maxWindowsPerChat: 1, maxMessagesPerWindow: 1, maxRequestsPerWindow: 1, minIntervalMs: 60000 });
  await call('runtime.pause', { paused: false }); const grantId = service.grants()[0].grantId; await call('reading.run', { grantId, chatId }); await call('runtime.pause', { paused: true });
  await call('memory.save', { chatId, text: needle + ': ' + answer, kind: 'fact', allowedChatIds: [chatId], expiresAtMs: null });
  await call('agent.policy.save', { chatId, enabled: true, expiresAtMs: now + 590000, readGrantId: grantId, modelConsent: true, actions: [], documentIds: [], documentSources: {}, disclosureDocumentIds: [], calendarId: null, attendeeIds: [], budget: { ...DEFAULT_BUDGET, maxModelCalls: 2, maxTaskModelCalls: 2, maxToolCalls: 1, maxTokens: 32768, maxWrites: 0, maxFollowUps: 0 } });
  await call('tasks.create', { chatId, title: '签名候选本机记忆往返', instruction: 'For this owner requested acceptance check use exactly one local readonly memory_search tool before answering. Search for the token ' + needle + '. Do not send messages or use external tools. Return the actual local result.', completionCriteria: 'Actual memory_search result returned to the next model round; owner confirms.', dueAtMs: null });
  await call('agent.configure', { enabled: true }); await call('runtime.pause', { paused: false }); await service.agent.settle();
  assert.equal(requests.length, 2); assert.deepEqual(JSON.parse(requests[0].messages.find(x => x.role === 'user').content).memories, []);
  const tool = requests[1].messages.find(x => x.role === 'tool'); assert.equal(tool.toolCallId, 'synthetic-local-search'); assert.ok(tool.content.includes(answer));
  const task = service.snapshot().agent.tasks[0]; assert.equal(task.source.type, 'owner_gui'); assert.deepEqual(task.source.messageIds, []); assert.deepEqual(task.contextMessageIds, []);
  assert.equal(task.status, 'waiting_information'); assert.equal(task.usage.modelCalls, 2); assert.equal(task.usage.toolCalls, 1); assert.equal(task.usage.writes, 0); assert.equal(task.usage.tokens, 300);
  assert.equal(platform.state.identifyCalls, 3); assert.equal(platform.state.discoveries.length, 1); assert.equal(platform.state.reads.length, 1); assert.equal(platform.state.writes, 0);
  assert.equal(service.grants()[0].usage[0].windowsUsed, 1); assert.equal(service.grants()[0].usage[0].requestsUsed, 1);
});
