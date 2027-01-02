import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { surface } from './surface-fixture.mjs';
import { menuStubs } from './component-script-fixture.mjs';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import {createModelLoginFlow} from '../../../client/model-login.ts';
import * as model from '../../../client/model-state.ts';

const now = 1_800_000_000_000;
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ModelSettings.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);

// Evaluate the actual script with an in-memory store, then render the actual
// template in Node. No native API, browser, SDK or global profile is loaded.
function fixture(t, saved = null) {
  const calls = [], disposers = [], scope = Vue.effectScope();
  const client = Vue.reactive({ snapshot: { model: saved, connection: { accountAlias: 'fixture-account' } }, now, nativeAvailable: true, externalProfileReady: true, busy: false, busyFor() { return this.busy; }, error: null,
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
  const Modal = { props: ['open'], setup: (props,{slots}) => () => props.open ? Vue.h('div', slots.default?.()) : null }, Icon = { setup: () => () => Vue.h('span') };
  const DialogHeader = surface('DialogHeader', Icon);
  const modules = { '../model-login':{createModelLoginFlow}, vue: { ...Vue, onBeforeUnmount: callback => disposers.push(callback) }, './Modal.vue': { default: Modal }, 'reka-ui':menuStubs, '../components/ChoiceMenu.vue':{default:Icon}, './Icon.vue': { default: Icon }, './DialogHeader.vue': { default: DialogHeader }, '../stores/client': { useClientStore: () => client }, '../agent': { dateLabel: () => '合成到期' }, '../model-state': model };
  const component = componentScript(descriptor, modules);
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  const html = () => renderToString(Vue.createSSRApp({ components: { Icon, Modal, DialogHeader, ChoiceMenu: Icon, ...menuStubs }, setup: () => ({ ...ui }), render: Vue.compile(descriptor.template.content) }));
  t.after(() => { for (const dispose of disposers) dispose(); scope.stop(); });
  return { client, calls, ui, html };
}

test('legacy shared saved state renders as reconnect-required without SDK calls or its historical instruction path', async t => {
  const f = fixture(t, { protocol: 'codex-app-server', ready: true, installationId: 'fixture-installation', executablePath: '/controlled/codex-code', version: 'old-fixture', model: 'fixture-model', instructionSources: [{ path: '/controlled/AGENTS.md', sha256: 'b'.repeat(64) }] });
  const html = await f.html();
  assert.match(html, /旧接入已停用/); assert.match(html, /需为 Vesivo 独立登录/); assert.doesNotMatch(html, /\/controlled\//);
  assert.equal(f.client.modelReady, false); assert.deepEqual(f.calls, []);
});

test('a retired API connection keeps its draft but requires an explicit Responses save',async t=>{
 const f=fixture(t,{protocol:'openai-chat-completions',model:'base',models:{reply:'fast'},ready:false,
   endpoint:'https://fixture.invalid/v1',fingerprint:'a'.repeat(64),keyConfigured:true});
 assert.equal(f.client.modelReady,false);
 assert.match(await f.html(),/请编辑连接，确认服务支持 Responses 后重新保存/);
 assert.deepEqual(f.calls,[]);
 f.ui.editConnection();
 assert.equal(f.ui.endpoint.value,'https://fixture.invalid/v1');
 assert.equal(f.ui.allowSave.value,false);
 await f.ui.refreshModels();
 assert.deepEqual(f.calls,[{method:'model.list',params:{endpoint:'https://fixture.invalid/v1',modelFingerprint:'a'.repeat(64)}}]);
 await f.ui.saveApi();
 assert.deepEqual(f.calls.at(-1),{method:'model.save',params:{protocol:'openai-responses',endpoint:'https://fixture.invalid/v1',model:'base',models:{reply:'fast'}}});
});

test('a retained legacy item is reported separately from deleting the current model', async t=>{
  const f=fixture(t,{protocol:'openai-responses',model:'base',endpoint:'https://fixture.invalid/v1',keyConfigured:true,ready:true,fingerprint:'a'.repeat(64)});
  const notices=[];
  f.client.notify=value=>notices.push(value);
  f.client.call=async method=>{assert.equal(method,'model.delete');return {legacyKeyRetained:true,snapshot:{model:null}}};
  f.ui.openDialog('delete');
  await f.ui.confirmDialog();
  assert.deepEqual(notices,['模型配置已删除，旧钥匙串条目未能清理。']);
  f.client.isWindows = true;
  f.ui.openDialog('delete');
  await f.ui.confirmDialog();
  assert.equal(notices[1], '模型配置已删除，旧版模型凭据未能清理。');
});

test('browser login gets its own models and requires explicit save of listed choices', async t=>{
 const f=fixture(t);f.ui.editConnection();f.ui.selectMode('chatgpt');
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
 assert.deepEqual(f.calls.slice(4), [
  {method:'model.saveChatGPT',params:{catalogId:'proof',model:'base',models:{reply:'fast'}}},
  {method:'model.login.cancel',params:{attemptId:'fixture-login'}}
 ]);
 assert.doesNotMatch(await f.html(),/查找 Codex|独立规则|API 密钥/);
});

test('API entry stays local until an explicit test, then exposes only listed models and saves routes explicitly',async t=>{
 t.mock.timers.enable({apis:['setTimeout']});
 const f=fixture(t);
 const home=await f.html();
 assert.match(home,/连接模型/);
 assert.doesNotMatch(home,/测试连接|model-key|默认模型|回复起草/);
 f.ui.editConnection();
 const html=await f.html();
 assert.match(html,/测试连接/);
 assert.doesNotMatch(html,/默认模型|回复起草|任务处理|回复复盘|定期学习|保存连接|刷新/);
 assert.equal(f.calls.length,0);
 f.ui.endpoint.value='https://fixture.invalid/v1';f.ui.apiKey.value='synthetic';
 await Vue.nextTick(); t.mock.timers.tick(420); await Vue.nextTick();
 assert.deepEqual(f.calls,[]);
 f.ui.setModel('name','base');await f.ui.saveApi();assert.equal(f.calls.length,0);
 await f.ui.refreshModels();
 const ready=await f.html();
 assert.doesNotMatch(ready,/API Key|synthetic/);
 assert.match(ready,/测试通过/);
 assert.deepEqual(f.calls,[{method:'model.list',params:{endpoint:'https://fixture.invalid/v1',apiKey:'synthetic'}}]);
 f.ui.setModel('name','base');f.ui.routes.value={reply:'fast',task:'deep',review:'',learning:'long'};
 await f.ui.saveApi();
 assert.deepEqual(f.calls.at(-1),{method:'model.save',params:{protocol:'openai-responses',endpoint:'https://fixture.invalid/v1',apiKey:'synthetic',model:'base',models:{reply:'fast',task:'deep',learning:'long'}}});
 assert.equal(f.ui.apiKey.value,'');f.ui.selectMode('chatgpt');assert.deepEqual(f.ui.routes.value,{});
});

test('API test rejects failed, unsupported and empty catalogs, and edits invalidate prior success',async t=>{
 const f=fixture(t);f.ui.editConnection();
 f.ui.endpoint.value='https://fixture.invalid/v1';f.ui.apiKey.value='synthetic';
 const success=f.client.call;
 for(const reply of [undefined,{manual:true,models:[]},{manual:false,models:[]},{models:[{id:'only'}]}]){
  f.client.call=async()=>reply;
  await f.ui.refreshModels();
  const html=await f.html();
  assert.match(html,/role="alert"/);
  assert.doesNotMatch(html,/默认模型|保存连接|测试通过/);
 }
 f.client.call=success;
 for (const change of [()=>{f.ui.apiKey.value='next'},()=>{f.ui.endpoint.value='https://fixture.invalid/v1/responses'},()=>{f.ui.selectMode('chatgpt')}]){
  await f.ui.refreshModels();f.ui.setModel('name','base');assert.equal(f.ui.allowSave.value,true);
  change();assert.equal(f.ui.showModels.value,false);assert.equal(f.ui.allowSave.value,false);
 }
 assert.equal(f.calls.length,3);
});

test('a new saved binding discards the editor key and any late catalog', async t => {
  const saved = {protocol:'openai-responses',model:'base',models:{reply:'fast'},endpoint:'https://api.invalid/v1',
    fingerprint:'a'.repeat(64),keyConfigured:true,ready:true};
  const {ui,client} = fixture(t, saved), original = client.snapshot;
  for (const change of [
    {model:{...saved,endpoint:'https://other.invalid/v1'}}, {model:{...saved,model:'next'}},
    {model:{...saved,models:{reply:'next'}}}, {model:{...saved,fingerprint:'b'.repeat(64)}},
    {model:{protocol:'chatgpt',model:'base',ready:true}}, {connection:{accountAlias:'another-account'}},
  ]) {
    ui.editConnection();
    ui.apiKey.value = 'synthetic-unsaved';
    ui.setModel('reply','edited');
    const {promise,resolve} = Promise.withResolvers();
    client.call = method => { assert.equal(method,'model.list'); return promise; };
    const pending = ui.refreshModels();
    assert.equal(ui.loading.value,true);
    client.snapshot = {...original,...change};
    await Vue.nextTick();
    resolve({manual:false,models:[{id:'stale',name:'stale'}]});
    await pending;
    assert.equal(ui.editing.value,false);
    assert.equal(ui.apiKey.value,'');
    assert.equal(ui.endpoint.value,client.snapshot.model.endpoint ?? '');
    assert.equal(ui.apiModel.value,client.snapshot.model.model);
    assert.deepEqual(ui.routes.value,client.snapshot.model.models ?? {});
    assert.deepEqual(ui.catalog.value,[]);
    assert.equal(ui.allowSave.value,false);
    client.snapshot = original;
    await Vue.nextTick();
  }
});

test('a service switch discards the key, route choices and any late listing', async t=>{
 const f=fixture(t);f.ui.editConnection();
 let finish;f.client.call=()=>new Promise(resolve=>{finish=resolve});
 f.ui.endpoint.value='https://example.invalid/tenant1/v1';f.ui.apiKey.value='fake-key';
 f.ui.apiModel.value='base';f.ui.routes.value={learning:'long'};
 const pending=f.ui.refreshModels();
 f.ui.endpoint.value='https://example.invalid/tenant2/v1';
 finish({models:[{id:'foreign',name:'foreign'}],manual:false});await pending;
 assert.equal(f.ui.apiKey.value,'');assert.equal(f.ui.apiModel.value,'');assert.deepEqual(f.ui.catalog.value,[]);
 assert.deepEqual(f.ui.routes.value,{});assert.equal(f.ui.allowSave.value,false);
});

test('restored API models are visible without a request and cancel rejects a late test of another service',async t=>{
  const f=fixture(t,{protocol:'openai-responses',model:'base',models:{learning:'long'},displayNames:{base:'常用模型',long:'学习模型'},ready:true,
    endpoint:'https://api.invalid/v1',fingerprint:'a'.repeat(64),keyConfigured:true});
  assert.match(await f.html(),/已配置.*编辑连接.*默认模型.*定期学习/s);
  assert.deepEqual(f.calls,[]);
  assert.equal(f.ui.picker(f.ui.fields[0],true).displayLabel,'常用模型');
  assert.equal(f.ui.picker(f.ui.fields[4],true).displayLabel,'学习模型');
  assert.equal(f.ui.allowSave.value,false);
  f.ui.openedModel();
  await Vue.nextTick();
  assert.deepEqual(f.calls,[{method:'model.list',params:{endpoint:'https://api.invalid/v1',modelFingerprint:'a'.repeat(64)}}]);
  f.ui.setModel('reply','fast');
  let finish;
  f.client.call=()=>new Promise(resolve=>{finish=resolve;});
  f.ui.editConnection();
  f.ui.endpoint.value='https://other.invalid/v1';
  f.ui.apiKey.value='unsaved';
  const pending=f.ui.refreshModels();
  f.client.snapshot={...f.client.snapshot, revision:2, model:{...f.client.snapshot.model,models:{learning:'long'}}};
  await Vue.nextTick();
  assert.equal(f.ui.editing.value,true);
  assert.equal(f.ui.loading.value,true);
  assert.equal(f.ui.endpoint.value,'https://other.invalid/v1');
  assert.equal(f.ui.apiKey.value,'unsaved');
  f.ui.cancelEditor();
  finish({manual:false,models:[{id:'foreign',name:'foreign'}]});
  await pending;
  assert.equal(f.ui.editing.value,false);
  assert.equal(f.ui.apiKey.value,'');
  assert.equal(f.ui.base.value,'https://api.invalid/v1');
  assert.equal(f.ui.apiModel.value,'base');
  assert.deepEqual(f.ui.routes.value,{learning:'long',reply:'fast'});
  assert.equal(f.ui.catalog.value.some(m=>m.id==='foreign'),false);
  assert.equal(f.ui.changed.value,true);
  f.ui.revertChoices();
  assert.equal(f.ui.changed.value,false);
});

test('canceling an untouched ChatGPT editor keeps unsaved choices bound to the saved catalog',async t=>{
  const f=fixture(t,{protocol:'chatgpt',model:'base',ready:true,fingerprint:'a'.repeat(64)});
  f.client.call=async()=>({manual:false,catalogId:'saved-proof',models:['base','fast'].map(id=>({id,name:id}))});
  await f.ui.refreshModels();
  f.ui.setModel('review','fast');
  f.ui.editConnection();
  assert.equal(f.ui.showModels.value,false);
  f.ui.cancelEditor();
  assert.equal(f.ui.routes.value.review,'fast');
  assert.equal(f.ui.catalogId.value,'saved-proof');
  assert.equal(f.ui.allowSave.value,true);
});
