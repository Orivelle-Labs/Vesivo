import { randomUUID } from 'node:crypto';
import { canonical } from './schema.mjs';

export function migrate(db,now) {
 db.exec('SAVEPOINT vesivo_agent_startup');
 try{
 db.exec(`CREATE TABLE IF NOT EXISTS agent_settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS agent_policies(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,policy_id TEXT NOT NULL UNIQUE,policy_json TEXT NOT NULL,PRIMARY KEY(account_key,chat_id));
 CREATE TABLE IF NOT EXISTS agent_events(event_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,message_id TEXT NOT NULL,task_id TEXT,disposition TEXT NOT NULL,created_ms INTEGER NOT NULL,UNIQUE(account_key,message_id));
 CREATE TABLE IF NOT EXISTS agent_tasks(task_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,business_key TEXT NOT NULL,status TEXT NOT NULL,task_json TEXT NOT NULL,UNIQUE(account_key,chat_id,business_key));
 CREATE TABLE IF NOT EXISTS agent_contexts(task_id TEXT PRIMARY KEY,messages_json TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS agent_calls(call_id TEXT PRIMARY KEY,task_id TEXT NOT NULL,policy_id TEXT NOT NULL,policy_version INTEGER NOT NULL,status TEXT NOT NULL,reserved_tokens INTEGER NOT NULL,usage_json TEXT,created_ms INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS agent_operations(operation_id TEXT PRIMARY KEY,task_id TEXT NOT NULL,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,business_key TEXT NOT NULL,tool_name TEXT NOT NULL,argument_digest TEXT NOT NULL,arguments_json TEXT NOT NULL,status TEXT NOT NULL,result_json TEXT,policy_id TEXT NOT NULL,policy_version INTEGER NOT NULL,created_ms INTEGER NOT NULL,updated_ms INTEGER NOT NULL,UNIQUE(account_key,chat_id,business_key));
 CREATE TABLE IF NOT EXISTS agent_memories(memory_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,memory_json TEXT NOT NULL,deleted INTEGER NOT NULL DEFAULT 0);
 CREATE TABLE IF NOT EXISTS agent_memory_proposals(memory_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,memory_json TEXT NOT NULL);
 CREATE INDEX IF NOT EXISTS agent_memory_review ON agent_memory_proposals(account_key,chat_id);
 CREATE TABLE IF NOT EXISTS agent_memory_tombstones(account_key TEXT NOT NULL,content_digest TEXT NOT NULL,created_ms INTEGER NOT NULL,PRIMARY KEY(account_key,content_digest));
 CREATE TABLE IF NOT EXISTS agent_memory_source_tombstones(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,message_id TEXT NOT NULL,PRIMARY KEY(account_key,chat_id,message_id));
 CREATE TABLE IF NOT EXISTS agent_approvals(approval_id TEXT PRIMARY KEY,task_id TEXT NOT NULL,account_key TEXT NOT NULL,approval_json TEXT NOT NULL);
 CREATE INDEX IF NOT EXISTS agent_task_status ON agent_tasks(account_key,status);
 CREATE INDEX IF NOT EXISTS agent_event_chat ON agent_events(account_key,chat_id);`);
 // Keep ownership, consent and sample references. Retire only old scheduler fields.
 db.exec(`UPDATE agent_settings SET value=json_remove(value,'$.monthDay','$.limit')
   WHERE key LIKE 'learning:%' AND (json_type(value,'$.monthDay') IS NOT NULL OR json_type(value,'$.limit') IS NOT NULL);
   UPDATE agent_settings SET value=json_remove(value,'$.monthly')
   WHERE key LIKE 'maintenance:%' AND json_type(value,'$.monthly') IS NOT NULL;`);
 // Older builds auto-promoted repeated notes and combined two review topics.
 // Move any unconfirmed material out of the searchable store exactly once.
 for(const row of db.prepare("SELECT memory_json FROM agent_memories WHERE deleted=0 AND (json_extract(memory_json,'$.trust')='third_party' OR json_extract(memory_json,'$.pending')=1)").all()){
  const m=JSON.parse(row.memory_json);
  const parts=m.source.type==='reply_review'?m.text.match(/^表达习惯 · ([\s\S]+?)\n处理经验 · ([\s\S]+)$/u):null;
  const notes=parts?[{...m,category:'style',text:parts[1]},{...m,memoryId:randomUUID(),category:'experience',text:parts[2]}]:[m];
  for(const note of notes){
   note.pending=true;
   note.trust='third_party';
   note.category??=note.source.type==='reply_review'?note.text.startsWith('表达习惯 · ')?'style':'experience':note.kind==='owner_preference'?'habit':'knowledge';
   db.prepare('INSERT INTO agent_memory_proposals VALUES (?,?,?,?)').run(note.memoryId,note.accountKey,note.chatId,JSON.stringify(note));
  }
  db.prepare('DELETE FROM agent_memories WHERE memory_id=?').run(m.memoryId);
  db.prepare('DELETE FROM agent_contexts WHERE task_id IN (SELECT task_id FROM agent_tasks WHERE account_key=?)').run(m.accountKey);
 }
 db.prepare("UPDATE agent_calls SET status='interrupted' WHERE status='running'").run();
 db.prepare("UPDATE agent_operations SET status='unknown',updated_ms=? WHERE status='executing'").run(now());
 // Legacy one-off reviews of direct replies had no learning consent. Retire
 // those prompts without releasing takeover or replaying a superseded draft.
 // Let JSON.parse reject corrupt rows with the same SyntaxError as task recovery.
 for(const row of db.prepare(`SELECT task_json FROM agent_tasks WHERE CASE
   WHEN json_valid(task_json) THEN json_extract(task_json,'$.review.candidate') IS NOT NULL
   ELSE 1 END`).all()){
  const job=JSON.parse(row.task_json);
  if(job.review.candidate&&!['cancelled','completed','failed'].includes(job.status)){
   job.status='cancelled';job.reason='单条回复核对已停用。';job.updatedAtMs=now();
   const origin=db.prepare("SELECT task_json FROM agent_tasks WHERE task_id=? AND account_key=? AND chat_id=? AND status='paused'").get(job.review.origin,job.accountKey,job.chatId);
   if(origin){
    const source=JSON.parse(origin.task_json);
    if(source.pauseSource==='takeover'&&source.pendingCalls?.[0]?.name==='messages_reply'){
     if(source.source.type==='message')source.status='cancelled';
     source.pauseSource='owner';source.reason='本人已回复，旧草稿已作废。';source.pendingCalls=[];source.updatedAtMs=now();
     db.prepare('DELETE FROM agent_contexts WHERE task_id=?').run(source.taskId);
     db.prepare('UPDATE agent_tasks SET status=?,task_json=? WHERE task_id=?').run(source.status,JSON.stringify(source),source.taskId);
    }
   }
  }
  delete job.review.candidate;
  db.prepare('UPDATE agent_tasks SET status=?,task_json=? WHERE task_id=?').run(job.status,JSON.stringify(job),job.taskId);
 }
 for(const row of db.prepare('SELECT task_id,task_json FROM agent_tasks').all()) {
  const task=JSON.parse(row.task_json);const unknown=db.prepare("SELECT 1 FROM agent_operations WHERE task_id=? AND status IN ('unknown','accepted') LIMIT 1").get(task.taskId);
  let changed=false;
  if(task.status==='running'){
   const interrupted=task.steps?.some(step=>step.name==='model'&&step.status==='running');
   task.status=unknown?'unknown':interrupted?'waiting_owner':'queued';
   task.reason=unknown?'上次外部动作结果待核对，不会重复执行。':interrupted?'上次推理中断，请确认后继续。':'上次计算已中断，将按当前授权恢复。';
   task.updatedAtMs=now();changed=true;
  }
  for(const step of task.steps??[])if(step.status==='running'){step.status=unknown&&step.name!=='model'?'unknown':'interrupted';step.completedAtMs=now();if(!task.bodyDeleted)step.result={summary:'上次步骤已中断；当前未在运行。'};changed=true;}
  if(!changed)continue;
  db.prepare('UPDATE agent_tasks SET status=?,task_json=? WHERE task_id=?').run(task.status,JSON.stringify(task),task.taskId);
 }
 db.exec('RELEASE vesivo_agent_startup');
 }catch(error){db.exec('ROLLBACK TO vesivo_agent_startup;RELEASE vesivo_agent_startup;');throw error;}
}
// Read pre-upgrade policies without reviving retired limits. Historical
// usage and in-flight records remain intact, including on rollback.
function readPolicy(json){
 const policy=JSON.parse(json);
 if(policy)delete policy.budget;
 return policy;
}
export class AgentDatabase {
 constructor(db,now){this.db=db;this.now=now;migrate(db,now);}
 transaction(fn){this.db.exec('BEGIN IMMEDIATE');try{const out=fn();this.db.exec('COMMIT');return out;}catch(e){this.db.exec('ROLLBACK');throw e;}}
 get(key,fallback=null){const row=this.db.prepare('SELECT value FROM agent_settings WHERE key=?').get(key);return row?(key.startsWith('defaultPolicy:')?readPolicy(row.value):JSON.parse(row.value)):fallback;}
 set(key,value){this.db.prepare('INSERT INTO agent_settings VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value').run(key,JSON.stringify(value));}
 policies(account){return account?this.db.prepare('SELECT policy_json FROM agent_policies WHERE account_key=? ORDER BY chat_id').all(account).map(r=>readPolicy(r.policy_json)):[];}
 // Bulk lists carry only per-chat state. Resolve the reviewed resource list
 // from the matching account and template version when executing one policy.
 policy(account,chat){
  const r=this.db.prepare('SELECT policy_json FROM agent_policies WHERE account_key=? AND chat_id=?').get(account,chat);
  if(!r)return null;
  const p=readPolicy(r.policy_json);
  if(!p.inherited||p.revoked)return p;
  const source=this.get('defaultPolicy:'+account);
  if(!source||source.accountKey!==account||source.policyId!==p.templateId||source.version!==p.templateVersion)return {...p,enabled:false,revoked:true};
  return {...p,documentIds:source.documentIds,documentSources:source.documentSources,disclosureDocumentIds:source.disclosureDocumentIds,attendeeIds:source.attendeeIds};
 }
 savePolicy(p){
  // Avoid multiplying sensitive links and attendee lists by the chat count.
  const row=p.inherited?{...p,documentIds:[],documentSources:{},disclosureDocumentIds:[],attendeeIds:[]}:p;
  this.db.prepare('INSERT INTO agent_policies VALUES (?,?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET policy_id=excluded.policy_id,policy_json=excluded.policy_json').run(p.accountKey,p.chatId,p.policyId,JSON.stringify(row));
  return p;
 }
 tasks(account,chat){return account?this.db.prepare('SELECT task_json FROM agent_tasks WHERE account_key=? '+(chat?'AND chat_id=? ':'')+'ORDER BY rowid').all(...(chat?[account,chat]:[account])).map(r=>JSON.parse(r.task_json)):[];}
 task(id){const row=this.db.prepare('SELECT task_json FROM agent_tasks WHERE task_id=?').get(id);return row?JSON.parse(row.task_json):null;}
 saveTask(t){this.db.prepare('INSERT INTO agent_tasks VALUES (?,?,?,?,?,?) ON CONFLICT(task_id) DO UPDATE SET status=excluded.status,task_json=excluded.task_json').run(t.taskId,t.accountKey,t.chatId,t.businessKey,t.status,JSON.stringify(t));return t;}
 context(id){const r=this.db.prepare('SELECT messages_json FROM agent_contexts WHERE task_id=?').get(id);return r?JSON.parse(r.messages_json):[];}
 saveContext(id,messages){this.db.prepare('INSERT INTO agent_contexts VALUES (?,?) ON CONFLICT(task_id) DO UPDATE SET messages_json=excluded.messages_json').run(id,JSON.stringify(messages));}
 operation(id){const r=this.db.prepare('SELECT * FROM agent_operations WHERE operation_id=?').get(id);return r?{operationId:r.operation_id,taskId:r.task_id,accountKey:r.account_key,chatId:r.chat_id,businessKey:r.business_key,toolName:r.tool_name,digest:r.argument_digest,arguments:JSON.parse(r.arguments_json),status:r.status,result:r.result_json?JSON.parse(r.result_json):null,policyId:r.policy_id,policyVersion:r.policy_version,createdAtMs:r.created_ms,updatedAtMs:r.updated_ms}:null;}
 operations(task){return this.db.prepare('SELECT operation_id FROM agent_operations WHERE task_id=? ORDER BY created_ms,operation_id').all(task).map(r=>this.operation(r.operation_id));}
 saveOperation(op){this.db.prepare('INSERT INTO agent_operations VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)').run(op.operationId,op.taskId,op.accountKey,op.chatId,op.businessKey,op.toolName,op.digest,JSON.stringify(canonical(op.arguments)),op.status,null,op.policyId,op.policyVersion,this.now(),this.now());return this.operation(op.operationId);}
 finishOperation(id,status,result){this.db.prepare('UPDATE agent_operations SET status=?,result_json=?,updated_ms=? WHERE operation_id=?').run(status,result===undefined?null:JSON.stringify(result),this.now(),id);}
 approvals(account){return account?this.db.prepare('SELECT approval_json FROM agent_approvals WHERE account_key=? ORDER BY rowid').all(account).map(r=>JSON.parse(r.approval_json)):[];}
 saveApproval(a,account){this.db.prepare('INSERT INTO agent_approvals VALUES (?,?,?,?) ON CONFLICT(approval_id) DO UPDATE SET approval_json=excluded.approval_json').run(a.approvalId,a.taskId,account,JSON.stringify(a));return a;}
 memories(account){return account?this.db.prepare('SELECT memory_json FROM agent_memories WHERE account_key=? AND deleted=0 ORDER BY rowid DESC').all(account).map(r=>JSON.parse(r.memory_json)):[];}
 proposals(account,chat){
  if(!account)return [];
  const sql='SELECT memory_json FROM agent_memory_proposals WHERE account_key=?'+(chat?' AND chat_id=?':'')+' ORDER BY rowid';
  return this.db.prepare(sql).all(...(chat?[account,chat]:[account])).map(r=>JSON.parse(r.memory_json));
 }
 saveProposal(m){
  this.db.prepare('INSERT INTO agent_memory_proposals VALUES (?,?,?,?) ON CONFLICT(memory_id) DO UPDATE SET memory_json=excluded.memory_json').run(m.memoryId,m.accountKey,m.chatId,JSON.stringify(m));
 }
 removeProposal(account,id){this.db.prepare('DELETE FROM agent_memory_proposals WHERE account_key=? AND memory_id=?').run(account,id);}
 saveMemory(m){
  if(m.pending||m.trust!=='owner')throw Error('Only owner-confirmed memories can be saved');
  this.db.prepare('INSERT INTO agent_memories VALUES (?,?,?,?,0) ON CONFLICT(memory_id) DO UPDATE SET memory_json=excluded.memory_json,deleted=0').run(m.memoryId,m.accountKey,m.chatId,JSON.stringify(m));return m;}
}
