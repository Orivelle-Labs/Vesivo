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
  let failGroup=false;
  mockIPC((command,{request})=>{
    assert.equal(command,'vesivo_call');
    const {params,requestId}=request;
    calls.push(params);
    if(failGroup&&params.chatType==='group')return {requestId,ok:false,error:{kind:'network'}};
    return {requestId,ok:true,data:{page:{items:[],hasMore:!params.pageToken,nextPageToken:params.chatType+'-older'}}};
  });
  const profile='vesivo-owned-v1';
  const snapshot=(at,cursor)=>({
    connection:{accountAlias:'fixture',sessionId:'session-one',identityState:'verified',profile,independentStorageAccepted:true,readReady:true,scopeGranted:['im:chat:read']},
    readGrants:[{automatic:true,decision:'allowed',scope:'global',expiresAtMs:null}],
    runtime:{paused:false,sleeping:false,externalProfile:{profile,state:'ready'},inbox:{lastDiscoveryMs:at,recentIds:{p2p:[],group:['oc_group']},nextPages:{group:cursor}}},
    chats:[{chatId:'oc_group',selected:true,selectable:true,chatType:'group'}],agent:{tasks:[],approvals:[]}
  });
  client.initialized=true;client.snapshot=snapshot(1,'first');await Vue.nextTick();
  assert.deepEqual(calls,[]);
  assert.equal(client.recentChats[0].chatId,'oc_group');assert.equal(client.hasOlderChats,true);
  await client.syncChats(true);
  assert.deepEqual(calls,[{chatType:'group',recent:true,pageToken:'first'}]);
  client.snapshot=snapshot(2,'second');await Vue.nextTick();
  assert.equal(client.hasOlderChats,false,'an automatic refresh cannot rewind user pagination');
  failGroup=true;await client.syncChats();
  assert.match(client.chatSyncError,/群聊/);
  client.snapshot=snapshot(3,'third');await Vue.nextTick();
  assert.equal(client.chatSyncError,'');assert.equal(client.hasOlderChats,true);
  failGroup=false;await client.syncChats(true);
  assert.equal(calls.at(-1).pageToken,'third');
});
