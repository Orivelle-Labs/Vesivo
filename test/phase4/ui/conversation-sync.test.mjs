import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from 'vue/server-renderer';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { componentScript } from './component-script-fixture.mjs';
import * as conversations from '../../../client/conversations.ts';
import * as agent from '../../../client/agent.ts';
import * as modelState from '../../../client/model-state.ts';
import { replyGrantIssue } from '../../../client/external-state.ts';
import * as messageText from '../../../client/message-text.ts';
import * as revision from '../../../client/revision.ts';
import { completedDeletion } from '../../../client/tasks.ts';
import { useGrowingTextarea } from '../../../client/composables/useGrowingTextarea.ts';
import { observeCompletions } from '../../../client/completion-feedback.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
const { useLocalPage } = await import('../../../client/composables/useLocalPage.ts');
const { useConversationHistory } = await import('../../../client/conversation-history.ts');
const { useTopicDirectory } = await import('../../../client/composables/useTopicDirectory.ts');
const { useGroupSearch } = await import('../../../client/composables/useGroupSearch.ts');
hook.deregister();

function reviewFixture(t) {
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore();
  t.after(()=>{client.dispose();clearMocks();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  client.nativeAvailable=true;
  client.snapshot={schemaVersion:2,phase:3,revision:1,connection:{accountAlias:'owner',sessionId:'first',identityState:'verified'},
    runtime:{},preferences:{},data:{bodyCount:4,proposalCount:1,proposalVersion:'v1'},chats:[],agent:{tasks:[],policies:[],approvals:[],memories:[]}};
  return client;
}

const readScopes=['im:chat:read','im:message','im:message.p2p_msg:get_as_user','im:message.group_msg:get_as_user'];
const readableGroup={chatType:'group',chatMode:'group',selected:true,selectable:true,decision:'allowed',readMode:'inherit',actions:{read_context:true}};

test('topic paging discards stale and misrouted rows and never acknowledges the whole chat',async t=>{
  // Unmount before the shared fixture restores window.
  let app;
  t.after(()=>app?.unmount());
  const client=reviewFixture(t), profile='vesivo-owned-v1';
  client.snapshot={...client.snapshot,runtime:{externalProfile:{profile,state:'ready'}},
    connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,readReady:true,scopeGranted:readScopes}};
  const chatId='oc_topics', thread=Vue.ref('omt_a'), pages=[], writes=[];
  client.snapshot={...client.snapshot,readGrants:[{grantId:'g',scope:'global',decision:'allowed',chatIds:[chatId],expiresAtMs:null}]};
  const chat=Vue.ref({...readableGroup,chatId,activity:{kind:'message',id:'batch',unreadCount:3}});
  const page=(threadId,id)=>({messages:[{messageId:id,threadId,chatId}],total:2});
  client.call=async (method,params)=>{
    if(method==='data.messages')return new Promise(finish=>pages.push({params,finish}));
    writes.push([method,params]);
  };
  globalThis.window.addEventListener=globalThis.window.removeEventListener=()=>{};
  const doc=globalThis.document, resize=globalThis.ResizeObserver;
  globalThis.document={hidden:false,hasFocus:()=>true,querySelector:()=>null};
  globalThis.ResizeObserver=class {observe(){} disconnect(){}};
  let history;
  const renderer=Vue.createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  app=renderer.createApp({setup(){
    history=useConversationHistory(chat,Vue.ref(''),Vue.ref(true),thread);
    history.scroller.value={querySelector:()=>null,scrollHeight:10,scrollTop:0,clientHeight:10,addEventListener(){},removeEventListener(){}};
    return ()=>null;
  }});
  app.mount({});
  t.after(()=>{
    if(doc===undefined)delete globalThis.document;else globalThis.document=doc;
    if(resize===undefined)delete globalThis.ResizeObserver;else globalThis.ResizeObserver=resize;
  });
  const settle=()=>new Promise(done=>setImmediate(done));
  thread.value='omt_b';await Vue.nextTick();
  assert.deepEqual(pages.map(p=>p.params),['omt_a','omt_b'].map(threadId=>({chatId,threadId,offset:0,limit:30})));
  pages[1].finish(page('omt_b','om_new'));await settle();
  pages[0].finish(page('omt_a','om_stale'));await settle();
  assert.equal(history.more.value,true);
  const more=history.load(true);
  assert.deepEqual(pages[2].params,{chatId,threadId:'omt_b',offset:1,limit:30});
  pages[2].finish(page('omt_a','om_wrong'));await more;
  assert.equal(history.failed.value,true);
  assert.deepEqual(history.history.value.map(m=>m.messageId),['om_new']);
  const retry=history.load(true);
  pages[3].finish(page('omt_b','om_old'));await retry;
  assert.deepEqual(history.history.value.map(m=>m.messageId),['om_old','om_new']);
  assert.deepEqual(writes,[]);
  // A partial scope refresh leaves the same account, session and private-chat access.
  client.snapshot={...client.snapshot,connection:{...client.snapshot.connection,scopeGranted:readScopes.slice(0,-1)}};
  await Vue.nextTick();
  assert.equal(client.feishuReady,true);
  assert.deepEqual(history.history.value,[]);
  assert.equal(pages.length,4);
  client.snapshot={...client.snapshot,connection:{...client.snapshot.connection,scopeGranted:readScopes}};
  await Vue.nextTick();
  pages[4].finish(page('omt_b','om_restored'));await settle();
  assert.deepEqual(history.history.value.map(m=>m.messageId),['om_restored']);
  chat.value.expiresAtMs=client.now+1000;
  client.now=chat.value.expiresAtMs;await Vue.nextTick();
  assert.deepEqual(history.history.value,[]);
  chat.value.expiresAtMs=null;
  thread.value='';await Vue.nextTick();
  assert.deepEqual(history.history.value,[]);
  assert.deepEqual(pages[5].params,{chatId,offset:0,limit:30});
  pages[5].finish(page('omt_a','om_all'));await settle();
  assert.deepEqual(writes,[['chats.markRead',{chatId,activityId:'batch'}]]);
});

test('an empty group needs a separate click, current scope, available quota and no active read',async t=>{
  let app, history;
  t.after(()=>app?.unmount());
  const client=reviewFixture(t), profile='vesivo-owned-v1', chatId='oc_empty';
  const grant={scope:'global',grantId:'g',decision:'allowed',expiresAtMs:null,chatIds:[chatId],
    maxWindowsPerChat:2,minIntervalMs:30000,usage:[{chatId,windowsUsed:0,lastStartedAtMs:null}]};
  const state={...client.snapshot,runtime:{externalProfile:{profile,state:'ready'}},readGrants:[grant],
    connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,readReady:true,scopeGranted:readScopes}};
  client.snapshot=state;
  globalThis.window.addEventListener=globalThis.window.removeEventListener=()=>{};
  const calls=[],chat=Vue.ref({...readableGroup,chatId,muted:true});
  client.call=async(method,params)=>{
    calls.push({method,...params});
    if (method==='data.messages') return {messages:[],total:0};
  };
  const renderer=Vue.createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  app=renderer.createApp({setup(){
    history=useConversationHistory(chat,Vue.ref(''),Vue.ref(false),Vue.ref(''));
    return ()=>null;
  }});
  app.mount({});
  await Vue.nextTick();
  assert.equal(history.emptyGroupWindow.value.grant.grantId,'g');
  for (const patch of [
    {runtime:{...state.runtime,activeReads:1}},{runtime:{...state.runtime,paused:true}},
    {connection:{...state.connection,scopeGranted:readScopes.slice(0,-1)}},
    {readGrants:[{...grant,collectionPaused:true}]},{readGrants:[{...grant,expiresAtMs:client.now}]},
    {readGrants:[{...grant,usage:[{chatId,windowsUsed:2}]}]},
    {readGrants:[{...grant,usage:[{chatId,windowsUsed:1,lastStartedAtMs:client.now}]}]},
  ]) {
    client.snapshot={...state,...patch};
    await history.readGroup();
  }
  client.snapshot=state;
  chat.value.paused=true;
  await history.readGroup();
  assert.deepEqual(calls,[{method:'data.messages',chatId,offset:0,limit:30}]);
  chat.value.paused=false;
  await history.readGroup();
  assert.deepEqual(calls.slice(1),[{method:'reading.run',chatId,grantId:'g'}]);
});

test('the topic directory searches beyond the current page and isolates filters, stale pages and logins',async t=>{
  const client=reviewFixture(t), profile='vesivo-owned-v1';
  const group=readableGroup;
  client.snapshot={...client.snapshot,runtime:{externalProfile:{profile,state:'ready'}},
    connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,readReady:true,scopeGranted:readScopes},
    readGrants:[{grantId:'g',scope:'global',decision:'allowed',chatIds:['oc_a','oc_b','oc_c'],expiresAtMs:null}],
    chats:[{...group,chatId:'oc_a',chatMode:'topic'},{...group,chatId:'oc_b',groupMessageType:'thread'},
      {...group,chatId:'oc_c',hasTopics:true},{...group,chatId:'oc_plain'},{...group,chatId:'oc_excluded',hasTopics:true,selected:false}]};
  const calls=[];
  client.call=async(method,params,{isCurrent})=>new Promise(finish=>calls.push({method,params,isCurrent,finish}));
  const selected=Vue.ref('omt_8'), id=Vue.ref('oc_a');
  const chat=Vue.computed(()=>client.snapshot.chats.find(c=>c.chatId===id.value));
  const scope=Vue.effectScope(),dir=scope.run(()=>useTopicDirectory(chat,selected));
  t.after(()=>scope.stop());
  const settle=()=>new Promise(resolve=>setImmediate(resolve));
  const page=(offset,...ids)=>({topics:ids.map(threadId=>({threadId})),total:8,offset,counts:{all:8,at:1,pending:2,mine:1}});
  assert.equal(dir.opened,false);
  assert.equal(dir.available,true);
  dir.open();
  assert.deepEqual(calls[0].params,{chatId:'oc_a',filter:'all',threadId:'omt_8',limit:6});
  calls[0].finish(page(6,'omt_7','omt_8'));await settle();
  assert.equal(dir.current.threadId,'omt_8');
  assert.equal(dir.total,8);
  dir.move(-1);
  assert.equal(calls[1].params.offset,0);
  calls[1].finish(page(0,'omt_1'));await settle();
  assert.equal(dir.current.threadId,'omt_8','paging must not choose the first row');
  dir.find(' 登录 ');
  await new Promise(resolve=>setTimeout(resolve,210));
  assert.deepEqual(calls[2].params,{chatId:'oc_a',filter:'all',query:'登录',limit:6,offset:0});
  calls[2].finish({...page(0,'omt_2'),counts:{all:1,at:1,pending:0,mine:0}});await settle();
  assert.equal(dir.total,8,'the button counts all topics, independent of a search');
  assert.equal(dir.current.threadId,'omt_8');
  assert.equal(dir.selected,'omt_8');
  dir.close();assert.equal(dir.opened,false);
  dir.open();assert.equal(dir.query,' 登录 ');assert.equal(calls.length,3);
  selected.value='omt_2';await Vue.nextTick();
  assert.equal(dir.current.threadId,'omt_2');
  dir.find(dir.query,'at');
  assert.deepEqual(calls[3].params,{chatId:'oc_a',filter:'at',threadId:'omt_2',limit:6,query:'登录'});
  id.value='oc_b';selected.value='';await Vue.nextTick();
  assert.equal(calls[3].isCurrent(),false);
  assert.equal(dir.opened,false);assert.equal(dir.query,'');assert.equal(dir.filter,'all');
  assert.equal(dir.current,undefined);assert.equal(dir.total,undefined);
  calls[4].finish(page(0,'omt_new'));await settle();
  calls[3].finish(page(0,'omt_late'));await settle();
  assert.equal(dir.page.topics[0].threadId,'omt_new');
  assert.equal(dir.selected,'','the whole group stays selected');
  dir.open();
  dir.find('超'.repeat(81));
  assert.match(dir.queryError,/80/);assert.equal(calls.length,5);
  dir.find('','mine');
  client.snapshot={...client.snapshot,connection:{...client.snapshot.connection,sessionId:'reconnected'}};
  calls[5].finish(page(0,'omt_wrong'));await settle();
  assert.equal(dir.page,undefined);assert.equal(dir.current,undefined);assert.equal(dir.opened,false);
  assert.equal(calls[5].isCurrent(),false);
  assert.deepEqual(calls[6].params,{chatId:'oc_b',filter:'all',offset:0,limit:6});
  calls[6].finish(page(0,'omt_fresh'));await settle();
  dir.open();
  const allowed=client.snapshot;
  client.snapshot={...allowed,readGrants:[{...allowed.readGrants[0],decision:'revoked'}]};await Vue.nextTick();
  assert.equal(dir.page,undefined);assert.equal(dir.opened,false);assert.equal(dir.available,false);
  dir.open();assert.equal(dir.opened,false);
  client.snapshot=allowed;id.value='oc_excluded';await Vue.nextTick();
  assert.equal(dir.available,false);assert.equal(calls.length,7);
  assert.ok(calls.every(c=>c.method==='data.topics'));
});

