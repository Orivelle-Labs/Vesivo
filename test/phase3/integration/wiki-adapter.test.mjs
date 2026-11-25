import { syntheticRuntimeEnvironment } from '../../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import {AgentFeishuCli,validDocumentSource,wikiSourceNode} from '../../../src/cli/agent-adapter.mjs';
const nodeToken='wikiNodeFixture01', documentId='realDocFixture01';
const sourceUrl=`https://fixture.feishu.cn/wiki/${nodeToken}`;
const node={node_token:nodeToken,obj_token:documentId,obj_type:'docx',node_type:'origin',title:'Selected fixture'};
const reply=data=>({exitCode:0,stdout:JSON.stringify({ok:true,identity:'user',data}),stderr:''});
function setup({wikiNode=node,onCall=()=>{}}={}){
 const calls=[];
 const adapter=new AgentFeishuCli({binaryPath:'/fixture/cli',configDir:'/project/test-data/external/v1/feishu/config',environment:syntheticRuntimeEnvironment('/project/test-data',{prepare:false}),runner:async request=>{
  calls.push(request);await onCall(request,calls.length);
  const path=request.args[2];
  if(path==='/open-apis/wiki/v2/spaces/get_node')return reply({node:wikiNode});
  if(path===`/open-apis/docx/v1/documents/${documentId}`)return reply({document:{document_id:documentId,title:'Selected fixture',revision_id:7}});
  if(path===`/open-apis/docx/v1/documents/${documentId}/raw_content`)return reply({content:'Fixture evidence in the selected document.'});
  throw Error('Unexpected endpoint');
 }});
 return {adapter,calls};
}
test('wiki source syntax rejects alternate destinations and noncanonical node addresses',async t=>{
 assert.equal(wikiSourceNode(sourceUrl),nodeToken);assert.equal(validDocumentSource(documentId,sourceUrl),true);
 for(const bad of ['http://fixture.feishu.cn/wiki/'+nodeToken,'https://fixture.feishu.cn.evil.example/wiki/'+nodeToken,'https://user:pass@fixture.feishu.cn/wiki/'+nodeToken,'https://fixture.feishu.cn:8443/wiki/'+nodeToken,sourceUrl+'?share=hidden',sourceUrl+'#hidden',sourceUrl+'/',sourceUrl.replace(nodeToken,'short'),'https://FIXTURE.feishu.cn/wiki/'+nodeToken,'https://fixture.feishu.cn/wiki/%77ikiNodeFixture01'])await t.test(bad,async()=>{
  assert.equal(wikiSourceNode(bad),null);const {adapter,calls}=setup();assert.equal((await adapter.resolveWiki({sourceUrl:bad})).ok,false);assert.equal(calls.length,0);
 });
});
test('selected wiki resolves a different actual docx token and preserves the original citation',async()=>{
 const {adapter,calls}=setup();let checks=0;const result=await adapter.readDocument({documentId,sourceUrl,assertAuthorized:()=>{checks++;}});
 assert.equal(result.ok,true);assert.equal(result.data.documentId,documentId);assert.equal(result.data.sourceUrl,sourceUrl);assert.equal(result.data.content,'Fixture evidence in the selected document.');assert.equal(result.data.revision,7);
 assert.deepEqual(calls.map(c=>c.args.slice(0,3)),[['api','GET','/open-apis/wiki/v2/spaces/get_node'],['api','GET',`/open-apis/docx/v1/documents/${documentId}`],['api','GET',`/open-apis/docx/v1/documents/${documentId}/raw_content`]]);
 assert.deepEqual(JSON.parse(calls[0].args.at(-1)),{token:nodeToken});assert.ok(calls.every(c=>c.args.includes('user')&&!c.args.includes('--data')));assert.ok(checks>=5);
});
test('direct docx sources retain their two fixed requests and need no wiki lookup',async()=>{
 const {adapter,calls}=setup();const direct=`https://fixture.feishu.cn/docx/${documentId}`;const result=await adapter.readDocument({documentId,sourceUrl:direct});
 assert.equal(result.ok,true);assert.equal(result.data.sourceUrl,direct);assert.equal(calls.length,2);assert.ok(calls.every(c=>!c.args[2].includes('/wiki/')));
});
test('wiki metadata target changes and malformed nodes stop before any docx body request',async t=>{
 for(const [label,change,kind] of [['target drift',{obj_token:'differentDocument01'},'permission'],['node mismatch',{node_token:'differentWikiNode01'},'protocol'],['legacy document',{obj_type:'doc'},'unsupported'],['other object',{obj_type:'sheet'},'unsupported'],['invalid object token',{obj_token:'../escape'},'protocol'],['unknown node type',{node_type:'other'},'protocol'],['missing title',{title:undefined},'protocol']])await t.test(label,async()=>{
  const {adapter,calls}=setup({wikiNode:{...node,...change}});const r=await adapter.readDocument({documentId,sourceUrl});assert.equal(r.ok,false);assert.equal(r.kind,kind);assert.equal(calls.length,1);
 });
});
test('revocation while resolving prevents both metadata result delivery and docx reading',async()=>{
 let authorized=true;const {adapter,calls}=setup({onCall:()=>{authorized=false;}});
 await assert.rejects(adapter.readDocument({documentId,sourceUrl,assertAuthorized:()=>{if(!authorized)throw Error('Revoked');}}),/Revoked/);assert.equal(calls.length,1);
});
test('cancellation while resolving suppresses the late result and stops all following reads',async()=>{
 const controller=new AbortController();const {adapter,calls}=setup({onCall:()=>controller.abort()});
 const r=await adapter.readDocument({documentId,sourceUrl,signal:controller.signal});assert.equal(r.ok,false);assert.equal(r.kind,'process');assert.equal(calls.length,1);
});
test('wiki shortcut is accepted only through its exact selected node and returned docx',async()=>{
 const {adapter,calls}=setup({wikiNode:{...node,node_type:'shortcut'}});const r=await adapter.resolveWiki({sourceUrl});assert.equal(r.ok,true);assert.deepEqual(r.data,{documentId,sourceUrl,sourceType:'wiki',nodeToken,title:'Selected fixture'});assert.equal(calls.length,1);
});
