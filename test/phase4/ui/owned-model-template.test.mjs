import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import {createModelLoginFlow} from '../../../client/model-login.ts';
import * as model from '../../../client/model-state.ts';

const now = 1_800_000_000_000;
const source = { path: 'builtin:vesivo-codex-instructions:v1', sha256: 'a'.repeat(64) };
const inspection = { profile: 'vesivo-cli-oauth-v1', installationId: 'fixture-installation', executablePath: '/controlled/codex-code', version: 'fixture-version', authState: 'chatgpt', compatible: true, models: [{ id: 'fixture-model', name: '合成模型', isDefault: true }], instructionSources: [source], inspectionId: 'fixture-proof', expiresAtMs: now + 30000, reason: null };
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ModelSettings.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);

// Evaluate the actual script with an in-memory store, then render the actual
// template in Node. No native API, browser, SDK or global profile is loaded.
function fixture(t, saved = null) {
  const calls = [], disposers = [], scope = Vue.effectScope();
  const client = Vue.reactive({ snapshot: { model: saved, connection: { accountAlias: 'fixture-account' } }, now, nativeAvailable: true, externalProfileReady: true, busy: false, error: null,
    get modelReady() { return model.modelReady(this.snapshot.model); }, modelLabel: '合成模型', isPending: () => false,
    call: async (method, params) => {
      calls.push({method,params});
      if(method==='model.list') return {manual:false,models:['base','fast','deep','long'].map(id=>({id,name:id})), ...(params.attemptId ? {catalogId:'proof'} : {})};
      if(method.startsWith('model.login.')){
        const waiting=method!=='model.login.status' && method!=='model.login.cancel';
        return {attemptId:'fixture-login',status:waiting?'waiting':method==='model.login.cancel'?'canceled':'complete',canOpen:waiting,expiresAtMs:now+30000,reason:null};
      }
      return {};
    },
    refresh: async () => {}, notify: () => {}, rememberApiCatalog: () => {},
  });
  const Modal = { props: ['open'], setup: props => () => props.open ? Vue.h('div') : null }, Icon = { setup: () => () => Vue.h('span') };
  const modules = { '../model-login':{createModelLoginFlow}, vue: { ...Vue, onBeforeUnmount: callback => disposers.push(callback) }, './Modal.vue': { default: Modal }, '../components/ChoiceMenu.vue':{default:Icon}, './Icon.vue': { default: Icon }, '../stores/client': { useClientStore: () => client }, '../agent': { dateLabel: () => '合成到期' }, '../model-state': model };
  const component = componentScript(descriptor, modules);
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const html = () => renderToString(Vue.createSSRApp({ components: { Icon, Modal, ChoiceMenu: Icon }, setup: () => ({ ...ui }), render: Vue.compile(descriptor.template.content) }));
  t.after(() => { for (const dispose of disposers) dispose(); scope.stop(); });
  return { client, calls, ui, html };
}

test('legacy shared saved state renders as reconnect-required without SDK calls or its historical instruction path', async t => {
  const f = fixture(t, { protocol: 'codex-app-server', ready: true, installationId: 'fixture-installation', executablePath: inspection.executablePath, version: 'old-fixture', model: 'fixture-model', instructionSources: [{ path: '/controlled/AGENTS.md', sha256: 'b'.repeat(64) }] });
  const html = await f.html();
  assert.match(html, /旧接入已停用/); assert.match(html, /需为 Vesivo 独立登录/); assert.doesNotMatch(html, /\/controlled\/AGENTS\.md/);
  assert.equal(f.client.modelReady, false); assert.deepEqual(f.calls, []);
});

test('browser login gets its own models and requires explicit save of listed choices', async t=>{
 const f=fixture(t);f.ui.selectMode('chatgpt');
 assert.deepEqual(f.calls,[]);
 await f.ui.startLogin();await f.ui.login.refresh();await Vue.nextTick();
 assert.deepEqual(f.calls,[
  {method:'model.login.start',params:{confirmIndependentLogin:true,newAccount:false}},
  {method:'model.login.open',params:{attemptId:'fixture-login'}},
  {method:'model.login.status',params:{attemptId:'fixture-login'}},
  {method:'model.list',params:{attemptId:'fixture-login'}}]);
 assert.equal(f.ui.allowSave.value,false);
 f.ui.setModel('name','base');f.ui.setModel('reply','unlisted');assert.equal(f.ui.allowSave.value,false);
 f.ui.setModel('reply','fast');assert.equal(f.ui.allowSave.value,true);
 await f.ui.saveApi();
 assert.deepEqual(f.calls.at(-1),{method:'model.saveChatGPT',params:{catalogId:'proof',model:'base',models:{reply:'fast'}}});
 assert.doesNotMatch(await f.html(),/查找 Codex|独立规则|API 密钥/);
});