function topicRefreshFixture(t) {
  const client=reviewFixture(t),profile='vesivo-owned-v1',chatId='oc_topics',calls=[];
  client.snapshot={...client.snapshot,runtime:{externalProfile:{profile,state:'ready'}},
    connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,readReady:true,scopeGranted:readScopes},
    readGrants:[{grantId:'g',scope:'global',decision:'allowed',chatIds:[chatId],expiresAtMs:null}],
    chats:[{...readableGroup,chatId,expiresAtMs:client.now+1000}],data:{messageCount:8,bodyCount:8}};
  client.call=async(method,params,{isCurrent})=>new Promise(finish=>calls.push({params,isCurrent,finish}));
  const scope=Vue.effectScope(),chat=Vue.computed(()=>client.snapshot.chats[0]);
  const dir=scope.run(()=>useTopicDirectory(chat,Vue.ref('omt_0')));
  t.after(()=>scope.stop());
  const finish=async(call,total=7)=>{
    const offset=call.params.offset??0;
    const topics=Array.from({length:Math.min(6,total-offset)},(_,i)=>({threadId:'omt_'+(i+offset)}));
    call.finish({topics,offset,total,counts:{all:8,at:1,pending:total,mine:0}});
    await new Promise(done=>setImmediate(done));
  };
  const refresh=async()=>{client.snapshot={...client.snapshot,data:{...client.snapshot.data,messageCount:9}};await Vue.nextTick();};
  dir.open();
  return {client,dir,calls,finish,refresh};
}

test('a filtered directory reopened during a badge refresh reissues its filter and discards the stale result',async t=>{
  const {dir,calls,finish,refresh}=topicRefreshFixture(t);
  await finish(calls[0],8);
  dir.find('','at');await finish(calls[1],1);
  dir.close();await refresh();
  assert.equal(calls[2].params.filter,'all');
  dir.open();
  assert.equal(calls[2].isCurrent(),false);
  assert.equal(calls[3].params.filter,'at');
  await finish(calls[3],1);await finish(calls[2],8);
  assert.equal(dir.page.total,1);
  assert.equal(dir.current.threadId,'omt_0');
});

test('when the last pending topic leaves a page the directory returns to a valid page',async t=>{
  const {dir,calls,finish,refresh}=topicRefreshFixture(t);
  await finish(calls[0],8);
  dir.find('','pending');await finish(calls[1]);
  dir.move(1);await finish(calls[2]);
  assert.equal(dir.page.offset,6);
  await refresh();await finish(calls[3],6);
  assert.equal(calls.length,5);
  assert.equal(calls[4].params.filter,'pending');
  assert.equal(calls[4].params.offset,0);
  await finish(calls[4],6);
  assert.equal(dir.page.topics.length,6);
  assert.equal(dir.selected,'omt_0');
});

for (const reason of ['platform scope','chat action','chat expiry']) {
  test('topic cache and in-flight reads stop on loss of '+reason+' in the same session',async t=>{
    const {client,dir,calls,finish,refresh}=topicRefreshFixture(t);
    await finish(calls[0],8);
    assert.equal(dir.current.threadId,'omt_0');
    await refresh();
    const state=client.snapshot;
    if (reason==='platform scope') client.snapshot={...state,connection:{...state.connection,scopeGranted:readScopes.slice(0,-1)}};
    if (reason==='chat action') client.snapshot={...state,chats:[{...state.chats[0],actions:{read_context:false}}]};
    if (reason==='chat expiry') client.now=state.chats[0].expiresAtMs;
    await Vue.nextTick();
    assert.equal(client.feishuReady,true);
    assert.equal(calls[1].isCurrent(),false);
    await finish(calls[1],8);
    assert.equal(dir.available,false);assert.equal(dir.opened,false);
    assert.equal(dir.page,undefined);assert.equal(dir.current,undefined);assert.equal(dir.total,undefined);
    assert.equal(calls.length,2);
  });
}

test('search matches use their own offset and wrap both ways without moving the approval anchor',async t=>{
  let app;
  t.after(()=>app?.unmount());
  const client=reviewFixture(t),profile='vesivo-owned-v1';
  client.snapshot={...client.snapshot,runtime:{externalProfile:{profile,state:'ready'}},
    connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,readReady:true,scopeGranted:readScopes}};
  globalThis.window.addEventListener=globalThis.window.removeEventListener=()=>{};
  const chatId='oc_topics',threadId='omt_thread',calls=[],query=Vue.ref('登录'),target=Vue.ref('om_source');
  client.snapshot={...client.snapshot,readGrants:[{grantId:'g',scope:'global',decision:'allowed',chatIds:[chatId],expiresAtMs:null}]};
  const page=(offset,...ids)=>({messages:ids.map(messageId=>({chatId,threadId,messageId})),total:90,offset});
  client.call=async(method,params)=>new Promise(finish=>calls.push({method,params,finish}));
  const renderer=Vue.createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  let history;
  app=renderer.createApp({setup(){
    history=useConversationHistory(Vue.ref({...readableGroup,chatId}),target,Vue.ref(true),Vue.ref(threadId),query);
    return ()=>null;
  }});
  app.mount({});
  const settle=()=>new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(calls[0].params,{chatId,threadId,limit:30,query:'登录'});
  calls[0].finish({...page(2,'om_b','om_a'),hitCount:2,hitIndex:1,hitMessageId:'om_b'});await settle();
  assert.equal(history.hit.value.messageId,'om_b');
  history.loadNewer();
  assert.deepEqual(calls[1].params,{chatId,threadId,offset:0,limit:2});
  calls[1].finish(page(0,'om_d','om_c'));await settle();
  assert.deepEqual(history.history.value.map(m=>m.messageId),['om_a','om_b','om_c','om_d']);
  history.moveHit(1);assert.equal(calls[2].params.hitIndex,0);
  calls[2].finish({...page(40,'om_old'),hitCount:2,hitIndex:0,hitMessageId:'om_old'});await settle();
  assert.equal(history.hit.value.index,0);
  const older=history.load(true);
  assert.deepEqual(calls[3].params,{chatId,threadId,offset:41,limit:30});
  calls[3].finish(page(41,'om_older'));await older;
  assert.equal(history.hit.value.messageId,'om_old');
  history.moveHit(-1);assert.equal(calls[4].params.hitIndex,1);
  query.value='';await Vue.nextTick();
  assert.deepEqual(calls[5].params,{chatId,threadId,anchorMessageId:'om_source',limit:30});
  calls[5].finish(page(0,'om_source'));await settle();
  calls[4].finish({...page(2,'om_b'),hitCount:2,hitIndex:1,hitMessageId:'om_b'});await settle();
  assert.equal(history.hit.value.count,0);
  assert.deepEqual(history.history.value.map(m=>m.messageId),['om_source']);
  assert.equal(target.value,'om_source');
  calls[5].finish(page(0,'om_source'));await settle();
  assert.equal(history.history.value[0].messageId,'om_source');
  const more=history.load(true);
  client.snapshot={...client.snapshot,readGrants:[]};await Vue.nextTick();
  assert.deepEqual(history.history.value,[],'a revoked grant must clear the displayed thread');
  calls[6].finish(page(1,'om_after_revoke'));await more;
  assert.deepEqual(history.history.value,[]);
  assert.equal(calls.length,7,'losing the grant must not fall back to whole-group history');
  assert.ok(calls.every(c=>c.method==='data.messages'));
});

test('collector revisions keep a reviewed proposal actionable, but a changed source invalidates it',async t=>{
  const client=reviewFixture(t);
  let page, finish;
  const reads=[];
  mockIPC((_command,{request})=>{
    const {revision,data}=client.snapshot;
    reads.push(request);
    return new Promise(done=>{finish=()=>done({requestId:request.requestId,ok:true,revision,
      data:{version:data.proposalVersion,total:1,memories:[{memoryId:'p',source:{messageIds:[data.proposalVersion]}}]}})});
  });
  const renderer=Vue.createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  const app=renderer.createApp({setup(){
    page=useLocalPage('memory.list','memories','proposalCount',100,'proposals');
    return ()=>null;
  }});
  app.mount({});t.after(()=>app.unmount());
  const update=async data=>{
    client.snapshot={...client.snapshot,revision:client.snapshot.revision+1,data:{...client.snapshot.data,...data}};
    await Vue.nextTick();
  };
  assert.equal(page.loading.value,true);
  const first=finish;
  await update({});
  first();
  assert.equal(reads.length,1);
  assert.equal((await page.latestItems())[0].memoryId,'p');
  await update({bodyCount:5});
  assert.equal(page.loaded.value,true);
  assert.equal(page.loading.value,false);
  assert.equal(reads.length,1);
  await update({proposalVersion:'v2'});
  assert.equal(page.loading.value,true);
  assert.equal(reads.length,2);
  finish();
  assert.deepEqual((await page.latestItems())[0].source.messageIds,['v2']);
  await update({bodyCount:0});
  assert.deepEqual(page.items.value,[]);
  assert.equal(page.loaded.value,false);
  finish();
  await page.latestItems();
  client.snapshot={...client.snapshot,connection:{...client.snapshot.connection,sessionId:'second'}};
  await Vue.nextTick();
  assert.deepEqual(page.items.value,[]);
});

test('a memory list cannot combine a snapshot with a tail from another version',async t=>{
  const client=reviewFixture(t);
  client.snapshot={...client.snapshot,data:{...client.snapshot.data,memoryCount:2,memoryVersion:'m1'},
    agent:{...client.snapshot.agent,memories:[{memoryId:'first'}]}};
  const reads=[];
  mockIPC((_command,{request})=>{
    reads.push(request.params.offset);
    return {requestId:request.requestId,ok:true,revision:2,data:{version:'m2',total:2,memories:[{memoryId:'second'}]}};
  });
  let page;
  const renderer=Vue.createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  const app=renderer.createApp({setup(){
    page=useLocalPage('memory.list','memories','memoryCount',1);
    return ()=>null;
  }});
  app.mount({});t.after(()=>app.unmount());
  assert.equal(await page.latestItems(),undefined);
  assert.deepEqual(page.items.value,[]);
  client.snapshot={...client.snapshot,revision:2,data:{...client.snapshot.data,memoryVersion:'m2'}};
  assert.deepEqual((await page.latestItems()).map(m=>m.memoryId),['first','second']);
  client.snapshot={...client.snapshot,revision:3,data:{...client.snapshot.data,proposalVersion:'v2'}};
  await Vue.nextTick();
  assert.deepEqual(reads,[1,1]);
});

test('a rejected write refreshes an advanced receipt revision without losing its error',async t=>{
  const client=reviewFixture(t), requests=[];
  mockIPC((_command,{request})=>{
    requests.push(request);
    const base={requestId:request.requestId,revision:2};
    if(request.method==='snapshot')return {...base,ok:true,data:{...client.snapshot,revision:2}};
    if(requests.length===1)return {...base,ok:false,error:{kind:'validation'}};
    return {...base,ok:true,data:{...client.snapshot,revision:3}};
  });
  await client.call('preferences.save',{appearance:'invalid',defaultMarker:false});
  assert.equal(client.error,'请检查输入和配置。');
  assert.equal(client.snapshot.revision,2);
  await client.call('preferences.save',{appearance:'dark',defaultMarker:false});
  assert.deepEqual(requests.map(r=>[r.method,r.expectedRevision]),[['preferences.save',1],['snapshot',undefined],['preferences.save',2]]);
  assert.equal(client.error,null);
});

test('only a verified, unchanged memory confirmation can recover one pre-claim conflict',async t=>{
  const client=reviewFixture(t);
  const initial={...client.snapshot,readGrants:[],data:{...client.snapshot.data,memoryVersion:'m1'},
    chats:[{chatId:'c',permissionRevision:2,selected:true,selectable:true,decision:'allowed'}]};
  const params={action:'confirm',memoryId:'p',scope:'chat',allowedChatIds:['c'],category:'preference',text:'先说结果'};
  for(const variant of ['same','session','proposal','saved','permission','grant','bodies','edited','processed','duplicate','unknown','staleRefresh','twice']){
    const attempts=[];
    client.snapshot=initial;
    const next=structuredClone(initial);
    next.revision=variant==='staleRefresh'?1:2;
    if(variant==='session')next.connection.sessionId='second';
    if(variant==='proposal')next.data.proposalVersion='v2';
    if(variant==='saved')next.data.memoryVersion='m2';
    if(variant==='permission')next.chats[0].permissionRevision++;
    if(variant==='grant')next.readGrants.push({grantId:'other'});
    if(variant==='bodies')next.data.bodyCount=0;
    mockIPC((_command,{request})=>{
      const base={requestId:request.requestId,revision:2};
      if(request.method==='snapshot')return {...base,ok:true,data:next};
      attempts.push(request);
      if(attempts.length===2 && variant==='same')return {...base,ok:true,revision:3,data:{...next,revision:3}};
      const message=variant==='processed'?'这条建议已处理。':variant==='duplicate'?'已有相同记忆。':'状态已变化，请刷新后再确认。';
      return {...base,ok:false,error:{kind:variant==='unknown'?'unknown':'conflict',message}};
    });
    const result=await client.call('memory.manage',params,{canRetryConfirm:()=>variant!=='edited'});
    assert.deepEqual(attempts.map(r=>r.expectedRevision),['same','twice'].includes(variant)?[1,2]:[1],variant);
    assert.ok(attempts.every(r=>JSON.stringify(r.params)===JSON.stringify(params)));
    assert.equal(!!result,variant==='same');
    assert.equal(client.busy,false);
    if(variant==='same')assert.equal(client.error,null);
    else if(variant==='duplicate')assert.equal(client.error,'已有相同记忆。');
    else if(variant==='processed')assert.equal(client.error,'这条建议已处理。');
    else assert.ok(client.error,variant);
  }
});

