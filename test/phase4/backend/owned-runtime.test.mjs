import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID,createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { readFileSync,writeFileSync,existsSync,rmSync,statSync,readdirSync,mkdirSync } from 'node:fs';
import { FeishuCli,cliEnvironment,externalRuntimePaths,externalRuntimeState } from '../../../src/cli/adapter.js';
import { ClientService } from '../../../src/client/service.mjs';
import { ConnectionDriver } from '../../../src/client/connection.mjs';
import { syntheticRuntimeEnvironment } from './owned-runtime-fixture.mjs';
import { isolatedDirectory,fixtureAdapter } from '../../phase2/fixtures.mjs';
import { seedUpgradeFixture,upgradeFixtureContext,snapshotUpgradeFixture,compareIndependentUpgradeSnapshots,compareUpgradeSnapshots } from './upgrade-fixture.mjs';

test('owned CLI environment strips host credentials/config and fails before runner without native capability',async t=>{
 const dataDir=isolatedDirectory(t,'owned-env'),environment=syntheticRuntimeEnvironment(dataDir),paths=externalRuntimePaths(dataDir,'feishu');let calls=0;
 const poisoned={...environment,PATH:'/synthetic/host/bin',HTTP_PROXY:'http://synthetic.invalid',SSL_CERT_FILE:'/synthetic/host/ca.pem',NODE_OPTIONS:'--import /synthetic/host.mjs',CODEX_HOME:'/synthetic/host/.codex',LARKSUITE_CLI_APP_SECRET:'synthetic-secret',OPENCLAW_HOME:'/synthetic/host/openclaw'};
 const env=cliEnvironment(paths.config,poisoned);assert.equal(env.HOME,paths.home);assert.equal(env.LARKSUITE_CLI_CONFIG_DIR,paths.config);assert.equal(env.PATH,'/usr/bin:/bin');assert.equal(env.LARKSUITE_CLI_NO_SKILLS_NOTIFIER,'1');assert.equal(env.LARKSUITE_CLI_NO_UPDATE_NOTIFIER,'1');
 assert.doesNotMatch(JSON.stringify(env),/synthetic-secret|synthetic\.invalid|host\.mjs|\/host/);for(const key of ['HTTP_PROXY','SSL_CERT_FILE','NODE_OPTIONS','CODEX_HOME','OPENCLAW_HOME','LARKSUITE_CLI_APP_SECRET'])assert.equal(Object.hasOwn(env,key),false);
 for(const source of [{},{...environment,VESIVO_EXTERNAL_PROFILE:'unknown'},{...environment,HOME:'/synthetic/host'}]){
  assert.equal(externalRuntimeState(dataDir,source).state,'blocked');const adapter=new FeishuCli({binaryPath:'/synthetic/managed/cli',configDir:paths.config,configInstance:'synthetic',environment:source,runner:async()=>{calls++;throw Error('Must not run');}});
  assert.equal((await adapter.authStatus()).kind,'unsupported');assert.throws(()=>cliEnvironment(join(dataDir,'lark-config'),source));
 }
 let credentials=0,registration=0;const driver=new ConnectionDriver({cliPath:'/synthetic/managed/cli',configDir:paths.config,environment:{},credentialStore:{get:async()=>{credentials++;}},request:async()=>{registration++;},runner:async()=>{calls++;}});
 await assert.rejects(driver.createConfiguration({attemptId:randomUUID()}),{kind:'unsupported'});assert.deepEqual({calls,credentials,registration},{calls:0,credentials:0,registration:0});
});

