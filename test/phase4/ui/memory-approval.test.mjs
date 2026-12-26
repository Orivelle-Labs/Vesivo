import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import * as memory from '../../../client/memory.ts';
import * as agent from '../../../client/agent.ts';
import { componentScript } from './component-script-fixture.mjs';

test('memory columns preserve category, source order and legacy rows while searching saved notes', () => {
  const row = (id, category, kind = 'owner_preference', source = 'manual') => ({
    memoryId:id, category, kind, source:{ type:source }, text:'note '+id, allowedChatIds:[id],
  });
  const rows = [
    row('case', 'experience'), row('style', 'style'), row('old-rule', undefined, 'fact'),
    row('old-case', undefined, 'owner_preference', 'reply_review'), row('old-habit'), row('rule', 'knowledge', 'fact'),
  ];
  const proposals = rows.map(r => ({ ...r, pending:true })).reverse();
  const names = new Map([['case','Design'],['style','Design']]);
  const ids = values => values.map(m => m.memoryId);
  const [library, preferences] = memory.memorySections(rows, proposals, {}, '', names);
  assert.deepEqual(ids(library.saved), ['case','old-rule','old-case','rule']);
  assert.deepEqual(ids(preferences.saved), ['style','old-habit']);
  const [left,right] = memory.memorySections(rows, proposals, {preferences:'habit'}, ' design ', names);
  assert.deepEqual(ids(left.saved), ['case']);
  assert.deepEqual(ids(right.saved), []);
  assert.deepEqual([left.total,right.total], [4,2]);
  assert.deepEqual(ids(left.pending), ['rule','old-case','old-rule','case']);
  assert.deepEqual(ids(right.pending), ['old-habit','style']);
  assert.deepEqual(ids(memory.memorySections(rows, proposals, {}, '处理经验', names)[0].saved), ['case','old-case']);
  assert.equal(rows[3].category, undefined);
  assert.deepEqual(memory.memoryOptions.map(o => o.value), ['knowledge','experience','habit','style']);
});

function setup(t, name, props, client, emit) {
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const { descriptor } = parse(readFileSync(new URL('../../../client/components/'+name+'.vue', import.meta.url), 'utf8'));
  const stub = { default: () => null };
  const component = componentScript(descriptor, {
    vue: { ...Vue, onBeforeUnmount: Vue.onScopeDispose },
    '../stores/client': { useClientStore: () => client },
    '../memory': memory, '../agent': agent,
    '../model-state': { savedModelName: () => 'fixture' },
    './Toggle.vue': stub, '../assets/learning-book.svg': stub,
    '../composables/useMemorySource': { useMemorySource: () => ({}) },
    './MemoryScopePicker.vue': stub, './ConversationAvatar.vue': stub, './MemoryExchange.vue': stub,
    './Icon.vue': stub, './ChoiceMenu.vue': stub, './Modal.vue': stub, './MemoryTypeTag.vue': stub,
  });
  return scope.run(() => component.setup(props, { expose() {}, emit }));
}

test('manual organization keeps unsaved settings and confines delayed feedback to the original dialog', async t => {
  t.mock.timers.enable({apis:['setTimeout']});
  let respond;
  const requests=[];
  const client=Vue.reactive({
    snapshot:{connection:{accountAlias:'owner',sessionId:'a',identityState:'verified'},
      agent:{learning:{enabled:false,scheduled:true,weekly:false,hour:22,weekDay:0,weeklyHour:22}}},
    busy:false,isPending:method=>method==='memory.organize'&&client.busy,
    call(method,params,options){
      requests.push([method,params]);
      client.busy=true;
      return new Promise(resolve=>{respond=(counts,error)=>{
        client.busy=false;
        if(error)options.onMemoryError(error);
        resolve(counts?{memoryOrganization:counts}:undefined);
      };});
    },
  });
  const ui=setup(t,'LearningPanel',{},client);
  ui.edit();
  ui.weeklyHour.value=7;
  const first=ui.organize();
  assert.ok(ui.organizing.value);
  await ui.organize();
  assert.deepEqual(requests,[['memory.organize',{}]]);
  ui.weekDay.value=4;
  respond({merged:3,disabled:0});
  await first;
  assert.equal(ui.organization.value.message,'已合并 3 条重复建议。');
  assert.equal(ui.weeklyHour.value,7);
  assert.equal(ui.weekDay.value,4);
  assert.equal(client.snapshot.agent.learning.weeklyHour,22);
  t.mock.timers.tick(4000);
  assert.equal(ui.organization.value,undefined);
  const failed=ui.organize();
  respond(null,'未能保存');
  await failed;
  assert.deepEqual(ui.organization.value,{message:'未能保存',failed:true});
  const late=ui.organize();
  ui.open.value=false;
  ui.edit();
  respond({merged:0,disabled:1});
  await late;
  assert.equal(ui.organization.value,undefined);
  const switched=ui.organize();
  client.snapshot.connection.sessionId='b';
  assert.equal(ui.open.value,false);
  respond(null,'属于旧会话的错误');
  await switched;
  assert.equal(ui.organization.value,undefined);
  client.snapshot.connection.accountAlias=null;
  ui.edit();
  await ui.organize();
  assert.equal(requests.length,4);
});

