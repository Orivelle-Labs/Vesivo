CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS accounts(account_key TEXT PRIMARY KEY,binding_json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS discovered(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,chat_json TEXT NOT NULL,PRIMARY KEY(account_key,chat_id));
CREATE TABLE IF NOT EXISTS permissions(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,permission_json TEXT NOT NULL,PRIMARY KEY(account_key,chat_id));
CREATE TABLE IF NOT EXISTS grants(grant_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,grant_json TEXT NOT NULL,decision TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS usage(grant_id TEXT NOT NULL,chat_id TEXT NOT NULL,windows_used INTEGER NOT NULL DEFAULT 0,requests_used INTEGER NOT NULL DEFAULT 0,last_started_ms INTEGER,PRIMARY KEY(grant_id,chat_id));
CREATE TABLE IF NOT EXISTS runs(run_id TEXT PRIMARY KEY,grant_id TEXT NOT NULL,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,status TEXT NOT NULL,started_ms INTEGER NOT NULL,completed_ms INTEGER,requests INTEGER NOT NULL DEFAULT 0,messages INTEGER NOT NULL DEFAULT 0,error_kind TEXT);
CREATE TABLE IF NOT EXISTS requests(request_id TEXT PRIMARY KEY,method TEXT NOT NULL,digest TEXT NOT NULL,status TEXT NOT NULL,error_kind TEXT,created_ms INTEGER NOT NULL);
PRAGMA user_version=2;
