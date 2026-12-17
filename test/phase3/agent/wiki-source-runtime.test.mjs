import { confirmReply } from '../confirm-reply.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { AgentRuntime } from '../../../src/agent/runtime.mjs';
import { DEFAULT_BUDGET, TOOL_NAMES } from '../../../src/agent/schema.mjs';

const NOW=1795400000000,CHAT='oc_wiki_fixture',DOC='docx_fixture_primary',OTHER='docx_fixture_other';
const NODE='wiki_fixture_selected',WIKI=`https://fixture.feishu.cn/wiki/${NODE}`;
const DOCX=`https://fixture.feishu.cn/docx/${DOC}`,OTHER_URL=`https://fixture.feishu.cn/docx/${OTHER}`;
const FOREIGN_WIKI='https://fixture.feishu.cn/wiki/wiki_fixture_unselected';
const tool=(name,args)=>({role:'assistant',content:null,toolCalls:[{id:'fixture_'+name,name,arguments:args}]});
const reply=(text,sourceDocumentIds)=>tool('messages_reply',{chatId:CHAT,text,parentMessageId:null,sourceDocumentIds});
async function harness(t,{sources={[DOC]:WIKI},script=[],readResult,searchResult}={}) {
 const db=new DatabaseSync(':memory:'),state={models:[],reads:[],searches:[],writes:[],bindings:0};let agent;
 const context={accountKey:'a'.repeat(64),verified:true,paused:false,sleeping:false,epoch:0,chats:[{chatId:CHAT,selected:true,selectable:true,paused:false,decision:'allowed',permissionRevision:1,expiresAtMs:NOW+3600000,marker:false,actions:{read_context:true}}],model:{fingerprint:'f'.repeat(64),ready:true,protocol:'codex-app-server',hardOutputTokenLimit:false,requiresReportedUsage:true}};
 const grant={grantId:'fixture_wiki_grant',chatIds:[CHAT],decision:'allowed',expiresAtMs:NOW+3600000,earliestReadSec:NOW/1000-300,maxWindowsPerChat:1,minIntervalMs:1000,usage:[{chatId:CHAT,windowsUsed:1,requestsUsed:1,lastStartedAtMs:NOW}]};
 const messages=[{messageId:'om_wiki_fixture_question',chatId:CHAT,text:'Synthetic question about the selected document.',msgType:'text',source:'peer',eligibleForReply:true,baseline:false,createTimeMs:NOW,firstSeenMs:NOW}];
 const host={context:()=>context,listMessages:()=>structuredClone(messages),readGrants:()=>[grant],readWindow:async()=>assert.fail('No chat read window is available'),assertBinding:async()=>{state.bindings++;},tools:{
  documents_read:async(args,ctx)=>{ctx.assertAuthorized();state.reads.push(args);return readResult?.(args,ctx)??{ok:true,data:{documentId:args.documentId,sourceUrl:ctx.policy.documentSources[args.documentId],text:'Synthetic selected body.',title:'Fixture document'}};},
  documents_search:async(args,ctx)=>{ctx.assertAuthorized();state.searches.push(args);return searchResult?.(args,ctx)??{ok:true,data:{items:args.documentIds.map(documentId=>({documentId,sourceUrl:ctx.policy.documentSources[documentId],title:'Fixture document',excerpt:'Synthetic matched evidence.'}))}};},
  messages_reply:async(args,ctx)=>{ctx.assertAuthorized();state.writes.push({args,authorization:ctx.authorization});return{ok:true,status:'verified',data:{platformMessageId:'om_wiki_fixture_answer'}};},
 }};
 const queue=[...script],model={complete:async request=>{state.models.push(structuredClone(request));const next=queue.shift();return{callId:request.callId,ok:true,modelFingerprint:request.modelFingerprint,message:typeof next==='function'?next(request):next??{role:'assistant',content:'Synthetic result checked.'},usage:{promptTokens:120,completionTokens:30,totalTokens:150}};}};
 agent=new AgentRuntime({db,host,model,now:()=>NOW});t.after(async()=>{await agent.close();db.close();});
 const policy={chatId:CHAT,enabled:true,expiresAtMs:NOW+3500000,readGrantId:grant.grantId,modelConsent:true,actions:['search_documents','reply'],documentIds:Object.keys(sources),documentSources:sources,disclosureDocumentIds:Object.keys(sources),calendarId:null,attendeeIds:[],budget:{...DEFAULT_BUDGET,maxTokens:20000,maxWrites:1}};
 return{agent,db,state,policy,save:async overrides=>{await agent.handle('agent.policy.save',{...policy,...overrides});await agent.settle();},run:async()=>{await agent.handle('agent.configure',{enabled:true});await agent.settle();}};
}