test('narrowing a global memory restores selected chats or save-only without adding its source', async t => {
  for (const allowedChatIds of [['b','c'], []]) {
    const saved = { scope:'global', allowedChatIds };
    const props = Vue.reactive({ modelValue:memory.copyScope(saved), chatId:'a', category:'habit' });
    const ui = setup(t, 'MemoryScopePicker', props, {}, (_, value) => { props.modelValue = value; });
    ui.pick();
    assert.deepEqual(ui.ids.value, allowedChatIds);
    ui.apply();
    props.category = 'knowledge';
    await Vue.nextTick();
    assert.deepEqual(props.modelValue, { scope:'chat', allowedChatIds });
    assert.notEqual(Vue.toRaw(props.modelValue.allowedChatIds), allowedChatIds);
    ui.pick();
    props.category = 'style';
    await Vue.nextTick();
    ui.mode.value = 'global';
    ui.apply();
    assert.deepEqual(props.modelValue, saved);
    assert.deepEqual(memory.scopeParams(props.modelValue), { scope:'global', allowedChatIds:[] });
  }
});

test('stale proposal rows and edits cannot be submitted during or after a source refresh', async t => {
  const old = { memoryId:'p', chatId:'a', category:'habit', pending:true, text:'简洁回答', source:{messageIds:['m1']} };
  const props = Vue.reactive({ ready:true, items:[old], latestProposals:async () => props.items });
  const calls = [];
  const client = { busy:false, call:async (method, params) => { calls.push({method, params}); return true; } };
  const ui = setup(t, 'MemoryReview', props, client);
  props.ready = false;
  await ui.decide('p', 'dismiss');
  await ui.decide('p', 'confirm');
  assert.deepEqual(calls, []);
  props.ready = true;
  ui.edit(old);
  props.items = [{ ...old, source:{messageIds:['m1','m2']} }];
  await Vue.nextTick();
  await ui.decide('p', 'confirm');
  assert.deepEqual(calls, []);
  ui.edit(props.items[0]);
  await ui.decide('p', 'confirm');
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].params, {memoryId:'p',action:'confirm',category:'habit',text:'简洁回答',scope:'chat',allowedChatIds:['a']});
});

test('the original review, edit and chosen scope must still be visible before confirming', async t => {
  const row = {memoryId:'p',chatId:'a',category:'habit',pending:true,text:'简短回答',source:{messageIds:['m1']}};
  const props = Vue.reactive({ready:true,items:[row]});
  let verify;
  const client = {busy:false,call:async (_,params,options)=>{verify=options?.canRetryConfirm;}};
  const ui = setup(t,'MemoryReview',props,client);
  await ui.decide('p','confirm');
  assert.equal(verify(),true);
  ui.scope.value={scope:'global',allowedChatIds:[]};
  assert.equal(verify(),false);
  ui.edit(row);
  ui.text.value='先说结论';
  await ui.decide('p','confirm');
  assert.equal(verify(),true);
  ui.text.value='补充背景';
  assert.equal(verify(),false);
  await ui.decide('p','confirm');
  ui.edit();
  assert.equal(verify(),false);
  await ui.decide('p','confirm');
  props.items=[{...row,source:{messageIds:['m2']}}];
  assert.equal(verify(),false);
});
