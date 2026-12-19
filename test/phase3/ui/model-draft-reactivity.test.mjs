import test from 'node:test';
import assert from 'node:assert/strict';
import { computed, effectScope, nextTick, ref, shallowRef, watch } from 'vue';
import { apiModelDraftIdentity, createModelDraftGuard, modelDraftIdentity, modelMode } from '../../../client/model-state.ts';

const api = { protocol: 'openai-chat-completions', model: 'fixture-model', endpoint: 'https://fixture.invalid/v1', fingerprint: 'api-one', ready: true, keyConfigured: true, keyHint: 'fixture', hardOutputTokenLimit: true, requiresReportedUsage: false };
const codex = { protocol: 'codex-app-server', model: 'fixture-codex', fingerprint: 'codex-one', ready: true, installationId: 'fixture-installation', executablePath: '/controlled/codex', version: 'fixture', authState: 'chatgpt', instructionSources: [], hardOutputTokenLimit: false, requiresReportedUsage: true };
function draftHarness(t) {
  const scope = effectScope();
  const state = scope.run(() => {
    const snapshot = shallowRef({ revision: 1, model: { ...api } });
    const saved = computed(() => snapshot.value.model);
    const apiConfig = computed(() => saved.value?.protocol === 'openai-chat-completions' ? saved.value : null);
    const mode = ref('api'), endpoint = ref(''), apiModel = ref(''), apiKey = ref(''), proof = ref(null), inspecting = ref(false);
    const guard = createModelDraftGuard(), counts = { selection: 0, api: 0, fingerprint: 0 };
    watch(() => modelDraftIdentity(saved.value), () => { counts.selection++; guard.invalidate(); mode.value = modelMode(saved.value); apiKey.value = ''; proof.value = null; }, { immediate: true });
    watch(() => apiModelDraftIdentity(apiConfig.value), () => { counts.api++; if (apiConfig.value) { endpoint.value = apiConfig.value.endpoint; apiModel.value = apiConfig.value.model; } }, { immediate: true });
    watch(() => saved.value?.fingerprint, () => { counts.fingerprint++; apiKey.value = ''; if (!inspecting.value) proof.value = null; });
    return { snapshot, mode, endpoint, apiModel, apiKey, proof, inspecting, guard, counts };
  });
  t.after(() => { scope.stop(); state.guard.close(); });
  return state;
}

test('fresh equal model objects and unrelated revisions retain Codex draft, API input and current request', async t => {
  const h = draftHarness(t);
  h.mode.value = 'chatgpt'; h.endpoint.value = 'https://edited.invalid/v1'; h.apiModel.value = 'edited-model'; h.apiKey.value = 'synthetic-unsaved-key'; h.proof.value = 'synthetic-proof';
  const request = h.guard.begin();
  for (const revision of [2, 3]) { h.snapshot.value = { revision, model: { ...api } }; await nextTick(); }
  h.snapshot.value = { ...h.snapshot.value, revision: 4 }; await nextTick();
  assert.equal(h.mode.value, 'chatgpt'); assert.equal(h.endpoint.value, 'https://edited.invalid/v1'); assert.equal(h.apiModel.value, 'edited-model');
  assert.equal(h.apiKey.value, 'synthetic-unsaved-key'); assert.equal(h.proof.value, 'synthetic-proof'); assert.equal(h.guard.accepts(request), true);
  assert.deepEqual(h.counts, { selection: 1, api: 1, fingerprint: 0 });
});

test('actual saved protocol and model changes invalidate the pending draft request', async t => {
  const h = draftHarness(t); h.proof.value = 'old-proof';
  const apiRequest = h.guard.begin(); h.snapshot.value = { revision: 2, model: { ...codex } }; await nextTick();
  assert.equal(h.mode.value, 'chatgpt'); assert.equal(h.guard.accepts(apiRequest), false); assert.equal(h.proof.value, null); assert.equal(h.counts.selection, 2);
  const codexRequest = h.guard.begin(); h.proof.value = 'old-model-proof';
  h.snapshot.value = { revision: 3, model: { ...codex, model: 'another-listed-model', fingerprint: 'codex-two' } }; await nextTick();
  assert.equal(h.guard.accepts(codexRequest), false); assert.equal(h.proof.value, null); assert.equal(h.counts.selection, 3);
});

test('API endpoint or model content refreshes API fields while equal snapshots preserve edits', async t => {
  const h = draftHarness(t); h.endpoint.value = 'https://local-edit.invalid/v1'; h.apiModel.value = 'local-edit';
  h.snapshot.value = { revision: 2, model: { ...api } }; await nextTick();
  assert.equal(h.endpoint.value, 'https://local-edit.invalid/v1'); assert.equal(h.apiModel.value, 'local-edit');
  h.snapshot.value = { revision: 3, model: { ...api, endpoint: 'https://new-saved.invalid/v1' } }; await nextTick();
  assert.equal(h.endpoint.value, 'https://new-saved.invalid/v1'); assert.equal(h.apiModel.value, api.model); assert.equal(h.counts.selection, 1); assert.equal(h.counts.api, 2);
  h.snapshot.value = { revision: 4, model: { ...api, model: 'new-saved-model' } }; await nextTick();
  assert.equal(h.apiModel.value, 'new-saved-model'); assert.equal(h.counts.selection, 2); assert.equal(h.counts.api, 3);
});

