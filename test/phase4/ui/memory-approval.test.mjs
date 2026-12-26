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
  const props=Vue.reactive({memories:[],ready:true});
  const ui=setup(t,'LearningPanel',props,client);
  ui.edit();
  ui.weeklyHour.value=7;
  const first=ui.organize();
  assert.ok(ui.organizing.value);
  await ui.organize();
  assert.deepEqual(requests,[['memory.organize',{}]]);
  ui.weekDay.value=4;
  respond({groups:3});
  await first;
  assert.equal(ui.organization.value.message,'发现 3 组整理建议。');
  assert.equal(ui.weeklyHour.value,7);
  assert.equal(ui.weekDay.value,4);
  assert.equal(client.snapshot.agent.learning.weeklyHour,22);
  const empty=ui.organize();
  respond({groups:0});
  await empty;
  assert.equal(ui.organization.value.message,'已确认记忆暂无新的整理建议。');
  t.mock.timers.tick(4000);
  assert.equal(ui.organization.value,undefined);
  const failed=ui.organize();
  respond(null,'未能保存');
  await failed;
  assert.deepEqual(ui.organization.value,{message:'未能保存',failed:true});
  const late=ui.organize();
  ui.open.value=false;
  ui.edit();
  respond({groups:1});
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
  assert.equal(requests.length,5);
});

function organizationPair(kind,first='先核对范围。',second='先核对范围。再确认时间。'){
  const rows=[first,second].map((text,i)=>({
    accountKey:'a',memoryId:kind+i,category:'style',kind:'owner_preference',trust:'owner',chatId:'chat'+i,
    scope:'chat',allowedChatIds:i?['chat0','chat1']:['chat1','chat0'],text,
    source:{type:'scheduled',messageIds:['m'+i]},updatedAtMs:1000,expiresAtMs:null,
  }));
  const suggestion={groupId:kind,kind,title:kind,memoryIds:rows.map(r=>r.memoryId)};
  return {rows,suggestion,pair:memory.suggestionPairs([suggestion],rows,1000)[0]};
}

test('organization pairs only join matching active originals, including across saved pages', () => {
  const {rows:[a,b],suggestion}=organizationPair('duplicate');
  const join=(second,first=a)=>memory.suggestionPairs([suggestion],[first,second],1000);
  assert.equal(join(b).length,1);
  assert.equal(memory.suggestionPairs([suggestion],[a],1000).length,0);
  assert.equal(join({...b,scope:'global',allowedChatIds:[]},{...a,scope:'global'}).length,1);
  for(const change of [
    {text:'  '},{pending:true},{trust:'third_party'},{accountKey:'b'},{disabled:true},{expiresAtMs:1000},
    {category:'habit'},{kind:'fact'},{allowedChatIds:['chat0']},{scope:'global'},{expiresAtMs:2000},
  ])assert.deepEqual(join({...b,...change}),[]);
  assert.deepEqual(join({...b,expiresAtMs:1000},{...a,expiresAtMs:1000}),[]);
  const all=[a,...Array.from({length:100},(_,i)=>({...a,memoryId:'row-'+i})),b];
  assert.deepEqual(memory.suggestionPairs([suggestion],all,1000)[0].rows,[a,b]);
});

test('organization keeps unsaved learning settings, waits for complete lists and closes on login changes', t=>{
  const {rows,suggestion}=organizationPair('duplicate');
  const client=Vue.reactive({
    snapshot:{connection:{accountAlias:'owner',sessionId:'a',identityState:'verified'},
      agent:{learning:{enabled:false,hour:22,weekDay:0},memorySuggestions:[suggestion]}},
    now:1000,busy:false,
  });
  const props=Vue.reactive({memories:rows.slice(0,1),ready:false});
  const ui=setup(t,'LearningPanel',props,client);
  ui.edit();ui.weeklyHour.value=12;
  assert.deepEqual(ui.pairs.value,[]);
  props.memories=rows;
  ui.viewSuggestions();
  assert.equal(ui.viewing.value,false);
  props.ready=true;
  ui.viewSuggestions();
  assert.equal(ui.viewing.value,true);
  ui.closeSuggestions();
  assert.equal(ui.viewing.value,false);
  assert.equal(ui.open.value,true);
  assert.equal(ui.weeklyHour.value,12);
  ui.viewSuggestions();
  client.snapshot.connection.sessionId='next';
  assert.equal(ui.open.value,false);
  assert.equal(ui.viewing.value,false);
});

