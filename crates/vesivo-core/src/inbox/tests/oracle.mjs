// Development-only oracle. Run on the frozen pre-transition implementation.
// The shipped worker never loads this file or an interpreter.
import assert from 'node:assert/strict'
import {mkdirSync,mkdtempSync,rmSync,writeFileSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {ClientService} from '../../../../../src/client/service.mjs'
import {syntheticRuntimeEnvironment} from '../../../../../test/phase4/backend/owned-runtime-fixture.mjs'
import {fixtureAdapter,ok,syntheticChats,syntheticMessage} from '../../../../../test/phase2/fixtures.mjs'
const local = fileURLToPath(new URL('../../../../../.local/',import.meta.url))
mkdirSync(local,{recursive:true,mode:0o700})
const dataDir=mkdtempSync(local+'inbox-oracle-')
const base=1795400000000
let clock=base, step=0
const now=()=>clock
const {state,factory}=fixtureAdapter({now,pageSize:2})
const service=new ClientService({dataDir,now,environment:syntheticRuntimeEnvironment(dataDir),cliPath:'/synthetic-managed/lark-cli',
  adapterFactory:factory,connectionDriver:{requireDpop:async()=>({ok:true})}})
const call=async(method,params={})=>{
  const r=await service.handle({method,requestId:'oracle-'+step++,params,expectedRevision:service.revision})
  assert.equal(r.ok,true,JSON.stringify(r.error))
  return r.data
}
try {
  await call('connection.prepare',{acceptIndependentStorage:true})
  await call('connection.start',{mode:'restore'})
  await call('connection.confirmIdentity')
  await call('runtime.pause',{paused:false})
  const discovery=await call('chats.discover',{chatType:'all',recent:true})
  const chatId=syntheticChats[1].chatId
  const grant={scope:'chat',chatIds:[chatId],earliestReadSec:base/1000-60,expiresAtMs:base+600000,
    maxWindowsPerChat:3,maxMessagesPerWindow:20,maxRequestsPerWindow:4,minIntervalMs:1000}
  const {grantId}=(await call('reading.grant',grant)).readGrants[0]
  const message=(id,delta,extra={})=>({...syntheticMessage({id:'om_'+id,chatId,atMs:base+delta,text:'离线 🚀 '+id}),...extra})
  const history=[message('history',-20000)]
  const fresh=[message('system',120,{msgType:'system',sender:{type:'system',id:null}}),message('self',440,{sender:{type:'user',id:'ou_fixture_owner'}}),
    message('member',700,{sender:{type:'user',id:'ou_unknown'}}),message('mention',880,{mentionOpenIds:['ou_fixture_owner']})]
  const pages=[]
  service.adapter.listMessages=async(args)=>{
    const {signal,...request}=args
    const result=await factory({}).listMessages(args)
    pages.push({request,result})
    return result
  }
  const run=()=>call('reading.run',{grantId,chatId})
  state.records.push(...history)
  await run()
  const initial=await call('data.messages',{chatId})
  clock+=2000
  state.records.push(...fresh)
  await run()
  clock+=1000
  await run()
  const snapshot=service.snapshot()
  const chat=snapshot.chats.find(c=>c.chatId===chatId)
  assert.ok(chat.activity.id)
  delete chat.activity.id
  const messages=await call('data.messages',{chatId})
  const db=service.store()
  const runs=db.listSyncRuns(chatId)
  const cursor=db.getChat(chatId)
  const usage=snapshot.readGrants[0].usage
  const raw=db.listMessages(chatId)
  const reads=pages.length
  const denied=await service.handle({requestId:'denied',method:'reading.run',params:{grantId,chatId},expectedRevision:service.revision})
  assert.equal(denied.error.kind,'permission')
  assert.equal(reads,pages.length)
  assert.equal(state.writes,0)
  await call('data.deleteBodies')
  const deleted=await call('data.messages',{chatId})
  const output={base,chatId,grant,directory:syntheticChats.slice(0,2),page:discovery.page,pages,initial,chat,messages,raw,runs,cursor,usage,deleted}
  writeFileSync(new URL('./oracle.json',import.meta.url),JSON.stringify(output,null,2)+'\n')
} finally {
  await service.shutdown()
  rmSync(dataDir,{recursive:true,force:true})
}
