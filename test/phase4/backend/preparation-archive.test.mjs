import test from 'node:test';
import assert from 'node:assert/strict';
import {randomUUID,createHash} from 'node:crypto';
import {mkdirSync,mkdtempSync,rmSync,readFileSync,writeFileSync,symlinkSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {ClientService} from '../../../src/client/service.mjs';
import {syntheticRuntimeEnvironment} from './owned-runtime-fixture.mjs';
import {fixtureAdapter,deferred} from '../../phase2/fixtures.mjs';
import {seedUpgradeFixture,upgradeFixtureContext} from './upgrade-fixture.mjs';

const NOW=1800000000000,DEVICE='SYNTHETIC_PRIVATE_DEVICE_ARCHIVE',USER_CODE='SYNTHETIC_PRIVATE_USER_ARCHIVE',SECRET='SYNTHETIC_PRIVATE_APP_SECRET_ARCHIVE';
const waiting=(extra={})=>({stage:'awaiting_browser',deviceCode:DEVICE,url:`https://open.feishu.cn/page/cli?user_code=${USER_CODE}&lpv=1.0.100&ocv=1.0.100&from=cli`,expiresAtMs:NOW-1,intervalSec:5,...extra});
const turn=()=>new Promise(ok=>setImmediate(ok));
async function until(predicate){for(let i=0;i<1000;i++){if(predicate())return;await turn();}assert.fail('Synthetic state did not converge');}
const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
function harness(t,{dataDir,record=JSON.stringify(waiting()),registrationRequest,connectionDriver}={}){
 if(!dataDir){mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});dataDir=mkdtempSync(resolve('.local/phase4-test/preparation-archive-'));}
 const attemptId=randomUUID(),sessionId=randomUUID(),secure=new Map();if(record!==null)secure.set(attemptId,record);
 const calls={get:[],set:[],delete:[],remote:[],cli:[],model:0},fixture=fixtureAdapter({now:()=>NOW});let readOverride;
 const credentialStore={async get(id){calls.get.push(id);return readOverride?readOverride(id):secure.get(id)??null;},async set(id,value){calls.set.push(id);secure.set(id,value);},async delete(id){calls.delete.push(id);secure.delete(id);}};
 const options={dataDir,environment:syntheticRuntimeEnvironment(dataDir),cliPath:'/synthetic/managed/lark-cli',now:()=>NOW,adapterFactory:fixture.factory,credentialStore,
  registrationRequest:async(form,signal)=>{calls.remote.push(form.action);return registrationRequest?registrationRequest(form,signal):form.action==='begin'?{device_code:'SYNTHETIC_NEW_DEVICE',user_code:'SYNTHETIC_NEW_USER',expire_in:600,interval:1}:{error:'access_denied'};},
  runner:async args=>{calls.cli.push(args);assert.fail('No real CLI or local SDK save allowed');},modelClient:{cancelAll(){},async complete(){calls.model++;assert.fail('No model inference allowed');}},...(connectionDriver?{connectionDriver}:{})};
 const h={dataDir,attemptId,sessionId,secure,calls,fixture,credentialStore,options,service:new ClientService(options),setGet:fn=>{readOverride=fn;}};
 h.prepare=()=>{Object.assign(h.service.connection,{profile:'vesivo-owned-v1',profileInstance:h.service.profileInstance,sharedStorageAccepted:false,independentStorageAccepted:true,attemptId,sessionId,creationStarted:true,configState:'recovery_required',oauthState:'cancelled',identityState:'unverified'});h.service.changed();};
 h.prepare();h.request=(method,params,extra={})=>({requestId:randomUUID(),method,params,expectedRevision:h.service.revision,...extra});h.call=(method,params,extra)=>h.service.handle(h.request(method,params,extra));h.archive=(extra={})=>h.call('connection.archivePreparation',{attemptId:h.service.connection.attemptId,confirm:true},extra);
 t.after(async()=>{await h.service.shutdown();rmSync(dataDir,{recursive:true,force:true});});return h;
}
function archiveRows(service){return service.persistence.get('preparationArchives',[]);}
function businessRows(service){return Object.fromEntries(service.db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all().filter(r=>!['settings','requests','agent_settings'].includes(r.name)).map(({name})=>[name,service.db.prepare(`SELECT * FROM "${name}" ORDER BY rowid`).all()]));}
function noExternal(h){assert.deepEqual(h.calls.remote,[]);assert.deepEqual(h.calls.cli,[]);assert.equal(h.calls.model,0);assert.equal(h.fixture.state.identifyCalls,0);assert.equal(h.fixture.state.reads.length,0);assert.equal(h.fixture.state.discoveries.length,0);assert.deepEqual(h.calls.set,[]);assert.deepEqual(h.calls.delete,[]);}

