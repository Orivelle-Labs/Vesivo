import test from 'node:test';
import assert from 'node:assert/strict';
import { canSaveCodex, codexInspectionLabel, createModelDraftGuard, modelBudgetDescription, modelDisplayLabel, modelMode, modelReady, modelStatusLabel } from '../../../client/model-state.ts';
import { tokenUsageLabels } from '../../../client/agent.ts';

const now = 1_800_000_000_000;
const inspection = { installationId: 'installation-one', executablePath: '/controlled/Codex.app/Contents/Resources/codex', version: 'fixture-version', profile: 'vesivo-isolated-local-auth-v1', authenticationSource: { kind: 'local-codex-auth', readOnly: true }, authState: 'chatgpt', compatible: true, models: [{ id: 'model-one', name: '受控模型', isDefault: true }], inspectionId: 'proof-one', expiresAtMs: now + 30_000, reason: null, instructionSources: [{ path: 'builtin:vesivo-codex-instructions:v1', sha256: 'a'.repeat(64) }] };

test('Codex readiness has no API-key dependency and a restored unchecked config is not ready', () => {
  const codex = { protocol: 'codex-app-server', profile: 'vesivo-isolated-local-auth-v1', authenticationSource: { kind: 'local-codex-auth', readOnly: true }, instructionSources: inspection.instructionSources, ready: true, model: 'model-one', authState: 'chatgpt', fingerprint: 'opaque' };
  assert.equal('keyConfigured' in codex, false);
  assert.equal(modelReady(codex), true);
  assert.equal(modelReady({ ...codex, authenticationSource: undefined }), false);
  assert.equal(modelMode(codex), 'codex');
  assert.equal(modelDisplayLabel(codex), '本机 Codex · model-one');
  assert.equal(modelReady({ ...codex, ready: false, authState: 'needs_check' }), false);
  assert.equal(modelStatusLabel({ ...codex, ready: false, authState: 'needs_check' }), '已保存，需重新核对');
  assert.equal(modelMode({ protocol: 'openai-chat-completions', ready: true, keyConfigured: true }), 'api');
  assert.equal(modelReady({ protocol: 'openai-chat-completions', ready: true, keyConfigured: true }), true);
});

test('saving Codex requires the exact fresh inspection, listed model and explicit instruction consent', () => {
  assert.equal(canSaveCodex(inspection, 'installation-one', 'model-one', now, false), false);
  assert.equal(canSaveCodex(inspection, 'installation-one', 'model-one', now, true), true);
  assert.equal(canSaveCodex(inspection, 'installation-other', 'model-one', now, true), false);
  assert.equal(canSaveCodex(inspection, 'installation-one', 'guessed-model', now, true), false);
  assert.equal(canSaveCodex(inspection, 'installation-one', 'model-one', now + 30_000, true), false);
  for (const patch of [{ authState: 'api_key' }, { authState: 'signed_out' }, { compatible: false }, { inspectionId: null }, { authenticationSource: undefined }, { authenticationSource: { kind: 'local-codex-auth', readOnly: false } }]) assert.equal(canSaveCodex({ ...inspection, ...patch }, 'installation-one', 'model-one', now, true), false);
  assert.equal(canSaveCodex({ ...inspection, instructionSources: [] }, 'installation-one', 'model-one', now), false);
});

test('authentication and compatibility states never imply subscription inference has passed', () => {
  assert.match(codexInspectionLabel(inspection, now), /尚未进行推理测试/);
  assert.match(codexInspectionLabel({ ...inspection, authState: 'api_key' }, now), /不能作为订阅接入/);
  assert.match(codexInspectionLabel({ ...inspection, authState: 'signed_out' }, now), /鉴权尚未就绪/);
  assert.match(codexInspectionLabel({ ...inspection, compatible: false }, now), /不满足/);
  assert.match(codexInspectionLabel(inspection, now + 30_000), /已过期/);
});

test('an inspection response arriving after a mode or installation change cannot fill the new draft', async () => {
  const guard = createModelDraftGuard();
  let resolveOld, resolveCurrent, applied = null;
  const oldRequest = guard.begin();
  const oldReply = new Promise(resolve => { resolveOld = resolve; }).then(value => { if (guard.accepts(oldRequest)) applied = value; });
  guard.invalidate(); // Owner switches to API, then selects a different Codex installation.
  const currentRequest = guard.begin();
  const currentReply = new Promise(resolve => { resolveCurrent = resolve; }).then(value => { if (guard.accepts(currentRequest)) applied = value; });
  resolveOld('old-inspection'); await oldReply; assert.equal(applied, null);
  resolveCurrent('current-inspection'); await currentReply; assert.equal(applied, 'current-inspection');
  guard.close(); assert.equal(guard.accepts(currentRequest), false);
});

test('a mode change invalidates pending work and never carries forward instruction consent', () => {
  const guard = createModelDraftGuard();
  const request = guard.begin();
  guard.invalidate();
  assert.equal(guard.accepts(request), false);
  assert.equal(canSaveCodex(inspection, 'installation-one', 'model-one', now), false);
  assert.equal(canSaveCodex(inspection, 'installation-one', 'model-one', now, true), true);
});

test('Codex budget explains a next-round threshold and unreported rounds without inventing usage', () => {
  const copy = modelBudgetDescription('codex-app-server');
  assert.match(copy, /停止下一轮/); assert.match(copy, /单轮可能超过/); assert.match(copy, /冻结值不代表实际/);
  const labels = tokenUsageLabels({ modelCalls: 2, toolCalls: 0, tokens: 0, writes: 0, unreportedModelCalls: 2 }, 20_000);
  assert.ok(labels.includes('有 2 轮用量未报告'));
  assert.ok(!labels.some(label => label.includes('token 0')));
  assert.ok(labels.some(label => label.includes('不代表实耗')));
  assert.doesNotMatch(modelBudgetDescription('openai-chat-completions'), /订阅额度/);
});

test('prior Codex profile cannot become ready or be saved under the new isolation contract', () => {
  const old = { ...inspection, profile: 'vesivo-owned-v1' };
  assert.equal(canSaveCodex(old, old.installationId, 'model-one', now, true), false);
  assert.equal(modelReady({ ...old, protocol: 'codex-app-server', model: 'model-one', ready: true }), false);
  assert.match(codexInspectionLabel(old, now), /本机鉴权/);
  const priorOwned = { ...inspection, profile: 'vesivo-owned-v2-preference-service' };
  assert.equal(canSaveCodex(priorOwned, priorOwned.installationId, 'model-one', now, true), false);
  assert.equal(modelReady({ ...priorOwned, protocol: 'codex-app-server', model: 'model-one', ready: true }), false);
});