test('legacy shared connection becomes an independent reconnect without touching credentials, unknown freezes or history',async t=>{
 const run='owned-'+randomUUID();await seedUpgradeFixture(run,{now:1800000000000});const {dir,data}=upgradeFixtureContext(run);t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const before=snapshotUpgradeFixture(run,'before').snapshot,legacyConfig=readFileSync(join(data,'lark-config/config.json')),hash=b=>createHash('sha256').update(b).digest('hex');let calls=0,credentials=0;
 let service=new ClientService({dataDir:data,cliPath:'/synthetic/managed/cli',environment:syntheticRuntimeEnvironment(data),runner:async()=>{calls++;throw Error('Must not run');},credentialStore:{get:async()=>{credentials++;throw Error('Must not read old vault');}}});
 const snapshot=service.snapshot(),newInstance=service.configInstance;assert.equal(snapshot.runtime.externalProfile.state,'ready');assert.equal(snapshot.connection.profile,'reconnect-required');assert.equal(snapshot.connection.readReady,false);assert.equal(snapshot.connection.sharedStorageAccepted,false);assert.equal(snapshot.connection.independentStorageAccepted,false);assert.equal(snapshot.autonomousEnabled,false);assert.equal(snapshot.writesEnabled,false);assert.equal(service.agentContext().verified,false);assert.equal(snapshot.connection.attemptId,null);
 const oldInstance=JSON.parse(before.databaseContents.client.settings.find(r=>r.key==='configInstance').value);assert.equal(newInstance,oldInstance);const profileInstance=service.profileInstance;assert.notEqual(profileInstance,oldInstance);assert.equal(service.persistence.get('legacySharedConfigInstance'),oldInstance);assert.equal(service.activeKey,JSON.parse(before.databaseContents.client.settings.find(r=>r.key==='activeKey').value));assert.equal(snapshot.runtime.paused,true);assert.equal(snapshot.agent.enabled,false);assert.equal(snapshot.agent.tasks.length,4);assert.equal(snapshot.agent.policies[0].reservedTokens,6341);
 await service.shutdown();const after=snapshotUpgradeFixture(run,'after').snapshot;assert.equal(compareUpgradeSnapshots(before,after).ok,false,'old comparison must not silently allow the new transition');assert.deepEqual(compareIndependentUpgradeSnapshots(before,after).errors,[]);assert.equal(hash(readFileSync(join(data,'lark-config/config.json'))),hash(legacyConfig));assert.equal(existsSync(join(data,'external/v1/feishu/config/config.json')),false);
 const tampered=structuredClone(after);tampered.databaseContents.client.agent_calls.find(row=>row.reserved_tokens>0).reserved_tokens=0;assert.equal(compareIndependentUpgradeSnapshots(before,tampered).ok,false);
 const binding=JSON.parse(before.databaseContents.client.accounts[0].binding_json),platform=fixtureAdapter({identity:binding});service=new ClientService({dataDir:data,cliPath:'/synthetic/managed/cli',environment:syntheticRuntimeEnvironment(data),adapterFactory:platform.factory,connectionDriver:{async requireDpop(){return{ok:true};}},runner:async()=>{calls++;throw Error('Must not run');}});assert.equal(service.configInstance,newInstance);assert.equal(service.profileInstance,profileInstance);
 const call=(method,params)=>service.handle({requestId:randomUUID(),method,params,expectedRevision:service.revision});const rejected=await call('connection.start',{mode:'restore'});assert.equal(rejected.ok,false);assert.equal(rejected.error.kind,'permission');assert.equal((await call('connection.prepare',{acceptIndependentStorage:true})).ok,true);await call('connection.start',{mode:'restore'});assert.equal(service.snapshot().connection.identityState,'awaiting_confirmation');assert.equal(service.snapshot().connection.readReady,false);assert.equal((await call('connection.confirmIdentity',{})).ok,true);assert.equal(service.activeKey,before.databaseContents.client.accounts[0].account_key);assert.equal(service.snapshot().agent.tasks.length,4);assert.equal(service.snapshot().agent.policies[0].reservedTokens,6341);assert.equal(service.snapshot().agent.policies[0].revoked,true);assert.equal(service.snapshot().readGrants[0].decision,'revoked');assert.equal(service.snapshot().autonomousEnabled,false);
 await service.shutdown();assert.deepEqual({calls,credentials},{calls:0,credentials:0});
});

test('independent connection requires current capability and explicit new consent; old prepare arguments are rejected',async t=>{
 const dataDir=isolatedDirectory(t,'owned-prepare');let calls=0;
 let service=new ClientService({dataDir,cliPath:'/synthetic/managed/cli',environment:{},runner:async()=>{calls++;throw Error('Must not run');}});
 const call=(method,params)=>service.handle({requestId:randomUUID(),method,params,expectedRevision:service.revision});
 assert.equal((await call('connection.prepare',{acceptIndependentStorage:true})).error.kind,'unsupported');assert.equal(service.snapshot().runtime.externalProfile.state,'blocked');await service.shutdown();
 service=new ClientService({dataDir,cliPath:'/synthetic/managed/cli',environment:syntheticRuntimeEnvironment(dataDir),runner:async()=>{calls++;throw Error('Must not run');}});
 assert.equal((await call('connection.prepare',{acceptSharedStorage:true})).error.kind,'validation');assert.equal((await call('connection.prepare',{acceptIndependentStorage:false})).error.kind,'permission');assert.equal((await call('connection.prepare',{acceptIndependentStorage:true})).ok,true);assert.equal(service.snapshot().connection.independentStorageAccepted,true);assert.equal(service.snapshot().connection.sharedStorageAccepted,false);assert.equal(service.snapshot().connection.readReady,false);assert.equal(calls,0);await service.shutdown();
});

