import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { componentScript } from './component-script-fixture.mjs';
import * as communication from '../../../client/communication.ts';

const hook=registerHooks({resolve(specifier,context,next){
  try { return next(specifier,context); }
  catch(error) {
    if (error.code==='ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier+'.ts',context);
    throw error;
  }
}});
const {useClientStore}=await import('../../../client/stores/client.ts');
hook.deregister();
const settle=async()=>{ await new Promise(resolve=>setImmediate(resolve)); await Vue.nextTick(); };
const chat=(chatId,chatType='p2p')=>({
  chatId,chatType,name:'张三',decision:'allowed',selectable:true,selected:true,paused:false,permissionRevision:1,
});

// Real component scripts, client store, revision handling and mock Tauri port.
// Never initialize the background collector or contact a model or chat service.
async function fixture(t) {
  const prior=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore(), profile='vesivo-owned-v1';
  const calls=[], unexpected=[], closed=[], scopes=[];
  const state={
    schemaVersion:2,phase:3,revision:5,communicationAvailable:true,
    connection:{accountAlias:'account',sessionId:'session',identityState:'verified',profile,independentStorageAccepted:true,readReady:true},
    runtime:{externalProfile:{state:'ready',profile}},preferences:{},
    data:{bodyCount:7,operationCount:0},model:{ready:true,fingerprint:'model'},
    chats:[chat('oc_a'),chat('oc_b'),chat('oc_group','group')],readGrants:[],
    agent:{policies:[],memories:[],tasks:[],approvals:[],learning:{enabled:true,generation:1,modelFingerprint:'model'}},
  };
  const port={reply:()=>{throw new Error('Unexpected IPC');}};
  mockIPC(async(command,payload)=>{
    try {
      assert.equal(command,'vesivo_call');
      const request=JSON.parse(JSON.stringify(payload.request));
      calls.push(request);
      return {requestId:request.requestId,revision:client.snapshot.revision,ok:true,...await port.reply(request)};
    } catch (error) { unexpected.push(error); throw error; }
  });
  client.nativeAvailable=true;
  client.snapshot=structuredClone(state);
  await Vue.nextTick();
  function setup(name,props={}) {
    const {descriptor}=parse(readFileSync(new URL('../../../client/components/'+name+'.vue',import.meta.url),'utf8'));
    const stub={default:()=>null};
    const component=componentScript(descriptor,{
      vue:{...Vue,onBeforeUnmount:Vue.onScopeDispose}, '../stores/client':{useClientStore:()=>client},'../communication':communication,
      './ConversationAvatar.vue':stub,'./ChoiceMenu.vue':stub,'./Icon.vue':stub,'./SuggestionPager.vue':stub,'./Modal.vue':stub,
    });
    const scope=Vue.effectScope();
    scopes.push(scope);
    return scope.run(()=>component.setup(props,{expose(){},emit:event=>closed.push(event)}));
  }
  t.after(()=>{
    scopes.forEach(s=>s.stop());
    client.dispose(); clearMocks();
    if (prior===undefined) delete globalThis.window; else globalThis.window=prior;
    assert.deepEqual(unexpected,[]);
  });
  return {client,port,calls,setup,closed,state};
}

test('the shared task shortcut and editor pin the chat ID, discard late reads and save only the second namesake',async t=>{
  const {client,port,calls,setup,closed,state}=await fixture(t);
  const props=Vue.reactive({chat:state.chats[0],disabled:false});
  const shortcut=setup('CommunicationShortcut',props);
  shortcut.edit();
  assert.deepEqual({...client.conversationPanel},{kind:'directory',chatId:'oc_a',section:'communication'});
  const reads=new Map();
  port.reply=({method,params})=>{
    assert.equal(method,'communication.get');
    return new Promise(resolve=>reads.set(params.chatId,resolve));
  };
  const editor=setup('CommunicationEditor',props);
  props.chat=state.chats[1];
  await settle();
  const data=(chatId,alias)=>({data:{chatId,version:chatId+'-v1',profile:{...communication.defaultProfile(),alias}}});
  reads.get('oc_b')(data('oc_b','三哥')); await settle();
  reads.get('oc_a')(data('oc_a','张先生')); await settle();
  assert.equal(editor.profile.value.alias,'三哥');
  assert.ok(calls.every(c=>!('expectedRevision' in c)));
  editor.setAlias('  张三哥  ');
  editor.profile.value.customrole='不应发送的隐藏值';
  assert.match(editor.sample.value[0],/^张三哥，/);
  port.reply=()=>({data:{...state,revision:6}});
  await editor.save();
  assert.equal(calls.length,3);
  assert.equal(calls[2].method,'communication.save');
  assert.equal(calls[2].expectedRevision,5);
  assert.deepEqual(calls[2].params,{chatId:'oc_b',version:'oc_b-v1',profile:{...communication.defaultProfile(),alias:'张三哥'}});
  assert.deepEqual(closed,['close']);
  assert.equal(client.snapshot.revision,6);
});

test('a changed permission or misrouted response cannot populate the form or silently reset an existing profile',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const props=Vue.reactive({chat:state.chats[0]});
  port.reply=()=>({data:{chatId:'oc_b',version:'other',profile:{...communication.defaultProfile(),alias:'不应显示'}}});
  const editor=setup('CommunicationEditor',props);
  await settle();
  assert.ok(editor.error.value);
  assert.equal(editor.original.value,undefined);
  await editor.save();
  assert.equal(calls.length,1);
  port.reply=()=>({data:{chatId:'oc_a',version:'new',profile:communication.defaultProfile()}});
  props.chat.permissionRevision++;
  await settle();
  assert.equal(editor.error.value,'');
  editor.setAlias('领导');
  props.chat.paused=true;
  await editor.save();
  assert.equal(calls.length,2);
  assert.equal(client.canEditCommunication(props.chat),false);
  client.snapshot={...client.snapshot,communicationAvailable:false};
  assert.equal(client.canEditCommunication(state.chats[1]),false);
  assert.equal(await client.call('communication.get',{chatId:'oc_b'}),undefined);
  assert.equal(calls.length,2);
});

