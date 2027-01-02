import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import * as memory from '../../../client/memory.ts';
import * as agent from '../../../client/agent.ts';
import * as external from '../../../client/external-state.ts';
import * as models from '../../../client/model-state.ts';
import { componentScript } from './component-script-fixture.mjs';

test('the same two categories drive editors, saved lists, search and the independent review queues', () => {
  const row=(id, category) => ({
    memoryId:id, category, kind:category==='knowledge'?'fact':'owner_preference',
    text:'note '+id, allowedChatIds:[id],
  });
  const rows=[row('case','knowledge'),row('tone','preference'),row('rule','knowledge'),row('timing','preference')];
  const proposals=rows.map(r=>({...r,pending:true})).reverse();
  const names=new Map([['case','Design'],['tone','Design']]);
  const ids=values=>values.map(m=>m.memoryId);
  const search=query=>memory.memorySections(rows,proposals,query,names);
  const labels=[['knowledge','知识库'],['preference','个人偏好']];
  assert.deepEqual(memory.memoryOptions.map(({value,label})=>[value,label]),labels);
  assert.deepEqual(search('').map(({value,label})=>[value,label]),labels);
  assert.deepEqual(search('').map(g=>ids(g.saved)),[['case','rule'],['tone','timing']]);
  assert.deepEqual(search('知识库').map(g=>ids(g.saved)),[['case','rule'],[]]);
  assert.deepEqual(search('个人偏好').map(g=>ids(g.saved)),[[],['tone','timing']]);
  assert.deepEqual(search(' NOTE ruLe ').map(g=>ids(g.saved)),[['rule'],[]]);
  const [left,right]=search(' design ');
  assert.deepEqual(ids(left.saved),['case']);
  assert.deepEqual(ids(right.saved),['tone']);
  assert.deepEqual([left.total,right.total],[2,2]);
  assert.deepEqual(ids(left.pending),['rule','case']);
  assert.deepEqual(ids(right.pending),['timing','tone']);
  assert.deepEqual(memory.chatScope('case'),{scope:'chat',allowedChatIds:['case']});
  assert.deepEqual(memory.chatScope(''),{scope:'chat',allowedChatIds:[]});
});

function setup(t, name, props, client, emit) {
  client.busyFor = () => client.busy;
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const { descriptor } = parse(readFileSync(new URL('../../../client/components/'+name+'.vue', import.meta.url), 'utf8'));
  const stub = { default: () => null };
  const component = componentScript(descriptor, {
    vue: { ...Vue, onBeforeUnmount: Vue.onScopeDispose },
    '../stores/client': { useClientStore: () => client },
    '../memory': memory, '../agent': agent,
    '../model-state': models, '../external-state': external,
    './Toggle.vue': stub, '../assets/learning-book.svg': stub,
    '../composables/useMemorySource': { useMemorySource: () => ({}) },
    './MemoryScopePicker.vue': stub, './ConversationAvatar.vue': stub, './MemoryExchange.vue': stub,
    './Icon.vue': stub, './ChoiceMenu.vue': stub, './Modal.vue': stub, './MemoryTypeTag.vue': stub,
    './DialogHeader.vue': stub, './SuggestionPager.vue': stub,
  });
  return scope.run(() => component.setup(props, { expose() {}, emit }));
}

function organizationSnapshot(){
  return {
    connection:{accountAlias:'owner',sessionId:'a',identityState:'verified',readReady:false},
    runtime:{paused:false,sleeping:false},
    model:{protocol:'openai-responses',ready:true,fingerprint:'stored-model',model:'main',models:{learning:'daily-model'}},
    data:{memoryVersion:'confirmed',proposalVersion:'unconfirmed'},
    agent:{enabled:false,learning:{enabled:false,scheduled:true,weekly:false,hour:22,weekDay:0,weeklyHour:22}},
  };
}

