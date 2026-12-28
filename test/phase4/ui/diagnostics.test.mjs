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
async function fixture(t, target, data = sample, client = {now:Date.now()}) {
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
    '../stores/client': {useClientStore:()=>client},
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

test('focus links select their exact analysis, and expired links never pick another retry', async t => {
  const target={id:'failed',module:'关注',task:'关注分析',warn:true,summary:'未完成分析'};
  const retry={id:'retry',module:'关注',task:'重试关注分析',warn:false,summary:'分析完成'};
  const data={...sample,records:[retry,...sample.records,target]};
  let refreshes=0;
  const client={snapshot:{connection:{},agent:{focus:{rules:[{failure:{diagnosticId:'failed'}}]}}},refresh:()=>refreshes++};
  const {ui,port}=await fixture(t,'failed',data,client);
  assert.equal(ui.active.value.id,'failed');
  assert.ok(ui.moduleOptions.some(o=>o.value==='关注'));
  ui.filter.value='关注';
  await Vue.nextTick();
  assert.deepEqual(ui.history.value.map(r=>r.id),['retry','failed']);
  ui.errorsOnly.value=true;
  await Vue.nextTick();
  assert.deepEqual(ui.history.value.map(r=>r.id),['failed']);
  assert.equal(refreshes,0);
  ui.go('config');
  port.reply=async ({requestId})=>({requestId,ok:true,data:{...sample,settings:{enabled:true,days:1},records:[retry]}});
  ui.configure({days:1});
  await setImmediate();
  ui.go('history');
  assert.equal(refreshes,1);
  assert.equal(ui.active.value,undefined);
  assert.match(ui.problem.value,/已清理或不可用/);
  ui.resetFilter();
  await Vue.nextTick();
  assert.equal(ui.active.value.id,'retry');
  assert.equal(ui.problem.value,'');
});

test('missing and cleared focus links refresh the snapshot once, unavailable storage is not treated as deletion', async t => {
  let refreshes=0;
  const client={snapshot:{connection:{},agent:{focus:{rules:[{failure:{diagnosticId:'target'}},{failure:{diagnosticId:'older'}}]}}},refresh:()=>refreshes++};
  const {ui,port,calls}=await fixture(t,undefined,sample,client);
  assert.equal(refreshes,0);
  port.reply=async ({requestId})=>({requestId,ok:true,data:{...sample,records:[]}});
  ui.go('clear');
  await ui.request('diagnostics.clear',{version:sample.version,confirm:true});
  assert.equal(refreshes,1);
  assert.equal(ui.active.value,undefined);
  assert.equal(ui.problem.value,'');
  assert.deepEqual(calls.map(c=>c.method),['diagnostics.list','diagnostics.clear']);
  const unavailable=await fixture(t,'target',{unavailable:true,records:[]},client);
  assert.equal(refreshes,1);
  assert.equal(unavailable.ui.active.value,undefined);
  const expired=await fixture(t,'target',{...sample,records:[sample.records[0]]},client);
  assert.equal(refreshes,2);
  assert.equal(expired.ui.active.value,undefined);
  assert.match(expired.ui.problem.value,/已清理或不可用/);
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
