import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { componentScript } from './component-script-fixture.mjs';

const {descriptor}=parse(readFileSync(new URL('../../../client/pages/SettingsPage.vue',import.meta.url),'utf8'));
const numbers=(n,unknownCount=n)=>({messageCount:n,bodyCount:n,operationCount:n,unknownCount});
const connection={accountAlias:'owner',sessionId:'login'};

function setup(t) {
  const calls=[];
  const client=vue.reactive({
    snapshot:{connection:{...connection},data:{...numbers(25,3),counts:{
      total:numbers(13000,3),period:numbers(6,1),periodStartMs:123,
    }}},
    busy:false,isPending:method=>method==='data.resetCounts' && client.busy,
    now:Date.now(),
    call(method,params,{isCurrent}) {
      client.busy=true;
      return new Promise(resolve=>calls.push({method,params,isCurrent,finish:(snapshot)=>{
        client.busy=false;
        if (snapshot && isCurrent())client.snapshot=snapshot;
        resolve(snapshot);
      }}));
    },
  });
  const modules={vue,'../stores/client':{useClientStore:()=>client}};
  for (const name of ['ChoiceMenu','DialogHeader','Icon','Modal','ModelSettings','UpdatePanel']) modules['../components/'+name+'.vue']={default:()=>null};
  const component=componentScript(descriptor,modules),scope=vue.effectScope();
  const ui=scope.run(()=>component.setup({}, {expose(){}}));
  t.after(()=>scope.stop());
  return {client,calls,ui,scope};
}

test('settings compact decimal counts promote rounding carries without turning missing values into zeros',t=>{
  const {ui}=setup(t);
  for (const [n,expected] of [
    [undefined,'—'],[null,'—'],[-1,'—'],[NaN,'—'],['','—'],['-1','—'],['1e5','—'],['1.1','—'],
    [0,'0'],[999,'999'],[1000,'1k'],[1050,'1.1k'],
    [12499,'12.5k'],[999949,'999.9k'],[999950,'1M'],[1000000,'1M'],[1234567,'1.2M'],
    [999950000,'1G'],[1e9,'1G'],[1e12,'1T'],[1e15,'1P'],[1e18,'1E'],
  ]) assert.equal(ui.formatCount(n).short,expected,String(n));
});

test('large decimal strings keep their last digit in exact labels and at the P to E threshold',t=>{
  const {ui,client}=setup(t);
  client.snapshot.data.counts.total={
    messageCount:'9007199254740993',bodyCount:'999949999999999999',
    operationCount:'999950000000000000',unknownCount:'9223372036854775807',
  };
  assert.deepEqual(ui.countRows.value.map(({short,exact})=>[short,exact]),[
    ['9P','9,007,199,254,740,993'],['999.9P','999,949,999,999,999,999'],
    ['1E','999,950,000,000,000,000'],['9.2E','9,223,372,036,854,775,807'],
  ]);
  assert.equal(ui.shownPending.value,9223372036854775807n);
  ui.scope.value='period';
  client.snapshot.data.counts.period.messageCount='9223372036854775806';
  assert.equal(ui.countRows.value[0].exact,'9,223,372,036,854,775,806');
  assert.equal(ui.shownPending.value,1n);
});

test('the selected scope follows the reset receipt while stored records and real outstanding results remain',async t=>{
  const {client,calls,ui}=setup(t);
  assert.deepEqual(ui.displayed.value,numbers(13000,3));
  ui.scope.value='period';
  assert.deepEqual(ui.displayed.value,numbers(6,1));
  assert.equal(ui.countStart.value,123);
  ui.openDialog('reset-counts');
  assert.equal(ui.dialogKind.value,'reset-counts');
  ui.closeDialog(false);
  assert.equal(ui.dialogKind.value,'reset-counts');
  await ui.confirm();
  assert.equal(calls.length,0);
  ui.openDialog('reset-counts');
  const pending=ui.confirm();
  await ui.confirm();
  ui.closeDialog(false);
  assert.equal(ui.dialog.value,'reset-counts');
  assert.equal(calls.length,1);
  assert.equal(calls[0].method,'data.resetCounts');
  assert.deepEqual(calls[0].params,{confirm:'RESET_DATA_COUNTS'});
  assert.deepEqual(ui.displayed.value,numbers(6,1));
  calls[0].finish({connection:{...connection},data:{...numbers(25,3),counts:{
    total:numbers(0),period:numbers(0),periodStartMs:456,resetAtMs:456,
  }}});
  await pending;
  assert.equal(ui.scope.value,'period');
  assert.equal(ui.dialog.value,null);
  assert.equal(ui.countStart.value,456);
  assert.deepEqual(ui.displayed.value,numbers(0));
  ui.scope.value='total';
  assert.deepEqual(ui.displayed.value,numbers(0));
  assert.equal(ui.pending.value,3);
  assert.equal(client.snapshot.data.messageCount,25);
  assert.equal(ui.resetDone.value,true);
  client.now=Date.now()+5000;
  assert.equal(ui.resetDone.value,false);
});

test('old clients, sign-out and a lost counter snapshot cannot reset or keep showing a prior period',async t=>{
  const {client,ui,calls}=setup(t);
  client.snapshot.connection.accountAlias=null;
  assert.equal(ui.canReset.value,false);
  ui.openDialog('reset-counts');
  await ui.confirm();
  client.snapshot.connection.accountAlias='owner';
  ui.scope.value='period';
  ui.openDialog('reset-counts');
  delete client.snapshot.data.counts;
  assert.equal(ui.dialog.value,null);
  assert.equal(ui.scope.value,'total');
  assert.deepEqual(ui.displayed.value,numbers(25,3));
  assert.equal(ui.canReset.value,false);
  ui.openDialog('reset-counts');
  await ui.confirm();
  assert.equal(calls.length,0);
});

test('failed resets retain the old counts and late replies cannot report success across sessions or pages',async t=>{
  for(const change of ['sessionId','accountAlias','page']){
    const {client,calls,ui,scope}=setup(t);
    ui.openDialog('reset-counts');
    const failed=ui.confirm();
    calls[0].finish(undefined);await failed;
    assert.equal(ui.resetFailed.value,true);
    assert.equal(ui.dialog.value,'reset-counts');
    assert.deepEqual(ui.displayed.value,numbers(13000,3));
    const retry=ui.confirm();
    if(change==='page')scope.stop();
    else client.snapshot.connection[change]='other';
    assert.equal(ui.dialog.value,null);
    if(change!=='page')assert.equal(calls[1].isCurrent(),false);
    calls[1].finish({connection:{...connection},data:{...numbers(25,3),counts:{total:numbers(0),period:numbers(0),periodStartMs:456,resetAtMs:456}}});
    await retry;
    if(change!=='page')assert.deepEqual(ui.displayed.value,numbers(13000,3));
    assert.equal(ui.resetDone.value,false);
  }
});