test('closing a review opened from the page restores focus even when the last suggestion disappears',async t=>{
  const ui=setup(t,'LearningPanel',{memories:[],ready:true},{snapshot:{connection:{},agent:{}}});
  let focus;
  ui.configButton.value={focus:()=>{focus='config';}};
  ui.suggestionsButton.value={focus:()=>{focus='suggestions';}};
  ui.viewing.value=true;
  ui.closeSuggestions();
  await Vue.nextTick();
  assert.equal(focus,'suggestions');
  ui.viewing.value=true;
  ui.suggestionsButton.value=undefined;
  ui.closeSuggestions();
  await Vue.nextTick();
  assert.equal(focus,'config');
});

test('group review preserves edits across skips, resolves exactly once and undoes only the latest action', async t=>{
  const duplicate=organizationPair('duplicate').pair;
  const complement=organizationPair('complement').pair;
  const conflict=organizationPair('conflict','每周三开会。','每周四开会。').pair;
  const pairs=[duplicate,complement,conflict];
  const props=Vue.reactive({ready:true,pairs:[...pairs]});
  const calls=[];
  let previous;
  const client={
    busy:false, snapshot:{chats:[{chatId:'chat0',name:'开发群'},{chatId:'chat1',name:'设计组'}]},
    async call(method,params) {
      assert.equal(method,'memory.resolve');
      calls.push(params);
      if(params.action==='undo')props.pairs=previous;
      else{
        previous=props.pairs;
        props.pairs=props.pairs.filter(pair=>pair.groupId!==params.groupId);
      }
      return {memoryResolution:{changeId:'change-'+calls.length}};
    },
  };
  const ui=setup(t,'MemoryOrganization',props,client);
  assert.equal(ui.selected.value,'duplicate');
  for(const [a,b,values] of [
    ['客服 9:00 至 17:00','客服 17:00 至 9:00',['9:00','17:00']],
    ['通知 A 组','通知 B 组',['A']],
    ['通过电话同步','通过邮件同步',['电话']],
    ['周三 15:00 开会','周四 15:00 开会',['周三']],
  ]){
    const segments=ui.parts(organizationPair('conflict',a,b).pair,0);
    assert.equal(segments.map(x=>x.text).join(''),a);
    assert.deepEqual(segments.filter(x=>x.mark).map(x=>x.text),values);
  }
  assert.equal(ui.merged.value,duplicate.rows[0].text);
  assert.equal(ui.scope(duplicate.rows[0]),'设计组、开发群');
  assert.equal(ui.source({...duplicate.rows[0],source:{type:'merged',origins:[
    {chatId:'chat1',type:'scheduled'},{chatId:'chat0',type:'owner_gui'},
  ]}}),'设计组 · 回复学习、开发群 · 手动记录');
  ui.amend();
  ui.draft.value.text='  修改稿。  ';
  ui.pick(ui.next());
  assert.equal(ui.merged.value,'先核对范围。\n再确认时间。');
  ui.pick(duplicate);
  assert.equal(ui.merged.value,'  修改稿。  ');
  assert.deepEqual(calls,[]);
  const first=ui.decide('duplicate');
  assert.equal(ui.writing.value,true);
  await ui.decide('duplicate');
  await first;await Vue.nextTick();
  assert.deepEqual(calls,[{groupId:'duplicate',action:'merge',text:'修改稿。'}]);
  assert.equal(ui.selected.value,'complement');
  await ui.submit({groupId:'complement',action:'keep'});await Vue.nextTick();
  assert.equal(ui.selected.value,'conflict');
  assert.equal(ui.canDecide.value,false);
  await ui.decide('conflict');
  assert.equal(calls.length,2);
  ui.draft.value.choice='conflict1';
  await ui.decide('conflict');await Vue.nextTick();
  assert.deepEqual(calls[2],{groupId:'conflict',action:'choose',memoryId:'conflict1'});
  assert.ok(ui.done.value);
  assert.equal(ui.summary.value,'已合并 1 组 · 保留原样 1 组 · 已解决冲突 1 组');
  await ui.submit({action:'undo',changeId:'change-2'});
  assert.equal(calls.length,3);
  await ui.submit({action:'undo',changeId:'change-3'});await Vue.nextTick();
  assert.equal(ui.selected.value,'conflict');
  assert.equal(ui.canDecide.value,false);
  assert.equal(ui.last.value,undefined);
  assert.equal(ui.summary.value,'已合并 1 组 · 保留原样 1 组');
  await ui.submit({action:'undo',changeId:'change-3'});
  assert.equal(calls.length,4);
});

