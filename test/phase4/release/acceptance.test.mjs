import test from 'node:test';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { ROOT,readJSON } from '../../../tools/phase4/integrity.mjs';
import { checkAcceptance } from '../../../tools/phase4/acceptance.mjs';
test('deferred certificate and unavailable real environments remain incomplete without breaking evidence bookkeeping',()=>{
  const evidence=readJSON(join(ROOT,'evidence/phase4/acceptance.json'));
  evidence.artifact=null;evidence.review={independent:false,complete:false,blockingOpen:null};
  for(const item of evidence.cases)if(['apple_signing','macos15'].includes(item.id)){item.status='not_run';item.sources=[];item.evidence=[];}
  assert.equal(checkAcceptance(evidence).ok,true);
  const r=checkAcceptance(evidence,{gate:true});assert.equal(r.ok,false);assert.equal(r.complete,false);assert.ok(r.errors.some(x=>x.includes('apple_signing')));assert.ok(r.errors.some(x=>x.includes('macos15')));
});
test('renaming every case passed cannot promote offline work or a plan to formal release',()=>{
  const evidence=readJSON(join(ROOT,'evidence/phase4/acceptance.json'));
  for(const item of evidence.cases){item.status='passed';item.sources=['offline'];item.evidence=['docs/phase4/plan.md'];}
  evidence.review={independent:true,complete:true,blockingOpen:0};
  const result=checkAcceptance(evidence,{gate:true});assert.equal(result.ok,false);assert.ok(result.errors.some(x=>x.includes('direct evidence class')));assert.ok(result.errors.some(x=>x.includes('receipt missing')));
});