for(const name of ['documents_read','documents_search'])test(`${name} retains the real docx ID and exact original wiki citation through the model loop`,async t=>{
 const args=name==='documents_read'?{documentId:DOC}:{query:'synthetic',documentIds:[DOC]};
 const h=await harness(t,{script:[tool(name,args),request=>{
  const result=JSON.parse(request.messages.find(m=>m.role==='tool').content);
  assert.equal((result.data.items?.[0]??result.data).documentId,DOC);
  assert.equal((result.data.items?.[0]??result.data).sourceUrl,WIKI);
  assert.deepEqual(request.tools.map(x=>x.name),TOOL_NAMES);
  assert.equal(request.tools.some(x=>x.name==='documents.resolveWiki'),false);
  return reply(`Grounded synthetic answer. ${WIKI}`,[DOC]);
 }]});await h.save();await h.run();assert.equal(h.state.writes.length,0);await confirmReply(h.agent);
 const task=h.agent.snapshot().tasks[0],policy=h.agent.snapshot().policies[0];
 assert.notEqual(DOC,NODE);assert.equal(task.status,'completed');assert.equal(h.state.writes.length,1);
 assert.deepEqual(policy.documentIds,[DOC]);assert.deepEqual(policy.documentSources,{[DOC]:WIKI});assert.deepEqual(policy.disclosureDocumentIds,[DOC]);
 assert.equal(task.documentEvidence[DOC].sourceUrl,WIKI);assert.deepEqual(h.state.writes[0].args.sourceDocumentIds,[DOC]);assert.ok(h.state.writes[0].args.text.includes(WIKI));assert.ok(!h.state.writes[0].args.text.includes(DOCX));
});

test('old docx sources retain their existing ID and citation behavior',async t=>{
 const h=await harness(t,{sources:{[DOC]:DOCX},script:[tool('documents_read',{documentId:DOC}),reply(`Synthetic docx answer. ${DOCX}`,[DOC])]});await h.save();await h.run();assert.equal(h.state.writes.length,0);await confirmReply(h.agent);assert.equal(h.agent.snapshot().tasks[0].status,'completed');assert.equal(h.state.writes.length,1);assert.deepEqual(h.state.reads,[{documentId:DOC}]);
});

test('direct docx policy saves retain the original 1-to-160 ID range without attempting a read',async t=>{
 for(const length of [1,160]) {
  const documentId='d'.repeat(length),source=`https://fixture.feishu.cn/docx/${documentId}`;
  const h=await harness(t,{sources:{[documentId]:source}});await h.save();
  const policy=h.agent.snapshot().policies[0];assert.deepEqual(policy.documentIds,[documentId]);assert.equal(policy.documentSources[documentId],source);assert.equal(h.state.models.length,0);assert.equal(h.state.reads.length,0);assert.equal(h.state.searches.length,0);assert.equal(h.state.bindings,0);assert.equal(h.state.writes.length,0);
 }
});

test('a policy permits ten selected objects including one wiki, and rejects two wiki sources or eleven objects',async t=>{
 const sources=Object.fromEntries(Array.from({length:10},(_,i)=>{const id='docx_fixture_limit_'+i;return[id,i===0?WIKI:`https://fixture.feishu.cn/docx/${id}`];}));
 const h=await harness(t,{sources});await h.save();assert.equal(h.agent.snapshot().policies[0].documentIds.length,10);
 await assert.rejects(h.save({documentSources:{...sources,docx_fixture_limit_1:FOREIGN_WIKI}}),/最多.*1/);
 const extra='docx_fixture_limit_10';await assert.rejects(h.save({documentIds:[...Object.keys(sources),extra],documentSources:{...sources,[extra]:`https://fixture.feishu.cn/docx/${extra}`}}));
 assert.equal(h.agent.snapshot().policies[0].version,1);assert.equal(h.state.models.length,0);assert.equal(h.state.bindings,0);
});

test('wiki policy sources require a canonical official URL and exact dictionary keys',async t=>{
 const h=await harness(t);
 for(const source of [WIKI+'/',WIKI+'?share=tracking',WIKI+'#section',WIKI.replace('https:','http:'),WIKI.replace('fixture.feishu.cn','fixture.feishu.cn.evil.test'),WIKI.replace('fixture.feishu.cn','user:secret@fixture.feishu.cn'),WIKI.replace('fixture.feishu.cn','fixture.feishu.cn:8443'),WIKI.replace(NODE,'short'),WIKI.replace(NODE,'x'.repeat(129)),WIKI.replace('/wiki/','/wiki/%2F'),WIKI.replace('fixture.feishu.cn','Fixture.Feishu.cn'),' '+WIKI])await assert.rejects(h.save({documentSources:{[DOC]:source}}));
 await assert.rejects(h.save({documentSources:{[NODE]:WIKI}}));
 await h.save({documentSources:{[DOC]:`https://feishu.cn/wiki/${NODE}`}});
 assert.equal(h.agent.snapshot().policies[0].documentSources[DOC],`https://feishu.cn/wiki/${NODE}`);assert.equal(h.state.models.length,0);
});

