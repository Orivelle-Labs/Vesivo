import test from 'node:test';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {resolve} from 'node:path';
import {ClientService} from '../../../src/client/service.mjs';
import {NativeCredentials,NATIVE_CREDENTIAL_TIMEOUT_MS} from '../../../src/client/native-credentials.mjs';
import {syntheticRuntimeEnvironment} from './owned-runtime-fixture.mjs';
import {fixtureAdapter,deferred} from '../../phase2/fixtures.mjs';

const NOW=1800000000000,DEVICE='SYNTHETIC_DELAYED_DEVICE',USER='SYNTHETIC_DELAYED_USER',SECRET='SYNTHETIC_DELAYED_APP_SECRET';
const waiting=()=>JSON.stringify({stage:'awaiting_browser',deviceCode:DEVICE,url:`https://open.feishu.cn/page/cli?user_code=${USER}`,expiresAtMs:NOW-1,intervalSec:5});
const turn=()=>new Promise(done=>setImmediate(done));
async function until(predicate){for(let i=0;i<1000;i++){if(predicate())return;await turn();}assert.fail('Synthetic bridge did not converge');}
function harness(t,{record=waiting(),delayMs=6000,reply=true}={}){
 t.mock.timers.enable({apis:['setTimeout']});
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const dataDir=mkdtempSync(resolve('.local/phase4-test/archive-native-budget-')),attemptId=randomUUID(),sessionId=randomUUID(),secure=new Map([[attemptId,record]]),events=[],fixture=fixtureAdapter({now:()=>NOW});
 const calls={cli:0,registration:0,model:0};let credentials;
 credentials=new NativeCredentials(event=>{events.push(event);assert.equal(event.event,'credential');assert.equal(event.operation,'get');assert.equal(Object.hasOwn(event,'value'),false);if(reply)setTimeout(()=>credentials.receive({requestId:event.requestId,ok:true,...(secure.get(event.attemptId)!==null?{value:secure.get(event.attemptId)}:{})}),delayMs);});
 const service=new ClientService({dataDir,environment:syntheticRuntimeEnvironment(dataDir),cliPath:'/synthetic-managed/lark-cli',now:()=>NOW,adapterFactory:fixture.factory,credentialStore:credentials,runner:async()=>{calls.cli++;assert.fail('No CLI allowed');},registrationRequest:async()=>{calls.registration++;assert.fail('No HTTP allowed');},modelClient:{cancelAll(){},async complete(){calls.model++;assert.fail('No model allowed');}}});
 Object.assign(service.connection,{profile:'vesivo-owned-v1',profileInstance:service.profileInstance,sharedStorageAccepted:false,independentStorageAccepted:true,attemptId,sessionId,creationStarted:true,configState:'recovery_required',oauthState:'cancelled',identityState:'unverified'});service.changed();
 const h={service,credentials,attemptId,sessionId,secure,events,fixture,calls};h.call=(method,params,extra={},options)=>service.handle({requestId:randomUUID(),method,params,expectedRevision:service.revision,...extra},options);h.archive=extra=>h.call('connection.archivePreparation',{attemptId,confirm:true},extra);
 t.after(async()=>{credentials.close();await service.shutdown();rmSync(dataDir,{recursive:true,force:true});t.mock.timers.reset();});return h;
}
function noExternal(h){assert.deepEqual(h.calls,{cli:0,registration:0,model:0});assert.equal(h.fixture.state.identifyCalls,0);assert.equal(h.fixture.state.reads.length,0);assert.equal(h.fixture.state.discoveries.length,0);assert.equal(h.events.every(e=>e.operation==='get'),true);}
function retained(h,record){assert.equal(h.service.connection.attemptId,h.attemptId);assert.equal(h.service.connection.sessionId,h.sessionId);assert.equal(h.secure.get(h.attemptId),record);assert.deepEqual(h.service.persistence.get('preparationArchives',[]),[]);assert.equal(h.service.connection.configState,'recovery_required');assert.equal(h.service.connection.identityState,'unverified');noExternal(h);}