test('fingerprint-specific invalidation still clears idle proof but preserves the explicitly pending inspection', async t => {
  const h = draftHarness(t); h.mode.value = 'chatgpt'; h.apiKey.value = 'synthetic-key'; h.proof.value = 'idle-proof';
  h.snapshot.value = { revision: 2, model: { ...api, fingerprint: 'api-two' } }; await nextTick();
  assert.equal(h.mode.value, 'chatgpt'); assert.equal(h.apiKey.value, ''); assert.equal(h.proof.value, null); assert.equal(h.counts.selection, 1); assert.equal(h.counts.api, 1);
  h.inspecting.value = true; h.proof.value = 'new-explicit-inspection';
  h.snapshot.value = { revision: 3, model: { ...api, fingerprint: 'api-three' } }; await nextTick();
  assert.equal(h.proof.value, 'new-explicit-inspection'); assert.equal(h.counts.fingerprint, 2); assert.equal(h.counts.selection, 1);
});

test('equivalent conversation and approval objects preserve edits, messages and review while actual identities invalidate them', async t => {
  const scope = effectScope(); t.after(() => scope.stop());
  const h = scope.run(() => {
    const state = shallowRef({ chats: [{ chatId: 'oc_one', permissionRevision: 1 }, { chatId: 'oc_two', permissionRevision: 1 }], approval: { approvalId: 'approval-one', digest: 'digest-one', policyVersion: 1, chatId: 'oc_one' } });
    const activeId = ref('oc_one'), selected = computed(() => state.value.chats.find(chat => chat.chatId === activeId.value));
    const actionDraft = ref('local unsaved action'), messages = ref(['local saved message']), reviewed = ref(true), counts = { chat: 0, approval: 0 };
    watch([() => selected.value?.chatId, () => selected.value?.permissionRevision], () => { counts.chat++; actionDraft.value = 'updated from saved permission'; messages.value = []; });
    watch([() => state.value.approval.approvalId, () => state.value.approval.digest, () => state.value.approval.policyVersion, () => state.value.approval.chatId], () => { counts.approval++; reviewed.value = false; });
    return { state, activeId, actionDraft, messages, reviewed, counts };
  });
  h.state.value = { chats: h.state.value.chats.map(chat => ({ ...chat })), approval: { ...h.state.value.approval } }; await nextTick();
  assert.equal(h.actionDraft.value, 'local unsaved action'); assert.deepEqual(h.messages.value, ['local saved message']); assert.equal(h.reviewed.value, true); assert.deepEqual(h.counts, { chat: 0, approval: 0 });
  h.state.value = { ...h.state.value, chats: h.state.value.chats.map(chat => chat.chatId === 'oc_one' ? { ...chat, permissionRevision: 2 } : { ...chat }) }; await nextTick();
  assert.equal(h.counts.chat, 1); assert.deepEqual(h.messages.value, []);
  h.activeId.value = 'oc_two'; await nextTick(); assert.equal(h.counts.chat, 2);
  for (const patch of [{ digest: 'digest-two' }, { policyVersion: 2 }, { chatId: 'oc_two' }, { approvalId: 'approval-two' }]) {
    const before = h.counts.approval; h.reviewed.value = true;
    h.state.value = { ...h.state.value, approval: { ...h.state.value.approval, ...patch } }; await nextTick();
    assert.equal(h.counts.approval, before + 1); assert.equal(h.reviewed.value, false);
  }
});

test('same-revision snapshots do not request detail or page reloads, but actual revisions and targets do', async t => {
  const scope = effectScope(); t.after(() => scope.stop());
  const h = scope.run(() => {
    const snapshot = shallowRef({ revision: 4, connection: { accountAlias: 'account-one' }, data: { bodyCount: 5, taskCount: 2 }, unrelated: 'old' });
    const activeId = ref('task-one'), counts = { detail: 0, page: 0 };
    watch([() => activeId.value, () => snapshot.value.revision], () => { counts.detail++; });
    watch([() => snapshot.value.connection.accountAlias, () => snapshot.value.revision, () => snapshot.value.data.bodyCount, () => snapshot.value.data.taskCount], () => { counts.page++; });
    return { snapshot, activeId, counts };
  });
  for (const unrelated of ['new-one', 'new-two']) { const previous = h.snapshot.value; h.snapshot.value = { ...previous, connection: { ...previous.connection }, data: { ...previous.data }, unrelated }; await nextTick(); }
  assert.deepEqual(h.counts, { detail: 0, page: 0 });
  h.snapshot.value = { ...h.snapshot.value, revision: 5 }; await nextTick(); assert.deepEqual(h.counts, { detail: 1, page: 1 });
  h.activeId.value = 'task-two'; await nextTick(); assert.deepEqual(h.counts, { detail: 2, page: 1 });
  h.snapshot.value = { ...h.snapshot.value, data: { bodyCount: 0, taskCount: 2 } }; await nextTick(); assert.equal(h.counts.page, 2);
  h.snapshot.value = { ...h.snapshot.value, connection: { accountAlias: 'account-two' } }; await nextTick(); assert.equal(h.counts.page, 3);
});