test('local preparation archive preserves secure material, all business rows and API/Codex references including 11200 frozen tokens',async t=>{
 const run='archive-'+randomUUID();await seedUpgradeFixture(run,{now:NOW});const {dir,data}=upgradeFixtureContext(run);t.after(()=>rmSync(dir,{recursive:true,force:true}));const h=harness(t,{dataDir:data}),s=h.service;
 for(const p of s.agent.storage.policies(s.activeKey)){p.reservedTokens=11200;p.usage.modelCalls=1;p.budget={maxModelCalls:8};s.agent.storage.savePolicy(p);}
 s.db.prepare('UPDATE agent_calls SET reserved_tokens=?,usage_json=?').run(11200,JSON.stringify({known:false,reservedTokens:11200}));s.agent.storage.set('enabled',true);s.paused=false;s.persistence.set('paused',false);
 const before=businessRows(s),native=digest(readFileSync(join(data,'native.sqlite'))),key=s.activeKey,logical=s.configInstance,profile=s.profileInstance,budget=s.agent.storage.get('budget'),secure=h.secure.get(h.attemptId);
 const request=h.request('connection.archivePreparation',{attemptId:h.attemptId,confirm:true}),reply=await s.handle(request);assert.equal(reply.ok,true,JSON.stringify(reply));
 assert.deepEqual(businessRows(s),before);assert.equal(s.activeKey,key);assert.equal(s.configInstance,logical);assert.equal(s.profileInstance,profile);assert.equal(digest(readFileSync(join(data,'native.sqlite'))),native);assert.deepEqual(s.agent.storage.get('budget'),budget);assert.equal(s.agent.storage.get('enabled'),false);assert.equal(s.paused,true);assert.equal(s.snapshot().agent.policies[0].reservedTokens,11200);
 assert.equal(s.connection.attemptId,null);assert.equal(s.connection.sessionId,null);assert.equal(Object.hasOwn(s.connection,'creationStarted'),false);assert.equal(s.connection.configState,'missing');assert.equal(s.connection.identityState,'unverified');assert.equal(h.secure.get(h.attemptId),secure);assert.deepEqual(h.calls.get,[h.attemptId]);
 assert.deepEqual(archiveRows(s),[{attemptId:h.attemptId,sessionId:h.sessionId,profile:'vesivo-owned-v1',configState:'recovery_required',oauthState:'cancelled',recoveryStage:'awaiting_browser',archivedAtMs:NOW,remoteOutcome:'unknown'}]);
 for(const material of [DEVICE,USER_CODE,SECRET,'deviceCode','appSecret']){assert.equal(JSON.stringify(reply).includes(material),false);assert.equal(JSON.stringify(archiveRows(s)).includes(material),false);}
 assert.equal((await s.handle(request)).duplicate,true);assert.deepEqual(h.calls.get,[h.attemptId]);noExternal(h);
 await s.shutdown();h.service=new ClientService(h.options);assert.deepEqual(businessRows(h.service),before);assert.equal(archiveRows(h.service).length,1);assert.equal(h.service.connection.attemptId,null);assert.equal(h.service.activeKey,key);assert.equal(h.service.snapshot().agent.policies[0].reservedTokens,11200);assert.equal(h.secure.get(h.attemptId),secure);assert.deepEqual(h.calls.get,[h.attemptId]);noExternal(h);
});

test('archive requires CAS, exact current attempt and explicit consent before reading the secure item',async t=>{
 const h=harness(t);for(const extra of [{expectedRevision:undefined},{expectedRevision:h.service.revision-1}]){const r=await h.archive(extra);assert.equal(r.ok,false);assert.equal(r.error.kind,'conflict');}
 for(const params of [{attemptId:randomUUID(),confirm:true},{attemptId:h.attemptId,confirm:false},{attemptId:h.attemptId},{attemptId:'bad',confirm:true},{attemptId:h.attemptId,confirm:true,startNew:true}])assert.equal((await h.call('connection.archivePreparation',params)).ok,false);
 assert.deepEqual(h.calls.get,[]);assert.equal(h.service.connection.attemptId,h.attemptId);assert.deepEqual(archiveRows(h.service),[]);noExternal(h);
});