test('group edits target opaque keys, show a distinct preview and guard the native request size before writes',async t=>{
  const {port,calls,setup,state}=await fixture(t);
  const members=Array.from({length:800},(_,i)=>({key:String(i).padStart(64,'0'),name:'同名',alias:i===1?'王工':''}));
  port.reply=()=>({data:{chatId:'oc_group',version:'g1',members}});
  const editor=setup('CommunicationEditor',{chat:state.chats[2]});
  await settle();
  assert.notEqual(editor.memberName(members[0]),editor.memberName(members[1]));
  assert.doesNotMatch(editor.sample.value[1],/王工/);
  editor.previewKey.value=members[1].key;
  assert.match(editor.sample.value[1],/^王工，/);
  editor.members.value[1].alias='张工';
  assert.deepEqual(editor.change.value.members,[{key:members[1].key,alias:'张工'}]);
  editor.members.value.forEach(m=>{m.alias='先生';});
  assert.match(editor.issue.value,/分批/);
  await editor.save();
  assert.equal(calls.length,1);
  editor.reset();
  assert.equal(editor.issue.value,'');
  port.reply=()=>({data:{...state,revision:6}});
  await editor.save();
  assert.deepEqual(calls.at(-1).params,{chatId:'oc_group',version:'g1',clearMembers:true});
});

const suggestion=(chatId,id,alias)=>({chatId,id,alias,currentAlias:'小张',proof:[1,2,3].map(atMs=>({atMs,text:alias+'，方便吗？'}))});

