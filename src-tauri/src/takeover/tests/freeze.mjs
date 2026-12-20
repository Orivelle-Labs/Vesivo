// Development fixture generator for the frozen v4 implementation. This file
// is never loaded by the desktop binary or required by the Rust test runner.
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { ClientService } from '../../../../src/client/service.mjs'
import { syntheticRuntimeEnvironment } from '../../../../test/phase4/backend/owned-runtime-fixture.mjs'
import { fixtureAdapter, syntheticChats, syntheticMessage } from '../../../../test/phase2/fixtures.mjs'

const local = fileURLToPath(new URL('../../../../.local/', import.meta.url))
mkdirSync(local, {recursive:true, mode:0o700})
const dataDir = mkdtempSync(local + 'takeover-oracle-')
let clock = 1795400000000
const now = () => clock
const {state, factory} = fixtureAdapter({now, pageSize:2})
const service = new ClientService({
  dataDir, now, environment:syntheticRuntimeEnvironment(dataDir),
  cliPath:'/synthetic-managed/lark-cli', adapterFactory:factory,
  runner:()=>{throw Error('A real process must never be started')},
  connectionDriver:{requireDpop:async()=>({ok:true})},
})
let seq=0
async function call(method, params={}) {
  const r = await service.handle({method, params, requestId:'legacy-'+seq++, expectedRevision:service.revision})
  assert.equal(r.ok,true,JSON.stringify(r.error))
  return r.data
}
function freeze(db, name) {
  const sql=['-- Synthetic fixture from the legacy ClientService. Regenerate with freeze.mjs.']
  const literal=db.prepare('SELECT quote(?) AS q')
  const tables=db.prepare("SELECT name,sql FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY rowid").all()
  for (const t of tables) {
    sql.push(t.sql+';')
    for(const row of db.prepare('SELECT * FROM '+t.name+' ORDER BY rowid').all()) {
      const fields=Object.values(row).map(v=>literal.get(v).q).join(',')
      sql.push('INSERT INTO '+t.name+' VALUES ('+fields+');')
    }
  }
  for(const idx of db.prepare("SELECT sql FROM sqlite_schema WHERE type='index' AND sql IS NOT NULL ORDER BY rowid").all()) sql.push(idx.sql+';')
  sql.push('PRAGMA user_version='+db.prepare('PRAGMA user_version').get().user_version+';')
  writeFileSync(new URL('./'+name+'.sql',import.meta.url),sql.join('\n')+'\n')
}
try {
  await call('connection.prepare',{acceptIndependentStorage:true})
  await call('connection.start',{mode:'restore'})
  await call('connection.confirmIdentity')
  await call('runtime.pause',{paused:false})
  await call('chats.discover',{chatType:'all', recent:true})
  const chatId=syntheticChats[1].chatId
  const grant={scope:'chat',chatIds:[chatId],earliestReadSec:clock/1000-60,expiresAtMs:clock+600000,
    maxWindowsPerChat:3,maxMessagesPerWindow:20,maxRequestsPerWindow:4,minIntervalMs:1000}
  const {grantId}=(await call('reading.grant',grant)).readGrants[0]
  const add=(id,atMs,text)=>state.records.push(syntheticMessage({id,chatId,atMs,text}))
  add('om_history',clock-15000,'历史消息')
  await call('reading.run',{grantId,chatId})
  add('om_fresh',clock+450,'离线 🌐 e\u0301测试')
  clock+=2000
  await call('reading.run',{grantId,chatId})
  assert.equal(state.writes,0)
  freeze(service.db,'legacy-client')
  freeze(service.store().db,'legacy-messages')
} finally {
  await service.shutdown()
  rmSync(dataDir,{recursive:true,force:true})
}
