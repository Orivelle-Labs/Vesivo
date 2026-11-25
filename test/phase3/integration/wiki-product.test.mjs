import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {ClientService} from '../../../src/client/service.mjs';
import {fixtureAdapter,syntheticScopes,isolatedDirectory,ok,deferred} from '../../phase2/fixtures.mjs';
const sourceUrl='https://fixture.feishu.cn/wiki/wikiNodeFixture01';
const resolved={documentId:'actualDocFixture01',sourceUrl,sourceType:'wiki',nodeToken:'wikiNodeFixture01',title:'Selected fixture'};
async function harness(t,{scopes=[...syntheticScopes,'wiki:node:read'],resolver,runner}={}){
 const fixture=fixtureAdapter({scopes});let calls=0,models=0;
 const adapter={resolveWiki:async args=>{calls++;return resolver?resolver(args):ok({...resolved});}};
 const dataDir=isolatedDirectory(t,'wiki-product');const service=new ClientService({dataDir,environment:syntheticRuntimeEnvironment(dataDir),cliPath:'/fixture/managed/cli',adapterFactory:fixture.factory,agentAdapterFactory:()=>adapter,runner,modelClient:{complete:async()=>{models++;throw Error('Metadata must never call a model');}}});
 service.driver.configuredDpop=()=> 'required';t.after(()=>service.shutdown());
 const call=(method,params={},extra={})=>service.handle({requestId:randomUUID(),method,params,expectedRevision:service.revision,...extra});
 assert.equal((await call('connection.prepare',{acceptIndependentStorage:true})).ok,true);assert.equal((await call('connection.start',{mode:'restore'})).ok,true);
 if(service.connection.identityState==='awaiting_confirmation')assert.equal((await call('connection.confirmIdentity')).ok,true);
 return {service,fixture,call,counts:()=>({metadata:calls,models,reads:fixture.state.reads.length,writes:fixture.state.writes})};
}
test('explicit wiki preparation works while paused, uses only current owner metadata and does not grant disclosure',async t=>{
 const h=await harness(t);const identities=h.fixture.state.identifyCalls;
 const result=await h.call('documents.resolveWiki',{sourceUrl,confirm:true});assert.equal(result.ok,true);assert.deepEqual(result.data,resolved);
 assert.equal(h.fixture.state.identifyCalls,identities+1);assert.deepEqual(h.counts(),{metadata:1,models:0,reads:0,writes:0});
 const s=h.service.snapshot();assert.equal(s.runtime.paused,true);assert.equal(s.agent.enabled,false);assert.equal(s.agent.policies.length,0);assert.equal(s.data.taskCount,0);assert.equal(s.readGrants.length,0);assert.equal(h.service.controllers.size,0);
});
test('wiki preparation requires explicit confirmation, exact parameters and the separate wiki platform grant',async t=>{
 for(const params of [{sourceUrl,confirm:false},{sourceUrl},{sourceUrl,confirm:true,path:'/arbitrary'},{sourceUrl:'https://fixture.feishu.cn/docx/actualDocFixture01',confirm:true}])await t.test(JSON.stringify(params),async t=>{
  const h=await harness(t);const result=await h.call('documents.resolveWiki',params);assert.equal(result.ok,false);assert.equal(h.counts().metadata,0);
 });
 const h=await harness(t,{scopes:[...syntheticScopes,'docx:document:readonly']});const result=await h.call('documents.resolveWiki',{sourceUrl,confirm:true});assert.equal(result.error.kind,'permission');assert.equal(h.counts().metadata,0);
});
test('scope removal or account change during fresh identity verification stops node access',async t=>{
 for(const mode of ['scope_removed','changed_account'])await t.test(mode,async t=>{
  const h=await harness(t);if(mode==='scope_removed')h.fixture.state.scopes=syntheticScopes;else h.fixture.state.identity.userOpenId='ou_other_fixture';
  const result=await h.call('documents.resolveWiki',{sourceUrl,confirm:true});assert.equal(result.ok,false);assert.equal(result.error.kind,mode==='scope_removed'?'permission':'auth');assert.equal(h.counts().metadata,0);
 });
});
test('pause, sleep and disconnect cancel in-flight wiki preparation and suppress late metadata',async t=>{
 for(const mode of ['pause','sleep','disconnect'])await t.test(mode,async t=>{
  const entered=deferred(),release=deferred();let signal;
  const h=await harness(t,{resolver:async args=>{signal=args.signal;entered.resolve();await release.promise;return ok({...resolved});}});
  const request=h.call('documents.resolveWiki',{sourceUrl,confirm:true});await entered.promise;
  let stop;if(mode==='sleep')stop=h.service.handle({requestId:randomUUID(),method:'runtime.sleep',params:{}},{internal:true});else stop=h.call(mode==='pause'?'runtime.pause':'connection.disconnect',mode==='pause'?{paused:true}:{});
  assert.equal(signal.aborted,true);release.resolve();const [result]=await Promise.all([request,stop]);assert.equal(result.ok,false);assert.equal(result.error.kind,'process');assert.equal(h.service.controllers.size,0);assert.equal(h.counts().metadata,1);assert.equal(h.counts().models,0);
 });
});
test('body cleanup waits for tracked wiki preparation and drops its late result',async t=>{
 const entered=deferred(),release=deferred();const h=await harness(t,{resolver:async()=>{entered.resolve();await release.promise;return ok({...resolved});}});
 const request=h.call('documents.resolveWiki',{sourceUrl,confirm:true});await entered.promise;const cleanup=h.call('data.deleteBodies');assert.equal(h.service.maintenance,true);release.resolve();const [result,cleaned]=await Promise.all([request,cleanup]);assert.equal(result.ok,false);assert.equal(cleaned.ok,true);assert.equal(h.service.maintenance,false);assert.equal(h.service.controllers.size,0);assert.equal(h.service.snapshot().runtime.paused,true);
});
test('metadata completion cannot change selected source or retain arbitrary response fields',async t=>{
 const h=await harness(t,{resolver:async()=>ok({...resolved,sourceUrl:'https://fixture.feishu.cn/wiki/differentNode01',raw:'Must not escape'})});const result=await h.call('documents.resolveWiki',{sourceUrl,confirm:true});assert.equal(result.ok,false);assert.equal(result.error.kind,'protocol');
});
test('same request ID cannot repeat node metadata access',async t=>{
 const h=await harness(t);const requestId=randomUUID();const a=await h.call('documents.resolveWiki',{sourceUrl,confirm:true},{requestId});assert.equal(a.ok,true);const b=await h.call('documents.resolveWiki',{sourceUrl,confirm:true},{requestId});assert.equal(b.ok,true);assert.equal(b.duplicate,true);assert.equal(h.counts().metadata,1);
});
test('wiki scope is requested only when its separate capability is explicitly selected',async t=>{
 for(const capability of ['documents','wiki_nodes'])await t.test(capability,async t=>{
  const fixtureScopes=[...syntheticScopes];let requested;let h;
  h=await harness(t,{scopes:fixtureScopes,runner:async({args})=>{requested=args.at(-1).split(' ');h.fixture.state.scopes=requested;return{exitCode:0,stderr:'',stdout:JSON.stringify({event:'authorization_complete',user_open_id:'ou_fixture_owner',granted:requested,missing:[],refresh_token_issued:true})};}});
  const result=await h.call('connection.authorizeTools',{capabilities:[capability],confirm:true});assert.equal(result.ok,true);await h.service.settle();assert.ok(requested.includes(capability==='documents'?'docx:document:readonly':'wiki:node:read'));assert.equal(requested.includes(capability==='documents'?'wiki:node:read':'docx:document:readonly'),false);assert.equal(h.service.snapshot().runtime.paused,true);assert.equal(h.counts().metadata,0);assert.equal(h.counts().models,0);
 });
});
