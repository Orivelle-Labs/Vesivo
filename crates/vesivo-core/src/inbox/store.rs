use super::data::Traffic;
use super::*;
use rusqlite::{OpenFlags, TransactionBehavior};
use std::cell::RefCell;
use std::io::ErrorKind;

const SCHEMA: &str = include_str!("messages.sql");

fn invalid_store() -> Error {
    Error::new("storage", "消息库或账号绑定不完整，已保留本地数据。")
}

pub(super) fn account_directory(root: &Path, key: &str, new: bool) -> Result<PathBuf> {
    if !fingerprint(&json!(key)) {
        return Err(invalid_store());
    }
    let mut dir = root.to_owned();
    for name in ["accounts", key] {
        dir.push(name);
        if new && !dir.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        if !fs::symlink_metadata(&dir)?.is_dir() {
            return Err(invalid_store());
        }
    }
    Ok(dir)
}

pub(super) struct Store {
    pub(super) db: Connection,
    pub(super) key: String,
    pub(super) owner: String,
    pub(super) traffic: RefCell<Option<Traffic>>,
    // Drop after the SQLite handle, never release the lock while it is open.
    _lock: Owner,
}
impl Store {
    pub(super) fn open(root: &Path, key: &str, binding: &V, new: bool, now: i64) -> Result<Self> {
        if key != binding_key(binding)? {
            return Err(invalid_store());
        }
        let dir = account_directory(root, key, new)?;
        let lock = Owner::acquire(dir.join("messages.sqlite.lock"))?;
        let path = dir.join("messages.sqlite");
        let existed = path.try_exists()?;
        if !existed && !new {
            return Err(invalid_store());
        }
        for name in [
            "messages.sqlite",
            "messages.sqlite-wal",
            "messages.sqlite-shm",
            "messages.sqlite-journal",
        ] {
            match fs::symlink_metadata(dir.join(name)) {
                Ok(info)
                    if !existed
                        || !info.is_file()
                        || info.nlink() != 1
                        || (name == "messages.sqlite" && info.len() == 0) =>
                {
                    return Err(invalid_store());
                }
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        if !existed {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
        }
        let mut db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=1).contains(&version) {
            return fail("unsupported", "消息库版本不兼容，未执行迁移。");
        }
        if existed {
            for table in ["bindings", "chats", "messages", "operations", "sync_runs"] {
                let mut q = db.prepare(&format!(
                    "SELECT 1 FROM {table} WHERE account_key<>? LIMIT 1"
                ))?;
                if q.exists([key])? {
                    return Err(invalid_store());
                }
            }
            let saved: String = db.query_row(
                "SELECT binding_json FROM bindings WHERE account_key=?",
                [key],
                |r| r.get(0),
            )?;
            if binding_key(&parse(&saved)?)? != key {
                return Err(invalid_store());
            }
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        db.execute_batch("PRAGMA secure_delete=ON; PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        if !existed {
            tx.execute(
                "INSERT INTO bindings VALUES (?,?)",
                params![key, binding.to_string()],
            )?;
        }
        tx.execute("UPDATE operations SET status='unknown',updated_at_ms=? WHERE account_key=? AND status='sending'",params![now,key])?;
        // Old 0.3.0 stores have a complete schema and user_version 0.
        // No data or approval JSON is regenerated here.
        if version == 0 {
            tx.pragma_update(None, "user_version", 1)?;
        }
        tx.commit()?;
        Ok(Self {
            db,
            key: key.into(),
            owner: s(&binding["userOpenId"]).into(),
            traffic: RefCell::default(),
            _lock: lock,
        })
    }
    pub(super) fn chat(&self, id: &str) -> Result<Option<V>> {
        Ok(self.db.query_row("SELECT chat_type,history_start_sec,checkpoint_sec,baseline_done FROM chats WHERE account_key=? AND chat_id=?",params![self.key,id],|r|Ok(json!({
            "chatId":id,"chatType":r.get::<_,String>(0)?,"historyStartSec":r.get::<_,i64>(1)?,
            "checkpointSec":r.get::<_,Option<i64>>(2)?,"baselineDone":r.get::<_,bool>(3)?
        }))).optional()?)
    }
    pub(super) fn select_chat(&self, id: &str, kind: &str, start: i64) -> Result<V> {
        if !matches!(kind, "group" | "p2p") || start < 0 || id.trim().is_empty() {
            return Err(invalid_store());
        }
        self.db.execute("INSERT OR IGNORE INTO chats(account_key,chat_id,chat_type,history_start_sec) VALUES (?,?,?,?)",params![self.key,id,kind,start])?;
        let chat = self.chat(id)?.ok_or_else(invalid_store)?;
        if chat["chatType"] != kind || chat["historyStartSec"] != start {
            return fail("permission", "已确认的会话基线不可更改。");
        }
        Ok(chat)
    }

    pub(super) fn commit_window(
        &self,
        id: &str,
        messages: &[V],
        end: i64,
        baseline: bool,
        summary: &mut V,
        now: i64,
    ) -> Result<HashSet<String>> {
        let tx = self.db.unchecked_transaction()?;
        let chat = self.chat(id)?.ok_or_else(invalid_store)?;
        if end
            < chat["checkpointSec"]
                .as_i64()
                .unwrap_or_else(|| n(&chat["historyStartSec"]))
            || baseline == yes(&chat["baselineDone"])
        {
            return fail("conflict", "消息读取窗口与当前基线不一致。");
        }
        let mut inserted = HashSet::new();
        let mut duplicate_count = n(&summary["duplicateCount"]);
        let mut latencies = Vec::new();
        {
            let mut lookup =
                tx.prepare("SELECT chat_id FROM messages WHERE account_key=? AND message_id=?")?;
            let mut save = tx.prepare("INSERT INTO messages VALUES (?,?,?,?,?,?,?)")?;
            for message in messages {
                validate_message(message, id)?;
                let mid = s(&message["messageId"]);
                if let Some(known) = lookup
                    .query_row(params![self.key, mid], |r| r.get::<_, String>(0))
                    .optional()?
                {
                    if known != id {
                        return fail("protocol", "消息已归属其他会话。");
                    }
                    duplicate_count += 1;
                    continue;
                }
                save.execute(params![
                    self.key,
                    mid,
                    id,
                    message.to_string(),
                    now,
                    baseline,
                    !baseline && message["msgType"] != "system"
                ])?;
                inserted.insert(mid.to_owned());
                if !baseline {
                    latencies.push((now - n(&message["createTimeMs"])).max(0));
                }
            }
        }
        if summary.get("insertedCount").is_some() {
            summary["insertedCount"] = json!(inserted.len());
            summary["duplicateCount"] = json!(duplicate_count);
            summary["observedLatencyMs"] = json!(latencies);
            summary["completedAtMs"] = json!(now);
        }
        if tx.execute(
            "UPDATE chats SET checkpoint_sec=?,baseline_done=1 WHERE account_key=? AND chat_id=?",
            params![end, self.key, id],
        )? != 1
        {
            return Err(invalid_store());
        }
        tx.execute(
            "INSERT INTO sync_runs(account_key,chat_id,summary_json) VALUES (?,?,?)",
            params![self.key, id, summary.to_string()],
        )?;
        tx.commit()?;
        if !inserted.is_empty() {
            self.traffic.replace(None);
        }
        Ok(inserted)
    }

    pub(super) fn classify(&self, msg: &V) -> Result<&'static str> {
        if msg["msgType"] == "system" {
            return Ok("system");
        }
        if msg["sender"]["id"] != self.owner || msg["sender"]["type"] != "user" {
            return Ok("peer");
        }
        let known:Option<String>=self.db.query_row("SELECT operation_json FROM operations WHERE account_key=? AND platform_message_id=? AND status IN ('accepted','verified')",params![self.key,s(&msg["messageId"])],|r|r.get(0)).optional()?;
        if let Some(raw) = known {
            let op = parse(&raw)?;
            if matches_message(&op, msg) {
                return Ok("agent_echo");
            }
        }
        Ok("self_unattributed")
    }
    pub(super) fn messages(&self, chat: &str, ids: Option<&V>) -> Result<Vec<V>> {
        let mut query=self.db.prepare("SELECT message_json,baseline,eligible_for_reply,first_seen_ms FROM messages WHERE account_key=? AND chat_id=? AND (? IS NULL OR message_id IN (SELECT value FROM json_each(?3))) ORDER BY first_seen_ms,message_id")?;
        let mut rows = query.query(params![self.key, chat, ids.map(V::to_string)])?;
        let mut messages = Vec::new();
        while let Some(r) = rows.next()? {
            let mut m = parse(&r.get::<_, String>(0)?)?;
            if !m.is_object() || m["chatId"] != chat {
                return Err(invalid_store());
            }
            let source = self.classify(&m)?;
            m["source"] = json!(source);
            m["baseline"] = json!(r.get::<_, bool>(1)?);
            m["eligibleForReply"] =
                json!(source == "peer" && !yes(&m["bodyDeleted"]) && r.get::<_, bool>(2)?);
            m["firstSeenMs"] = json!(r.get::<_, i64>(3)?);
            messages.push(m);
        }
        Ok(messages)
    }
}

pub(super) fn matches_message(op: &V, m: &V) -> bool {
    let content = if yes(&op["bodyDeleted"]) {
        fingerprint(&op["contentSha256"])
            && if yes(&m["bodyDeleted"]) {
                m["contentSha256"] == op["contentSha256"]
            } else {
                m["text"].is_string() && sha256(s(&m["text"])) == s(&op["contentSha256"])
            }
    } else {
        m["text"].is_string() && m["text"] == op["text"]
    };
    m["chatId"] == op["chatId"]
        && m["msgType"] == "text"
        && content
        && (m["parentId"] == op["parentMessageId"]
            || m["parentId"] == "" && op["parentMessageId"].is_null())
}
pub(super) fn validate_message(m: &V, chat: &str) -> Result<()> {
    let sender = &m["sender"];
    if !required(&m["messageId"])
        || m["chatId"] != chat
        || !required(&m["msgType"])
        || !required(&sender["type"])
        || !(required(&sender["id"])
            || m["msgType"] == "system" && sender.get("id") == Some(&V::Null))
        || !integer(&m["createTimeMs"], 0, i64::MAX)
        || m.get("text").is_some_and(|t| !t.is_string())
    {
        return fail("protocol", "消息内容、发送者或会话无效。");
    }
    Ok(())
}
impl Service {
    pub(crate) fn inbox_init(&mut self) -> Result<()> {
        let mut q = self
            .db
            .prepare("SELECT account_key,binding_json FROM accounts ORDER BY account_key")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let binding = parse(&row.get::<_, String>(1)?)?;
            let store = Store::open(&self.root, &key, &binding, false, self.now())?;
            self.inbox.stores.insert(key, store);
        }
        let key = self.active_key()?;
        if !key.is_empty() && !self.inbox.stores.contains_key(&key) {
            return Err(invalid_store());
        }
        Ok(())
    }
    pub(crate) fn ensure_store(&mut self, key: &str) -> Result<()> {
        if !self.inbox.stores.contains_key(key) {
            let raw: String = self.db.query_row(
                "SELECT binding_json FROM accounts WHERE account_key=?",
                [key],
                |r| r.get(0),
            )?;
            let store = Store::open(&self.root, key, &parse(&raw)?, true, self.now())?;
            self.inbox.stores.insert(key.to_owned(), store);
        }
        Ok(())
    }
    pub(super) fn current_store(&self) -> Result<&Store> {
        self.inbox
            .stores
            .get(&self.active_key()?)
            .ok_or_else(invalid_store)
    }
    pub(crate) fn list_messages(&self, chat: &str, ids: Option<&V>) -> Result<Vec<V>> {
        if self.active_key()?.is_empty() {
            return Ok(Vec::new());
        }
        self.current_store()?.messages(chat, ids)
    }
}