test('confirmation waits for every refreshed page, focuses the next group and rejects stale buttons', async t=>{
  const a=organizationPair('duplicate').pair,b=organizationPair('complement').pair;
  const props=Vue.reactive({ready:true,pairs:[a,b]});
  const calls=[],focused=[];
  const client={busy:false,async call(method,params){
    calls.push(params);
    props.ready=false;
    props.pairs=[];
    return {memoryResolution:{changeId:'change-1'}};
  }};
  const ui=setup(t,'MemoryOrganization',props,client);
  ui.panel.value={querySelectorAll:()=>[{
    getClientRects:()=>[{}],focus(){focused.push(ui.selected.value);},scrollIntoView(){},
  }]};
  await Vue.nextTick();
  assert.deepEqual(focused,['duplicate']);
  await ui.decide('duplicate');await Vue.nextTick();
  assert.equal(ui.done.value,false);
  assert.equal(ui.current.value,undefined);
  props.pairs=[b];
  await Vue.nextTick();
  await ui.decide('complement');
  await ui.submit({action:'undo',changeId:'change-1'});
  assert.equal(ui.current.value,undefined);
  assert.deepEqual(focused,['duplicate']);
  props.ready=true;
  await Vue.nextTick();
  assert.equal(ui.current.value.groupId,'complement');
  assert.deepEqual(focused,['duplicate','complement']);
  await ui.decide('duplicate');
  await ui.submit({action:'keep',groupId:'duplicate'});
  assert.deepEqual(calls,[{action:'merge',groupId:'duplicate',text:a.rows[0].text}]);
});

test('stale or oversize groups cannot be confirmed and an ambiguous write is not replayed', async t=>{
  const pair=organizationPair('complement','首条。','界'.repeat(666)).pair;
  const props=Vue.reactive({ready:true,pairs:[pair]});
  const calls=[];
  const client={busy:false,async call(method,params,options){
    calls.push(params);
    options.onMemoryError('记忆已更新，请重新核对。');
  }};
  const ui=setup(t,'MemoryOrganization',props,client);
  assert.ok(ui.overLimit.value);
  assert.equal(ui.merged.value,'首条。\n'+'界'.repeat(666));
  await ui.decide('complement');
  ui.amend();
  ui.draft.value.text='   ';
  await ui.decide('complement');
  ui.draft.value.text='精简后的建议';
  props.ready=false;
  await ui.decide('complement');
  await ui.submit({action:'keep',groupId:pair.groupId});
  props.pairs=[];
  await Vue.nextTick();
  assert.equal(ui.done.value,false);
  props.ready=true;
  props.pairs=[{...pair,rows:[pair.rows[0],{...pair.rows[1],text:'更新后的内容'}]}];
  await Vue.nextTick();
  assert.equal(ui.current.value,undefined);
  await ui.decide('complement');
  await ui.submit({action:'keep',groupId:pair.groupId});
  assert.equal(calls.length,0);
  ui.pick(props.pairs[0]);
  assert.equal(ui.merged.value,'首条。\n更新后的内容');
  await ui.decide('complement');await Vue.nextTick();
  assert.deepEqual(calls,[{action:'merge',groupId:pair.groupId,text:'首条。\n更新后的内容'}]);
  assert.equal(ui.error.value,'记忆已更新，请重新核对。');
  assert.equal(ui.last.value,undefined);
  assert.equal(ui.summary.value,'');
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