test('over-budget picture records stay visible without blocking a separate learning batch',async t=>{
  const snapshot=organizationSnapshot(),calls=[];
  Object.assign(snapshot.agent.learning,{enabled:true,includeImages:true,modelFingerprint:'stored-model',
    ready:2,messages:2,manualCount:1,deferredImageSamples:1});
  const client=Vue.reactive({snapshot,busy:false,canRunAgent:true,isPending:()=>false,
    async call(method,params){calls.push([method,params]);}});
  const ui=setup(t,'LearningPanel',{memories:[],ready:true},client);
  assert.match(ui.imageNotice.value,/1 条记录.*图片读取额度.*已保留/);
  assert.equal(ui.unavailable.value,'');
  await ui.learnNow();
  assert.deepEqual(calls,[['agent.learnNow',{modelFingerprint:'stored-model'}]]);
  Object.assign(client.snapshot.agent.learning,{ready:1,messages:1,manualCount:0});
  assert.equal(ui.unavailable.value,ui.imageNotice.value);
  await ui.learnNow();
  assert.equal(calls.length,1);
  delete client.snapshot.agent.learning.deferredImageSamples;
  assert.equal(ui.imageNotice.value,'');
  assert.equal(ui.unavailable.value,'暂无可学习的记录');
});

test('image learning starts off, binds consent to the reviewed model, and clears it when learning stops',async t=>{
  const snapshot=organizationSnapshot();
  const saves=[];
  const client=Vue.reactive({snapshot,busy:false,canRunAgent:true,isPending:()=>false,
    async saveLearning(params,current){saves.push({params,current});return true;}});
  const ui=setup(t,'LearningPanel',{memories:[],ready:true},client);
  ui.edit();
  ui.enabled.value=true;
  assert.equal(ui.includeImages.value,false);
  ui.includeImages.value=true;
  await ui.save();
  assert.equal(saves[0].params.includeImages,true);
  Object.assign(client.snapshot.agent.learning,saves[0].params);
  ui.edit();
  assert.equal(ui.includeImages.value,true);
  ui.enabled.value=false;
  assert.equal(ui.includeImages.value,false);
  await ui.save();
  assert.equal(saves[1].params.includeImages,false);
  client.snapshot.model.fingerprint='new model';
  ui.edit();
  assert.equal(ui.includeImages.value,false);
  await ui.save();
  assert.equal(saves[2].params.includeImages,false);
  assert.equal(saves[2].params.modelFingerprint,'new model');
});

test('legacy knowledge hides generated labels without rewriting manual content, subjects or evidence',()=>{
  const body='IR 漏洞由供应商负责修复。';
  const row={category:'knowledge',knowledgeType:'rule',text:'规则　IR 漏洞\n'+body,
    verification:'verified',source:{type:'scheduled'}};
  for (const heading of ['问题','排查','规则','流程','决策','事实']) {
    const original={...row,text:heading+'　IR 漏洞\n'+body};
    assert.equal(memory.memoryText(original),body);
    assert.equal(memory.memoryWriteText(original,'knowledge','  '+body+'  '),original.text);
    assert.equal(memory.memoryWriteText(original,'knowledge',' 已重新确认。 '),'已重新确认。');
    assert.equal(memory.memoryWriteText(original,'preference',body),body);
  }
  const title='IR SQL 注入漏洞跟进';
  const detail='联系供应商修复。';
  const legacy={...row,text:'流程　'+title+'\n'+detail,knowledgeType:'procedure'};
  assert.equal(memory.memoryText(legacy),title+'\n'+detail);
  assert.equal(memory.memoryText({...legacy,text:'流程　'+title+'\r\n'+detail}),title+'\n'+detail);
  assert.equal(memory.memoryWriteText(legacy,'knowledge',title+'\n'+detail),legacy.text);
  assert.equal(memory.memoryText({...legacy,source:{type:'owner_gui'}}),legacy.text);
  assert.equal(memory.memoryText({...legacy,category:'preference'}),legacy.text);
  assert.equal(memory.memoryText({...legacy,knowledgeType:undefined}),legacy.text);
  assert.equal(memory.memoryText({...legacy,knowledgeType:undefined,source:{type:'merged'}}),title+'\n'+detail);
  const manual={...legacy,text:'  '+legacy.text+'  ',source:{type:'owner_gui'}};
  assert.equal(memory.memoryWriteText(manual,'knowledge',manual.text),manual.text);
  const oldCase='问题　报错\n适用条件　设备版本\n做法　检查更新\n结果　已恢复';
  for (const text of [oldCase,body,'流程　手写标题','规则　标题\n','新流程　标题\n正文']) {
    assert.equal(memory.memoryText({...row,text}),text);
  }
  assert.equal(memory.memoryWriteText(undefined,'knowledge','  '+body+'  '),body);
});

