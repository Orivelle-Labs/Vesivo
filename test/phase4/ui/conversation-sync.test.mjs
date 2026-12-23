import test from 'node:test';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import * as Vue from 'vue';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
const { useLocalPage } = await import('../../../client/composables/useLocalPage.ts');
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
  const params={action:'confirm',memoryId:'p',scope:'chat',allowedChatIds:['c'],category:'style',text:'先说结果'};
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
  assert.equal(client.queue.decisions.at(-1).summary,'草稿已过期');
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
  for(mode of ['unread','note','another','version','taken','again','dismiss']){
    client.snapshot=initial;attempts=[];next=structuredClone(initial);next.revision=2;
    next.chats[0].activity.unreadCount=0;
    const row=next.agent.tasks.find(t=>t.taskId===draft.taskId);
    if(mode==='another')row.source.messageIds.push('c');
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
  let next,attempts,resolveMemory;
  mockIPC((command,{request})=>{
    const answer={requestId:request.requestId,revision:2,ok:true};
    if(request.method==='memory.list')return new Promise(done=>{resolveMemory=()=>done({...answer,data:{memories:[],total:0}})});
    if(request.method==='snapshot')return {...answer,data:next};
    assert.equal(request.method,'agent.learning');
    attempts.push(request);
    return {...answer,ok:false,error:{kind:'conflict'}};
  });
  for(const mode of ['same','edited','model','account','setting','session','weekly','weeklyHour']){
    attempts=[];client.snapshot=initial;next=structuredClone(initial);next.revision=2;
    if(mode==='model')next.model.fingerprint='b'.repeat(64);
    if(mode==='account')next.connection.accountAlias='someone-else';
    if(mode==='setting')next.agent.learning.generation='another';
    if(mode==='weekly')next.agent.learning.weekly=true;
    if(mode==='weeklyHour')next.agent.learning.weeklyHour=14;
    if(mode==='session')next.connection.sessionId='another';
    const loading=client.call('memory.list',{offset:0,limit:25});
    assert.equal(client.busy,false);
    await client.saveLearning(params,()=>mode!=='edited');
    assert.deepEqual(attempts.map(r=>r.expectedRevision),mode==='same'?[1,2]:[1]);
    assert.equal(new Set(attempts.map(r=>r.requestId)).size,attempts.length);
    resolveMemory();await loading;
    assert.equal(client.error,'状态已变化，请核对后重试。');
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
      canRetryDelete,onDeleteError:message=>errors.push(message),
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
