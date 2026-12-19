import test from 'node:test';
import assert from 'node:assert/strict';
import { NativeModel,modelReady } from '../../../src/client/native-model.mjs';
const req=()=>({callId:'call-fixture',taskId:'task-fixture',accountKey:'fixture',chatId:'oc_fixture',policyId:'policy-fixture',policyVersion:1,modelFingerprint:'fixture-model',messages:[{role:'user',content:'synthetic task'}],tools:[],maxOutputTokens:100,timeoutMs:1000});
test('provider readiness does not invent a Codex API key or ignore an explicit blocked state',()=>{
 assert.equal(modelReady({keyConfigured:true}),true);
 assert.equal(modelReady({protocol:'openai-chat-completions',ready:false,keyConfigured:true}),false);
 assert.equal(modelReady({protocol:'codex-app-server',keyConfigured:true}),false);
 assert.equal(modelReady({protocol:'codex-app-server',ready:true}),true);
 assert.equal(modelReady({protocol:'codex-app-server',ready:false}),false);
});
test('private model bridge delivers only matching configured results and ignores late/foreign replies',async()=>{
 const events=[];const bridge=new NativeModel(x=>events.push(x));const r=req();const done=bridge.complete(r);
 assert.equal(events[0].event,'model');assert.equal('apiKey' in events[0].request,false);
 assert.equal(bridge.receive({callId:'foreign',ok:true}),false);
 bridge.receive({callId:r.callId,ok:true,modelFingerprint:'old',message:{role:'assistant',content:'late'},usage:{}});
 assert.equal((await done).error.kind,'protocol');assert.equal(bridge.pending.size,0);
 assert.equal(bridge.receive({callId:r.callId,ok:true}),false);bridge.close();
});
test('private model abort propagates cancellation and does not accept a successful late response',async()=>{
 const events=[];const bridge=new NativeModel(x=>events.push(x));const c=new AbortController();const done=bridge.complete(req(),{signal:c.signal});c.abort();
 assert.equal((await done).ok,false);assert.equal(events.at(-1).event,'model_cancel');assert.equal(bridge.pending.size,0);
 assert.equal(bridge.receive({callId:req().callId,ok:true,modelFingerprint:'fixture-model',message:{role:'assistant',content:'late'},usage:{}}),false);bridge.close();
});
test('private model rejects duplicate calls, oversized payloads and raw error messages',async()=>{
 const events=[];const bridge=new NativeModel(x=>events.push(x));const first=bridge.complete(req());assert.equal((await bridge.complete(req())).error.kind,'protocol');
 bridge.receive({callId:req().callId,ok:false,error:{kind:'network',message:'private token must never echo'}});assert.equal((await first).error.message.includes('private'),false);
 const huge={...req(),messages:[{role:'user',content:'x'.repeat(70000)}]};assert.equal((await bridge.complete(huge)).ok,false);assert.equal(events.length,1);bridge.close();
});