test('a replacement peer in the same chat drops a conflicted draft and rejects late reads even for namesakes',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const chat={...state.chats[0],communicationBinding:'peer-a'};
  client.snapshot={...state,chats:[chat]};
  const pending=[];
  const detail=(version,alias)=>({data:{chatId:chat.chatId,version,profile:{...communication.defaultProfile(),alias}}});
  port.reply=({method})=>{
    if (method==='communication.get') return new Promise(resolve=>pending.push(resolve));
    if (method==='snapshot') return {data:client.snapshot};
    assert.equal(method,'communication.save');
    return {ok:false,error:{kind:'conflict',message:'沟通偏好或联系人已变化，请重新打开后再保存。'}};
  };
  const ui=setup('CommunicationEditor',Vue.reactive({get chat(){return client.snapshot.chats[0];}}));
  pending.shift()(detail('first','三哥')); await settle();
  ui.setAlias('张经理');
  await ui.save();
  assert.match(ui.error.value,/沟通偏好或联系人已变化/);
  client.snapshot={...state,chats:[{...chat,name:'新显示名'}]};
  await settle();
  assert.equal(ui.profile.value.alias,'张经理','a display name change is not a new peer');
  client.snapshot={...state,revision:6,chats:[{...chat,communicationBinding:'peer-b'}]};
  await ui.save(); // Before Vue flushes the replacement read.
  await settle();
  assert.equal(ui.profile.value.alias,'');
  assert.equal(ui.original.value,undefined);
  assert.equal(ui.error.value,'');
  await ui.save();
  client.snapshot={...state,revision:7,chats:[{...chat,communicationBinding:'peer-c'}]};
  await settle();
  assert.equal(pending.length,2);
  pending.pop()(detail('third','张老师')); await settle();
  pending.pop()(detail('second','小张')); await settle();
  assert.equal(ui.profile.value.alias,'张老师');
  assert.equal(ui.original.value.version,'third');
  assert.equal(calls.filter(c=>c.method==='communication.save').length,1);
});

test('a live group grant change drops the old member list before the replacement read and never resubmits old edits',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const chat=state.chats[2];
  const grant={grantId:'read',revision:8,chatIds:[chat.chatId],decision:'allowed',expiresAtMs:null};
  client.snapshot={...state,readGrants:[grant]};
  const detail={chatId:chat.chatId,version:'g1',members:[{key:'a',name:'同事',alias:''}]};
  port.reply=()=>({data:detail});
  const ui=setup('CommunicationEditor',{chat});
  await settle();
  ui.members.value[0].alias='陈姐';
  client.snapshot={...client.snapshot,revision:6,data:{...state.data,bodyCount:8}};
  await settle();
  assert.equal(calls.length,1,'unrelated new activity must not reset form edits');
  let finish;
  port.reply=()=>new Promise(resolve=>{ finish=resolve; });
  client.snapshot={...client.snapshot,revision:7,readGrants:[{...grant,decision:'revoked'}],data:{...state.data,bodyCount:1}};
  await settle();
  assert.equal(calls.length,2);
  assert.deepEqual(ui.members.value,[]);
  assert.equal(ui.original.value,undefined);
  finish({data:{...detail,version:'g2',members:[]}});
  await settle();
  assert.equal(ui.change.value,undefined);
  assert.ok(calls.every(c=>c.method==='communication.get'));
});

test('a worker profile conflict keeps the draft for comparison and a deliberate reload reads the updated version',async t=>{
  const {client,port,calls,setup,state,closed}=await fixture(t);
  let alias='三哥';
  port.reply=({method})=>{
    if (method==='communication.get')
      return {data:{chatId:'oc_a',version:alias,profile:{...communication.defaultProfile(),alias}}};
    if (method==='snapshot') return {data:{...state,revision:6}};
    assert.equal(method,'communication.save');
    alias='张老师';
    return {revision:6,ok:false,error:{kind:'conflict',message:'沟通偏好或联系人已变化，请重新打开后再保存。'}};
  };
  const ui=setup('CommunicationEditor',{chat:state.chats[0]});
  await settle();
  ui.setAlias('张经理');
  await ui.save();
  assert.match(ui.error.value,/沟通偏好或联系人已变化/);
  assert.equal(ui.profile.value.alias,'张经理');
  assert.equal(client.error,null);
  assert.deepEqual(closed,[]);
  assert.equal(calls.filter(c=>c.method==='communication.save').length,1);
  await ui.load();
  assert.equal(ui.profile.value.alias,'张老师');
  assert.equal(ui.change.value,undefined);
});

