CREATE TABLE IF NOT EXISTS bindings (account_key TEXT PRIMARY KEY, binding_json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS chats (
  account_key TEXT NOT NULL, chat_id TEXT NOT NULL, chat_type TEXT NOT NULL,
  history_start_sec INTEGER NOT NULL, checkpoint_sec INTEGER, baseline_done INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(account_key, chat_id));
CREATE TABLE IF NOT EXISTS messages (
  account_key TEXT NOT NULL, message_id TEXT NOT NULL, chat_id TEXT NOT NULL,
  message_json TEXT NOT NULL, first_seen_ms INTEGER NOT NULL,
  baseline INTEGER NOT NULL, eligible_for_reply INTEGER NOT NULL,
  PRIMARY KEY(account_key, message_id));
CREATE INDEX IF NOT EXISTS messages_chat ON messages(account_key,chat_id);
-- Only groups with actual threads need a second history query. Keep the
-- rotation independent of message bodies and inexpensive for all other chats.
CREATE INDEX IF NOT EXISTS messages_by_thread
  ON messages(account_key,chat_id,json_extract(message_json,'$.threadId'),json_extract(message_json,'$.createTimeMs'))
  WHERE CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.threadId') END='text';
-- Keep ordinary polling on the existing thread index. Only search hits
-- need their additional consent boundary and priority checked.
CREATE INDEX IF NOT EXISTS mentions_by_thread
  ON messages(account_key,chat_id,json_extract(message_json,'$.threadId'))
  WHERE CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.mentionEnabledAtMs') END='integer';
-- Direct reply targets fetched outside a list page never generate inbox events.
CREATE TABLE IF NOT EXISTS message_quotes (
  account_key TEXT NOT NULL, chat_id TEXT NOT NULL, message_id TEXT NOT NULL,
  message_json TEXT NOT NULL, PRIMARY KEY(account_key,message_id));
CREATE TABLE IF NOT EXISTS inbox_traffic (
  account_key TEXT NOT NULL, bucket_ms INTEGER NOT NULL, chat_id TEXT NOT NULL,
  messages INTEGER NOT NULL, mentions INTEGER NOT NULL,
  PRIMARY KEY(account_key,bucket_ms,chat_id));
CREATE TABLE IF NOT EXISTS operations (
  account_key TEXT NOT NULL, operation_id TEXT NOT NULL, approval_id TEXT NOT NULL,
  operation_json TEXT NOT NULL, uuid TEXT NOT NULL, status TEXT NOT NULL,
  platform_message_id TEXT, last_result_json TEXT, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY(account_key, operation_id), UNIQUE(account_key, approval_id), UNIQUE(account_key, uuid));
CREATE INDEX IF NOT EXISTS operations_platform_id ON operations(account_key,platform_message_id);
-- The settings counters are independent of retained records and send receipts.
CREATE TABLE IF NOT EXISTS data_counters (
  account_key TEXT PRIMARY KEY, reset_at_ms INTEGER, prior_operations INTEGER NOT NULL,
  messages INTEGER NOT NULL, bodies INTEGER NOT NULL, month_ms INTEGER NOT NULL,
  month_messages INTEGER NOT NULL, month_bodies INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sync_runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT, account_key TEXT NOT NULL, chat_id TEXT NOT NULL,
  summary_json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS thread_scans ON sync_runs(account_key,chat_id)
  WHERE CASE WHEN json_valid(summary_json) THEN json_type(summary_json,'$.threads') END='object';
