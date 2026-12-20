-- Synthetic fixture from the legacy ClientService. Regenerate with freeze.mjs.
CREATE TABLE bindings (account_key TEXT PRIMARY KEY, binding_json TEXT NOT NULL);
INSERT INTO bindings VALUES ('3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','{"platform":"feishu","tenantId":"tenant_fixture","appId":"cli_fixture","userOpenId":"ou_fixture_owner","configInstance":"365dcb29-1359-48f1-a4d6-dd69f82c2efd"}');
CREATE TABLE chats (
          account_key TEXT NOT NULL, chat_id TEXT NOT NULL, chat_type TEXT NOT NULL,
          history_start_sec INTEGER NOT NULL, checkpoint_sec INTEGER, baseline_done INTEGER NOT NULL DEFAULT 0,
          PRIMARY KEY(account_key, chat_id));
INSERT INTO chats VALUES ('3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','oc_fixture_group','group',1795399940.0,1795400002.0,1.0);
CREATE TABLE messages (
          account_key TEXT NOT NULL, message_id TEXT NOT NULL, chat_id TEXT NOT NULL,
          message_json TEXT NOT NULL, first_seen_ms INTEGER NOT NULL,
          baseline INTEGER NOT NULL, eligible_for_reply INTEGER NOT NULL,
          PRIMARY KEY(account_key, message_id));
INSERT INTO messages VALUES ('3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','om_history','oc_fixture_group','{"messageId":"om_history","chatId":"oc_fixture_group","createTimeMs":1795399985000,"msgType":"text","sender":{"id":"ou_fixture_peer","type":"user"},"text":"历史消息"}',1795400000000.0,1.0,0.0);
INSERT INTO messages VALUES ('3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','om_fresh','oc_fixture_group','{"messageId":"om_fresh","chatId":"oc_fixture_group","createTimeMs":1795400000450,"msgType":"text","sender":{"id":"ou_fixture_peer","type":"user"},"text":"离线 🌐 é测试"}',1795400002000.0,0.0,1.0);
CREATE TABLE operations (
          account_key TEXT NOT NULL, operation_id TEXT NOT NULL, approval_id TEXT NOT NULL,
          operation_json TEXT NOT NULL, uuid TEXT NOT NULL, status TEXT NOT NULL,
          platform_message_id TEXT, last_result_json TEXT, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL,
          PRIMARY KEY(account_key, operation_id), UNIQUE(account_key, approval_id), UNIQUE(account_key, uuid));
CREATE TABLE sync_runs (
          id INTEGER PRIMARY KEY AUTOINCREMENT, account_key TEXT NOT NULL, chat_id TEXT NOT NULL,
          summary_json TEXT NOT NULL);
INSERT INTO sync_runs VALUES (1.0,'3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','oc_fixture_group','{"baseline":true,"startTimeSec":1795399940,"endTimeSec":1795400000,"requestCount":1,"pageCount":1,"retryCount":0,"duplicateCount":0,"insertedCount":1,"observedLatencyMs":[],"startedAtMs":1795400000000,"completedAtMs":1795400000000}');
INSERT INTO sync_runs VALUES (2.0,'3b4cdc0d879fe6f2a3e242bcd30fa84b4d14094209f89d0c823629f1f76016de','oc_fixture_group','{"baseline":false,"startTimeSec":1795399998,"endTimeSec":1795400002,"requestCount":1,"pageCount":1,"retryCount":0,"duplicateCount":0,"insertedCount":1,"observedLatencyMs":[1550],"startedAtMs":1795400002000,"completedAtMs":1795400002000}');
CREATE INDEX messages_chat ON messages(account_key,chat_id);
CREATE INDEX operations_platform_id ON operations(account_key,platform_message_id);
PRAGMA user_version=1;
