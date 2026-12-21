import test from 'node:test';
import assert from 'node:assert/strict';
import { modelName, decodeCatalog, apiAddress, createModelDraftGuard, modelDisplayLabel, modelMode, modelReady, modelStatusLabel } from '../../../client/model-state.ts';
import { tokenUsageLabels } from '../../../client/agent.ts';

const now = 1_800_000_000_000;
const inspection = { installationId: 'installation-one', executablePath: '/controlled/Codex.app/Contents/Resources/codex', version: 'fixture-version', profile: 'vesivo-cli-oauth-v1', authState: 'chatgpt', compatible: true, models: [{ id: 'model-one', name: '受控模型', isDefault: true }], inspectionId: 'proof-one', expiresAtMs: now + 30_000, reason: null, instructionSources: [{ path: 'builtin:vesivo-codex-instructions:v1', sha256: 'a'.repeat(64) }] };

test('only direct providers can become ready, never historical CLI credentials', () => {
  const plan={protocol:'chatgpt',model:'model-one',ready:true};
  assert.equal(modelReady(plan), true);
  assert.equal(modelDisplayLabel(plan), 'ChatGPT · Model One');
  assert.equal(modelDisplayLabel({...plan,displayNames:{'model-one':'首选模型'}}),'ChatGPT · 首选模型');
  assert.equal(modelName('openai/gpt-5.4-mini'),'GPT-5.4 Mini');
  assert.equal(modelName('ep-202604010201-xyz'),'未命名模型');
  assert.equal(modelMode(plan),'chatgpt');
  for (const protocol of ['codex-cli','codex-app-server','openai-chat-completions']) {
    const old={...inspection,protocol,ready:true,model:'model-one'};
    assert.equal(modelReady(old),false);
    assert.equal(modelReady({...old,profile:undefined}),false);
    assert.match(modelStatusLabel(old),/登录|重新保存/);
  }
  {
    const protocol = 'openai-responses';
    assert.equal(modelDisplayLabel({protocol,model:'model-one'}),'API · Model One');
    assert.equal(modelMode({protocol}),'api');
    assert.equal(modelReady({protocol,ready:true}),true);
    assert.equal(modelReady({protocol,ready:false}),false);
  }
});

test('catalog proof is exclusive to login and cannot contain hidden credentials or executable paths', () => {
  const data={catalogId:'proof',manual:false,models:[{id:'provider/abc:long',name:'Model'}]};
  assert.deepEqual(decodeCatalog(data,true),data);
  assert.equal(decodeCatalog(data,false),null);
  for(const patch of [{catalogId:undefined},{manual:true},{models:[]},{token:'secret'},{models:[{...data.models[0],path:'private'}]},inspection]) {
    assert.equal(decodeCatalog({...data,...patch},true),null);
  }
  assert.equal(decodeCatalog({models:[],manual:true},false).manual,true);
  assert.equal(decodeCatalog({models:[],manual:true},true),null);
});

test('service bases normalize one resource suffix and never take a query string or embedded key', () => {
  for (const suffix of ['', '/v1','/v1/','/v1/models','/v1/responses','/v1/chat/completions']) {
    assert.equal(apiAddress('https://models.example'+suffix),'https://models.example/v1');
  }
  for(const invalid of ['http://remote.invalid','https://user:pw@example.com','https://example.com/v1?key=private','file:///tmp/no'])assert.equal(apiAddress(invalid),'');
  assert.equal(apiAddress('http://127.0.0.1:2000/sub/v1'),'http://127.0.0.1:2000/sub/v1');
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
  assert.equal(modelReady({protocol:'codex-app-server',...inspection,ready:true}),false);
  assert.equal(decodeCatalog(inspection,true), null);
});

test('usage labels distinguish missing counts from zero without displaying a retired ceiling', () => {
  const labels = tokenUsageLabels({ modelCalls: 2, toolCalls: 0, tokens: 0, writes: 0, unreportedModelCalls: 2 });
  assert.deepEqual(labels,['用量未完整报告','有 2 轮用量未报告']);
  assert.deepEqual(tokenUsageLabels({ modelCalls: 1, tokens: 320 }), ['已报告 token 320']);
});

test('prior Codex profile cannot become ready or be saved under the new isolation contract', () => {
  const old = { ...inspection, profile: 'vesivo-owned-v1' };
  assert.equal(decodeCatalog(old,true),null);
  assert.equal(modelReady({ ...old, protocol: 'codex-app-server', model: 'model-one', ready: true }), false);
  assert.match(modelStatusLabel({...old,protocol:"codex-app-server"}), /独立登录/);
  const priorOwned = { ...inspection, profile: 'vesivo-owned-v2-preference-service' };
  assert.equal(decodeCatalog(priorOwned,true),null);
  assert.equal(modelReady({ ...priorOwned, protocol: 'codex-app-server', model: 'model-one', ready: true }), false);
});