test('review uses explicit knowledge scope and never sends model-only metadata, even when the text changes',async t=>{
  const row={memoryId:'p',chatId:'a',category:'knowledge',scope:'chat',allowedChatIds:['a'],pending:true,
    text:'排查　模型不兼容\n模型不兼容时，可尝试切换模型对照。',source:{type:'reply_review',messageIds:['m']},
    knowledgeType:'investigation',verification:'verified'};
  const props=Vue.reactive({ready:true,items:[row]});
  const calls=[];
  const ui=setup(t,'MemoryReview',props,{busy:false,call:async (_,params)=>{calls.push(params);return true;}});
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls,[{memoryId:'p',action:'confirm',scope:'chat',allowedChatIds:['a']}]);
  ui.scope.value.scope='global';
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls[1],{memoryId:'p',action:'confirm',scope:'global',allowedChatIds:[]});
  ui.edit(row);
  assert.equal(ui.text.value,'模型不兼容时，可尝试切换模型对照。');
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls[2],{...calls[1],text:row.text,category:'knowledge'});
  ui.edit(row);
  ui.text.value='   修改后的做法。  ';
  ui.editScope.value={scope:'chat',allowedChatIds:['b']};
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls[3],{...calls[0],allowedChatIds:['b'],text:'修改后的做法。',category:'knowledge'});
  ui.edit(row);
  ui.editCategory.value='preference';
  ui.editScope.value=memory.chatScope(row.chatId);
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls[4],{...calls[0],text:'模型不兼容时，可尝试切换模型对照。',category:'preference'});
  assert.match(memory.relationHint({relation:'complement',evidenceOnly:true}),/仅补充已有知识的依据/);
  assert.match(memory.relationHint({relation:'conflict'}),/与已有知识有冲突/);
  assert.equal(row.verification,'verified');
  assert.equal(row.knowledgeType,'investigation');
});

test('old invalidations act like disabled records and internal labels are not searchable',()=>{
  const row={category:'knowledge',memoryId:'active',scope:'global',allowedChatIds:[],text:'规则　发票\n发票需要盖章。',
    knowledgeType:'rule',verification:'verified',source:{type:'scheduled'}};
  const saved=[row,{...row,memoryId:'invalid',verification:'invalidated'},{...row,memoryId:'off',disabled:true}];
  assert.deepEqual(saved.map(memory.memoryDisabled),[false,true,true]);
  const all=saved.map(m=>m.memoryId);
  for(const [query,ids] of [['已停用',['invalid','off']],['全部会话',['active']],['发票',all],['已验证',[]],['业务规则',[]],['规则　发票',[]]]){
    const [knowledge]=memory.memorySections(saved,[row],query,new Map());
    assert.deepEqual(knowledge.saved.map(r=>r.memoryId),ids);
    assert.deepEqual(knowledge.pending,[row]);
  }
});

test('the memory editor saves only its visible fields, preserving hidden text and exact expiry on a scope change',async t=>{
  const row={memoryId:'old',category:'knowledge',chatId:'a',scope:'chat',allowedChatIds:['a'],
    text:'规则　报销\n报销须在本月内完成。',knowledgeType:'rule',verification:'invalidated',
    source:{type:'scheduled'},expiresAtMs:Date.UTC(2099,5,12,9,10,48,321)};
  const calls=[];
  const client={
    now:Date.now(),snapshot:{connection:{},data:{bodyCount:1},chats:[]},selectedChats:[{chatId:'a',decision:'allowed'}],
    busyFor:()=>false,notify(){},async call(method,params,checks){
      assert.equal(method,'memory.save');
      assert.equal(checks.stillEditing(),true);
      calls.push(params);
      return true;
    },
  };
  const {descriptor}=parse(readFileSync(new URL('../../../client/pages/MemoryPage.vue',import.meta.url),'utf8'));
  const stub={default:()=>null};
  const page=componentScript(descriptor,{
    vue:Vue,'../memory':memory,'../agent':agent,'../stores/client':{useClientStore:()=>client},
    '../components/ChoiceMenu.vue':stub,'../components/LearningPanel.vue':stub,'../components/CommunicationSuggestions.vue':stub,
    '../components/MemoryScopePicker.vue':stub,'../components/Icon.vue':stub,'../components/Modal.vue':stub,
    '../composables/useLocalPage':{useLocalPage:(_,__,count)=>({
      items:Vue.shallowRef(count==='memoryCount'?[row]:[]),loaded:Vue.ref(true),loading:Vue.ref(false),
    })},
  });
  const scope=Vue.effectScope();
  t.after(()=>scope.stop());
  const ui=scope.run(()=>page.setup({},{expose(){}}));
  ui.edit(row);
  assert.equal(ui.status(row),'已停用');
  assert.equal(ui.text.value,'报销须在本月内完成。');
  assert.equal(ui.expires.value,agent.localDateInput(row.expiresAtMs));
  ui.scope.value.scope='global';
  await ui.save();
  assert.deepEqual(calls[0],{memoryId:'old',category:'knowledge',chatId:'a',text:row.text,
    scope:'global',allowedChatIds:[],expiresAtMs:row.expiresAtMs});
  ui.edit(row);
  ui.text.value='报销截止日期为下月初。';
  ui.expires.value='';
  await ui.save();
  assert.deepEqual(calls[1],{memoryId:'old',category:'knowledge',chatId:'a',text:'报销截止日期为下月初。',
    scope:'chat',allowedChatIds:['a'],expiresAtMs:null});
  ui.edit();
  assert.deepEqual(ui.scope.value,memory.chatScope('a'));
  ui.text.value='IR 漏洞由供应商负责修复。';
  ui.scope.value.scope='global';
  await ui.save();
  assert.deepEqual(calls[2],{category:'knowledge',chatId:'a',text:'IR 漏洞由供应商负责修复。',
    scope:'global',allowedChatIds:[],expiresAtMs:null});
});

