//! Bind a backup and its migrated trial to logical rows, not SQLite page
//! order or the destination's schema cookie. No message text, credential,
//! raw identifier or model output is recorded in the takeover journal.
use super::*;
use rusqlite::types::ValueRef;
use sha2::{Digest, Sha256};
use std::sync::Arc;

// Each entry specifies the exact columns, ordered PK, and additional unique
// keys used for replay prevention. Old clients may predate entire feature
// groups. Once a group exists its durable ledgers must not silently disappear.
const CLIENT: &[(&str, &str, &str, &[&str])] = &[
    ("settings", "key,value", "key", &[]),
    ("accounts", "account_key,binding_json", "account_key", &[]),
    (
        "discovered",
        "account_key,chat_id,chat_json",
        "account_key,chat_id",
        &[],
    ),
    (
        "inbox_unread",
        "account_key,chat_id,message_id,created_ms",
        "account_key,chat_id,message_id",
        &[],
    ),
    (
        "permissions",
        "account_key,chat_id,permission_json",
        "account_key,chat_id",
        &[],
    ),
    (
        "grants",
        "grant_id,account_key,grant_json,decision",
        "grant_id",
        &[],
    ),
    (
        "usage",
        "grant_id,chat_id,windows_used,requests_used,last_started_ms",
        "grant_id,chat_id",
        &[],
    ),
    (
        "runs",
        "run_id,grant_id,account_key,chat_id,status,started_ms,completed_ms,requests,messages,error_kind",
        "run_id",
        &[],
    ),
    (
        "requests",
        "request_id,method,digest,status,error_kind,created_ms",
        "request_id",
        &[],
    ),
    ("agent_settings", "key,value", "key", &[]),
    (
        "agent_policies",
        "account_key,chat_id,policy_id,policy_json",
        "account_key,chat_id",
        &["policy_id"],
    ),
    (
        "agent_events",
        "event_id,account_key,chat_id,message_id,task_id,disposition,created_ms",
        "event_id",
        &["account_key,message_id"],
    ),
    (
        "agent_tasks",
        "task_id,account_key,chat_id,business_key,status,task_json",
        "task_id",
        &["account_key,chat_id,business_key"],
    ),
    ("agent_contexts", "task_id,messages_json", "task_id", &[]),
    (
        "agent_calls",
        "call_id,task_id,policy_id,policy_version,status,reserved_tokens,usage_json,created_ms",
        "call_id",
        &[],
    ),
    (
        "agent_operations",
        "operation_id,task_id,account_key,chat_id,business_key,tool_name,argument_digest,arguments_json,status,result_json,policy_id,policy_version,created_ms,updated_ms",
        "operation_id",
        &["account_key,chat_id,business_key"],
    ),
    (
        "agent_memories",
        "memory_id,account_key,chat_id,memory_json,deleted",
        "memory_id",
        &[],
    ),
    (
        "agent_memory_proposals",
        "memory_id,account_key,chat_id,memory_json",
        "memory_id",
        &[],
    ),
    (
        "agent_memory_tombstones",
        "account_key,content_digest,created_ms",
        "account_key,content_digest",
        &[],
    ),
    (
        "agent_memory_source_tombstones",
        "account_key,chat_id,message_id",
        "account_key,chat_id,message_id",
        &[],
    ),
    (
        "agent_approvals",
        "approval_id,task_id,account_key,approval_json",
        "approval_id",
        &[],
    ),
    (
        "agent_samples",
        "sample_id,account_key,chat_id,source,ref,related,created_ms,status,grant_id",
        "sample_id",
        &["account_key,chat_id,source,ref"],
    ),
    (
        "agent_document_access",
        "account_key,task_id,document_id,content_sha",
        "account_key,task_id,document_id",
        &[],
    ),
    (
        "agent_calendar_operations",
        "account_key,operation_id,business_key,params_json,params_sha,idempotency_key,event_id,event_status,invite_status,created_ms,updated_ms",
        "account_key,operation_id",
        &["account_key,business_key"],
    ),
    ("focus_rules", "account,chat,data", "account,chat", &[]),
    (
        "focus_pending",
        "account,chat,mid,due,created,state",
        "account,chat,mid",
        &[],
    ),
    (
        "focus_items",
        "account,chat,item,at,data",
        "account,item",
        &[],
    ),
    (
        "focus_daily",
        "account,chat,day,item,data",
        "account,day,item",
        &[],
    ),
];
const NATIVE: &[(&str, &str, &str, &[&str])] = &[
    ("model_config", "id,endpoint,model,key_account", "id", &[]),
    ("model_credentials", "account,state", "account", &[]),
    (
        "native_receipts",
        "request_id,method,status",
        "request_id",
        &[],
    ),
    ("pending_credentials", "attempt_id", "attempt_id", &[]),
    ("model_generation", "id,generation", "id", &[]),
    ("active_model", "id,protocol", "id", &[]),
    ("codex_config", "id,configuration", "id", &[]),
    ("model_routes", "id,models", "id", &[]),
    ("model_display_names", "model,name", "model", &[]),
    ("key_protocol", "id,protocol", "id", &[]),
    ("login_host", "id,host_id", "id", &[]),
];
const MESSAGES: &[(&str, &str, &str, &[&str])] = &[
    ("bindings", "account_key,binding_json", "account_key", &[]),
    (
        "chats",
        "account_key,chat_id,chat_type,history_start_sec,checkpoint_sec,baseline_done",
        "account_key,chat_id",
        &[],
    ),
    (
        "messages",
        "account_key,message_id,chat_id,message_json,first_seen_ms,baseline,eligible_for_reply",
        "account_key,message_id",
        &[],
    ),
    (
        "message_quotes",
        "account_key,chat_id,message_id,message_json",
        "account_key,message_id",
        &[],
    ),
    (
        "operations",
        "account_key,operation_id,approval_id,operation_json,uuid,status,platform_message_id,last_result_json,created_at_ms,updated_at_ms",
        "account_key,operation_id",
        &["account_key,approval_id", "account_key,uuid"],
    ),
    (
        "inbox_traffic",
        "account_key,bucket_ms,chat_id,messages,mentions",
        "account_key,bucket_ms,chat_id",
        &[],
    ),
    (
        "data_counters",
        "account_key,reset_at_ms,prior_operations,messages,bodies,month_ms,month_messages,month_bodies",
        "account_key",
        &[],
    ),
    (
        "sync_runs",
        "id,account_key,chat_id,summary_json",
        "id",
        &[],
    ),
];