test('an active inbox supplies recent pages without duplicate discovery, preserves older cursors and clears transient warnings',async t=>{
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore(), calls=[];
  t.after(()=>{client.dispose();clearMocks();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  client.nativeAvailable=true;
  let failDiscovery=false;
  mockIPC((command,{request})=>{
    assert.equal(command,'vesivo_call');
    const {params,requestId}=request;
    calls.push(params);
    if(failDiscovery&&params.chatType==='all')return {requestId,ok:false,error:{kind:'network'}};
    return {requestId,ok:true,data:{page:{items:[],hasMore:!params.pageToken,nextPageToken:params.chatType+'-older'}}};
  });
  const profile='vesivo-owned-v1';
  const snapshot=(at,cursor)=>({
    connection:{accountAlias:'fixture',sessionId:'session-one',identityState:'verified',profile,independentStorageAccepted:true,readReady:true,scopeGranted:['im:chat:read']},
    readGrants:[{automatic:true,decision:'allowed',scope:'global',expiresAtMs:null}],
    runtime:{paused:false,sleeping:false,externalProfile:{profile,state:'ready'},inbox:{lastDiscoveryMs:at,recentIds:['oc_muted','oc_group'],nextPageToken:cursor}},
    chats:[{chatId:'oc_muted',selected:true,selectable:true,chatType:'group',muted:true,activity:{kind:'message',atMs:5}},{chatId:'oc_group',selected:true,selectable:true,chatType:'group'}],agent:{tasks:[],approvals:[]}
  });
  client.initialized=true;client.snapshot=snapshot(1,'first');await Vue.nextTick();
  assert.deepEqual(calls,[]);
  assert.deepEqual(client.recentChats.map(c=>c.chatId),['oc_group']);assert.deepEqual(client.newChats,[]);assert.equal(client.hasOlderChats,true);
  await client.syncChats(true);
  assert.deepEqual(calls,[{chatType:'all',recent:true,pageToken:'first'}]);
  client.snapshot=snapshot(2,'second');await Vue.nextTick();
  assert.equal(client.hasOlderChats,false,'an automatic refresh cannot rewind user pagination');
  failDiscovery=true;await client.syncChats();
  assert.match(client.chatSyncError,/会话/);
  client.snapshot=snapshot(3,'third');await Vue.nextTick();
  assert.equal(client.chatSyncError,'');assert.equal(client.hasOlderChats,true);
  failDiscovery=false;await client.syncChats(true);
  assert.equal(calls.at(-1).pageToken,'third');
});

function directoryFixture(t, page) {
  const client=reviewFixture(t), profile='vesivo-owned-v1';
  const term=Vue.ref('项目 交付'), calls=[];
  client.initialized=true;
  client.snapshot={...client.snapshot,connection:{...client.snapshot.connection,profile,independentStorageAccepted:true,
    readReady:true,scopeGranted:readScopes},chats:[{...readableGroup,chatId:'oc_recent',name:'周会'}],
    runtime:{paused:false,sleeping:false,externalProfile:{profile,state:'ready'},
      inbox:{lastDiscoveryMs:1,recentIds:['oc_recent'],nextPageToken:'mixed-cursor'}},
    readGrants:[{automatic:true,decision:'allowed',scope:'global',expiresAtMs:null}]};
  const scope=Vue.effectScope();
  const lookup=scope.run(()=>useGroupSearch(term));
  t.after(()=>scope.stop());
  mockIPC(async (_,{request})=>{
    const {method,params,requestId}=request;
    calls.push({method,params});
    const batch=await page(params,calls.length);
    if (!batch) return {requestId,ok:false,error:{kind:'network'}};
    const snapshot=structuredClone(client.snapshot);
    snapshot.revision++;
    snapshot.chats.push(...batch.items);
    return {requestId,ok:true,revision:snapshot.revision,data:{snapshot,page:batch}};
  });
  return {client,term,lookup,calls,scope};
}

test('only user-initiated group directory passes advance their own cursor and stop on a new local hit',async t=>{
  const {client,term,lookup,calls}=directoryFixture(t,(_,n)=>({
    items:[{...readableGroup,chatId:'oc_'+n,name:n===7?'项目 - 交付群':'往期周会 '+n,muted:true}],
    hasMore:n<8,nextPageToken:'groups-'+n,
  }));
  term.value='交付 项目';
  await Vue.nextTick();
  assert.deepEqual(calls,[]);
  await lookup.find();
  assert.equal(lookup.pages,5);
  assert.equal(lookup.label,'继续查找群聊');
  await lookup.find();
  assert.equal(lookup.pages,7);
  assert.deepEqual(calls,Array.from({length:7},(_,i)=>({method:'chats.discover',
    params:{chatType:'group',recent:true,...(i?{pageToken:'groups-'+i}:{})}})));
  assert.equal(client.selectedChats.at(-1).name,'项目 - 交付群');
  assert.deepEqual(client.recentChats.map(c=>c.chatId),['oc_recent']);
  assert.equal(client.hasOlderChats,true);
  assert.deepEqual(client.newChats,[]);
  await lookup.find();
  assert.equal(lookup.complete,true);
  await client.syncChats(true);
  assert.deepEqual(calls.at(-1).params,{chatType:'all',recent:true,pageToken:'mixed-cursor'});
});

for (const change of ['query','stop','session','account','access','unmount']) {
  test('group lookup discards late pages and stops after '+change,async t=>{
    const delayed=Promise.withResolvers();
    const {client,term,lookup,calls,scope}=directoryFixture(t,()=>delayed.promise);
    const run=lookup.find();
    await lookup.find();
    assert.equal(lookup.running,true);
    if (change==='query') term.value='新词';
    if (change==='stop') lookup.stop();
    if (change==='unmount') scope.stop();
    if (['account','session','access'].includes(change)) client.snapshot={...client.snapshot,connection:{
      ...client.snapshot.connection,...(change==='session'?{sessionId:'different'}:change==='account'?{accountAlias:'other'}:{scopeGranted:[]})}};
    delayed.resolve({items:[{...readableGroup,name:'旧结果',chatId:'oc_late'}],hasMore:true,nextPageToken:'more'});
    await run;
    assert.equal(calls.length,1,change);
    assert.equal(lookup.running,false);
    assert.equal(lookup.pages,0);
    assert.equal(lookup.failed,false);
    assert.equal(client.syncingChats,false);
    assert.deepEqual(client.selectedChats.map(c=>c.chatId),['oc_recent']);
  });
}

test('failed and cycling group directory cursors stop with a retry affordance',async t=>{
  const {lookup,calls,client}=directoryFixture(t,(_,n)=>n===1?undefined:
    {items:[],hasMore:n<5,nextPageToken:n===3?'two':'one'});
  await lookup.find();
  assert.equal(lookup.failed,true);
  assert.equal(lookup.label,'重试查找');
  await lookup.find();
  assert.equal(lookup.failed,true);
  assert.equal(calls.length,4);
  assert.equal(client.chatSyncError,'');
  await lookup.find();
  assert.equal(calls.at(-1).params.pageToken,undefined);
  assert.equal(lookup.complete,true);
  assert.equal(lookup.failed,false);
});

test('decisions beyond the task snapshot retain their version and count each approval only once',async t=>{
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore();
  t.after(()=>{client.dispose();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  const pending=i=>({taskId:'id'+i,chatId:'oc_'+i,businessKey:'inbox:'+i,informationVersion:3,status:'waiting_owner',updatedAtMs:i});
  const tasks=Array.from({length:100},(_,i)=>pending(i+2));
  const extraDecisions=[{...pending(1),hasPendingCalls:true}, pending(0)];
  const approval={taskId:'id0',chatId:'oc_0',approvalId:'a',status:'pending',toolName:'messages_reply',expiresAtMs:Date.now()+60000};
  client.snapshot={connection:{accountAlias:'one'},runtime:{},agent:{tasks,extraDecisions,approvals:[approval]}};
  assert.equal(client.queue.count,102);
  assert.equal(client.queue.replies[0].task.taskId,'id0');
  assert.equal(client.queue.decisions.at(-1).key,'id1/3');
  assert.equal(client.queue.decisions.at(-1).summary,'暂无可用草稿，来信仍待处理。');
  assert.equal(client.queue.decisions.at(-1).heldDraft,undefined);
  client.snapshot={connection:{accountAlias:'two'},runtime:{},agent:{tasks:[],approvals:[]}};
  assert.equal(client.queue.count,0);
});

test('unread totals include every visible conversation independently of pending decisions and pagination',async t=>{
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore();
  t.after(()=>{client.dispose();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  const chat=(chatId,unreadCount,props={})=>({chatId,selected:true,selectable:true,activity:{kind:'message',unreadCount},...props});
  const makeSnapshot=(accountAlias,chats)=>({connection:{accountAlias},runtime:{},chats,agent:{tasks:[],approvals:[]}});
  client.snapshot=makeSnapshot('first',[
    ...Array.from({length:42},(_,i)=>chat('chat-'+i,1)),chat('last',4),
    chat('excluded',8,{selected:false}),chat('unsupported',9,{selectable:false}),chat('silent',12,{muted:true}),
  ]);
  assert.equal(client.unread,46);
  assert.equal(client.queue.count,0);
  client.snapshot=makeSnapshot('second',[chat('last',0)]);
  assert.equal(client.unread,0);
  assert.deepEqual(client.newChats,[]);
  client.snapshot=makeSnapshot('second',[chat('last',1)]);
  assert.deepEqual(client.newChats.map(c=>c.chatId),['last']);
});

function replyFixture(t){
  const client=reviewFixture(t);
  const initial=structuredClone(client.snapshot),chatId='oc_owner',profile='vesivo-owned-v1';
  Object.assign(initial.connection,{profile,independentStorageAccepted:true,readReady:true,scopeGranted:['im:chat:read']});
  initial.runtime={paused:false,sleeping:false,externalProfile:{profile,state:'ready'}};
  initial.model={fingerprint:'a'.repeat(64),ready:true,protocol:'openai-responses'};
  initial.chats=[{chatId,selected:true,selectable:true,decision:'allowed',takenOver:true,permissionRevision:4,
    activity:{kind:'message',id:'last',unreadCount:2}}];
  initial.agent.enabled=true;
  initial.agent.replySettings={delivery:'review',scope:'both'};
  initial.agent.policies=[{chatId,policyId:'policy',accountKey:'owner',version:2,readGrantId:'read',takenOver:true,enabled:true,actions:['reply']}];
  initial.readGrants=[{grantId:'read',chatIds:[chatId,'oc_other'],decision:'allowed',revision:3,usage:[]}];
  const draft={taskId:'held',version:3};
  initial.agent.tasks.push({chatId,taskId:draft.taskId,status:'waiting_owner',ownerReview:'owner_speaking',informationVersion:draft.version});
  return {client,initial,chatId,draft};
}

function blockedModelFixture(t) {
  const {client,initial,chatId}=replyFixture(t);
  const grant=initial.readGrants[0], p=initial.agent.policies[0], task=initial.agent.tasks[0];
  Object.assign(grant,{automatic:true,scope:'global',expiresAtMs:null});
  Object.assign(initial.chats[0],{takenOver:false,chatType:'p2p',readMode:'inherit'});
  Object.assign(p,{takenOver:false,expiresAtMs:null,draftOnly:true,inherited:true,modelConsent:true,
    modelFingerprint:'b'.repeat(64),templateId:'global',templateVersion:2});
  initial.agent.defaultPolicy={...p,policyId:'global'};
  Object.assign(task,{businessKey:'inbox:msg',source:{type:'message',messageIds:['om_1']},ownerReview:undefined,
    reason:'模型传输许可或模型配置已变化，请重新审阅策略。'});
  client.snapshot=structuredClone(initial);
  return {client,initial,chatId,grant,p,task};
}

test('a blocked inbox card resolves the current connection and consent scope, including old saved reasons', t=>{
  const {client,initial,chatId,grant,p,task}=blockedModelFixture(t);
  const review=()=>{client.snapshot=structuredClone(initial);return client.queue.decisions[0].review;};
  assert.equal(review().recovery?.target,'review-model');
  assert.match(review().prompt,/全局/);
  initial.model.ready=false;
  assert.equal(review().recovery?.target,'settings');
  initial.model.ready=true;
  grant.collectionPaused=true;
  assert.equal(review().recovery?.target,'overview');
  grant.collectionPaused=false;
  p.inherited=false; p.draftOnly=false;
  assert.equal(review().recovery?.target,'policy');
  assert.match(review().prompt,/此会话/);
  p.modelFingerprint=initial.model.fingerprint;
  p.modelConsent=false;
  assert.equal(review().recovery?.target,'policy');
  p.modelConsent=true;
  assert.equal(review().kind,'retry');
  assert.doesNotMatch(review().prompt,/配置已变化|重新审阅/);
  p.readBlocked=true;
  assert.equal(review().recovery?.target,'directory');
  p.revoked=true;
  assert.equal(review().recovery?.target,'directory');
  task.reason='模型服务暂时不可用。';
  assert.equal(review().recovery,undefined);
  task.incoming='模型传输许可或模型配置已变化，请重新审阅策略。';
  assert.equal(review().recovery,undefined);
  assert.equal(client.queue.decisions[0].chatId,chatId);
});

test('global model review dispatches only after a current explicit confirmation, without toggling the agent', async t=>{
  const {client,initial,chatId}=blockedModelFixture(t);
  const calls=[],routes=[];
  client.call=async (method,params)=>{calls.push({method,params});return true;};
  const stub={default:()=>null};
  const component=name=>componentScript(parse(readFileSync(new URL('../../../client/components/'+name+'.vue',import.meta.url),'utf8')).descriptor,{
    vue:Vue,'vue-router':{useRouter:()=>({push:path=>routes.push(path)})},
    '../stores/client':{useClientStore:()=>client},'../conversations':conversations,'../model-state':modelState,
    '../external-state':{replyGrantIssue},'../components/ChoiceMenu.vue':stub,'./Modal.vue':stub,'./Toggle.vue':stub,
  });
  const action=component('ModelReviewAction'), dialog=component('AgentDialog');
  const open=()=>action.setup({item:client.queue.decisions[0]},{expose(){}}).open();
  const form=()=>{
    const scope=Vue.effectScope();
    t.after(()=>scope.stop());
    return scope.run(()=>dialog.setup({},{expose(){}}));
  };
  open();
  assert.deepEqual(client.conversationPanel,{kind:'review-model',chatId});
  form().close();
  assert.equal(client.conversationPanel,null);
  open();
  const stale=form();
  const next=structuredClone(initial); next.agent.defaultPolicy.version++;
  client.snapshot=next;
  assert.equal(stale.stale.value,true);
  await stale.start();
  assert.deepEqual(calls,[]);
  stale.close();
  client.snapshot=structuredClone(initial);
  open();
  const live=form();
  assert.equal(live.stale.value,false);
  await live.start();
  assert.deepEqual(calls,[{method:'agent.drafts',params:{confirm:true,grantId:'read',modelFingerprint:initial.model.fingerprint}}]);
  assert.equal(client.conversationPanel,null);
  const old=action.setup({item:client.queue.decisions[0]},{expose(){}});
  initial.agent.policies[0].inherited=false;
  client.snapshot=structuredClone(initial);
  old.open();
  assert.equal(client.conversationPanel,null);
  open();
  assert.deepEqual(client.conversationPanel,{kind:'policy',chatId});
  client.conversationPanel=null;
  initial.model.ready=false;client.snapshot=structuredClone(initial);open();
  assert.deepEqual(routes,['/settings']);
  assert.equal(calls.length,1);
});

function timedReplyFixture(t) {
  const {client,initial,chatId,draft}=replyFixture(t);
  initial.connection.grantedCapabilities=['reply'];
  initial.connection.scopeGranted.push('im:message.send_as_user');
  initial.connection.sendAvailable=false;
  const policy=initial.agent.policies[0];
  policy.takenOver=initial.chats[0].takenOver=false;
  const args={chatId,parentMessageId:'om_approve',text:'待核对'};
  const expiresAtMs=client.now+600000;
  Object.assign(initial.agent.tasks[0],{businessKey:'inbox:turn',ownerReview:undefined,
    source:{type:'message',messageIds:['om_approve']},pendingCalls:[{id:'call',name:'messages_reply',arguments:args}]});
  const a={approvalId:'approval',policyId:policy.policyId,policyVersion:policy.version,taskId:draft.taskId,
    informationVersion:draft.version,chatId,status:'pending',callId:'call',toolName:'messages_reply',
    digest:'d',expiresAtMs,arguments:args};
  initial.agent.approvals=[a];
  client.snapshot=initial;
  return {client,initial,expiresAtMs,a};
}

test('text approval checks the latest grant before IPC even when another send is available',async t=>{
  const {client,initial,a}=timedReplyFixture(t);
  const calls=[];
  mockIPC((_,{request})=>{
    calls.push(request.params);
    return {requestId:request.requestId,ok:true,revision:client.snapshot.revision,data:{}};
  });
  const decide=(decision,approvalId=a.approvalId)=>client.call('approvals.decide',{approvalId,decision});
  const revoked=structuredClone(initial);
  revoked.connection.grantedCapabilities=[];
  revoked.connection.sendAvailable=true;
  revoked.agent.approvals.push({...a,approvalId:'react',toolName:'messages_react'},
    {...a,approvalId:'calendar',toolName:'calendar_create'});
  client.snapshot=revoked;
  await decide('approve');
  assert.deepEqual(calls,[]);
  assert.match(client.error,/发送权限/);
  for (const decision of ['reject','rewrite','recheck']) await decide(decision);
  await decide('approve','react');
  await decide('approve','calendar');
  client.snapshot=initial;
  await decide('approve');
  assert.deepEqual(calls.map(p=>[p.approvalId,p.decision]),[
    ['approval','reject'],['approval','rewrite'],['approval','recheck'],
    ['react','approve'],['calendar','approve'],['approval','approve'],
  ]);
});

function holdRequests() {
  const requests=[];
  mockIPC((_,{request})=>new Promise(resolve=>{
    requests.push({
      method:request.method,
      finish:data=>resolve({requestId:request.requestId,ok:true,revision:data.revision,data}),
    });
  }));
  return requests;
}

test('only confirmed writes with a new, matching verified step give completion feedback once',async t=>{
  const {client,initial,a}=timedReplyFixture(t);
  const requests=holdRequests();
  let count=0;
  t.after(observeCompletions(client,()=>count++));
  const decide=()=>client.call('approvals.decide',{approvalId:a.approvalId,decision:'approve'});
  const receipt={stepId:a.callId,name:'messages_reply',status:'completed',result:{status:'verified'}};
  const update=(steps,approval,revision=client.snapshot.revision+1)=>({
    ...initial,revision,agent:{...initial.agent,approvals:approval?[approval]:[],tasks:[{...initial.agent.tasks[0],steps}]}
  });
  const first=decide();
  requests[0].finish(update([], {...a,status:'approved'}));
  await first;
  const other={...receipt,stepId:'another-send'};
  client.snapshot=update([other,{...receipt,status:'unknown'}]);
  client.snapshot=update([{...receipt,result:{status:'accepted'}}]);
  client.snapshot=update([{...receipt,name:'messages_react'}]);
  assert.equal(count,0,'approval, activity in another turn and unverified writes stay quiet');
  client.snapshot=update([receipt]);
  client.snapshot=update([receipt]);
  assert.equal(count,1);
  const reaction={...a,toolName:'messages_react',callId:'reaction'};
  client.snapshot=update([receipt],reaction);
  const second=decide();
  const queued=update([receipt]);
  client.snapshot=update([{...receipt,stepId:reaction.callId,name:reaction.toolName}],null,queued.revision+1);
  assert.equal(count,1,'wait for the actual decision to succeed even when the state event arrived early');
  requests[1].finish(queued);
  await second;
  assert.equal(count,2);
  client.snapshot=update([],a);
  const third=decide();
  requests[2].finish(update([]));
  await third;
  client.snapshot={...update([receipt]),connection:{...initial.connection,sessionId:'other'}};
  client.snapshot=update([receipt]);
  assert.equal(count,2,'an old session cannot animate a new one');
  assert.equal(requests.length,3,'receipt observation never issues an extra request');
  client.snapshot=update([],a);
  mockIPC((_,{request})=>({requestId:request.requestId,ok:false,revision:client.snapshot.revision,error:{kind:'permission'}}));
  await decide();
  client.snapshot=update([receipt]);
  assert.equal(count,2,'a rejected decision cannot arm a later success animation');
});

test('only the requested completion, while the same observer is active, gives task feedback',async t=>{
  const {client,initial}=timedReplyFixture(t);
  let count=0;
  const stop=observeCompletions(client,()=>count++);
  const requests=holdRequests();
  const finish=async(method,action,taskId)=>{
    const call=client.call(method,{action,taskId:'target',...(method==='tasks.local'?{version:'a'.repeat(64)}:{})});
    requests.at(-1).finish({...initial,revision:client.snapshot.revision+1,taskChange:{taskId}});
    await call;
  };
  await finish('tasks.local','remove','target');
  await finish('tasks.local','complete','other');
  await finish('tasks.control','pause');
  assert.equal(count,0);
  await finish('tasks.local','complete','target');
  await finish('tasks.control','complete');
  assert.equal(count,2);
  const pending=finish('tasks.local','complete','target');
  stop();
  await pending;
  await finish('tasks.control','complete');
  assert.equal(count,2);
});

test('independent inbox decisions release their own buttons even when the newer reply arrives first',async t=>{
  const {client,initial,chatId,draft}=replyFixture(t);
  const other={...draft,taskId:'another'};
  initial.agent.tasks.push({...initial.agent.tasks[0],taskId:other.taskId});
  client.snapshot=initial;
  const requests=holdRequests();
  const dismiss=row=>client.call('tasks.inbox',{...row,action:'dismiss',note:''});
  const first=dismiss(draft);
  assert.equal(client.busyFor('chat',{chatId,...draft}),true);
  assert.equal(client.busyFor('chat',{chatId,...other}),false);
  assert.equal(client.busyFor('controls'),false);
  assert.equal(client.busyFor('model'),false);
  assert.equal(client.busyFor('task',{taskId:'report'}),false);
  const second=dismiss(other);
  await dismiss(draft);
  await client.call('data.deleteBodies',{});
  assert.deepEqual(requests.map(r=>r.method),['tasks.inbox','tasks.inbox']);
  requests[1].finish({...initial,revision:3});
  await second;
  assert.equal(client.busyFor('chat',{chatId,...other}),false);
  assert.equal(client.busyFor('chat',{chatId,...draft}),true);
  assert.equal(client.isPending('tasks.inbox'),true);
  requests[0].finish({...initial,revision:2});
  await first;
  assert.equal(client.snapshot.revision,3);
  assert.equal(client.busy,false);
});

test('a local task keeps a single reservation across refresh and pre-claim retry while another task finishes',async t=>{
  const {client,initial}=timedReplyFixture(t);
  const first=Promise.withResolvers(),retry=Promise.withResolvers(),retryStarted=Promise.withResolvers();
  const writes=[];
  mockIPC(async(_,{request})=>{
    const {requestId,method,expectedRevision,params}=request;
    const ok=revision=>({requestId,ok:true,revision,data:{...initial,revision}});
    if(method==='snapshot')return ok(2);
    writes.push([params.taskId,expectedRevision]);
    if(params.taskId==='first'){await first.promise;return ok(2);}
    if(expectedRevision===1)return {requestId,ok:false,revision:2,error:{kind:'conflict',code:'stale_revision'}};
    retryStarted.resolve();
    await retry.promise;
    return ok(3);
  });
  const complete=taskId=>client.call('tasks.local',{action:'complete',taskId,version:'a'.repeat(64)});
  const one=complete('first'),two=complete('second');
  await retryStarted.promise;
  assert.deepEqual(client.pending,['tasks.local','tasks.local']);
  first.resolve();
  await one;
  assert.equal(client.busyFor('task',{taskId:'first'}),false);
  assert.equal(client.busyFor('task',{taskId:'second'}),true);
  assert.equal(client.busyFor('taskList'),true);
  assert.equal(client.busyFor('controls'),false);
  retry.resolve();
  await two;
  assert.deepEqual(writes,[['first',1],['second',1],['second',2]]);
  assert.equal(client.busy,false);
});

test('an approval and a redraft share their chat lock across views without disabling other chats or controls',async t=>{
  const {client,initial,a}=timedReplyFixture(t);
  const requests=holdRequests();
  const review=client.queue.replies[0];
  const send=client.call('approvals.decide',{approvalId:a.approvalId,decision:'approve'});
  assert.equal(client.reviewBusy(review),true);
  assert.equal(client.busyFor('chat',{chatId:a.chatId}),true);
  assert.equal(client.busyFor('chat',{chatId:'oc_other'}),false);
  assert.equal(client.busyFor('task',{chatId:a.chatId,taskId:'unrelated'}),false);
  assert.equal(client.busyFor('controls'),false);
  assert.equal(client.busyFor('model'),true);
  const params={action:'redraft',taskId:a.taskId,version:3,note:''};
  await client.call('tasks.inbox',params);
  assert.deepEqual(requests.map(r=>r.method),['approvals.decide']);
  requests[0].finish(initial);
  await send;
  const rewrite=client.call('tasks.inbox',params);
  assert.equal(client.busyFor('chat',{chatId:a.chatId}),true);
  assert.equal(client.busyFor('controls'),false);
  assert.equal(client.reviewBusy(review),true);
  requests[1].finish(initial);
  await rewrite;
  assert.equal(client.reviewBusy(review),false);
  const focus=client.call('agent.focusAction',{itemId:'f',version:1,action:'draft'},{focusChatId:a.chatId});
  assert.equal(client.reviewBusy(review),true);
  assert.equal(client.busyFor('chat',{chatId:'oc_other'}),false);
  requests[2].finish(initial);
  await focus;
  assert.equal(client.busy,false);
});

test('testing a model is local to settings, changing it also protects dependent actions',async t=>{
  const {client,initial}=timedReplyFixture(t);
  const requests=holdRequests();
  const probe=client.call('model.test',{confirmCost:true});
  assert.equal(client.busyFor('model'),true);
  assert.equal(client.busyFor('controls'),false);
  assert.equal(client.reviewBusy(client.queue.replies[0]),false);
  requests[0].finish(initial);
  await probe;
  const save=client.call('model.save',{protocol:'openai-responses',endpoint:'https://example.invalid',model:'test'});
  assert.equal(client.busyFor('model'),true);
  assert.equal(client.busyFor('controls'),true);
  assert.equal(client.reviewBusy(client.queue.replies[0]),true);
  assert.equal(client.busyFor('task',{taskId:'report'}),false);
  assert.equal(client.busyFor('preferences'),false);
  requests[1].finish(initial);
  await save;
  assert.equal(client.busy,false);
});

test('collection and agent controls stay coupled, while maintenance excludes every foreground change',async t=>{
  const {client,initial}=timedReplyFixture(t);
  const requests=holdRequests();
  const pause=client.call('reading.pause',{grantId:'read',paused:true});
  assert.equal(client.busyFor('controls'),true);
  assert.equal(client.busyFor('preferences'),false);
  await client.call('agent.configure',{enabled:true});
  assert.equal(requests.length,1);
  requests[0].finish(initial);
  await pause;
  const clear=client.call('data.deleteBodies',{});
  for(const area of ['controls','preferences','model','memory','task','chat','create']) {
    assert.equal(client.busyFor(area),true,area);
  }
  await client.call('tasks.local',{action:'complete',taskId:'t',version:'v'});
  assert.deepEqual(requests.map(r=>r.method),['reading.pause','data.deleteBodies']);
  requests[1].finish(initial);
  await clear;
  assert.equal(client.busy,false);
});

test('the review timer keeps a local edit on this turn only and never approves it',async t=>{
  const {client,initial,expiresAtMs,a}=timedReplyFixture(t);
  await Vue.nextTick();
  const key=client.queue.replies[0].key;
  const edit={body:'我改过的草稿',learn:false};
  client.replyEdits[key]=edit;
  client.now=expiresAtMs;
  await Vue.nextTick();
  assert.equal(client.pendingApprovals.length,0);
  assert.equal(client.queue.count,1);
  assert.equal(client.queue.replies.length,0);
  assert.equal(client.queue.decisions[0].heldDraft,a);
  assert.deepEqual(client.replyEdits[key],edit);
  const later=structuredClone(initial);
  Object.assign(later.agent.approvals[0],{status:'expired',canRecheck:true});
  client.snapshot=later;
  await Vue.nextTick();
  assert.deepEqual(client.replyEdits[key],edit);
  const relogin=structuredClone(later);
  relogin.connection.sessionId='next-session';
  client.snapshot=relogin;
  await Vue.nextTick();
  assert.deepEqual(client.replyEdits,{});
  client.replyEdits[key]=edit;
  const next=structuredClone(relogin);
  next.agent.tasks[0].informationVersion++;
  client.snapshot=next;
  await Vue.nextTick();
  assert.equal(client.queue.count,1);
  assert.equal(client.queue.all[0].heldDraft,undefined);
  assert.deepEqual(client.replyEdits,{});
});

function reviewRenderer(client) {
  const {descriptor}=parse(readFileSync(new URL('../../../client/components/ConversationReview.vue',import.meta.url),'utf8'));
  const stub={default:()=>null};
  const component=componentScript(descriptor,{
    vue:Vue,'../stores/client':{useClientStore:()=>client},'../message-text':messageText,'../revision':revision,
    '../composables/useGrowingTextarea':{useGrowingTextarea},
    '../conversations':conversations,'../agent':agent,'./CloudSources.vue':stub,'./ApprovalCard.vue':stub,'./Icon.vue':stub,'./ModelReviewAction.vue':stub,
  });
  const render=Vue.compile(descriptor.template.content);
  return item=>{
    const props={item,recipient:'测试会话',inCard:false};
    const ui=component.setup(props,{expose(){}});
    const html=()=>renderToString(Vue.createSSRApp({
      components:{CloudSources:stub.default,ApprovalCard:stub.default,Icon:stub.default,ModelReviewAction:stub.default},
      setup:()=>({...props,...ui}), render,
    }));
    return {ui,html};
  };
}

test('only a previously bound Feishu account with an interrupted login needs a warning',t=>{
  const {client,initial}=replyFixture(t);
  const show=patch=>{
    client.snapshot={...initial,connection:{...initial.connection,configState:'ready',identityState:'unverified',
      readReady:false,oauthState:'complete',refresh:{status:'local_metadata'},...patch}};
    return client.connectionInterrupted;
  };
  for (const oauthState of ['complete','partial','network_error','expired','needs_authorization','security_confirmation_required']) {
    assert.equal(show({oauthState}),true,oauthState);
    assert.equal(show({oauthState,accountAlias:null}),false,'first login: '+oauthState);
  }
  for (const oauthState of ['disconnected','cancelled','declined_by_owner','waiting_browser','polling']) {
    assert.equal(show({oauthState}),false,oauthState);
  }
  for (const patch of [
    {identityState:'restoring'}, {identityState:'awaiting_confirmation'}, {identityState:'mismatch'},
    {identityState:'verified',oauthState:'partial'}, {refresh:{status:'reported'}}, {replacingApp:true},
    {configState:'preparing'}, {independentStorageAccepted:false},
  ]) assert.equal(show(patch),false,JSON.stringify(patch));
  assert.equal(show({}),true);
  assert.equal(client.connectionPrompt.note,'连接飞书后查看会话和任务。');
  assert.equal(client.connectionLabel,'待重新连接');
  assert.equal(show({identityState:'verified',readReady:true}),false);
});

test('a held draft names the actual blocker and keeps its send and review guards', async t => {
  const {client,initial,expiresAtMs}=timedReplyFixture(t);
  client.now=expiresAtMs;
  const render=reviewRenderer(client);
  async function show({connection,runtime,agent,model=initial.model}={}) {
    client.snapshot={...initial,connection:{...initial.connection,assetState:'verified',configState:'ready',oauthState:'complete',...connection},
      runtime:{...initial.runtime,...runtime},agent:{...initial.agent,...agent},model};
    return render(client.queue.decisions[0]).html();
  }
  for (const oauthState of ['complete','partial']) {
    const html=await show({connection:{identityState:'unverified',readReady:false,oauthState}});
    assert.equal(client.connectionLabel,'待重新连接');
    assert.match(html,/飞书账号待核验.*aria-haspopup="dialog".*重新连接飞书/s);
    assert.match(html,/已保留草稿，发送前请重新核对。/);
    assert.doesNotMatch(html,/模型|确认发送/);
    assert.match(html,/<button[^>]*disabled[^>]*>[^<]*<!---->重新起草/);
    assert.match(html,/<button[^>]*disabled[^>]*>重新核对/);
  }
  for (const [patch,reason] of [
    [{runtime:{paused:true}},'全部活动已暂停'],[{runtime:{sleeping:true}},'设备休眠中'],
    [{agent:{enabled:false}},'自主代理已暂停'],[{model:null},'请在「设置」中连接模型'],
    [{connection:{identityState:'restoring',readReady:false}},'正在连接飞书'],
    [{connection:{identityState:'awaiting_confirmation',readReady:false}},'请确认本人账号'],
    [{connection:{identityState:'unverified',readReady:false,oauthState:'network_error'}},'网络不可用'],
    [{connection:{readReady:false,oauthState:'partial'}},'缺少飞书读取权限'],
  ]) {
    const html=await show(patch);
    assert.ok(html.includes(reason),reason);
    assert.doesNotMatch(html,/请核对模型与授权|重新连接飞书|确认发送/);
    assert.match(html,/<button[^>]*disabled[^>]*>重新核对/);
  }
  const ready=await show({connection:{oauthState:'partial',scopeMissing:['im:message.reactions:read']}});
  assert.doesNotMatch(ready,/idle-note|确认发送|<button[^>]*disabled[^>]*>重新核对/);
  assert.match(ready,/>重新核对<\/button>/);
  assert.equal(client.connectionOpen,false);
});

function decisionFixture(t,question={}) {
  const {client,initial,draft}=replyFixture(t);
  initial.agent.policies[0].takenOver=initial.chats[0].takenOver=false;
  initial.agent.replySettings.delivery='auto';
  Object.assign(initial.agent.tasks[0],{businessKey:'inbox:turn',ownerReview:undefined,
    source:{type:'message',messageIds:['om_decide']},question:'你想怎么回应？',suggestions:[' 表示理解 ','先问原因','其他'],...question});
  client.snapshot=initial;
  const render=reviewRenderer(client),calls=[];
  client.call=async(method,params)=>{calls.push([method,params]);return true;};
  return {client,initial,draft,calls,view:()=>render(client.queue.decisions[0])};
}

test('handling displays only the private explanation and binds assistance to the current item, even in auto mode',async t=>{
  const humanHandling={kind:'physicalAction',necessity:'required',summary:'现场检查工位设备',reason:'请亲自核对实物。'};
  const {client,initial,draft,calls,view}=decisionFixture(t,{ownerReview:'human',humanHandling,question:undefined});
  const {ui,html}=view();
  const shown=await html();
  assert.match(shown,/需要你亲自处理.*现场检查工位设备.*请亲自核对实物。.*无需处理.*我已处理.*辅助起草.*我来处理/s);
  assert.doesNotMatch(shown,/确认发送|<textarea|这次我回复|表示理解|建议方向|无需回复/);
  assert.deepEqual(calls,[]);
  ui.beginTracking();
  assert.equal(ui.title.value,humanHandling.summary);
  await ui.act('track');
  assert.deepEqual(calls.pop(),['tasks.inbox',{...draft,action:'track',note:humanHandling.summary}]);
  const assist=view().ui;
  await assist.act('redraft');
  assert.deepEqual(calls.pop(),['tasks.inbox',{...draft,action:'redraft',note:''}]);
  client.decisionNotes[client.queue.decisions[0].key]='  请对方提供设备编号  ';
  await view().ui.act('answer');
  assert.deepEqual(calls.pop(),['tasks.inbox',{...draft,action:'answer',note:'请对方提供设备编号'}]);
  await view().ui.act('takeover');
  assert.deepEqual(calls.pop(),['tasks.inbox',{...draft,action:'takeover',note:''}]);
  const after=structuredClone(initial);
  Object.assign(after.agent.tasks[0],{ownerReview:'handling',humanReplied:true,informationVersion:4});
  client.snapshot=after;
  const pending=view();
  const accepted=await pending.html();
  assert.match(accepted,/已回复，事项仍待处理.*转为任务.*无需处理.*我已处理/s);
  assert.doesNotMatch(accepted,/辅助起草|我来处理|补充要点|确认发送/);
  await pending.ui.act('takeover');
  await pending.ui.act('redraft');
  await pending.ui.act('handled');
  assert.deepEqual(calls,[['tasks.inbox',{...draft,version:4,action:'handled',note:''}]]);
});

test('a recommendation beyond the first task page is still actionable without resuming a conversation-wide handoff',async t=>{
  const humanHandling={kind:'personalExpression',necessity:'recommended',summary:'💬'.repeat(100),reason:'请本人回应 <b>原话</b>。'};
  const {client,initial,draft,calls,view}=decisionFixture(t,{ownerReview:'human',humanHandling,question:undefined});
  const state=structuredClone(initial);
  state.agent.extraDecisions=state.agent.tasks.splice(0);
  state.agent.policies[0].takenOver=state.chats[0].takenOver=true;
  client.snapshot=state;
  const {ui,html}=view();
  const shown=await html();
  assert.match(shown,/建议你亲自处理.*请本人回应 &lt;b&gt;原话&lt;\/b&gt;。/s);
  assert.doesNotMatch(shown,/辅助起草|补充要点|恢复代理|确认发送/);
  await ui.act('redraft');
  assert.deepEqual(calls,[]);
  ui.beginTracking();
  assert.equal(ui.title.value,'💬'.repeat(56));
  await ui.act('track');
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'track',note:ui.title.value}]]);
});

test('declining submits one answer and leaves the independent no-reply action available',async t=>{
  const {client,initial,draft,calls,view}=decisionFixture(t,{question:'你要参加吗？',canReconsiderReply:true,
    suggestions:['参加','不参加']});
  const {ui,html}=view();
  const shown=await html();
  assert.match(shown,/>参加<\/button>.*>不参加<\/button>.*>其他<\/button>.*>无需回复<\/button>.*只在需要回复时起草/s);
  assert.doesNotMatch(shown,/不参加 · 无需回复|选择方向后自动起草|>确认发送<|<textarea/);
  ui.toggleNote();
  assert.match(await html(),/<textarea.*提交决定/s);
  const submitted=ui.act('answer','不参加');
  assert.match(await html(),/正在提交决定，尚未发送/);
  await submitted;
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'不参加'}]]);
  client.snapshot={...initial,runtime:{...initial.runtime,paused:true}};
  const paused=view();
  assert.match(await paused.html(),/<button[^>]*disabled[^>]*>不参加<\/button>/);
  assert.doesNotMatch(await paused.html(),/<button[^>]*disabled[^>]*>无需回复<\/button>/);
  await paused.ui.act('answer','不参加');
  await paused.ui.act('dismiss');
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'不参加'}],
    ['tasks.inbox',{...draft,action:'dismiss',note:''}]]);
});