test('API entry stays local until an explicit test, then exposes only listed models and saves routes explicitly',async t=>{
 const f=fixture(t);
 const html=await f.html();
 for(const label of ['API Key','ChatGPT','测试连接'])assert.ok(html.includes(label),label);
 assert.doesNotMatch(html,/默认模型|回复起草|任务处理|回复复盘|定期学习|保存 API 配置|刷新/);
 assert.doesNotMatch(html,/CLI ·|查找 Codex/);assert.equal(f.calls.length,0);
 f.ui.endpoint.value='https://fixture.invalid/v1';f.ui.apiKey.value='synthetic';
 await new Promise(resolve=>setTimeout(resolve,420));
 assert.deepEqual(f.calls,[]);
 f.ui.setModel('name','base');await f.ui.saveApi();assert.equal(f.calls.length,0);
 await f.ui.refreshModels();
 const ready=await f.html();
 for(const label of ['测试通过','默认模型','回复起草','任务处理','回复复盘','定期学习'])assert.ok(ready.includes(label),label);
 assert.deepEqual(f.calls,[{method:'model.list',params:{endpoint:'https://fixture.invalid/v1',apiKey:'synthetic'}}]);
 f.ui.setModel('name','base');f.ui.routes.value={reply:'fast',task:'deep',review:'',learning:'long'};
 await f.ui.saveApi();
 assert.deepEqual(f.calls.at(-1),{method:'model.save',params:{protocol:'openai-responses',endpoint:'https://fixture.invalid/v1',apiKey:'synthetic',model:'base',models:{reply:'fast',task:'deep',learning:'long'}}});
 assert.equal(f.ui.apiKey.value,'');f.ui.selectMode('chatgpt');assert.deepEqual(f.ui.routes.value,{});
});

test('API test rejects failed, unsupported and empty catalogs, and edits invalidate prior success',async t=>{
 const f=fixture(t);
 f.ui.endpoint.value='https://fixture.invalid/v1';f.ui.apiKey.value='synthetic';
 const success=f.client.call;
 for(const reply of [undefined,{manual:true,models:[]},{manual:false,models:[]},{models:[{id:'only'}]}]){
  f.client.call=async()=>reply;
  await f.ui.refreshModels();
  assert.match(await f.html(),/role="alert"/);
  assert.doesNotMatch(await f.html(),/默认模型|保存 API 配置|测试通过/);
 }
 f.client.call=success;
 for (const change of [()=>{f.ui.apiKey.value='next'},()=>{f.ui.protocol.value='openai-chat-completions'},()=>{f.ui.selectMode('chatgpt')}]){
  await f.ui.refreshModels();f.ui.setModel('name','base');assert.equal(f.ui.allowSave.value,true);
  change();assert.equal(f.ui.showModels.value,false);assert.equal(f.ui.allowSave.value,false);
 }
 assert.equal(f.calls.length,3);
});

test('a service switch discards the key, route choices and any late listing', async t=>{
 const f=fixture(t);
 let finish;f.client.call=()=>new Promise(resolve=>{finish=resolve});
 f.ui.endpoint.value='https://example.invalid/tenant1/v1';f.ui.apiKey.value='fake-key';
 f.ui.apiModel.value='base';f.ui.routes.value={learning:'long'};
 const pending=f.ui.refreshModels();
 f.ui.endpoint.value='https://example.invalid/tenant2/v1';
 finish({models:[{id:'foreign',name:'foreign'}],manual:false});await pending;
 assert.equal(f.ui.apiKey.value,'');assert.equal(f.ui.apiModel.value,'');assert.deepEqual(f.ui.catalog.value,[]);
 assert.deepEqual(f.ui.routes.value,{});assert.equal(f.ui.allowSave.value,false);
});
