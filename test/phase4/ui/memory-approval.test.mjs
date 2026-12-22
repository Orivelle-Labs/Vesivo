import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import * as memory from '../../../client/memory.ts';
import * as agent from '../../../client/agent.ts';
import { componentScript } from './component-script-fixture.mjs';

function setup(t, name, props, client, emit) {
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const { descriptor } = parse(readFileSync(new URL('../../../client/components/'+name+'.vue', import.meta.url), 'utf8'));
  const stub = { default: () => null };
  const component = componentScript(descriptor, {
    vue: { ...Vue, onBeforeUnmount: Vue.onScopeDispose },
    '../stores/client': { useClientStore: () => client },
    '../memory': memory, '../agent': agent,
    '../composables/useMemorySource': { useMemorySource: () => ({}) },
    './MemoryScopePicker.vue': stub, './ConversationAvatar.vue': stub, './MemoryExchange.vue': stub,
    './Icon.vue': stub, './ChoiceMenu.vue': stub, './Modal.vue': stub,
  });
  return scope.run(() => component.setup(props, { expose() {}, emit }));
}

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
