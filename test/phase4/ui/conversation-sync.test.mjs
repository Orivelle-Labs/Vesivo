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
hook.deregister();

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
  for(const mode of ['same','edited','model','account','setting','session']){
    attempts=[];client.snapshot=initial;next=structuredClone(initial);next.revision=2;
    if(mode==='model')next.model.fingerprint='b'.repeat(64);
    if(mode==='account')next.connection.accountAlias='someone-else';
    if(mode==='setting')next.agent.learning.generation='another';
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