test('manual organization keeps unsaved settings and confines delayed feedback to the original dialog', async t => {
  t.mock.timers.enable({apis:['setTimeout']});
  let respond;
  const requests=[];
  const client=Vue.reactive({
    snapshot:organizationSnapshot(),
    busy:false,isPending:method=>method==='memory.organize'&&client.busy,
    call(method,params,options){
      requests.push([method,params]);
      client.busy=true;
      return new Promise(resolve=>{respond=(counts,error)=>{
        client.busy=false;
        if(error)options.onMemoryError(error);
        if(counts)client.snapshot.agent.memoryOrganization={runId:'run'+requests.length,running:false,manual:true,...counts};
        resolve(counts?{memoryOrganization:client.snapshot.agent.memoryOrganization}:undefined);
      };});
    },
  });
  const props=Vue.reactive({memories:[],ready:true});
  const ui=setup(t,'LearningPanel',props,client);
  ui.edit();
  assert.equal(ui.modelName.value,'Daily Model');
  assert.equal(ui.canOrganize.value,true);
  ui.weeklyHour.value=7;
  const first=ui.organize();
  assert.ok(ui.organizing.value);
  await ui.organize();
  assert.deepEqual(requests,[['memory.organize',{modelFingerprint:'stored-model',memoryVersion:'confirmed'}]]);
  ui.weekDay.value=4;
  respond({running:true});
  await first;
  assert.equal(ui.organization.value,undefined);
  assert.equal(ui.organizing.value,true);
  await ui.organize();
  assert.equal(requests.length,1);
  client.snapshot.agent.memoryOrganization={runId:'run1',running:false,manual:true,groups:3};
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

test('manual and scheduled runs exclude learning and accept feedback only for the initiating dialog and run',async t=>{
  const saved=organizationPair('duplicate');
  const client=Vue.reactive({
    snapshot:organizationSnapshot(),busy:false,canRunAgent:true,isPending:()=>false,now:1000,
    async call(method){
      assert.equal(method,'memory.organize');
      const receipt={manual:true,running:true,runId:'manual-'+(++started)};
      client.snapshot.agent.memoryOrganization=receipt;
      return {memoryOrganization:receipt};
    },
  });
  let started=0;
  const agent=client.snapshot.agent;
  agent.memorySuggestions=[saved.suggestion];
  Object.assign(agent.learning,{enabled:true,modelFingerprint:'stored-model',ready:1,manualCount:1});
  const ui=setup(t,'LearningPanel',{memories:saved.rows,ready:true},client);
  ui.edit();
  for(const [field,key,blocked] of [
    ['connection','identityState','pending'],['runtime','paused',true],['runtime','sleeping',true],
    ['model','ready',false],['model','fingerprint',''],['data','memoryVersion',undefined],
  ]){
    const before=client.snapshot[field][key];
    client.snapshot[field][key]=blocked;
    ui.edit();
    assert.equal(ui.canOrganize.value,false,key);
    await ui.organize();
    client.snapshot[field][key]=before;
  }
  ui.edit();
  agent.learning.running=true;
  await ui.organize();
  agent.learning.running=false;
  agent.memoryOrganization={runId:'weekly',running:true,manual:false};
  assert.equal(ui.organizing.value,true);
  await ui.learnNow();await ui.organize();
  assert.equal(started,0);
  agent.memoryOrganization={runId:'weekly',running:false,manual:false,error:'上次定时整理失败。'};
  assert.equal(ui.weeklyError.value,'上次定时整理失败。');
  assert.equal(ui.organization.value,undefined);
  await ui.organize();
  assert.equal(ui.weeklyError.value,undefined);
  agent.memoryOrganization={runId:'manual-1',running:false,manual:true,error:'模型整理失败。'};
  assert.deepEqual(ui.organization.value,{failed:true,message:'模型整理失败。'});
  assert.equal(ui.pairs.value.length,1);
  await ui.organize();
  ui.open.value=false;ui.edit();
  agent.memoryOrganization={runId:'manual-2',running:false,manual:true,groups:9};
  assert.equal(ui.organization.value,undefined);
  await ui.organize();
  agent.memoryOrganization={runId:'unrelated',running:false,manual:true,error:'不相关的整理回执'};
  assert.equal(ui.organization.value,undefined);
  await ui.organize();
  client.snapshot.model.fingerprint='replacement';
  assert.equal(ui.open.value,false);
  ui.edit();
  agent.memoryOrganization={runId:'manual-4',running:false,manual:true,groups:4};
  assert.equal(ui.organization.value,undefined);
  assert.equal(started,4);
});

test('a previously enabled weekly plan loads unchanged and requires a save with the current model', async t=>{
  const snapshot=organizationSnapshot();
  Object.assign(snapshot.agent.learning,{enabled:true,scheduled:false,weekly:true,weekDay:3,weeklyHour:8,
    weeklyNeedsConfirmation:true,modelFingerprint:snapshot.model.fingerprint});
  const saves=[];
  const client=Vue.reactive({snapshot,busy:false,canRunAgent:true,isPending:()=>false,
    async saveLearning(params){saves.push(params);return true;}});
  const ui=setup(t,'LearningPanel',{memories:[],ready:true},client);
  ui.edit();
  assert.equal(ui.weekly.value,true);
  assert.equal(ui.scheduled.value,false);
  assert.equal(ui.scheduleLabel.value,'每周整理待确认');
  assert.deepEqual(saves,[]);
  await ui.save();
  assert.deepEqual(saves,[{enabled:true,scheduled:false,hour:22,weekly:true,weekDay:3,weeklyHour:8,modelFingerprint:'stored-model'}]);
  client.snapshot.agent.learning.weeklyNeedsConfirmation=false;
  assert.equal(ui.scheduleLabel.value,'每周三 08:00 整理');
});

function organizationPair(kind,first='先核对范围。',second='先核对范围。再确认时间。'){
  const rows=[first,second].map((text,i)=>({
    accountKey:'a',memoryId:kind+i,category:'preference',kind:'owner_preference',trust:'owner',chatId:'chat'+i,
    scope:'chat',allowedChatIds:i?['chat0','chat1']:['chat1','chat0'],text,
    source:{type:'scheduled',messageIds:['m'+i]},updatedAtMs:1000,expiresAtMs:null,
  }));
  const suggestion={groupId:kind,kind,title:kind,memoryIds:rows.map(r=>r.memoryId)};
  if(kind!=='conflict')suggestion.suggestedText=kind==='duplicate'?'请先核实范围。':'核对范围后再敲定时间。';
  return {rows,suggestion,pair:memory.suggestionPairs([suggestion],rows,1000)[0]};
}

test('organization pairs only join matching active originals, including across saved pages', () => {
  const {rows:[a,b],suggestion}=organizationPair('duplicate');
  const join=(second,first=a)=>memory.suggestionPairs([suggestion],[first,second],1000);
  assert.equal(join(b).length,1);
  assert.equal(memory.suggestionPairs([suggestion],[a],1000).length,0);
  assert.equal(join({...b,scope:'global',allowedChatIds:[]},{...a,scope:'global'}).length,1);
  for(const change of [
    {text:'  '},{pending:true},{trust:'third_party'},{accountKey:'b'},{disabled:true},{expiresAtMs:1000},{verification:'invalidated'},
    {category:'knowledge'},{kind:'fact'},{allowedChatIds:['chat0']},{scope:'global'},{expiresAtMs:2000},
  ])assert.deepEqual(join({...b,...change}),[]);
  assert.deepEqual(join({...b,expiresAtMs:1000},{...a,expiresAtMs:1000}),[]);
  const all=[a,...Array.from({length:100},(_,i)=>({...a,memoryId:'row-'+i})),b];
  assert.deepEqual(memory.suggestionPairs([suggestion],all,1000)[0].rows,[a,b]);
});

test('global knowledge with identical text and new evidence is reviewed separately from contradictory claims',async t=>{
  const text='IR 漏洞由供应商负责修复。';
  const {rows,suggestion}=organizationPair('conflict',text,text);
  for (const [index,row] of rows.entries()) Object.assign(row,{category:'knowledge',kind:'fact',scope:'global',
    verification:index?'verified':'pending',knowledgeType:'rule'});
  Object.assign(suggestion,{evidenceOnly:true,title:'核对新增依据'});
  const pairs=memory.suggestionPairs([suggestion],rows,1000);
  assert.equal(pairs.length,1);
  assert.deepEqual(pairs[0].rows.map(row=>row.memoryId),suggestion.memoryIds);
  assert.equal(memory.suggestionKind(pairs[0]),'evidence');
  assert.equal(memory.suggestionKind({...pairs[0],evidenceOnly:undefined}),'conflict');
  const props=Vue.reactive({ready:true,pairs});
  const requests=[];
  const client=Vue.reactive({busy:false,now:1000,snapshot:organizationSnapshot(),async call(method,params){
    requests.push([method,params]);
    props.pairs=params.action==='undo'?pairs:[];
    return {memoryResolution:{changeId:'proof'}};
  }});
  client.snapshot.agent.memorySuggestions=[suggestion];
  const panel=setup(t,'LearningPanel',{ready:true,memories:rows},client);
  assert.equal(panel.breakdown.value,'1 组依据更新');
  const ui=setup(t,'MemoryOrganization',props,client);
  assert.equal(ui.currentKind.value,'evidence');
  assert.deepEqual(ui.groups.value.map(g=>g.label),['依据更新']);
  assert.equal(ui.canDecide.value,false);
  ui.draft.value.choice=rows[1].memoryId;
  await ui.decide(suggestion.groupId);
  assert.deepEqual(requests,[['memory.resolve',{action:'choose',groupId:suggestion.groupId,memoryId:rows[1].memoryId}]]);
  assert.equal(ui.summary.value,'已核对依据 1 组');
  await ui.submit({action:'undo',changeId:'proof'});
  await Vue.nextTick();
  assert.equal(ui.summary.value,'');
  assert.equal(ui.currentKind.value,'evidence');
});

test('organization presents plain legacy knowledge and only changes stored text on a real edit',async t=>{
  const body='报销时核对发票。';
  const {pair}=organizationPair('duplicate','规则　发票\n'+body,'报销时查看发票。');
  pair.suggestedText='规则　报销\n'+body;
  for(const row of pair.rows)Object.assign(row,{category:'knowledge',kind:'fact',knowledgeType:'rule'});
  for(const edited of [undefined,'  报销前核对发票。  ']){
    const calls=[];
    const client={busy:false,async call(method,params){calls.push(params);return {memoryResolution:{changeId:'c'}};}};
    const ui=setup(t,'MemoryOrganization',{ready:true,pairs:[pair]},client);
    assert.deepEqual(ui.parts(pair,0),[{text:body,mark:false}]);
    assert.equal(ui.merged.value,body);
    ui.amend();
    assert.equal(ui.draft.value.text,body);
    if(edited)ui.draft.value.text=edited;
    await ui.decide(pair.groupId);
    assert.deepEqual(calls,[{action:'merge',groupId:pair.groupId,text:edited?.trim()??pair.suggestedText}]);
  }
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
  assert.equal(ui.merged.value,duplicate.suggestedText);
  assert.notEqual(ui.merged.value,duplicate.rows[0].text);
  assert.equal(ui.scope(duplicate.rows[0]),'设计组、开发群');
  assert.equal(ui.source({...duplicate.rows[0],source:{type:'merged',origins:[
    {chatId:'chat1',type:'scheduled'},{chatId:'chat0',type:'owner_gui'},
  ]}}),'设计组 · 回复学习、开发群 · 手动记录');
  ui.amend();
  ui.draft.value.text='  修改稿。  ';
  ui.pick(ui.next());
  assert.equal(ui.merged.value,'核对范围后再敲定时间。');
  ui.amend();
  ui.draft.value.text='临时改动';
  ui.amend();
  assert.equal(ui.merged.value,complement.suggestedText);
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

test('legacy suggestions without model text still show originals but never synthesize a merge',async t=>{
  for(const kind of ['duplicate','complement']){
    const {pair}=organizationPair(kind);
    delete pair.suggestedText;
    const props=Vue.reactive({ready:true,pairs:[pair]});
    const ui=setup(t,'MemoryOrganization',props,{busy:false,call:()=>assert.fail('missing model text')});
    assert.deepEqual(ui.current.value.rows,pair.rows);
    assert.equal(ui.merged.value,'');
    ui.amend();
    assert.equal(ui.draft.value.text,undefined);
    assert.equal(ui.canDecide.value,false);
    await ui.decide(kind);
    props.pairs=[{...pair,suggestedText:'使用模型产出的建议。'}];
    await Vue.nextTick();
    assert.equal(ui.current.value,undefined);
    ui.pick(props.pairs[0]);
    assert.equal(ui.merged.value,'使用模型产出的建议。');
    ui.amend();ui.draft.value.text='仍未确认的草稿';
    props.pairs=[{...pair,suggestedText:'新的模型建议。'}];
    await ui.decide(kind);
    assert.equal(ui.current.value,undefined);
    ui.pick(props.pairs[0]);
    assert.equal(ui.merged.value,'新的模型建议。');
  }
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
  assert.deepEqual(calls,[{action:'merge',groupId:'duplicate',text:a.suggestedText}]);
});

test('stale or oversize groups cannot be confirmed and an ambiguous write is not replayed', async t=>{
  const pair=organizationPair('complement','首条。','界'.repeat(666)).pair;
  pair.suggestedText='模型合并建议。'+'界'.repeat(666);
  const props=Vue.reactive({ready:true,pairs:[pair]});
  const calls=[];
  const client={busy:false,async call(method,params,options){
    calls.push(params);
    options.onMemoryError('记忆已更新，请重新核对。');
  }};
  const ui=setup(t,'MemoryOrganization',props,client);
  assert.ok(ui.overLimit.value);
  assert.equal(ui.merged.value,pair.suggestedText);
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
  props.pairs=[{...pair,suggestedText:'根据新原文生成的建议。',rows:[pair.rows[0],{...pair.rows[1],text:'更新后的内容'}]}];
  await Vue.nextTick();
  assert.equal(ui.current.value,undefined);
  await ui.decide('complement');
  await ui.submit({action:'keep',groupId:pair.groupId});
  assert.equal(calls.length,0);
  ui.pick(props.pairs[0]);
  assert.equal(ui.merged.value,'根据新原文生成的建议。');
  await ui.decide('complement');await Vue.nextTick();
  assert.deepEqual(calls,[{action:'merge',groupId:pair.groupId,text:'根据新原文生成的建议。'}]);
  assert.equal(ui.error.value,'记忆已更新，请重新核对。');
  assert.equal(ui.last.value,undefined);
  assert.equal(ui.summary.value,'');
});

test('both categories support all chats by explicit choice, with no global grant inherited across category changes', async t => {
  for (const category of ['preference','knowledge']) {
    for (const allowedChatIds of [['a'],['b','c'], []]) {
      const saved = { scope:'chat', allowedChatIds };
      const props = Vue.reactive({ modelValue:memory.copyScope(saved), chatId:'a', category });
      const client={snapshot:{chats:[{chatId:'a',name:'设计组'}]}};
      const ui = setup(t, 'MemoryScopePicker', props, client, (_, value) => { props.modelValue = value; });
      assert.deepEqual(ui.options.value.map(o=>o.text),['仅此会话','指定会话','全部会话','仅保存']);
      assert.doesNotMatch(ui.options.value.find(o=>o.id==='global').description,/个人偏好/);
      ui.pick();
      assert.deepEqual(ui.ids.value, allowedChatIds);
      assert.equal(ui.mode.value,allowedChatIds.length===0?'none':allowedChatIds.length===1?'one':'some');
      ui.mode.value = 'global';
      assert.deepEqual(props.modelValue,saved);
      ui.apply();
      assert.deepEqual(props.modelValue, {scope:'global',allowedChatIds});
      assert.deepEqual(memory.scopeParams(props.modelValue), { scope:'global', allowedChatIds:[] });
      ui.pick();
      props.category = category==='knowledge'?'preference':'knowledge';
      await Vue.nextTick();
      assert.equal(ui.open.value,false);
      ui.apply();
      assert.deepEqual(props.modelValue,saved);
      assert.notEqual(Vue.toRaw(props.modelValue.allowedChatIds), allowedChatIds);
      ui.pick();
      ui.mode.value = 'global';
      ui.apply();
      assert.deepEqual(props.modelValue, {scope:'global',allowedChatIds});
      assert.deepEqual(memory.scopeParams(props.modelValue), { scope:'global', allowedChatIds:[] });
    }
  }
});

test('confirming migrated proposals retains explicit chat selections and never assumes global access', async t => {
  for (const category of ['knowledge','preference']) {
    for (const allowedChatIds of [[],['other'],['third','second']]) {
      const row={memoryId:'p',chatId:'a',category,scope:'global',allowedChatIds,pending:true,text:'确认范围',source:{messageIds:['m']}};
      const props=Vue.reactive({ready:true,items:[row]});
      const calls=[];
      const ui=setup(t,'MemoryReview',props,{busy:false,call:async (_,params)=>{calls.push(params);return true;}});
      assert.deepEqual(ui.scope.value,{scope:'chat',allowedChatIds});
      assert.notEqual(Vue.toRaw(ui.scope.value.allowedChatIds),allowedChatIds);
      ui.edit(row);
      await ui.decide(row.memoryId,'confirm');
      assert.deepEqual(calls,[{memoryId:'p',action:'confirm',category,text:row.text,scope:'chat',allowedChatIds}]);
    }
  }
});

test('review keeps a manual choice on refresh but respects a changed selection on the same proposal ID', async t => {
  const row={memoryId:'p',chatId:'a',category:'preference',scope:'chat',allowedChatIds:['b'],pending:true,text:'建议',source:{messageIds:['m']}};
  const props=Vue.reactive({ready:true,items:[row]});
  const calls=[];
  const ui=setup(t,'MemoryReview',props,{busy:false,call:async (_,params)=>{calls.push(params);return true;}});
  ui.scope.value={scope:'global',allowedChatIds:['b']};
  props.items=[{...row,allowedChatIds:['b']}];
  await Vue.nextTick();
  assert.equal(ui.scope.value.scope,'global');
  props.items=[{...row,allowedChatIds:[]}];
  await Vue.nextTick();
  await ui.decide(row.memoryId,'confirm');
  assert.deepEqual(calls,[{memoryId:'p',action:'confirm',scope:'chat',allowedChatIds:[]}]);
});

test('a new proposal text under the same id cannot inherit a prior all-chats decision',async t=>{
  const row={memoryId:'p',chatId:'a',category:'knowledge',scope:'chat',allowedChatIds:['b'],pending:true,text:'原结论',source:{messageIds:['m']}};
  const props=Vue.reactive({ready:true,items:[row]});
  const calls=[];
  const ui=setup(t,'MemoryReview',props,{busy:false,call:async (_,params)=>{calls.push(params);return true;}});
  ui.scope.value.scope='global';
  props.items=[{...row,text:'新结论'}];
  await Vue.nextTick();
  await ui.decide('p','confirm');
  assert.deepEqual(calls,[{memoryId:'p',action:'confirm',scope:'chat',allowedChatIds:['b']}]);
});

test('stale proposal rows and edits cannot be submitted during or after a source refresh', async t => {
  const old = { memoryId:'p', chatId:'a', category:'preference', pending:true, text:'简洁回答', source:{messageIds:['m1']} };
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
  assert.deepEqual(calls[0].params, {memoryId:'p',action:'confirm',category:'preference',text:'简洁回答',scope:'chat',allowedChatIds:['a']});
});

test('the original review, edit and chosen scope must still be visible before confirming', async t => {
  const row = {memoryId:'p',chatId:'a',category:'preference',pending:true,text:'简短回答',source:{messageIds:['m1']}};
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
