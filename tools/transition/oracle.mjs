// Developer-only differential fixture. Run on the frozen pre-transition source.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT } from '../phase4/integrity.mjs';
import { ClientService } from '../../src/client/service.mjs';
import { FIELDS, INTERNAL, canonical } from '../../src/client/schema.mjs';
import { bindingKey } from '../../src/contracts.js';

const baseline='6841d0f36b2f970dd368edea84c5d41e227f8573';
for (const path of JSON.parse(readFileSync(join(ROOT,'config/phase3-assets.json'))).reviewedSources) {
  assert.deepEqual(readFileSync(join(ROOT,path)),execFileSync('git',['show',baseline+':'+path],{cwd:ROOT}));
}
const now=1710000000000;
const binding={platform:'feishu',tenantId:'组织',appId:'cli_🧭',userOpenId:'ou_a',configInstance:'line\n"\u2028'};
const value={params:{'10':'ten','2':'two','𐀀':1,'Ｘ':'Ａ',a:[null,false,0,'e\u0301','中\n"']},method:'test'};
const sha=createHash('sha256').update(JSON.stringify(canonical(value))).digest('hex');
const fixture={baseline,now,binding,key:bindingKey(binding),value,sha,admission:{},sequence:[]};
const block=()=>{throw Error('External calls forbidden')};
mkdirSync(join(ROOT,'.local'),{recursive:true,mode:0o700});
async function run(steps,sequence=false) {
  const dataDir=mkdtempSync(join(ROOT,'.local/oracle-'));
  const events=[];
  const c=new ClientService({dataDir,cliPath:join(dataDir,'disabled'),environment:{},runner:block,registrationRequest:block,
    now:()=>now,adapterFactory:()=>({}),agentAdapterFactory:()=>({}),onState:s=>events.push(s.revision)});
  try {
    if(sequence) {
      fixture.snapshot=JSON.parse(JSON.stringify(c.snapshot()));
      assert.equal(fixture.snapshot.runtime.nodeVersion,'v24.18.0');
      fixture.snapshot.agent.focus.version='fixture-id';
    }
    for (const [method,params={},requestId=method,revision=c.revision] of steps) {
      const request={method,params,requestId,expectedRevision:revision};
      const r=await c.handle(request,{internal:INTERNAL.has(method)});
      const expected=[r.ok,r.revision,r.error?.kind??null,r.duplicate===true,events.splice(0)];
      if(sequence) fixture.sequence.push({request,expected});
      else fixture.admission[method]=expected;
    }
  } finally {
    await c.shutdown();
    rmSync(dataDir,{recursive:true});
  }
}
for(const method of Object.keys(FIELDS))await run([[method]]);
await run([['snapshot'],['runtime.startup'],['runtime.startup'],['native.modelChanged',{model:null}],
 ['preferences.save',{appearance:'dark',defaultMarker:true,automaticUpdates:false},'pref'],
 ['preferences.save',{automaticUpdates:false,defaultMarker:true,appearance:'dark'},'pref',0],
 ['preferences.save',{defaultMarker:true,appearance:'light'},'pref'],
 ['runtime.pause',{paused:false},'old',0],['runtime.pause',{paused:false},'resume'],
 ['runtime.sleep'],['runtime.prepareUpdate',{},'busy'],['runtime.wake'],['runtime.pause',{paused:true}],
 ['runtime.prepareUpdate'],['runtime.pause',{paused:false},'race'],['snapshot',{},'after'],['runtime.shutdown']],true);
process.stdout.write(JSON.stringify(fixture,null,2)+'\n');
