CREATE TABLE IF NOT EXISTS agent_settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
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
 CREATE INDEX IF NOT EXISTS agent_event_chat ON agent_events(account_key,chat_id);
UPDATE agent_settings SET value=json_remove(value,'$.monthDay','$.limit')
   WHERE key LIKE 'learning:%' AND (json_type(value,'$.monthDay') IS NOT NULL OR json_type(value,'$.limit') IS NOT NULL);
   UPDATE agent_settings SET value=json_remove(value,'$.monthly')
   WHERE key LIKE 'maintenance:%' AND json_type(value,'$.monthly') IS NOT NULL;
