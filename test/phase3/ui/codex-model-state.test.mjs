import test from 'node:test';
import assert from 'node:assert/strict';
import { modelName, decodeCatalog, apiAddress, modelDisplayLabel, modelMode, modelReady, modelStatusLabel } from '../../../client/model-state.ts';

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
    assert.equal(modelReady({protocol,ready:true}),false);
    assert.match(modelStatusLabel(old),/登录|重新保存/);
  }
  for (const profile of ['vesivo-owned-v1','vesivo-owned-v2-preference-service']) {
    const old = { ...inspection, profile, protocol: 'codex-app-server', model: 'model-one', ready: true };
    assert.equal(modelReady(old), false);
    assert.equal(decodeCatalog(old,true), null);
    assert.match(modelStatusLabel(old), /独立登录/);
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
  for(const patch of [{catalogId:undefined},{manual:true},{models:[]},{token:'secret'},{instructionSources:[{path:'/controlled/AGENTS.md',content:'secret'}]},{models:[{...data.models[0],path:'private'}]},inspection]) {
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