test('local clearing removes owned Feishu credentials and erase keeps only the active Node directory skeleton',async t=>{
 for(const erase of [false,true]){
  const dataDir=isolatedDirectory(t,'owned-clear'),environment=syntheticRuntimeEnvironment(dataDir);let calls=0;
  const service=new ClientService({dataDir,cliPath:'/synthetic/managed/cli',environment,runner:async()=>{calls++;throw Error('Must not run during clear');}}),oldInstance=service.configInstance,feishu=externalRuntimePaths(dataDir,'feishu'),node=externalRuntimePaths(dataDir,'node');
  const secret=join(feishu.home,'synthetic-secret');writeFileSync(secret,'SYNTHETIC_ONLY',{mode:0o600});writeFileSync(join(feishu.config,'config.json'),'{}',{mode:0o600});
  const nodeFile=join(node.home,'synthetic-cache');writeFileSync(nodeFile,'SYNTHETIC_ONLY',{mode:0o600});writeFileSync(join(node.cwd,'scratch'),'SYNTHETIC_ONLY',{mode:0o600});const cwdInode=statSync(node.cwd).ino;
  const legacy=join(dataDir,'lark-config');mkdirSync(legacy,{mode:0o700});writeFileSync(join(legacy,'config.json'),'SYNTHETIC_LEGACY_ONLY',{mode:0o600});
  const method=erase?'data.eraseAll':'data.clearConfiguration',confirm=erase?'ERASE_ALL_LOCAL_DATA':'CLEAR_LOCAL_CONFIGURATION';const reply=await service.handle({requestId:randomUUID(),method,params:{confirm},expectedRevision:service.revision});assert.equal(reply.ok,true,JSON.stringify(reply));
  assert.equal(existsSync(secret),false);assert.equal(existsSync(join(feishu.config,'config.json')),false);assert.equal(readFileSync(join(legacy,'config.json'),'utf8'),'SYNTHETIC_LEGACY_ONLY');if(erase)assert.notEqual(service.configInstance,oldInstance);else assert.equal(service.configInstance,oldInstance);assert.equal(service.snapshot().connection.independentStorageAccepted,false);assert.equal(service.snapshot().connection.readReady,false);assert.equal(calls,0);
  assert.equal(statSync(node.cwd).ino,cwdInode);if(erase){assert.equal(existsSync(nodeFile),false);assert.deepEqual(readdirSync(node.cwd),[]);}else assert.equal(existsSync(nodeFile),true);
  await service.shutdown();
 }
});

test('only eraseAll removes archived shared connection rows after migration; ordinary configuration clearing retains history',async t=>{
 for(const erase of [false,true]){
  const run='owned-erase-legacy-'+randomUUID();await seedUpgradeFixture(run,{now:1800000000000});const {dir,data}=upgradeFixtureContext(run);t.after(()=>rmSync(dir,{recursive:true,force:true}));let calls=0;
  const service=new ClientService({dataDir:data,cliPath:'/synthetic/managed/cli',environment:syntheticRuntimeEnvironment(data),runner:async()=>{calls++;throw Error('No SDK during local erase');},credentialStore:{get:async()=>{calls++;throw Error('No vault during local erase');}}});
  const legacy=service.persistence.get('legacySharedConnection'),instance=service.persistence.get('legacySharedConfigInstance');assert.equal(typeof legacy,'object');assert.equal(typeof instance,'string');
  const reply=await service.handle({requestId:randomUUID(),method:erase?'data.eraseAll':'data.clearConfiguration',params:{confirm:erase?'ERASE_ALL_LOCAL_DATA':'CLEAR_LOCAL_CONFIGURATION'},expectedRevision:service.revision});assert.equal(reply.ok,true,JSON.stringify(reply));
  assert.deepEqual(service.persistence.get('legacySharedConnection',null),erase?null:legacy);assert.equal(service.persistence.get('legacySharedConfigInstance',null),erase?null:instance);assert.equal(calls,0);await service.shutdown();
 }
});