test('active, ready, identity-confirmed or unaccepted connections and any saved config entry cannot be archived',async t=>{
 const variants=[{configState:'preparing'},{oauthState:'waiting_browser'},{oauthState:'polling'},{configState:'ready'},{configState:'remote_created_local_pending'},{identityState:'verified'},{identityState:'awaiting_confirmation'},{identityState:'mismatch'},{independentStorageAccepted:false},{profile:'reconnect-required'},{creationStarted:false}];
 for(const variant of variants){const h=harness(t);Object.assign(h.service.connection,variant);const result=await h.archive();assert.equal(result.ok,false,JSON.stringify(variant));assert.deepEqual(h.calls.get,[]);assert.equal(archiveRows(h.service).length,0);noExternal(h);}
 for(const alias of [false,true]){const h=harness(t),file=join(h.service.configDir,'config.json');if(alias)symlinkSync(join(h.dataDir,'nonexistent-target'),file);else writeFileSync(file,'SYNTHETIC_SAVED_CONFIG',{mode:0o600});assert.equal((await h.archive()).ok,false);assert.deepEqual(h.calls.get,[]);noExternal(h);}
});

test('created credentials, unknown begin, missing, malformed and ambiguous recovery items fail closed without leaking or deleting them',async t=>{
 const records=[{stage:'created',appId:'cli_fixture',appSecret:SECRET,createdAtMs:NOW},{...waiting(),appId:'cli_fixture',appSecret:SECRET},{stage:'begin_started',startedAtMs:NOW},{stage:'future'},{...waiting(),deviceCode:'bad\u0000device'},{...waiting(),expiresAtMs:0},{...waiting(),unexpected:SECRET},{...waiting(),url:'https://unrelated.invalid/?secret='+SECRET}];
 for(const record of [...records,'{malformed',null]){const raw=typeof record==='string'?record:record===null?null:JSON.stringify(record),h=harness(t,{record:raw}),result=await h.archive();assert.equal(result.ok,false);assert.equal(h.service.connection.attemptId,h.attemptId);assert.equal(archiveRows(h.service).length,0);assert.equal(h.secure.get(h.attemptId)??null,raw);assert.deepEqual(h.calls.get,[h.attemptId]);assert.equal(JSON.stringify(result).includes(SECRET),false);assert.equal(JSON.stringify(result).includes(DEVICE),false);noExternal(h);}
 const h=harness(t);h.setGet(async()=>{throw Error(SECRET);});const failed=await h.archive();assert.equal(failed.ok,false);assert.equal(failed.error.kind,'storage');assert.equal(JSON.stringify(failed).includes(SECRET),false);noExternal(h);
});

test('a convergence failure or untracked live controller preserves the original attempt before classification',async t=>{
 for(const mode of ['throw','controller']){const h=harness(t),settle=h.service.settle.bind(h.service);if(mode==='throw')h.service.settle=async()=>{throw Error(SECRET);};else h.service.controllers.set('synthetic-unsettled',new AbortController());const failed=await h.archive();assert.equal(failed.ok,false);assert.equal(failed.error.kind,'storage');assert.equal(h.service.connection.attemptId,h.attemptId);assert.equal(archiveRows(h.service).length,0);assert.deepEqual(h.calls.get,[]);assert.equal(h.service.paused,true);assert.equal(h.service.agent.storage.get('enabled'),false);assert.equal(JSON.stringify(failed).includes(SECRET),false);h.service.settle=settle;h.service.controllers.clear();noExternal(h);}
});

test('an unresolved local operation hits a finite archive wait without touching recovery material',async t=>{
 const h=harness(t),pending=deferred();h.service.tasks.add(pending.promise);const started=Date.now();try{const failed=await h.archive();assert.equal(failed.ok,false);assert.equal(failed.error.kind,'storage');assert.ok(Date.now()-started>=4500&&Date.now()-started<8000);assert.equal(h.service.connection.attemptId,h.attemptId);assert.deepEqual(h.calls.get,[]);assert.equal(archiveRows(h.service).length,0);noExternal(h);}finally{pending.resolve();h.service.tasks.delete(pending.promise);}
});