test('archive accepts a real NativeCredentials get reply later than five seconds within its thirty-second contract',async t=>{
 assert.equal(NATIVE_CREDENTIAL_TIMEOUT_MS,30000);const h=harness(t),record=h.secure.get(h.attemptId),logical=h.service.configInstance,profile=h.service.profileInstance;let done=false;
 const archiving=h.archive().then(r=>{done=true;return r;});await until(()=>h.events.length===1);t.mock.timers.tick(5001);await turn();assert.equal(done,false);assert.equal(h.credentials.pending.size,1);assert.equal(h.service.connection.attemptId,h.attemptId);
 t.mock.timers.tick(999);const result=await archiving;assert.equal(result.ok,true,JSON.stringify(result));assert.equal(h.credentials.pending.size,0);assert.equal(h.service.connection.attemptId,null);assert.equal(h.service.configInstance,logical);assert.equal(h.service.profileInstance,profile);assert.equal(h.secure.get(h.attemptId),record);assert.equal(h.service.persistence.get('preparationArchives').length,1);assert.equal(h.service.paused,true);assert.equal(h.service.agent.storage.get('enabled'),false);assert.equal(JSON.stringify(result).includes(DEVICE),false);assert.equal(JSON.stringify(result).includes(USER),false);assert.equal(h.events.length,1);noExternal(h);
});

test('delayed native created, unknown and missing replies still refuse archive and preserve the original safety item',async t=>{
 for(const record of [JSON.stringify({stage:'created',appId:'cli_fixture',appSecret:SECRET}),JSON.stringify({stage:'begin_started',startedAtMs:NOW}),null]){
  await t.test(record===null?'missing':JSON.parse(record).stage,async t=>{const h=harness(t,{record}),archiving=h.archive();await until(()=>h.events.length===1);t.mock.timers.tick(6000);const result=await archiving;assert.equal(result.ok,false);assert.equal(result.error.kind,record?.includes('created')?'permission':'unknown');assert.equal(JSON.stringify(result).includes(SECRET),false);retained(h,record);});
 }
});

test('stale request CAS and state changes during the delayed native read cannot retire the old attempt',async t=>{
 for(const change of ['revision','epoch'])await t.test(change,async t=>{
  const h=harness(t),record=h.secure.get(h.attemptId);assert.equal((await h.archive({expectedRevision:h.service.revision-1})).error.kind,'conflict');assert.deepEqual(h.events,[]);
  const archiving=h.archive();await until(()=>h.events.length===1);const changed=change==='epoch'?await h.call('runtime.pause',{paused:true}):await h.call('runtime.wake',{}, {},{internal:true});assert.equal(changed.ok,true);t.mock.timers.tick(6000);const result=await archiving;assert.equal(result.ok,false);assert.equal(result.error.kind,'conflict');assert.equal(h.credentials.pending.size,0);retained(h,record);
 });
});

test('native get keeps its finite thirty-second timeout while activity convergence still stops at five seconds',async t=>{
 await t.test('native timeout and late reply',async t=>{const h=harness(t,{reply:false}),record=h.secure.get(h.attemptId);let done=false;const archiving=h.archive().then(r=>{done=true;return r;});await until(()=>h.events.length===1);t.mock.timers.tick(29999);await turn();assert.equal(done,false);t.mock.timers.tick(1);const result=await archiving;assert.equal(result.ok,false);assert.equal(result.error.kind,'storage');assert.equal(h.credentials.pending.size,0);assert.equal(h.credentials.receive({requestId:h.events[0].requestId,ok:true,value:record}),false);retained(h,record);});
 await t.test('settle deadline unchanged',async t=>{const h=harness(t),record=h.secure.get(h.attemptId),pending=deferred();h.service.tasks.add(pending.promise);let done=false;try{const archiving=h.archive().then(r=>{done=true;return r;});await turn();t.mock.timers.tick(4999);await turn();assert.equal(done,false);t.mock.timers.tick(1);const result=await archiving;assert.equal(result.ok,false);assert.equal(result.error.kind,'storage');assert.deepEqual(h.events,[]);retained(h,record);}finally{h.service.tasks.delete(pending.promise);pending.resolve();}});
});
