// Development-only reference capture, run with the unmodified 6841d0f modules.
// Everything including SQLite is synthetic. The shipped worker never loads JS.
import assert from 'node:assert/strict'
import { DatabaseSync } from 'node:sqlite'
import { writeFileSync } from 'node:fs'
import { AgentRuntime } from '../../../../src/agent/runtime.mjs'
import { commitment } from '../../../../src/agent/commitments.mjs'
import { localDay } from '../../../../src/agent/focus.mjs'
import { digest, TOOLS } from '../../../../src/agent/schema.mjs'

const db = new DatabaseSync(':memory:')
let clock = 1795400000000
const person = 'oc_fixture_person', group = 'oc_fixture_group'
const userOpenId = 'ou_fixture_owner', modelFingerprint = 'f'.repeat(64), grantId = 'fixed'
const context = {
  accountKey:'a'.repeat(64), verified:true, paused:false, sleeping:false, epoch:0,
  binding:{userOpenId}, model:{ready:true,fingerprint:modelFingerprint,protocol:'openai-responses'},
  scopeGranted:['im:message.send_as_user'],
  chats:[person,group].map(chatId=>({
    chatId,chatType:chatId===person?'p2p':'group',chatMode:chatId===person?'p2p':'group',
    selected:true,selectable:true,readMode:'inherit',decision:'allowed',paused:false,
    permissionRevision:0,actions:{read_context:true},expiresAtMs:null
  }))
}
const grant = {
  scope:'global',grantId,decision:'allowed',chatIds:[person,group],automatic:true,
  approvedAtMs:clock,expiresAtMs:null,earliestReadSec:clock/1000,maxWindowsPerChat:null,usage:[]
}
const messages = [], requests = [], writes = [], responses = []
const pick = (row,keys)=>Object.fromEntries(keys.map(k=>[k,row[k]]))
const host = {
  context:()=>context,
  readGrants:()=>[grant],
  listMessages:(chat,ids)=>messages.filter(m=>m.chatId===chat&&(!ids||ids.includes(m.messageId))),
  assertBinding:async()=>{},
  tools:{messages_reply:async(args,ctx)=>{
    ctx.assertAuthorized()
    writes.push(args)
    const data={platformMessageId:'om_sent_0'}
    return {status:'verified',ok:true,evidence:data,data}
  }}
}
const model = {complete:async req=>{
  requests.push(structuredClone(pick(req,['tools','messages'])))
  assert.ok(responses.length,'unplanned model invocation')
  return {
    ok:true,modelFingerprint,callId:req.callId,usage:{promptTokens:120,completionTokens:30,totalTokens:150},
    message:{role:'assistant',content:responses.shift()}
  }
}}
const agent = new AgentRuntime({db,host,now:()=>clock,model})
const drive = async (name,params)=>{
  await agent.handle(name,params)
  await agent.settle()
}
const message = (chatId,messageId,text,mine=false)=>{
  clock+=31000
  messages.push({
    chatId,messageId,sender:{type:'user',id:mine?userOpenId:'ou_fixture_peer'},
    msgType:'text',source:mine?'self_unattributed':'peer',eligibleForReply:!mine,
    text,createTimeMs:clock-100,firstSeenMs:clock
  })
}
const task = ()=>pick(agent.snapshot().tasks[0],[
  'chatId','status','reason','informationVersion','messageGeneration','trigger','usage',
  'incoming','source','contextMessageIds'
])
const learning = ()=>pick(agent.snapshot().learning,[
  'enabled','scheduled','hour','weekDay','since','modelFingerprint','manualCount','manualChatId',
  'messages','outcomes','ready','last','running'
])
try {
  await drive('agent.drafts',{grantId,confirm:true,modelFingerprint})
  responses.push('收到，正在看。')
  message(person,'om_oracle','方案 👩‍💻 é 评审进度？')
  agent.kick()
  await agent.settle()
  const [a]=agent.snapshot().approvals
  const before=task()
  await drive('approvals.decide',{
    approvalId:a.approvalId,decision:'approve',replyText:'正在评审，下午同步。',review:false
  })
  assert.equal(writes.length,1)
  const trace={
    commit:'6841d0f',now:clock,toolsHash:digest(TOOLS),requests:requests.slice(),before,
    approval:pick(a,['chatId','toolName','digest','turn','arguments','incoming','reason','createdAtMs','expiresAtMs']),
    writes,after:task()
  }
  await drive('agent.learning',{enabled:true,scheduled:false,hour:22,weekDay:0,modelFingerprint})
  message(person,'om_owner','按计划推进。',true)
  agent.kick()
  await agent.settle()
  const view=learning()
  assert.equal(view.ready,1)
  const notes=[
    {category:'style',text:'先给结论。',indices:[0],conflict:false},
    {category:'habit',text:'缺少上下文，不应生成。',indices:[0],conflict:false}
  ]
  responses.push(JSON.stringify({notes}))
  await drive('agent.learnNow',{modelFingerprint})
  const page=await agent.handle('memory.list',{section:'proposals'})
  assert.equal(page.total,1)
  trace.learning={
    before:view,request:requests[1],notes,after:learning(),
    proposal:pick(page.memories[0],[
      'category','kind','trust','scope','pending','text','source','allowedChatIds','observations','conflict'
    ])
  }

  const rule={
    chatId:group,until:null,modelFingerprint,confirm:true,notify:true,link:true,role:'发布审核',
    instruction:'留意延期',keywords:['检查未通过','AB-20']
  }
  await drive('agent.focusSave',rule)
  message(group,'om_watch','紧急 ＩＮＣ－４２６ 检查未通过')
  agent.ingest(group)
  const batch=agent.focus.take(context)
  assert.equal(batch.fresh.length,1)
  const row={
    topic:'INC-426 发布风险',key:'INC-426',title:'发布需要复核',summary:'发布检查未通过',
    reason:'本人负责发布审核',suggestion:'核对发布检查项',status:'open',level:'urgent',sources:['om_watch']
  }
  const outcome=agent.focus.finish(context,batch,{role:'assistant',content:JSON.stringify({items:[row]})})
  const pageFocus=agent.focus.list(context,{day:'',offset:0})
  assert.equal(pageFocus.items.length,1)
  const {itemId,ruleId,...item}=pageFocus.items[0]
  trace.focus={rule,messages:batch.messages,row,notify:outcome.notify,item}
  assert.equal(requests.length,2)
  assert.equal(writes.length,1)
  // Process-local timezone. Compare the lost spring hour, both occurrences
  // of the autumn hour, week boundaries and day-level commitments.
  process.env.TZ='America/Los_Angeles'
  trace.civil=[
    ['2026-03-08T07:59:59Z',2,6],
    ['2026-03-08T08:00:00Z',2,6],
    ['2026-03-08T09:59:59Z',2,6],
    ['2026-03-08T10:00:00Z',2,6],
    ['2026-03-09T08:59:59Z',2,0],
    ['2026-11-01T07:59:59Z',1,6],
    ['2026-11-01T08:00:00Z',1,6],
    ['2026-11-01T09:00:00Z',1,6],
    ['2026-11-02T07:59:59Z',1,0],
    ['2026-11-02T08:00:00Z',1,0],
    ['2027-01-01T07:59:59Z',22,0],
    ['2027-01-01T08:00:00Z',22,0]
  ].map(([ts,hour,weekDay])=>{
    clock=Date.parse(ts)
    agent.storage.set('learning:'+context.accountKey,{hour,weekDay})
    const {slot,weekly}=agent.journal.schedule(context.accountKey)
    return {at:clock,hour,weekDay,slot,weekly,day:localDay(clock),
      plan:commitment('我明天整理日报',clock),nextWeek:commitment('我下周一整理日报',clock)}
  })
  writeFileSync(new URL('./oracle.json',import.meta.url),JSON.stringify(trace,null,2)+'\n')
} finally {
  await agent.close()
  db.close()
}