pub(super) fn check_version(db: &Connection, id: &str, current: bool) -> NativeResult<i64> {
    let version: i64 = sql(db.pragma_query_value(None, "user_version", |r| r.get(0)))?;
    let latest = match id {
        "native" => 6,
        "client" => 2,
        _ => 1,
    };
    if version > latest {
        return Err(NativeError::new(
            "unsupported",
            "本机数据由更高版本创建。请用原版本或更高版本打开。",
        ));
    }
    valid(version >= 0 && (!current || version == latest))?;
    Ok(version)
}

fn columns(db: &Connection, name: &str, stmt: &str) -> NativeResult<String> {
    sql(db.query_row(stmt, [name], |r| r.get(0)))
}
fn sql_names(db: &Connection, statement: &str) -> NativeResult<BTreeSet<String>> {
    let mut stmt = sql(db.prepare(statement))?;
    sql(sql(stmt.query_map([], |r| r.get(0)))?.collect())
}

pub(super) fn schema(db: &Connection, id: &str, current: bool) -> NativeResult<()> {
    let v = check_version(db, id, current)?;
    let tables = sql_names(
        db,
        "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'",
    )?;
    let expected = match id {
        "client" => CLIENT,
        "native" => NATIVE,
        _ => MESSAGES,
    };
    valid(
        !tables.is_empty()
            && tables
                .iter()
                .all(|name| expected.iter().any(|row| row.0 == name)),
    )?;
    let agent = tables.iter().any(|v| v.starts_with("agent_"));
    let focus = tables.iter().any(|v| v.starts_with("focus_"));
    for &(name, fields, primary, unique) in expected {
        if !tables.contains(name) {
            // Older builds of the same app version can predate these
            // tables. Their owners create them after this read-only check.
            if id == "native" && name == "model_display_names"
                || id == "client" && name == "inbox_unread"
                || files::account_id(id)
                    && matches!(name, "inbox_traffic" | "message_quotes" | "data_counters")
            {
                continue;
            }
            let optional = match id {
                "client" if name.starts_with("focus_") => !focus,
                "client" if name.starts_with("agent_") => {
                    !agent
                        || matches!(
                            name,
                            "agent_memory_proposals"
                                | "agent_samples"
                                | "agent_memory_source_tombstones"
                        )
                }
                "native" if v < 4 => name != "model_config",
                "native" if v == 4 => {
                    matches!(name, "model_routes" | "key_protocol" | "login_host")
                }
                "native" if v == 5 => name == "login_host",
                _ => false,
            };
            valid(!current && optional)?;
            continue;
        }
        let actual = columns(
            db,
            name,
            "SELECT group_concat(name,',') FROM (SELECT name FROM pragma_table_info(?) ORDER BY cid)",
        )?;
        let pk = columns(
            db,
            name,
            "SELECT group_concat(name,',') FROM (SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk)",
        )?;
        valid(actual == fields && pk == primary)?;
        let mut fields =
            sql(db.prepare("SELECT name,upper(type),hidden FROM pragma_table_xinfo(?)"))?;
        let mut rows = sql(fields.query([name]))?;
        while let Some(col) = sql(rows.next())? {
            let field: String = sql(col.get(0))?;
            let affinity = if matches!(
                field.as_str(),
                "id" | "windows_used"
                    | "requests_used"
                    | "requests"
                    | "messages"
                    | "mentions"
                    | "prior_operations"
                    | "bodies"
                    | "month_messages"
                    | "month_bodies"
                    | "policy_version"
                    | "reserved_tokens"
                    | "deleted"
                    | "due"
                    | "created"
                    | "at"
                    | "baseline"
                    | "baseline_done"
                    | "eligible_for_reply"
            ) || field.ends_with("_ms")
                || field.ends_with("_sec")
            {
                "INTEGER"
            } else {
                "TEXT"
            };
            valid(sql(col.get::<_, i64>(2))? == 0 && sql(col.get::<_, String>(1))? == affinity)?;
        }
        for key in unique {
            let found:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_index_list(?1) AS idx
                WHERE idx.[unique]=1 AND idx.partial=0 AND (SELECT group_concat(name,',') FROM (SELECT name FROM pragma_index_info(idx.name) ORDER BY seqno))=?2)",
                params![name,key],|r|r.get(0)))?;
            valid(found)?;
        }
    }
    // Recreating an absent named lookup index is safe for legacy data, but
    // never accept an index whose name masks different columns.
    for (index, table, keys) in [
        ("messages_chat", "messages", "account_key,chat_id"),
        (
            "operations_platform_id",
            "operations",
            "account_key,platform_message_id",
        ),
        (
            "agent_memory_review",
            "agent_memory_proposals",
            "account_key,chat_id",
        ),
        ("agent_task_status", "agent_tasks", "account_key,status"),
        ("agent_event_chat", "agent_events", "account_key,chat_id"),
        (
            "sample_queue",
            "agent_samples",
            "account_key,status,created_ms",
        ),
        ("focus_due", "focus_pending", "account,state,due"),
        ("focus_recent", "focus_items", "account,chat,at"),
    ] {
        let owner: Option<String> = sql(db
            .query_row(
                "SELECT tbl_name FROM sqlite_schema WHERE type='index' AND name=?",
                [index],
                |r| r.get(0),
            )
            .optional())?;
        if let Some(owner) = owner {
            valid(
                owner == table
                    && columns(
                        db,
                        index,
                        "SELECT group_concat(name,',') FROM (SELECT name FROM pragma_index_info(?) ORDER BY seqno)",
                    )? == keys,
            )?;
        } else {
            valid(!current || !tables.contains(table))?;
        }
    }
    valid(!sql(db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') OR upper(sql) LIKE 'CREATE VIRTUAL TABLE%')",[],|r|r.get::<_,bool>(0)))?)?;
    if files::account_id(id) {
        let mut stmt = sql(db.prepare("SELECT account_key,binding_json FROM bindings"))?;
        let mut rows = sql(stmt.query([]))?;
        let row = sql(rows.next())?.ok_or_else(invalid)?;
        valid(
            sql(row.get::<_, String>(0))? == id
                && bound(&sql(row.get::<_, String>(1))?)? == id
                && sql(rows.next())?.is_none(),
        )?;
    }
    Ok(())
}

fn bound(raw: &str) -> NativeResult<String> {
    let b: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    vesivo_core::binding_key(&b).map_err(|_| invalid())
}
pub(super) fn verify_accounts(
    db: &Connection,
    accounts: &BTreeSet<String>,
    data: &Path,
) -> NativeResult<()> {
    let mut stmt = sql(db.prepare("SELECT account_key,binding_json FROM accounts"))?;
    let mut rows = sql(stmt.query([]))?;
    let mut known = BTreeSet::new();
    while let Some(row) = sql(rows.next())? {
        let key: String = sql(row.get(0))?;
        valid(bound(&sql(row.get::<_, String>(1))?)? == key && known.insert(key))?;
    }
    // Only the exact, receipted account operation may explain a difference.
    // The preflight compares paths and keys without opening any live database.
    vesivo_core::reconcile_account_set(db, data, &mut known).map_err(|_| invalid())?;
    if !known.is_subset(accounts) {
        return Err(missing());
    }
    valid(&known == accounts)?;
    if let Some(active) = sql(db
        .query_row(
            "SELECT value FROM settings WHERE key='activeKey'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional())?
    {
        let key: Option<String> = serde_json::from_str(&active).map_err(|_| invalid())?;
        valid(key.is_none_or(|k| known.contains(&k)))?;
    }
    Ok(())
}

fn hash_field(hash: &mut Sha256, v: ValueRef<'_>) {
    match v {
        ValueRef::Null => hash.update([0]),
        ValueRef::Integer(x) => {
            hash.update([1]);
            hash.update(x.to_le_bytes());
        }
        ValueRef::Real(x) => {
            hash.update([2]);
            hash.update(x.to_bits().to_le_bytes());
        }
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            hash.update([if matches!(v, ValueRef::Text(_)) { 3 } else { 4 }]);
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
    }
}

fn stable_json(value: &str, table: &str) -> NativeResult<Vec<u8>> {
    let mut v: Value = serde_json::from_str(value).map_err(|_| invalid())?;
    let obj = v.as_object_mut().ok_or_else(invalid)?;
    match table {
        "settings" => {
            obj.remove("profileInstance");
        }
        "agent_memory_proposals" => {
            obj.remove("memoryId");
        }
        "agent_tasks" => {
            obj.remove("updatedAtMs");
            if let Some(steps) = obj.get_mut("steps").and_then(Value::as_array_mut) {
                for step in steps.iter_mut().filter_map(Value::as_object_mut) {
                    step.remove("completedAtMs");
                    if let Some(result) = step.get_mut("result").and_then(Value::as_object_mut) {
                        result.remove("recoveredAtMs");
                    }
                }
            }
        }
        _ => {}
    }
    serde_json::to_vec(&v).map_err(|_| invalid())
}

pub(super) fn seal(db: &Connection, id: &str) -> NativeResult<Seal> {
    valid(sql(db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)))? == "ok")?;
    let version = check_version(db, id, false)?;
    let schema = sql_names(
        db,
        "SELECT json_array(type,name,tbl_name,sql) FROM sqlite_schema ORDER BY name",
    )?;
    let tables = sql_names(db, "SELECT name FROM sqlite_schema WHERE type='table'")?;
    let indexes = sql(db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='index'",
        [],
        |r| r.get::<_, i64>(0),
    ))?;
    let mut full = Sha256::new();
    full.update(version.to_le_bytes());
    for line in schema {
        hash_field(&mut full, ValueRef::Text(line.as_bytes()));
    }
    let mut stable = full.clone();
    let mut restart = full.clone();
    let mut counts = BTreeMap::new();
    for table in &tables {
        valid(
            table
                .bytes()
                .all(|b| b == b'_' || b.is_ascii_alphanumeric()),
        )?;
        let mut stmt = sql(db.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid")))?;
        let names = stmt
            .column_names()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut rows = sql(stmt.query([]))?;
        for h in [&mut full, &mut stable, &mut restart] {
            hash_field(h, ValueRef::Text(table.as_bytes()));
        }
        let mut count = 0;
        while let Some(row) = sql(rows.next())? {
            let setting = if table == "settings" {
                sql(row.get::<_, String>(0))?
            } else {
                String::new()
            };
            // Native model publication increments revision before first
            // activation. The independent trial may have no model to publish.
            let revision = setting == "revision";
            if !revision {
                count += 1;
            }
            for (idx, name) in names.iter().enumerate() {
                let v = sql(row.get_ref(idx))?;
                hash_field(&mut full, v);
                if revision {
                    continue;
                }
                // A restart can publish metadata again, increasing revision.
                // Every other value must match the checked live copy exactly.
                hash_field(&mut restart, v);
                // Newly generated instance ids and interruption timestamps
                // differ between trial and real startup. Keep every stable key,
                // state, counter, content digest and operation UUID.
                match (table.as_str(), name.as_str()) {
                    ("settings", "value")
                        if matches!(
                            setting.as_str(),
                            "configInstance"
                                | "externalProfileInstance"
                                | "legacySharedConfigInstance"
                        ) =>
                    {
                        ()
                    }
                    ("model_generation", "generation")
                    | ("operations", "updated_at_ms")
                    | ("agent_operations", "updated_ms")
                    | ("agent_memory_proposals", "memory_id") => (),
                    ("settings", "value") if setting == "connection" => {
                        hash_field(
                            &mut stable,
                            ValueRef::Text(&stable_json(
                                sql(row.get_ref(idx))?.as_str().map_err(|_| invalid())?,
                                table,
                            )?),
                        );
                    }
                    ("agent_tasks", "task_json") | ("agent_memory_proposals", "memory_json") => {
                        hash_field(
                            &mut stable,
                            ValueRef::Text(&stable_json(
                                v.as_str().map_err(|_| invalid())?,
                                table,
                            )?),
                        );
                    }
                    _ => hash_field(&mut stable, v),
                }
            }
        }
        counts.insert(table.clone(), count);
    }
    Ok(Seal {
        version,
        indexes,
        counts,
        full: format!("{:x}", full.finalize()),
        restart: format!("{:x}", restart.finalize()),
        stable: format!("{:x}", stable.finalize()),
    })
}

// Even a future change to the model or worker constructors must never read
// a credential, invoke a model or send a Feishu request during preflight.
pub(super) struct Offline;
impl crate::model::Vault for Offline {
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        Err(invalid())
    }
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        Err(invalid())
    }
    fn delete(&self, _: &str) -> NativeResult<()> {
        Err(invalid())
    }
}
impl vesivo_core::Host for Offline {
    fn emit(&self, _: Value) {}
    fn call(&self, _: &str, _: Value) -> vesivo_core::Result<Value> {
        Err(vesivo_core::safe_error("permission"))
    }
}
#[cfg(test)]
pub(super) fn trial(root: &Path) -> NativeResult<()> {
    trial_copy(root, root)
}
pub(super) fn trial_copy(root: &Path, source: &Path) -> NativeResult<()> {
    let model =
        crate::model::ModelStore::open_with_vault(&root.join("native.sqlite"), Arc::new(Offline))?;
    let metadata = model.internal_metadata()?;
    let mut service = if root == source {
        vesivo_core::Service::open(root, Arc::new(Offline))
    } else {
        vesivo_core::Service::open_migration_trial(root, source, Arc::new(Offline))
    }
    .map_err(|_| invalid())?;
    // Match Worker::sync_model_metadata. The host cache starts as null.
    // Publishing a configured model bumps the local revision while external
    // work is still gated. Never execute runtime.startup on a trial copy.
    if !metadata.is_null() {
        let reply = service.handle(
            &serde_json::json!({
                "requestId": "takeover-model", "method":"native.modelChanged",
                "params":{"model":metadata}
            }),
            true,
        );
        valid(reply["ok"] == true)?;
    }
    let state = service.snapshot().map_err(|_| invalid())?;
    valid(
        state["schemaVersion"] == 2
            && state["runtime"]["activeReads"] == 0
            && state["autonomousEnabled"] == false
            && state["writesEnabled"] == false
            && state["connection"]["canOpenBrowser"] == false,
    )
}