test('a free decision is reassessed, including when it comes from an older pending page',async t=>{
  const {client,initial,draft,calls,view}=decisionFixture(t,{question:'这条来信需要回复吗？',
    canReconsiderReply:true,suggestions:undefined});
  const state=structuredClone(initial);
  state.agent.extraDecisions=state.agent.tasks.splice(0);
  client.snapshot=state;
  const {ui,html}=view();
  assert.match(await html(),/这条来信需要回复吗？.*<textarea.*无需回复.*提交决定/s);
  client.decisionNotes[client.queue.decisions[0].key]='不参加';
  await ui.act('answer');
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'不参加'}]]);
});

test('a suggested direction requests one draft without prefilling an answer or approving a send',async t=>{
  const {client,initial,draft,calls,view}=decisionFixture(t);
  client.snapshot={...initial,runtime:{...initial.runtime,paused:true}};
  const paused=view();
  assert.match(await paused.html(),/<button[^>]*disabled[^>]*>表示理解<\/button>/);
  await paused.ui.act('answer','表示理解');
  client.snapshot=initial;
  const {ui,html}=view();
  const shown=await html();
  assert.doesNotMatch(shown,/<textarea|>起草回复<|aria-pressed/);
  assert.equal(shown.match(/>其他<\/button>/g)?.length,1);
  await ui.act('answer','其他');
  assert.deepEqual(calls,[]);
  const first=ui.act('answer','表示理解');
  assert.deepEqual(client.decisionNotes,{});
  await ui.act('answer','先问原因');
  await first;
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'表示理解'}]]);
});