test('a cancelled late poll that returns credentials settles into recoverable created state and cannot be archived or invoke CLI',async t=>{
 const poll=deferred(),h=harness(t,{record:null,registrationRequest:form=>form.action==='begin'?{device_code:DEVICE,user_code:USER_CODE,expire_in:600,interval:1}:poll.promise});
 delete h.service.connection.creationStarted;h.service.connection.attemptId=null;h.service.connection.configState='missing';
 assert.equal((await h.call('connection.start',{mode:'create'})).ok,true);await until(()=>h.calls.remote.includes('poll'));const old=h.service.connection.attemptId;assert.equal((await h.call('connection.cancel',{})).ok,true);
 const archiving=h.archive();await until(()=>h.service.maintenance);poll.resolve({client_id:'cli_fixture',client_secret:SECRET,user_info:{tenant_brand:'feishu'}});const result=await archiving;assert.equal(result.ok,false);assert.equal(result.error.kind,'permission');assert.equal(h.service.connection.attemptId,old);assert.equal(JSON.parse(h.secure.get(old)).stage,'created');assert.deepEqual(h.calls.cli,[]);assert.deepEqual(h.calls.delete,[]);assert.deepEqual(h.calls.remote,['begin','poll']);assert.equal(archiveRows(h.service).length,0);assert.equal(JSON.stringify(result).includes(SECRET),false);
});

test('state changes while classifying fail CAS and do not retire the old attempt',async t=>{
 const h=harness(t),read=deferred();h.setGet(()=>read.promise);const active=h.archive();await until(()=>h.calls.get.length===1);const paused=await h.call('runtime.pause',{paused:true});assert.equal(paused.ok,true);read.resolve(JSON.stringify(waiting()));const result=await active;assert.equal(result.ok,false);assert.equal(result.error.kind,'conflict');assert.equal(h.service.connection.attemptId,h.attemptId);assert.equal(archiveRows(h.service).length,0);noExternal(h);
});

test('only a separate Start creates a fresh attempt; old callbacks and archive replays cannot attach to it',async t=>{
 const callbacks=[],h=harness(t),create=h.service.driver.createConfiguration.bind(h.service.driver);h.service.driver.createConfiguration=async options=>{callbacks.push(options);return{exitCode:5};};
 delete h.service.connection.creationStarted;h.service.connection.attemptId=null;h.service.connection.configState='missing';assert.equal((await h.call('connection.start',{mode:'create'})).ok,true);await h.service.settle();const old=h.service.connection.attemptId;h.secure.set(old,JSON.stringify(waiting()));
 const request=h.request('connection.archivePreparation',{attemptId:old,confirm:true});assert.equal((await h.service.handle(request)).ok,true);assert.deepEqual(h.calls.remote,[]);assert.deepEqual(h.calls.cli,[]);h.service.driver.createConfiguration=create;
 assert.equal((await h.call('connection.start',{mode:'create'})).ok,true);await h.service.settle();const next=h.service.connection.attemptId;assert.notEqual(next,old);assert.deepEqual(h.calls.remote,['begin','poll']);assert.equal(h.secure.has(old),true);assert.equal(JSON.parse(h.secure.get(next)).stage,'awaiting_browser');const before=structuredClone(h.service.connection),ephemeral=structuredClone(h.service.ephemeral),gets=h.calls.get.length;
 callbacks[0].onUrl('https://open.feishu.cn/page/cli?user_code=UNUSABLE_OLD');callbacks[0].onRemoteCreated();assert.deepEqual(h.service.connection,before);assert.deepEqual(h.service.ephemeral,ephemeral);assert.equal((await h.service.handle(request)).ok,false);assert.equal((await h.call('connection.archivePreparation',{attemptId:old,confirm:true})).ok,false);assert.equal(h.calls.get.length,gets);assert.equal(h.service.connection.attemptId,next);assert.equal(archiveRows(h.service).length,1);assert.deepEqual(h.calls.delete,[]);
});


test('explicit thorough erase also removes non-sensitive preparation archive metadata',async t=>{
 const h=harness(t);assert.equal((await h.archive()).ok,true);assert.equal(archiveRows(h.service).length,1);const result=await h.call('data.eraseAll',{confirm:'ERASE_ALL_LOCAL_DATA'});assert.equal(result.ok,true,JSON.stringify(result));assert.equal(archiveRows(h.service).length,0);assert.deepEqual(h.calls.remote,[]);assert.deepEqual(h.calls.cli,[]);
});