test('suggestion decisions send no proof or identity, ignore stale buttons, and undo exactly the latest change',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const a=suggestion('oc_a','first','张三哥'), b=suggestion('oc_b','second','张经理');
  let rows=[a,b], writes=0;
  port.reply=({method,params})=>{
    if (method==='communication.suggestions') return {data:{suggestions:rows}};
    assert.equal(method,'communication.resolve');
    rows=params.action==='undo'?[a,b]:[a];
    return {data:{...state,revision:state.revision+(++writes),
      ...(params.action!=='undo'?{communicationChange:{changeId:'decision'+writes}}:{})}};
  };
  const ui=setup('CommunicationSuggestions');
  await settle();
  assert.equal(ui.rows.value.length,2);
  assert.equal('expectedRevision' in calls[0],false);
  ui.choose(a); ui.choose(b);
  assert.equal(ui.chat.value.chatId,'oc_b');
  await ui.resolve({action:'dismiss',id:a.id});
  assert.equal(writes,0);
  ui.edit();
  ui.alias.value='王老师，';
  assert.equal(ui.valid.value,false);
  ui.alias.value='张老师';
  await ui.resolve({action:'confirm',id:b.id,alias:ui.alias.value});
  assert.equal(writes,1);
  assert.deepEqual(calls[1].params,{action:'confirm',id:'second',alias:'张老师'});
  assert.equal(ui.last.value.changeId,'decision1');
  assert.equal(ui.rows.value.length,1);
  await ui.resolve({action:'undo',changeId:'older'});
  assert.equal(writes,1);
  await ui.resolve({action:'undo',changeId:'decision1'});
  assert.equal(writes,2);
  assert.equal(ui.current.value.id,b.id);
  assert.equal(ui.last.value,undefined);
  await ui.resolve({action:'dismiss',id:b.id});
  assert.equal(ui.last.value.changeId,'decision3');
  client.now=ui.last.value.until;
  await ui.resolve({action:'undo',changeId:'decision3'});
  assert.equal(writes,3);
});

test('learning off, removed evidence, always omitted salutations, group names and a new login never reuse a previous proof',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const a=suggestion('oc_a','first','张三哥'), b=suggestion('oc_b','second','张经理');
  state.chats[1].communication={never:true};
  client.snapshot={...state,agent:{...state.agent,learning:{enabled:false}}};
  const ui=setup('CommunicationSuggestions');
  await settle();
  assert.equal(calls.length,0);
  port.reply=()=>({data:{suggestions:[a,b,suggestion('oc_group','group','组长')]}});
  client.snapshot={...state,revision:6};
  await settle();
  assert.deepEqual(ui.rows.value,[a]);
  ui.choose(a);
  const inflight=[];
  port.reply=()=>new Promise(resolve=>inflight.push(resolve));
  client.snapshot={...state,revision:7,data:{...state.data,bodyCount:1}};
  await settle();
  assert.equal(ui.current.value,undefined);
  client.snapshot={...state,revision:8,connection:{...state.connection,sessionId:'other'}};
  await settle();
  assert.equal(ui.open.value,false);
  inflight[1]({data:{suggestions:[]}}); inflight[0]({data:{suggestions:[a]}});
  await settle();
  assert.deepEqual(ui.rows.value,[]);
  assert.equal(ui.alias.value,'');
});