test('required DPoP is fixed with the official local command and read back before OAuth; failures never downgrade or retry',async t=>{
 const dataDir=isolatedDirectory(t,'required-dpop'),environment=syntheticRuntimeEnvironment(dataDir),paths=externalRuntimePaths(dataDir,'feishu'),file=join(paths.config,'config.json'),calls=[];
 const seed=()=>writeFileSync(file,JSON.stringify({apps:[{name:'vesivo',appId:'cli_fixture',dpopMode:'preferred'}]}),{mode:0o600});seed();let behavior='write';
 const driver=new ConnectionDriver({cliPath:'/synthetic/managed/cli',configDir:paths.config,environment,runner:async request=>{calls.push(request.args);if(request.args[0]==='config'){assert.deepEqual(request.args,['config','set','dpop','required']);if(behavior==='write'){const c=JSON.parse(readFileSync(file,'utf8'));c.apps[0].dpopMode='required';writeFileSync(file,JSON.stringify(c),{mode:0o600});}return{exitCode:behavior==='fail'?1:0};}return{exitCode:0,stdout:JSON.stringify({verification_url:'https://accounts.feishu.cn/oauth/fixture',device_code:'synthetic-device',expires_in:60})};}});
 assert.equal((await driver.requireDpop(undefined,{checkOnly:true})).subtype,'dpop_required');
 assert.deepEqual(calls,[]);assert.equal(driver.configuredDpop(),'preferred');
 assert.equal((await driver.beginLogin()).type,'pending');assert.deepEqual(calls.map(args=>args[0]),['config','auth']);assert.equal(driver.configuredDpop(),'required');
 for(const mode of ['fail','no-save']){seed();behavior=mode;calls.length=0;const result=await driver.beginLogin();assert.equal(result.ok,false);assert.equal(result.subtype,'dpop_required');assert.deepEqual(calls,[['config','set','dpop','required']]);await new Promise(r=>setImmediate(r));assert.equal(calls.length,1);}
 writeFileSync(file,'x'.repeat(262145),{mode:0o600});calls.length=0;assert.equal((await driver.requireDpop()).ok,false);assert.equal(calls.length,0);
});

test('a replaced owned configuration FIFO fails within the process bound before runner or vault access',t=>{
 const dataDir=isolatedDirectory(t,'owned-config-fifo'),environment=syntheticRuntimeEnvironment(dataDir),paths=externalRuntimePaths(dataDir,'feishu'),file=join(paths.config,'config.json');
 const made=spawnSync('/usr/bin/mkfifo',[file],{encoding:'utf8',timeout:2000});assert.equal(made.status,0,made.stderr);
 const moduleURL=new URL('../../../src/client/connection.mjs',import.meta.url).href;
 const script=`import {ConnectionDriver} from ${JSON.stringify(moduleURL)};let runner=0,vault=0;const driver=new ConnectionDriver({cliPath:'/synthetic/managed/cli',configDir:${JSON.stringify(paths.config)},environment:${JSON.stringify(environment)},runner:async()=>{runner++;throw Error('Must not run');},credentialStore:{get:async()=>{vault++;throw Error('Must not read');}}});const result=await driver.beginLogin();process.stdout.write(JSON.stringify({result,runner,vault}));`;
 const child=spawnSync(process.execPath,['--input-type=module','-e',script],{encoding:'utf8',env:{PATH:'/usr/bin:/bin',HOME:externalRuntimePaths(dataDir,'node').home,TMPDIR:externalRuntimePaths(dataDir,'node').tmp},timeout:2000,maxBuffer:4096});
 assert.equal(child.error,undefined,child.error?.message);assert.equal(child.status,0,child.stderr);assert.deepEqual(JSON.parse(child.stdout),{result:{ok:false,kind:'auth',subtype:'dpop_required'},runner:0,vault:0});
});

test('Bearer, missing software key and hardware-provider metadata cannot make an independent connection ready',async t=>{
 for(const metadata of [{tokenType:'Bearer'},{dpopKeyStatus:'missing'},{dpopKeyProvider:'macos-keychain'},{dpopKeySecurityLevel:'L1'}]){
  const dataDir=isolatedDirectory(t,'dpop-readiness'),fixture=fixtureAdapter({identity:metadata});let calls=0;
  const service=new ClientService({dataDir,cliPath:'/synthetic/managed/cli',environment:syntheticRuntimeEnvironment(dataDir),adapterFactory:fixture.factory,connectionDriver:{async requireDpop(){return{ok:true};}},runner:async()=>{calls++;throw Error('No SDK');}});
  const call=(method,params)=>service.handle({requestId:randomUUID(),method,params,expectedRevision:service.revision});await call('connection.prepare',{acceptIndependentStorage:true});await call('connection.start',{mode:'restore'});await service.settle();
  const snapshot=service.snapshot();assert.equal(snapshot.connection.identityState,'unverified');assert.equal(snapshot.connection.oauthState,'needs_authorization');assert.equal(snapshot.connection.readReady,false);assert.equal(snapshot.writesEnabled,false);assert.match(snapshot.connection.reason,/DPoP 软件密钥/);assert.equal(fixture.state.identifyCalls,1);assert.equal(calls,0);await service.shutdown();
 }
});