const blockedReplies=[
 ['fabricated docx citation',()=>reply(`Wrong alias. ${DOCX}`,[DOC])],
 ['missing source ID',()=>reply(`Source ID omitted. ${WIKI}`,[])],
 ['unselected extra wiki citation',()=>reply(`Extra fabricated source. ${WIKI} ${FOREIGN_WIKI}`,[DOC])],
];
for(const [name,plan]of blockedReplies)test(`read wiki evidence refuses ${name} before any message write`,async t=>{
 const h=await harness(t,{script:[tool('documents_read',{documentId:DOC}),plan()]});await h.save();await h.run();assert.equal(h.agent.snapshot().tasks[0].status,'waiting_owner');assert.equal(h.state.reads.length,1);assert.equal(h.state.writes.length,0);assert.equal(h.agent.snapshot().policies[0].usage.writes,0);
});

test('a model cannot invent an unselected wiki source under an unchanged docx-only policy',async t=>{
 const h=await harness(t,{sources:{[DOC]:DOCX},script:[tool('documents_read',{documentId:DOC}),reply(`Real plus fabricated citation. ${DOCX} ${FOREIGN_WIKI}`,[DOC])]});await h.save();await h.run();assert.equal(h.state.writes.length,0);assert.equal(h.agent.snapshot().tasks[0].status,'waiting_owner');
});

test('permission to read a wiki-backed document does not grant disclosure to the conversation',async t=>{
 const text=`Synthetic answer requiring owner disclosure review. ${WIKI}`;
 const h=await harness(t,{script:[tool('documents_read',{documentId:DOC}),reply(text,[DOC])]});await h.save({disclosureDocumentIds:[]});await h.run();
 const snapshot=h.agent.snapshot();assert.equal(h.state.reads.length,1);assert.equal(h.state.writes.length,0);assert.equal(snapshot.tasks[0].status,'waiting_owner');assert.equal(snapshot.approvals.length,1);assert.equal(snapshot.approvals[0].toolName,'messages_reply');assert.equal(snapshot.approvals[0].arguments.text,text);assert.deepEqual(snapshot.approvals[0].arguments.sourceDocumentIds,[DOC]);
});

test('a reply must list every read object and retain the wiki source alongside docx evidence',async t=>{
 const sources={[DOC]:WIKI,[OTHER]:OTHER_URL};
 for(const includeWiki of [false,true])await t.test(includeWiki?'all sources':'wiki omitted',async t=>{
  const h=await harness(t,{sources,script:[tool('documents_search',{query:'synthetic',documentIds:[DOC,OTHER]}),reply(`Combined answer. ${OTHER_URL}${includeWiki?' '+WIKI:''}`,includeWiki?[DOC,OTHER]:[OTHER])]});await h.save();await h.run();if(includeWiki)await confirmReply(h.agent);assert.equal(h.state.writes.length,includeWiki?1:0);assert.equal(h.agent.snapshot().tasks[0].status,includeWiki?'completed':'waiting_owner');
 });
});

for(const name of ['documents_read','documents_search'])test(`${name} rejects a mismatched wiki source in the host result`,async t=>{
 const args=name==='documents_read'?{documentId:DOC}:{query:'synthetic',documentIds:[DOC]};
 const h=await harness(t,{script:[tool(name,args),reply(`Must not send. ${WIKI}`,[DOC])],readResult:()=>({ok:true,data:{documentId:DOC,sourceUrl:FOREIGN_WIKI,text:'Unbound body.'}}),searchResult:()=>({ok:true,data:{items:[{documentId:DOC,sourceUrl:FOREIGN_WIKI,excerpt:'Unbound excerpt.'}]}})});await h.save();await h.run();assert.equal(h.state.writes.length,0);assert.equal(h.agent.snapshot().tasks[0].status,'waiting_owner');assert.equal(h.state.models.length,1);assert.deepEqual(h.agent.snapshot().tasks[0].documentEvidence,{});
});

test('a wiki node token returned as the body document ID cannot replace the authorized docx object',async t=>{
 const h=await harness(t,{script:[tool('documents_read',{documentId:DOC}),reply(`Must not send. ${WIKI}`,[DOC])],readResult:()=>({ok:true,data:{documentId:NODE,sourceUrl:WIKI,text:'Body under a mismatched ID.'}})});await h.save();await h.run();assert.equal(h.state.writes.length,0);assert.equal(h.state.models.length,1);assert.equal(h.agent.snapshot().tasks[0].status,'waiting_owner');assert.deepEqual(h.agent.snapshot().tasks[0].documentEvidence,{});
});