test('other accepts only a nonblank answer and keeps it on failure until a choice succeeds',async t=>{
  const {client,draft,calls,view}=decisionFixture(t);
  const {key}=client.queue.decisions[0];
  const {ui,html}=view();
  ui.toggleNote();
  client.decisionNotes[key]='   ';
  assert.match(await html(),/<textarea.*<button[^>]*disabled[^>]*>.*起草回复/s);
  await ui.act('answer');
  assert.deepEqual(calls,[]);
  client.decisionNotes[key]='  我先问问同事  ';
  const success=client.call;
  client.call=async(...args)=>{calls.push(args);};
  await ui.act('answer');
  assert.equal(client.decisionNotes[key],'  我先问问同事  ');
  assert.match(await view().html(),/<textarea/);
  client.call=success;
  await ui.act('answer','先问原因');
  assert.deepEqual(calls,[
    ['tasks.inbox',{...draft,action:'answer',note:'我先问问同事'}],
    ['tasks.inbox',{...draft,action:'answer',note:'先问原因'}],
  ]);
  assert.equal(client.decisionNotes[key],undefined);
});

test('a fact choice submits only the explicit answer and never approves delivery',async t=>{
  const {client,draft,calls,view}=decisionFixture(t,{questionKind:'fact',question:'你到了吗？',suggestions:['到了',' 没到 ','其它']});
  const {ui,html}=view();
  const shown=await html();
  assert.match(shown,/实际情况.*到了.*没到.*其他/s);
  assert.doesNotMatch(shown,/<textarea|>起草回复<|aria-pressed|其它/);
  await ui.act('answer','其它');
  await ui.act('answer','其他');
  assert.deepEqual(calls,[]);
  await Promise.all([ui.act('answer','没到'),ui.act('answer','到了')]);
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'没到'}]]);
  assert.deepEqual(client.decisionNotes,{});
});

