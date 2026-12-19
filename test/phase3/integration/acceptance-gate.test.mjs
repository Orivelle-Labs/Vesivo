import test from 'node:test';
import assert from 'node:assert/strict';
import { REQUIRED,validateReport } from '../../../tools/phase3/acceptance.mjs';
const report=()=>({schemaVersion:1,phase:3,status:'in_progress',review:{independent:true,complete:true,blockingOpen:0},realVenues:[],actualCalls:{model:0},cases:Object.entries(REQUIRED).map(([id,sources])=>({id,status:'not_run',sources:[],evidence:['docs/phase3/acceptance.md'],observed:'Awaiting the specifically required evidence.'}))});
test('phase-three gate keeps actual model and each actual Feishu scenario mandatory',()=>{
 const r=report();assert.equal(validateReport(r).ok,true);for(const c of r.cases){if(!c.id.endsWith('.real'))Object.assign(c,{status:'passed',sources:REQUIRED[c.id],checkedAt:'2026-11-23T10:00:00Z'});}assert.equal(validateReport(r,{gate:true}).ok,false);r.status='complete';assert.equal(validateReport(r).ok,false);
});
test('claiming fixture sources cannot satisfy core actual scenarios and public records cannot expose private material',()=>{
 const r=report();for(const c of r.cases)Object.assign(c,{status:'passed',sources:['offline'],checkedAt:'2026-11-23T10:00:00Z'});r.actualCalls.model=1;r.realVenues=['p2p','group'];assert.equal(validateReport(r,{gate:true}).ok,false);r.cases[0].evidence=['.local/private.json'];assert.equal(validateReport(r).ok,false);
});
test('complete gate requires both supported places and closed independent review, with no arbitrary exemptions',()=>{
 const r=report();for(const c of r.cases)Object.assign(c,{status:'passed',sources:REQUIRED[c.id],checkedAt:'2026-11-23T10:00:00Z'});r.status='complete';r.actualCalls.model=1;r.actualCalls.codex=1;r.realVenues=['p2p','group'];assert.equal(validateReport(r,{gate:true}).gatePassed,true);r.realVenues=['p2p'];assert.equal(validateReport(r,{gate:true}).ok,false);r.realVenues=['p2p','group'];r.review.blockingOpen=1;assert.equal(validateReport(r,{gate:true}).ok,false);r.cases.push({...r.cases[0]});assert.equal(validateReport(r).ok,false);
});
test('adding local Codex mode cannot be declared accepted from an API call or a scripted protocol fixture',()=>{
 const r=report();for(const c of r.cases)Object.assign(c,{status:'passed',sources:REQUIRED[c.id],checkedAt:'2026-11-23T10:00:00Z'});r.status='complete';r.actualCalls.model=1;r.actualCalls.codex=0;r.realVenues=['p2p','group'];assert.equal(validateReport(r,{gate:true}).ok,false);r.actualCalls.codex=1;r.cases.find(c=>c.id==='model.codex').sources=['offline'];assert.equal(validateReport(r,{gate:true}).ok,false);
});