test('an open proof is cleared at a grant, policy or chat deadline without waiting for another snapshot',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const now=client.now, contacts=[chat('oc_grant'),chat('oc_policy'),{...chat('oc_chat'),expiresAtMs:now+6000}];
  const rows=contacts.map(c=>suggestion(c.chatId,c.chatId,'张老师'));
  const readGrants=contacts.map(({chatId},i)=>({grantId:'read'+i,revision:1,chatIds:[chatId],decision:'allowed',
    expiresAtMs:i===0?now+2000:null}));
  const policies=contacts.map(({chatId},i)=>({policyId:'policy'+i,version:1,chatId,enabled:true,readGrantId:'read'+i,
    expiresAtMs:i===1?now+4000:null}));
  client.snapshot={...state,chats:contacts,readGrants,agent:{...state.agent,policies}};
  const reads=[];
  port.reply=({method})=>{
    assert.equal(method,'communication.suggestions');
    return new Promise(resolve=>reads.push(resolve));
  };
  const ui=setup('CommunicationSuggestions');
  const reply=()=>reads.shift()({data:{suggestions:[...rows]}});
  for (const delay of [2000,4000,6000]) {
    reply(); await settle();
    const row=rows.shift();
    ui.choose(row);
    assert.equal(ui.current.value.proof.length,3);
    client.now=now+delay-1; await settle();
    assert.equal(reads.length,0,'no polling between permission deadlines');
    client.now=now+delay; await settle();
    assert.equal(ui.current.value,undefined);
    assert.equal(reads.length,1);
    await ui.resolve({action:'dismiss',id:row.id});
  }
  reply(); await settle();
  assert.deepEqual(ui.rows.value,[]);
  assert.equal(calls.length,4);
});

test('paused and sleeping runtimes drop proof, ignore delayed results and only read again on resume',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const row=suggestion('oc_a','old','张老师');
  const reads=[];
  port.reply=()=>new Promise(resolve=>reads.push(resolve));
  const ui=setup('CommunicationSuggestions');
  const reply=()=>reads.shift()({data:{suggestions:[row]}});
  reply(); await settle();
  ui.choose(row);
  client.snapshot={...state,revision:6,runtime:{...state.runtime,paused:true}};
  await settle();
  assert.equal(ui.open.value,false);
  assert.equal(ui.alias.value,'');
  assert.deepEqual(ui.rows.value,[]);
  assert.equal(calls.length,1);
  client.snapshot={...state,revision:7}; await settle();
  client.snapshot={...state,revision:8,runtime:{...state.runtime,sleeping:true}}; await settle();
  reply(); await settle();
  assert.deepEqual(ui.rows.value,[]);
  assert.equal(calls.length,2);
  client.snapshot={...state,revision:9}; await settle();
  reply(); await settle();
  assert.deepEqual(ui.rows.value,[row]);
});

test('same-chat peer changes retire both an open proof and the prior recipient’s undo receipt',async t=>{
  const {client,port,calls,setup,state}=await fixture(t);
  const chat=state.chats[0], first=suggestion(chat.chatId,'first','三哥'), second=suggestion(chat.chatId,'second','张老师');
  const snapshot=(revision,communicationBinding)=>({...state,revision,chats:[{...chat,communicationBinding}]});
  client.snapshot=snapshot(5,'a');
  let rows=[first];
  port.reply=({method,params})=>{
    if (method==='communication.suggestions') return {data:{suggestions:rows}};
    assert.deepEqual(params,{action:'confirm',id:second.id,alias:second.alias});
    rows=[];
    return {data:{...snapshot(7,'b'),communicationChange:{changeId:'accepted'}}};
  };
  const ui=setup('CommunicationSuggestions');
  await settle(); ui.choose(first);
  rows=[second];
  client.snapshot=snapshot(6,'b'); await settle();
  assert.equal(ui.open.value,false);
  assert.equal(ui.alias.value,'');
  assert.deepEqual(ui.rows.value,[second]);
  ui.choose(second);
  await ui.resolve({action:'confirm',id:second.id,alias:second.alias});
  assert.equal(ui.last.value.changeId,'accepted');
  client.snapshot=snapshot(8,'c'); await settle();
  assert.equal(ui.open.value,false);
  assert.equal(ui.last.value,undefined);
  await ui.resolve({action:'undo',changeId:'accepted'});
  assert.equal(calls.filter(c=>c.method==='communication.resolve').length,1);
});