test('a fact question without usable choices accepts free text immediately',async t=>{
  const {client,draft,calls,view}=decisionFixture(t,{questionKind:'fact',question:'你在哪儿？',suggestions:[' ','其他']});
  const {ui,html}=view();
  const shown=await html();
  assert.doesNotMatch(shown,/class="directions"/);
  assert.match(shown,/<textarea[^>]*placeholder="填写实际情况"/);
  await ui.act('answer');
  assert.deepEqual(calls,[]);
  client.decisionNotes[client.queue.decisions[0].key]='  还在路上  ';
  await ui.act('answer');
  assert.deepEqual(calls,[['tasks.inbox',{...draft,action:'answer',note:'还在路上'}]]);
});

function reactionFixture(t,emojiType='OK') {
  const {client,initial,a,expiresAtMs}=timedReplyFixture(t);
  const args={chatId:a.chatId,parentMessageId:a.arguments.parentMessageId,emojiType};
  initial.connection.scopeGranted.push('im:message','im:message.reactions:read');
  initial.agent.replySettings.delivery='auto';
  Object.assign(a,{toolName:'messages_react',incoming:'可以呀',arguments:args});
  Object.assign(initial.agent.tasks[0].pendingCalls[0],{name:a.toolName,arguments:args});
  client.snapshot=structuredClone(initial);
  const calls=[],render=reviewRenderer(client);
  client.call=async(method,params)=>{calls.push([method,params]);return true;};
  client.refresh=async()=>{};
  return {client,initial,expiresAtMs,calls,view:()=>render(client.queue.all[0])};
}

test('each reaction needs a separate deliberate approval, even with automatic delivery',async t=>{
  const {client,initial,calls,view}=reactionFixture(t);
  const {ui,html}=view();
  const shown=await html();
  assert.match(shown,/建议表情回应.*title="OK".*👌 OK.*测试会话.*可以呀/s);
  assert.match(shown,/这次我回复.*无需回复.*改用文字.*确认添加/s);
  assert.doesNotMatch(shown,/<textarea|checkbox|复盘|确认发送|按要求改写/);
  for (const event of [{detail:2},{metaKey:true},{ctrlKey:true},{shiftKey:true},{altKey:true}])
    await ui.confirmReaction(event);
  assert.deepEqual(calls,[]);
  await Promise.all([ui.confirmReaction({detail:1}),ui.confirmReaction({detail:1})]);
  await ui.confirmReaction({detail:1});
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'approval',decision:'approve'}]]);
  const refreshed=structuredClone(initial);
  refreshed.agent.approvals[0].approvalId='next';
  client.snapshot=refreshed;
  await ui.confirmReaction({detail:1});
  assert.equal(calls.length,1);
  await view().ui.confirmReaction({detail:1});
  assert.deepEqual(calls[1],['approvals.decide',{approvalId:'next',decision:'approve'}]);
});

test('a timed out reaction can only be rechecked or replaced and never becomes a text edit',async t=>{
  const {client,initial,expiresAtMs,calls,view}=reactionFixture(t,'Custom_Face-02');
  const active=view();
  client.now=expiresAtMs;
  await active.ui.confirmReaction({detail:1});
  assert.deepEqual(calls,[]);
  const held=view();
  const shown=await held.html();
  assert.match(shown,/Custom_Face-02.*建议已过期.*重新核对/s);
  assert.doesNotMatch(shown,/确认添加|确认发送|<textarea/);
  await held.ui.confirmReaction({detail:1});
  await held.ui.recheck();
  assert.deepEqual(calls,[['approvals.decide',{approvalId:'approval',decision:'recheck'}]]);
  const renewed=structuredClone(initial);
  Object.assign(renewed.agent.approvals[0],{approvalId:'renewed',expiresAtMs:expiresAtMs+600000});
  client.snapshot=renewed;
  await held.ui.recheck();
  assert.equal(calls.length,1);
  assert.deepEqual(client.replyEdits,{});
  await view().ui.act('redraft');
  assert.deepEqual(calls[1],['tasks.inbox',{taskId:'held',version:3,action:'redraft',note:''}]);
});

test('a disconnected, paused, or insufficiently authorized session cannot confirm a reaction',async t=>{
  const {client,initial,calls,view}=reactionFixture(t,'THUMBSUP');
  for (const patch of [
    {connection:{...initial.connection,readReady:false}},
    {connection:{...initial.connection,scopeGranted:['im:message']}},
    {connection:{...initial.connection,scopeGranted:['im:message.reactions:read']}},
    {runtime:{...initial.runtime,paused:true}},{model:null},
  ]) {
    client.snapshot={...initial,...patch};
    const {ui,html}=view();
    assert.match(await html(),/👍 点赞.*<button[^>]*primary[^>]*disabled[^>]*>.*确认添加/s);
    await ui.confirmReaction({detail:1});
  }
  assert.deepEqual(calls,[]);
  client.snapshot={...initial,connection:{...initial.connection,assetState:'verified',configState:'ready',oauthState:'partial',
    scopeGranted:['im:message'],scopeMissing:['im:message.reactions:read']}};
  const blocked=view();
  assert.match(await blocked.html(),/缺少飞书表情回应权限.*aria-haspopup="dialog".*补充授权/s);
  await blocked.ui.confirmReaction({detail:1});
  assert.deepEqual(calls,[]);
  client.snapshot={...initial,connection:{...initial.connection,scopeGranted:['im:message.reactions:read','im:message.reactions:write_only']}};
  await view().ui.confirmReaction({detail:1});
  assert.equal(calls.length,1);
});

test('saved memory changes compare the visible record, login and permissions, even with a newer list',async t=>{
  const {client,initial,chatId}=replyFixture(t);
  const row={memoryId:'saved',kind:'owner_preference',category:'preference',trust:'owner',scope:'chat',chatId,
    allowedChatIds:[chatId],text:'先说结论',updatedAtMs:4,source:{type:'owner_gui',messageIds:['om_1']}};
  initial.agent.memories=[row];initial.data.memoryVersion='m1';initial.data.memoryCount=1;
  for (const action of ['global','chat','enable','disable']) {
    row.disabled=action==='enable';row.scope=action==='chat'?'global':'chat';
    for(const mode of ['read','other','unversioned','legacy','changed','removed','another','session','identity','model',
      'permission','policy','grant','closed','navigate','moved','edited','unknown','busy','differentCode','unconfirmed','twice']){
      const before=structuredClone(initial);
      if(mode==='unversioned')delete before.data.memoryVersion;
      const next=structuredClone(before);
      next.revision++;next.data.bodyCount++;
      next.readGrants[0].usage.push({chatId,windowsUsed:22});
      next.chats[0].activity.id='new';
      if(mode==='other'){next.data.memoryVersion='m2';next.agent.memories.push({...row,memoryId:'other'});}
      if(mode==='changed')next.agent.memories[0].source.messageIds=['om_2'];
      if(mode==='removed')next.agent.memories=[];
      if(mode==='another')next.connection.accountAlias='another';
      if(mode==='session')next.connection.sessionId='new';
      if(mode==='identity')next.connection.identityState='mismatch';
      if(mode==='model')next.model.fingerprint='b'.repeat(64);
      if(mode==='permission')next.chats[0].permissionRevision++;
      if(mode==='policy')next.agent.policies[0].version++;
      if(mode==='grant')next.readGrants[0].decision='revoked';
      const attempts=[];
      client.snapshot=before;
      mockIPC((_,{request})=>{
        const base={requestId:request.requestId,revision:next.revision,ok:true};
        if(request.method==='snapshot')return {...base,data:next};
        attempts.push(request);
        assert.equal(request.method,'memory.manage');
        if(attempts.length===2 && mode!=='twice')return {...base,revision:3,data:{...next,revision:3}};
        const error=mode==='unknown'?{kind:'unknown',code:'stale_revision'}:
          mode==='busy'?{kind:'conflict',message:'这项操作仍在进行，请等待当前结果。'}:
          mode==='unconfirmed'?{kind:'conflict',message:'provider diagnostic'}:
          mode==='differentCode'?{kind:'conflict',code:'in_progress',message:'状态已变化，请刷新后再确认。'}:
          mode==='legacy'?{kind:'conflict',message:'状态已变化，请刷新后再确认。'}:
          {kind:'conflict',code:'stale_revision',message:'wording independent'};
        return {...base,ok:false,error};
      });
      const params={action,memoryId:'saved'};
      const guarded=['closed','navigate','moved','edited','changed'].includes(mode);
      const canRetrySaved=async()=>{
        assert.ok(client.busy);
        if(mode==='navigate')client.clearPageFeedback();
        if(mode==='moved')client.snapshot={...next,revision:3};
        if(mode==='edited')params.memoryId='different';
        return mode!=='closed';
      };
      const result=await client.call('memory.manage',params,guarded?{canRetrySaved}:{});
      const retry=['read','legacy','other','twice'].includes(mode);
      assert.deepEqual(attempts.map(a=>a.expectedRevision),retry?[1,2]:[1],action+' '+mode);
      assert.equal(attempts[0].params.memoryVersion,before.data.memoryVersion);
      if(retry)assert.equal(attempts[1].params.memoryVersion,next.data.memoryVersion);
      assert.equal(!!result,retry && mode!=='twice',mode);
      assert.equal(client.busy,false);
      assert.doesNotMatch(client.error || '',/provider diagnostic|wording independent/);
      if(mode==='navigate'||result)assert.equal(client.error,null,mode);
    }
  }
});

