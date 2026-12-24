import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setImmediate } from 'node:timers/promises';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { componentScript } from './component-script-fixture.mjs';

const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/DiagnosticsDialog.vue', import.meta.url),'utf8'));
assert.deepEqual(errors, []);
const sample = {
  version:'a'.repeat(64), settings:{enabled:true,days:7},
  records:[
    {id:'new',module:'记忆',warn:false,summary:'更新记忆'},
    {id:'target',module:'飞书连接',warn:true,summary:'仅返回 Bearer'},
    {id:'older',module:'任务',warn:true,summary:'结果未通过校验'},
  ],
};
async function fixture(t, target, data = sample) {
  const scope = Vue.effectScope(), calls = [], closed = [];
  let start, stop;
  const port = { reply: async ({requestId}) => ({requestId,ok:true,data}) };
  const component = componentScript(descriptor, {
    vue: { ...Vue, onMounted:fn => start=fn, onBeforeUnmount:fn => stop=fn },
    '@tauri-apps/api/core': { invoke: async (name,{request}) => {
      assert.equal(name,'vesivo_call');
      calls.push(request);
      return port.reply(request);
    } },
    '../stores/client': {useClientStore:()=>({now:Date.now()})},
    './Modal.vue':{}, './Toggle.vue':{}, './ChoiceMenu.vue':{}, './Icon.vue':{}, '../assets/connection-plane.svg':{},
  });
  const ui = scope.run(() => component.setup({target}, {expose(){}, emit:event => closed.push(event)}));
  start();
  await setImmediate();
  t.after(()=>{ stop(); scope.stop(); });
  return {ui,calls,closed,port};
}

test('a link selects the exact failure, filters never share a hidden row, and a missing target stays empty', async t => {
  const {ui,calls} = await fixture(t,'target');
  assert.equal(ui.active.value.summary,'仅返回 Bearer');
  assert.deepEqual(calls.map(({method,params,expectedRevision})=>[method,params,expectedRevision]),[['diagnostics.list',{},undefined]]);
  ui.errorsOnly.value=true;
  await Vue.nextTick();
  assert.deepEqual(ui.history.value.map(r=>r.id),['target','older']);
  ui.filter.value='任务';
  await Vue.nextTick();
  assert.equal(ui.active.value.id,'older');
  ui.filter.value='记忆';
  await Vue.nextTick();
  assert.equal(ui.active.value,undefined);
  ui.resetFilter();
  await Vue.nextTick();
  assert.equal(ui.active.value.id,'new');
  const missing = await fixture(t,'cleared');
  assert.equal(missing.ui.active.value,undefined);
  assert.match(missing.ui.problem.value,/已清理或不可用/);
  assert.equal(missing.calls.length,1);
});

test('opening and cancelling clear never writes, and a stale change never retries or shows a raw error', async t => {
  const {ui,calls,closed,port} = await fixture(t);
  ui.go('config');
  ui.go('clear');
  ui.close();
  assert.equal(ui.page.value,'config');
  assert.equal(calls.length,1);
  assert.deepEqual(closed,[]);
  port.reply = async ({requestId})=>({requestId,ok:false,error:{kind:'conflict',message:'PRIVATE'}});
  ui.configure({enabled:false});
  ui.configure({days:1});
  await setImmediate();
  assert.equal(calls.length,2);
  assert.deepEqual(calls[1].params,{version:sample.version,enabled:false,days:7});
  assert.equal(ui.view.value.settings.enabled,true);
  assert.match(ui.problem.value,/重新打开/);
  assert.doesNotMatch(ui.problem.value,/PRIVATE/);
  assert.equal(ui.busy.value,false);
});

test('single-summary save distinguishes cancel, success and mismatched replies without opening authorization', async t => {
  const {ui,calls,port} = await fixture(t,'target');
  ui.go('share');
  const save = () => ui.request('diagnostics.export',{id:ui.active.value.id,confirm:true});
  for(const saved of [false,true]){
    port.reply = async ({requestId})=>({requestId,ok:true,data:{saved}});
    await save();
    assert.equal(Boolean(ui.feedback.value),saved);
    assert.deepEqual(calls.at(-1).params,{id:'target',confirm:true});
  }
  port.reply = async ()=>({requestId:'old',ok:true,data:{saved:true}});
  await save();
  assert.equal(ui.feedback.value,'');
  assert.match(ui.problem.value,/暂时无法完成/);
  assert.ok(calls.every(c=>c.method.startsWith('diagnostics.')));
});