test('domain conflicts show only known reasons for the operation and never repeat it',async t=>{
  const {client,initial}=replyFixture(t);
  const fallback='请先核对最新结果，避免重复操作。';
  for(const [method,params,message,expected=message] of [
    ['tasks.local',{action:'undo'},'待办已变化，无法撤销。'],
    ['tasks.create',{},'相同的委托已取消。请调整标题或要求后再创建。'],
    ['tasks.capture',{},'这条消息对应的待办已完成，可在「已完成」中重新打开。'],
    ['tasks.inbox',{action:'save'},'这条消息在旧任务中，请到任务页点「核对旧任务」。'],
    ['tasks.capture',{},'相同的委托已取消。请调整标题或要求后再创建。',fallback],
    ['tasks.inbox',{action:'dismiss'},'这条消息已处理。'],
    ['agent.learnNow',{},'正在总结。'],
    ['agent.focusAction',{action:'seen'},'关注事项已变化，请重新核对。'],
    ['memory.manage',{action:'confirm'},'已有相同记忆。'],
    ['tasks.local',{action:'undo'},'已有相同记忆。',fallback],
    ['tasks.local',{action:'undo'},'private diagnostic',fallback],
  ]){
    client.snapshot=initial;
    let calls=0;
    mockIPC((_,{request})=>{
      const base={requestId:request.requestId,revision:2};
      if(request.method==='snapshot')return {...base,ok:true,data:{...initial,revision:2}};
      calls++;
      return {...base,ok:false,error:{kind:'conflict',message}};
    });
    assert.equal(await client.call(method,params),undefined);
    assert.equal(calls,1);
    assert.equal(client.error,expected,method);
    client.clearPageFeedback();
    assert.equal(client.error,null);
  }
});

test('a fresh state read supersedes an old shared refresh without double executing the click',async t=>{
  const {client,initial}=replyFixture(t);
  client.snapshot=initial;
  let release,reads=0;
  const attempts=[];
  mockIPC((_,{request})=>{
    const base={ok:true,requestId:request.requestId};
    if(request.method==='snapshot'){
      if(++reads===1)return new Promise(resolve=>{release=()=>resolve({...base,revision:1,data:initial});});
      return {...base,revision:2,data:{...initial,revision:2}};
    }
    attempts.push(request);
    if(attempts.length===1)return {...base,ok:false,revision:2,error:{kind:'conflict',code:'stale_revision'}};
    return {...base,revision:3,data:{...initial,revision:3,preferences:request.params}};
  });
  const early=client.refresh();
  const write=client.call('preferences.save',{appearance:'dark',defaultMarker:false});
  await new Promise(resolve=>setImmediate(resolve));
  release();
  await early;
  assert.ok(await write);
  assert.equal(reads,2);
  assert.deepEqual(attempts.map(r=>r.expectedRevision),[1,2]);
  assert.equal(client.snapshot.preferences.appearance,'dark');
  assert.equal(client.error,null);
});

test('only supported owner edits recover once. External approvals, grants and destructive changes are never replayed',async t=>{
  const {client,initial,chatId,draft}=replyFixture(t);
  initial.chats.push({...readableGroup,chatId:'oc_pin',permissionRevision:1});
  initial.data.memoryVersion='saved';
  initial.agent.focus={version:'f1',rules:[]};
  const version='c'.repeat(64);
  const scenarios=[
    ['preferences.save',{appearance:'dark',defaultMarker:false},true,s=>{s.preferences.appearance='light';}],
    ['tasks.local',{action:'edit',taskId:'owner',version,title:'核对排期',note:'',dueDay:null,dueAtMs:null},true,s=>{s.runtime.paused=true;}],
    ['tasks.control',{taskId:draft.taskId,action:'complete'},true,s=>{s.agent.tasks[0].informationVersion++;}],
    ['tasks.update',{taskId:draft.taskId,title:'复核',dueAtMs:null,completionCriteria:'已确认'},true,s=>{s.agent.approvals.push({taskId:draft.taskId});}],
    ['agent.focusAction',{itemId:'f1',action:'seen',version:2},true,s=>{s.agent.focus.version='f2';}],
    ['memory.save',{chatId,text:'保存',category:'preference',expiresAtMs:null,allowedChatIds:[chatId]},true,s=>{s.data.memoryVersion='altered';}],
    ['chats.markRead',{chatId,activityId:'last'},true,s=>{s.chats[0].activity.id='new';}],
    ['chats.pin',{chatId:'oc_pin',hours:24},true,s=>{s.chats[1].pinnedUntilMs=Date.now()+60_000;}],
    ['chats.pin',{chatId:'oc_pin',hours:2},true,s=>{s.chats[1].permissionRevision++;}],
    ['chats.pin',{chatId:'oc_pin',hours:168},true,s=>{s.chats[1].expiresAtMs=Date.now()-1;}],
    ['approvals.decide',{approvalId:'approval',decision:'approve'},false],
    ['approvals.decide',{approvalId:'approval',decision:'reject'},false],
    ['approvals.decide',{approvalId:'approval',decision:'recheck'},false],
    ['agent.configure',{enabled:true},false],
    ['agent.learnNow',{modelFingerprint:initial.model.fingerprint},false],
    ['agent.replies',{scope:'both',delivery:'auto'},false],
    ['reading.grant',{scope:'chat',chatIds:[chatId]},false],
    ['tasks.control',{taskId:draft.taskId,action:'resume'},false],
    ['tasks.create',{chatId,title:'新委托'},false],
    ['agent.focusAction',{itemId:'f1',action:'draft',version:2},false],
    ['agent.focusAction',{itemId:'f1',action:'delete',version:2},false],
    ['model.delete',{},false],['data.eraseAll',{confirm:'ERASE_ALL_LOCAL_DATA'},false],
  ];
  for(const [method,params,retry,change] of scenarios)for(const altered of change?[false,true]:[false]){
    const next=structuredClone(initial),attempts=[];
    next.revision++;
    if(altered)change(next);
    client.snapshot=initial;
    mockIPC((_,{request})=>{
      const base={requestId:request.requestId,revision:2,ok:true};
      if(request.method==='snapshot')return {...base,data:next};
      attempts.push(request);
      if(attempts.length===2)return {...base,revision:3,data:{...next,revision:3}};
      return {...base,ok:false,error:{kind:'conflict',code:'stale_revision'}};
    });
    const ok=await client.call(method,params,{stillEditing:()=>true,stillReading:()=>true});
    assert.deepEqual(attempts.map(r=>r.expectedRevision),retry&&!altered?[1,2]:[1],method+' '+altered);
    assert.equal(!!ok,retry && !altered,method);
    assert.equal(client.busy,false);
  }
});

test('a draft request may cross one unread refresh but never a changed message set or a second conflict',async t=>{
  const {client,initial,draft}=replyFixture(t);
  initial.agent.policies[0].takenOver=initial.chats[0].takenOver=false;
  const task=initial.agent.tasks.find(t=>t.taskId===draft.taskId);
  task.source={type:'message',messageIds:['a','b']};
  let next,mode,attempts;
  mockIPC((_,{request})=>{
    const answer={requestId:request.requestId,revision:next.revision,ok:true};
    if(request.method==='snapshot')return {...answer,data:next};
    assert.equal(request.method,'tasks.inbox');
    attempts.push(request);
    if(attempts.length===2 && mode!=='again')return {...answer,revision:3,data:{...next,revision:3}};
    if(attempts.length===2)next={...next,revision:3};
    return {...answer,revision:next.revision,ok:false,error:{kind:'conflict',message:'状态已变化，请刷新后再确认。'}};
  });
  for(mode of ['unread','note','another','version','taken','again','dismiss','thread']){
    client.snapshot=initial;attempts=[];next=structuredClone(initial);next.revision=2;
    next.chats[0].activity.unreadCount=0;
    const row=next.agent.tasks.find(t=>t.taskId===draft.taskId);
    if(mode==='another')row.source.messageIds.push('c');
    if(mode==='thread')row.threadId='omt_changed';
    if(mode==='version')row.informationVersion++;
    if(mode==='taken')next.agent.policies[0].takenOver=true;
    const params={...draft,action:mode==='note'?'answer':mode==='dismiss'?'dismiss':'redraft',note:mode==='note'?'先询问时间':''};
    const result=await client.call('tasks.inbox',params);
    assert.deepEqual(attempts.map(r=>r.expectedRevision),['unread','note','again'].includes(mode)?[1,2]:[1],mode);
    assert.equal(!!result,['unread','note'].includes(mode),mode);
    for(const attempt of attempts)assert.deepEqual(attempt.params,params);
    assert.equal(client.busy,false);
  }
});

test('resume replies crosses only one pre-admission conflict with the same chat and authority',async t=>{
  const {client,initial,chatId,draft}=replyFixture(t);
  let next,attempts,mode,params;
  mockIPC((_,{request})=>{
    if(mode==='again' && request.method==='agent.takeover' && attempts.length===1)next={...next,revision:3};
    const answer={requestId:request.requestId,revision:next.revision,ok:true};
    if(request.method==='snapshot')return {...answer,data:next};
    assert.equal(request.method,'agent.takeover');
    assert.deepEqual(request.params,params);
    attempts.push(request);
    if(attempts.length===2 && ['progress','draft'].includes(mode)){
      const resumed=structuredClone(next);
      resumed.agent.policies[0].takenOver=resumed.chats[0].takenOver=false;
      return {...answer,revision:3,data:{...resumed,revision:3}};
    }
    return {...answer,ok:false,error:{kind:mode==='unknown'?'unknown':'conflict',
      message:mode==='busy'?'这项操作仍在进行，请等待当前结果。':'状态已变化，请刷新后再确认。'}};
  });
  for(mode of ['progress','again','session','policy','read','activity','delivery','send','task','busy','unknown','paused','autoUntil','already','draft','draftChanged','draftReleased']){
    params={chatId,takenOver:false,...(mode.startsWith('draft')?{draft}:{})};
    attempts=[];client.snapshot=initial;next=structuredClone(initial);next.revision=2;
    next.readGrants[0].usage=[{chatId,windowsUsed:2}];
    next.readGrants[0].chatIds.reverse();
    next.chats[0].activity.unreadCount=0;
    if(mode==='session')next.connection.sessionId='another';
    if(mode==='policy')next.agent.policies[0].version++;
    if(mode==='read')next.readGrants[0].decision='revoked';
    if(mode==='activity')next.chats[0].activity.id='another';
    if(mode==='delivery')next.agent.replySettings.delivery='auto';
    if(mode==='send')next.connection.sendAvailable=true;
    if(mode==='task')next.agent.tasks.push({chatId,taskId:'new',status:'paused',pauseSource:'takeover'});
    if(mode==='paused')next.runtime.paused=true;
    if(mode==='autoUntil')next.agent.policies[0].autoUntil=Date.now()+60000;
    if(mode==='draftChanged')next.agent.tasks.find(t=>t.taskId===draft.taskId).informationVersion++;
    if(mode==='already'||mode==='draftReleased')next.agent.policies[0].takenOver=next.chats[0].takenOver=false;
    const result=await client.call('agent.takeover',params);
    assert.deepEqual(attempts.map(r=>r.expectedRevision),['progress','again','draft'].includes(mode)?[1,2]:[1],mode);
    assert.equal(new Set(attempts.map(r=>r.requestId)).size,attempts.length);
    assert.equal(!!result,['progress','already','draft'].includes(mode),mode);
    assert.equal(client.snapshot.agent.policies[0].takenOver,!result && mode!=='draftReleased',mode);
    assert.equal(client.snapshot.chats[0].takenOver,!result && mode!=='draftReleased',mode);
    if(mode==='draftReleased')assert.match(client.error,/核对这条消息后再起草/);
    if(mode==='activity')assert.match(client.error,/新消息/);
    if(mode==='again')assert.match(client.error,/仍在更新/);
    if(mode==='send')assert.match(client.error,/权限已变化/);
    assert.equal(client.busy,false);
    assert.equal(!!client.error,!result,mode);
  }
});

test('collector refresh cannot block a learning save or silently override a changed consent',async t=>{
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore();
  t.after(()=>{client.dispose();clearMocks();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  client.nativeAvailable=true;
  const params={enabled:true,modelFingerprint:'a'.repeat(64),hour:22,weekDay:0};
  const initial={schemaVersion:2,phase:3,revision:1,connection:{accountAlias:'owner',sessionId:'session',identityState:'verified'},
    runtime:{paused:false,sleeping:false},preferences:{},data:{},chats:[],readGrants:[],model:{fingerprint:params.modelFingerprint,ready:true},
    agent:{tasks:[],policies:[],approvals:[],memories:[],enabled:false,learning:{...params,generation:'first'}}};
  let next,attempts,resolveMemory,variant;
  mockIPC((command,{request})=>{
    const answer={requestId:request.requestId,revision:2,ok:true};
    if(request.method==='memory.list')return new Promise(done=>{resolveMemory=()=>done({...answer,data:{memories:[],total:0}})});
    if(request.method==='snapshot')return {...answer,data:next};
    assert.equal(request.method,'agent.learning');
    attempts.push(request);
    // The worker distinguishes a rejected revision from a domain conflict
    // after registration. Only the former is eligible for another attempt.
    const error=variant==='unclassified'?{kind:'conflict'}:
      variant==='claimed'?{kind:'conflict',message:'这项操作仍在进行，请等待当前结果。'}:
      {kind:'conflict',code:'stale_revision',message:'已更新'};
    return {...answer,ok:false,error};
  });
  for(const mode of ['same','edited','model','account','setting','session','weekly','weeklyHour','weeklyConsent','imageConsent','unclassified','claimed']){
    variant=mode;
    attempts=[];client.snapshot=initial;next=structuredClone(initial);next.revision=2;
    if(mode==='model')next.model.fingerprint='b'.repeat(64);
    if(mode==='account')next.connection.accountAlias='someone-else';
    if(mode==='setting')next.agent.learning.generation='another';
    if(mode==='weekly')next.agent.learning.weekly=true;
    if(mode==='weeklyHour')next.agent.learning.weeklyHour=14;
    if(mode==='weeklyConsent')next.agent.learning.weeklyNeedsConfirmation=true;
    if(mode==='imageConsent')next.agent.learning.includeImages=true;
    if(mode==='session')next.connection.sessionId='another';
    const loading=client.call('memory.list',{offset:0,limit:25});
    assert.equal(client.busy,false);
    await client.saveLearning(params,()=>mode!=='edited');
    assert.deepEqual(attempts.map(r=>r.expectedRevision),mode==='same'?[1,2]:[1]);
    assert.equal(new Set(attempts.map(r=>r.requestId)).size,attempts.length);
    resolveMemory();await loading;
    assert.equal(client.error,mode==='same'?'仍有更新，本次操作未执行。请稍后重试。'
      :mode==='claimed'?'这项操作仍在进行，请等待当前结果。'
      :mode==='unclassified'?'请先核对最新结果，避免重复操作。':'学习设置或授权已更新，本次修改未保存。',mode);
  }
});

function organizationFixture(t){
  const client=reviewFixture(t);
  client.snapshot={...client.snapshot,model:{protocol:'openai-responses',fingerprint:'saved',ready:true},
    runtime:{paused:false,sleeping:false},data:{...client.snapshot.data,memoryVersion:'confirmed'},
    agent:{...client.snapshot.agent,enabled:false,learning:{enabled:false}}};
  return client;
}

test('manual organization refreshes a stale state without retrying or leaking dialog errors',async t=>{
  const client=organizationFixture(t);
  const next={...client.snapshot,revision:2};
  const requests=[],errors=[];
  mockIPC((_,{request})=>{
    requests.push(request);
    const result={requestId:request.requestId,revision:2};
    if(request.method==='snapshot')return {...result,ok:true,data:next};
    return {...result,ok:false,error:{kind:'conflict',code:'stale_revision'}};
  });
  const params={modelFingerprint:'saved',memoryVersion:'confirmed'};
  const reply=await client.call('memory.organize',params,{onMemoryError:message=>errors.push(message)});
  assert.equal(reply,undefined);
  assert.deepEqual(requests.map(r=>r.method),['memory.organize','snapshot']);
  assert.equal(requests[0].expectedRevision,1);
  assert.deepEqual(requests[0].params,params);
  assert.equal(client.snapshot.revision,2);
  assert.deepEqual(errors,['本机状态已更新，本次未整理，请重试。']);
  assert.equal(client.error,null);
});

test('manual organization requires the exact saved model and confirmed list, and never starts twice',async t=>{
  const client=organizationFixture(t);
  const requests=[],errors=[];
  const params={modelFingerprint:'saved',memoryVersion:'confirmed'};
  const options={onMemoryError:message=>errors.push(message)};
  mockIPC((_,{request})=>{
    requests.push(request);
    const memoryOrganization={runId:'manual-1',manual:true,running:true,batchCount:2};
    return {requestId:request.requestId,ok:true,revision:2,data:{...client.snapshot,revision:2,memoryOrganization,
      agent:{...client.snapshot.agent,memoryOrganization}}};
  });
  for(const stale of [{}, {...params,modelFingerprint:'other'}, {...params,memoryVersion:'v1'}]){
    assert.equal(await client.call('memory.organize',stale,options),undefined);
  }
  assert.equal(requests.length,0);
  const reply=await client.call('memory.organize',params,options);
  assert.equal(reply.memoryOrganization.runId,'manual-1');
  assert.equal(client.snapshot.agent.memoryOrganization.running,true);
  assert.equal(await client.call('memory.organize',params,options),undefined);
  assert.equal(requests.length,1);
  assert.deepEqual(requests[0].params,params);
  assert.deepEqual(errors,['学习模型已变化，请重新核对。','学习模型已变化，请重新核对。','记忆已更新，请重新核对。','正在整理记忆。']);
  assert.equal(client.error,null);
});

test('stale organization decisions are never replayed after refreshing the originals',async t=>{
  const client=reviewFixture(t);
  const requests=[],errors=[];
  const params={action:'merge',groupId:'d'.repeat(64),text:'核对过的合并内容'};
  mockIPC((_,{request})=>{
    requests.push(request);
    const result={requestId:request.requestId,revision:2};
    if(request.method==='snapshot')return {...result,ok:true,data:{...client.snapshot,revision:2}};
    return {...result,ok:false,error:{kind:'conflict',code:'stale_revision'}};
  });
  const reply=await client.call('memory.resolve',params,{onMemoryError:message=>errors.push(message)});
  assert.equal(reply,undefined);
  assert.deepEqual(requests.map(r=>r.method),['memory.resolve','snapshot']);
  assert.deepEqual(requests[0].params,params);
  assert.equal(client.snapshot.revision,2);
  assert.deepEqual(errors,['本机状态已更新，请重新核对这组记忆。']);
  assert.equal(client.error,null);
});

test('completed task deletion rechecks the open confirmation once, never a changed list or an uncertain receipt',async t=>{
  const client=reviewFixture(t);
  const initial=structuredClone(client.snapshot);
  initial.agent.workVersion=0;
  const rows=Array.from({length:1800},(_,i)=>({taskId:'done-'+String(i).padStart(32,'0'),status:'completed'}));
  initial.data.workCount=rows.length;
  const mask=await completedDeletion(rows,rows.map(row=>row.taskId),0);
  assert.ok(mask.selectionDigest);
  for (const mode of ['inbox','mask','again','expired','erased','list','count','account','session','identity',
    'closed','missing','navigate','changed','moved','relogin','claimed','unknown','domain','legacy']) {
    client.snapshot=initial;
    const next=structuredClone(initial), attempts=[];
    const params=mode==='mask' ? mask : {workVersion:0,taskIds:[rows.at(-1).taskId]};
    next.revision++;
    next.data.bodyCount+=mode==='expired' ? -1 : 1;
    if(mode==='erased')next.data.bodyCount=0;
    if(mode==='list')next.agent.workVersion++;
    if(mode==='count')next.data.workCount--;
    if(mode==='account')next.connection.accountAlias='other';
    if(mode==='session')next.connection.sessionId='other';
    if(mode==='identity')next.connection.identityState='unverified';
    mockIPC((_,{request})=>{
      const answer={requestId:request.requestId,revision:next.revision};
      if(request.method==='snapshot')return {...answer,ok:true,data:next};
      assert.equal(request.method,'tasks.deleteCompleted');
      attempts.push(structuredClone(request));
      if(attempts.length===2 && mode!=='again')return {...answer,ok:true,revision:3,
        data:{...next,revision:3,taskChange:{deletedTaskIds:params.taskIds ?? rows.map(row=>row.taskId)}}};
      if(attempts.length===2)next.revision++;
      const error=mode==='claimed'?{kind:'conflict',message:'这项操作仍在进行，请等待当前结果。'}
        : mode==='unknown'?{kind:'unknown',code:'stale_revision'}
        : mode==='legacy'?{kind:'conflict',message:'状态已变化，请刷新后再确认。'}
        : mode==='domain'?{kind:'conflict',message:'已完成任务已变化，请重新核对后再删除。'}
        : {kind:'conflict',code:'stale_revision'};
      return {...answer,ok:false,revision:next.revision,error};
    });
    const canRetryDelete=async()=>{
      assert.ok(client.busyFor('taskList'));
      if(mode==='navigate')client.clearPageFeedback();
      if(mode==='changed')params.taskIds.push('different');
      if(mode==='moved')client.snapshot={...next,revision:3};
      if(mode==='relogin')client.snapshot={...next,connection:{...next.connection,sessionId:'new'}};
      return mode!=='closed';
    };
    const result=await client.call('tasks.deleteCompleted',params,mode==='missing'?{}:{canRetryDelete});
    const retry=['inbox','mask','again','expired'].includes(mode);
    assert.deepEqual(attempts.map(a=>a.expectedRevision),retry?[1,2]:[1],mode);
    if(retry)assert.deepEqual(attempts[0].params,attempts[1].params);
    assert.equal(!!result,retry && mode!=='again',mode);
    assert.equal(client.busy,false);
  }
});

test('one deletion confirmation survives an unrelated revision only before the worker claims it',async t=>{
  const client=reviewFixture(t);
  const initial=structuredClone(client.snapshot);
  Object.assign(initial.data,{memoryVersion:'saved-1',memoryCount:1});
  const row={memoryId:'owner-1',text:'保留来源',updatedAtMs:4,source:{messageIds:['om_1']}};
  initial.agent.memories=[row];
  let mode,attempts,next,checks;
  mockIPC((_,{request})=>{
    const result={requestId:request.requestId,revision:next.revision,ok:true};
    if(request.method==='snapshot')return {...result,data:next};
    assert.equal(request.method,'memory.delete');
    assert.deepEqual(request.params,{memoryId:row.memoryId});
    attempts.push(request);
    if(attempts.length===2 && mode!=='again'){
      const removed=structuredClone(next);
      removed.revision++;
      removed.data.memoryVersion='deleted';
      removed.data.memoryCount=0;
      removed.agent.memories=[];
      return {...result,revision:removed.revision,data:removed};
    }
    if(attempts.length===2)next={...next,revision:3};
    return {...result,ok:false,revision:next.revision,error:{
      kind:mode==='unknown'?'unknown':'conflict',
      message:mode==='started'?'这项操作仍在进行，请等待当前结果。':'状态已变化，请刷新后再确认。'}};
  });
  for(mode of ['read','again','session','identity','account','changed','closed','navigate','unknown','started','unguarded','old']){
    attempts=[];checks=0;client.snapshot=initial;next=structuredClone(initial);
    next.revision=mode==='old'?1:2;
    next.data.bodyCount++;
    if(mode==='session')next.connection.sessionId='new';
    if(mode==='identity')next.connection.identityState='mismatch';
    if(mode==='account')next.connection.accountAlias='other';
    if(mode==='changed'){
      next.data.memoryVersion='saved-2';
      next.agent.memories[0].source.messageIds=['om_2'];
    }
    const canRetryDelete=async()=>{
      checks++;
      assert.ok(client.busy);
      if(mode==='navigate')client.clearPageFeedback();
      return mode!=='closed' && JSON.stringify(client.snapshot.agent.memories[0])===JSON.stringify(row);
    };
    const errors=[];
    const ok=await client.call('memory.delete',{memoryId:row.memoryId},mode==='unguarded'?{}:{
      canRetryDelete,onMemoryError:message=>errors.push(message),
    });
    assert.deepEqual(attempts.map(a=>a.expectedRevision),['read','again'].includes(mode)?[1,2]:[1],mode);
    assert.equal(new Set(attempts.map(a=>a.requestId)).size,attempts.length);
    assert.equal(checks,['read','again','changed','closed','navigate'].includes(mode)?1:0,mode);
    assert.equal(errors.length,mode==='read'||mode==='unguarded'?0:1,mode);
    if(mode!=='unguarded')assert.equal(client.error,null,mode);
    assert.equal(!!ok,mode==='read',mode);
    assert.equal(client.snapshot.data.memoryCount,mode==='read'?0:1,mode);
    assert.equal(client.busy,false);
  }
});

test('only a stale dismissal for the same login and proposal can retry once',async t=>{
  const previousWindow=globalThis.window;
  globalThis.window={crypto:globalThis.crypto};
  setActivePinia(createPinia());
  const client=useClientStore();
  t.after(()=>{client.dispose();clearMocks();if(previousWindow===undefined)delete globalThis.window;else globalThis.window=previousWindow;});
  client.nativeAvailable=true;
  const initial={schemaVersion:2,phase:3,revision:1,connection:{accountAlias:'owner',sessionId:'first',identityState:'verified'},
    runtime:{},preferences:{},data:{proposalCount:1},chats:[],agent:{tasks:[],policies:[],approvals:[],memories:[]}};
  for(const mode of ['same','account','session','identity','closed','advanced','processed','unknown','confirm']){
    client.snapshot=initial;
    const next=structuredClone(initial), attempts=[];
    next.revision=2;
    if(mode==='account')next.connection.accountAlias='another';
    if(mode==='session')next.connection.sessionId='second';
    if(mode==='identity')next.connection.identityState='unverified';
    mockIPC((_command,{request})=>{
      const answer={requestId:request.requestId,revision:2};
      if(request.method==='snapshot')return {...answer,ok:true,data:next};
      attempts.push(request);
      return {...answer,ok:false,error:{kind:mode==='unknown'?'unknown':'conflict',
        message:mode==='processed'?'这条建议已处理。':'状态已变化，请刷新后再确认。'}};
    });
    await client.call('memory.manage',{memoryId:'p1',action:mode==='confirm'?'confirm':'dismiss'},{
      canRetryDismiss:async()=>{
        if(mode==='advanced')client.snapshot={...next,revision:3};
        return mode!=='closed';
      },
    });
    assert.deepEqual(attempts.map(r=>r.expectedRevision),mode==='same'?[1,2]:[1],mode);
    assert.equal(client.busy,false);
    assert.ok(client.error,mode);
  }
});
