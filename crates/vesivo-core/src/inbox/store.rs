use super::data::Traffic;
use super::*;
use rusqlite::{OpenFlags, TransactionBehavior};
use std::cell::RefCell;
use std::io::ErrorKind;

pub(super) const SCHEMA: &str = include_str!("messages.sql");

pub(super) fn message_identity(m: &V) -> V {
    let mut identity = json!({"messageId":m["messageId"],"chatId":m["chatId"],"msgType":m["msgType"],
        "sender":{"type":m["sender"]["type"],"id":m["sender"]["id"]},"createTimeMs":m["createTimeMs"]});
    if let Some(thread) = crate::topic::id(m) {
        identity["threadId"] = json!(thread);
    }
    identity
}

// Bind a missing thread only after verifying the original message identity.
// Never reassign an existing thread or replay a body.
fn attach_thread(old: &mut V, fresh: &V) -> Result<()> {
    if !old["threadId"].is_null() || !topic::valid(&fresh["threadId"]) {
        return fail("protocol", "消息所属话题无法核对。");
    }
    old["threadId"] = fresh["threadId"].clone();
    if message_identity(old) != message_identity(fresh) {
        return fail("protocol", "无法核实话题的原消息。");
    }
    Ok(())
}

// A recall can arrive with a body. Preserve the original identity only.
fn recalled(m: &V) -> V {
    let mut value = message_identity(m);
    value["deleted"] = json!(true);
    value
}

pub(super) fn invalid_store() -> Error {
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
            platform::create_private_dir(&dir)?;
            platform::sync_dir(dir.parent().ok_or_else(invalid_store)?)?;
        }
        #[cfg(unix)]
        platform::check_owned_dir(&dir).map_err(|_| invalid_store())?;
        #[cfg(windows)]
        platform::check_private_dir(&dir).map_err(|_| invalid_store())?;
    }
    Ok(dir)
}

pub(super) struct Store {
    pub(super) db: Connection,
    pub(super) key: String,
    pub(super) owner: String,
    pub(super) traffic: RefCell<Option<Traffic>>,
    pub(super) file_id: platform::FileId,
    // Drop after the SQLite handle, never release the lock while it is open.
    _lock: Owner,
}
impl Store {
    pub(super) fn open(root: &Path, key: &str, binding: &V, now: i64) -> Result<Self> {
        if key != binding_key(binding)? {
            return Err(invalid_store());
        }
        let dir = account_directory(root, key, false)?;
        let lock = Owner::acquire(dir.join("messages.sqlite.lock"))?;
        let path = dir.join("messages.sqlite");
        let main = platform::owned_file(&path)?;
        if main.len == 0 {
            return Err(invalid_store());
        }
        for name in [
            "messages.sqlite-wal",
            "messages.sqlite-shm",
            "messages.sqlite-journal",
        ] {
            match platform::check_owned_file(dir.join(name)) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(_) => return Err(invalid_store()),
                Ok(()) => (),
            }
        }
        let mut db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=1).contains(&version) {
            return fail("unsupported", "消息库版本不兼容，未执行迁移。");
        }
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
        if platform::path_id(&path)? != main.id {
            return Err(invalid_store());
        }
        platform::set_private_file(&path)?;
        db.execute_batch("PRAGMA secure_delete=ON; PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let backfill = !tx.table_exists(None, "inbox_traffic")?;
        let import_counters = !tx.table_exists(None, "data_counters")?;
        tx.execute_batch(SCHEMA)?;
        if tx.exists("SELECT 1 FROM message_quotes WHERE account_key<>?", [key])? {
            return Err(invalid_store());
        }
        Self::init_counters(&tx, key, now, import_counters)?;
        if backfill {
            Self::count_incoming(&tx, key, s(&binding["userOpenId"]), i64::MIN)?;
        } else if tx.exists("SELECT 1 FROM inbox_traffic WHERE account_key<>?", [key])? {
            return Err(invalid_store());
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
            file_id: main.id,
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
        (messages, quotes): (&[V], &[V]),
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
        let mut new_bodies = 0;
        let mut duplicate_count = n(&summary["duplicateCount"]);
        let mut latencies = Vec::new();
        let mut first_row = None;
        // A dormant chat can reopen with a week-old checkpoint. Its two
        // seconds of overlap must not resurrect rows already aged out.
        let overlap = n(&chat["checkpointSec"]).saturating_mul(1000);
        {
            let mut lookup = tx.prepare(
                "SELECT chat_id,json_extract(message_json,'$.threadId')
                 FROM messages WHERE account_key=? AND message_id=?",
            )?;
            let mut save = tx.prepare("INSERT INTO messages VALUES (?,?,?,?,?,?,?)")?;
            let mut supersede = tx.prepare(
                "DELETE FROM message_quotes WHERE account_key=? AND chat_id=? AND message_id=?
                 RETURNING message_json",
            )?;
            for message in messages {
                validate_message(message, id)?;
                let mid = s(&message["messageId"]);
                let at = n(&message["createTimeMs"]);
                if let Some((known, thread)) = lookup
                    .query_row(params![self.key, mid], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                    })
                    .optional()?
                {
                    if known != id {
                        return fail("protocol", "消息已归属其他会话。");
                    }
                    if thread.as_deref() != crate::topic::id(message)
                        && !(yes(&message["deleted"]) && message["threadId"].is_null())
                    {
                        // An existing ordinary message can only become a root.
                        if ["rootId", "parentId"].iter().any(|&key| {
                            required(&message[key]) && message[key] != message["messageId"]
                        }) {
                            return fail("protocol", "消息所属话题无法核对。");
                        }
                        let mut old = self.stored_message(id, mid)?.ok_or_else(invalid_store)?;
                        attach_thread(&mut old, message)?;
                        summary["threadAttached"] = json!(true);
                        tx.execute(
                            "UPDATE messages SET message_json=? WHERE account_key=? AND chat_id=? AND message_id=?",
                            params![old.to_string(), self.key, id, mid],
                        )?;
                    }
                    // The overlap can carry a recall of a previously
                    // quoted message. A duplicate must never restore it.
                    if yes(&message["deleted"])
                        && let Some(old) = self.stored_message(id, mid)?
                        && n(&old["createTimeMs"]) == at
                    {
                        tx.execute(
                            "UPDATE messages SET eligible_for_reply=0, message_json=?
                             WHERE account_key=? AND chat_id=? AND message_id=?",
                            params![recalled(&old).to_string(), self.key, id, mid],
                        )?;
                    }
                    duplicate_count += 1;
                    continue;
                }
                if !baseline && at <= overlap && at < retention::cutoff(now) {
                    // Pending reviews can retain a quote past the cutoff.
                    // Apply a late recall without creating a history row.
                    if yes(&message["deleted"]) {
                        tx.execute(
                            "UPDATE message_quotes SET message_json=?
                            WHERE account_key=? AND chat_id=? AND message_id=?
                            AND json_extract(message_json,'$.createTimeMs')=?",
                            params![recalled(message).to_string(), self.key, id, mid, at],
                        )?;
                    }
                    duplicate_count += 1;
                    continue;
                }
                let cached = supersede
                    .query_row(params![self.key, id, mid], |row| row.get::<_, String>(0))
                    .optional()?;
                let mut cached = cached.as_deref().map(parse).transpose()?;
                if let Some(q) = cached.as_mut()
                    && !topic::same(q, message)
                    && !(yes(&message["deleted"]) && message["threadId"].is_null())
                {
                    // Older quote caches omitted the thread even for child
                    // replies. The full page supplies it, including on tombstones.
                    attach_thread(q, message)?;
                }
                // A delayed list page cannot undo a recall or a local deletion.
                let removed = cached
                    .as_ref()
                    .filter(|q| yes(&q["deleted"]) || yes(&q["bodyDeleted"]));
                if let Some(q) = removed
                    && (q["messageId"] != mid || q["chatId"] != id || n(&q["createTimeMs"]) != at)
                {
                    return Err(safe_error("protocol"));
                }
                let row = removed.unwrap_or(message);
                // A reply can first arrive as a quote. Promoting it to
                // ordinary history must not count the same saved body twice.
                if !yes(&message["deleted"])
                    && data::has_body(row)
                    && !cached.as_ref().is_some_and(data::has_body)
                {
                    new_bodies += 1;
                }
                save.execute(params![
                    self.key,
                    mid,
                    id,
                    if yes(&message["deleted"]) {
                        recalled(row).to_string()
                    } else {
                        row.to_string()
                    },
                    now,
                    baseline,
                    !baseline
                        && removed.is_none()
                        && message["msgType"] != "system"
                        && !yes(&message["deleted"])
                ])?;
                first_row.get_or_insert(tx.last_insert_rowid());
                inserted.insert(mid.to_owned());
                if !baseline {
                    latencies.push((now - n(&message["createTimeMs"])).max(0));
                }
            }
        }
        for quote in quotes {
            new_bodies += i64::from(self.cache_quote(id, quote)?);
        }
        self.count_additions(now, inserted.len() as i64, new_bodies)?;
        // A full window may contain only duplicates. Release deferred mentions
        // with its transaction, never on a partial page or an invisible thread.
        if !baseline && chat["chatType"] == "group" && !yes(&summary["mentionBackfill"]) {
            let ready = tx.execute(
                "UPDATE messages SET message_json=json_remove(message_json,'$.mentionAwaitingHistory')
                 WHERE account_key=?1 AND chat_id=?2 AND first_seen_ms<=?3
                   AND CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.mentionEnabledAtMs') END='integer'
                   AND json_extract(message_json,'$.mentionAwaitingHistory')=1
                   AND (json_extract(message_json,'$.threadId') IS NULL OR
                        json_extract(message_json,'$.threadId') IN (SELECT key FROM json_each(?4) WHERE value=1))",
                params![self.key, id, end.saturating_mul(1000), summary["threads"].to_string()],
            )?;
            if ready > 0 {
                summary["mentionsReady"] = json!(ready);
            }
        }
        if !baseline && let Some(first) = first_row {
            Self::count_incoming(&tx, &self.key, &self.owner, first)?;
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
    // A dispatch lookup can reveal an edit even when the collection cursor
    // has passed this message. Only update this exact, still-visible peer row.
    // Never create an inbox event, revive deleted bodies or move the cursor.
    pub(super) fn refresh_reply_source(&self, old: &V, fresh: &V) -> Result<bool> {
        let chat = s(&old["chatId"]);
        validate_message(fresh, chat)?;
        if fresh["messageId"] != old["messageId"]
            || !crate::topic::same(old, fresh)
            || fresh["createTimeMs"] != old["createTimeMs"]
            || fresh["sender"]["id"] != old["sender"]["id"]
            || fresh["sender"]["type"] != old["sender"]["type"]
            || fresh["msgType"] != old["msgType"]
            || yes(&fresh["bodyDeleted"])
            || yes(&old["bodyDeleted"])
            || yes(&old["deleted"])
            || old["source"] != "peer"
        {
            return fail("permission", "无法核对原来信，未发送。");
        }
        if !yes(&fresh["deleted"])
            && [
                "text",
                "parentId",
                "richText",
                "imageKeys",
                "cloudLinks",
                "mentionOpenIds",
                "mentionsAll",
                "unverifiedAll",
            ]
            .iter()
            .all(|field| old[*field] == fresh[*field])
        {
            return Ok(false);
        }
        if n(&fresh["updateTimeMs"]) < n(&old["updateTimeMs"]) && !yes(&fresh["deleted"]) {
            return fail("conflict", "原来信版本不一致，未发送。");
        }
        let updated = if yes(&fresh["deleted"]) {
            recalled(old)
        } else {
            let mut updated = fresh.clone();
            if yes(&old["mentionBackfill"]) {
                updated["mentionBackfill"] = json!(true);
                updated["mentionEnabledAtMs"] = old["mentionEnabledAtMs"].clone();
            }
            updated
        };
        if self.db.execute(
            "UPDATE messages SET message_json=? WHERE account_key=? AND chat_id=? AND message_id=?
            AND NOT coalesce(json_extract(message_json,'$.bodyDeleted'),0)
            AND NOT coalesce(json_extract(message_json,'$.deleted'),0)",
            params![updated.to_string(), self.key, chat, s(&old["messageId"])],
        )? != 1
        {
            return Err(safe_error("conflict"));
        }
        Ok(true)
    }
    pub(super) fn stored_message(&self, chat: &str, id: &str) -> Result<Option<V>> {
        let mut q = self.db.prepare_cached(
            "SELECT message_json FROM messages WHERE account_key=? AND chat_id=? AND message_id=?",
        )?;
        let raw: Option<String> = q
            .query_row(params![self.key, chat, id], |r| r.get(0))
            .optional()?;
        raw.as_deref().map(parse).transpose()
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
            m["eligibleForReply"] = json!(
                source == "peer"
                    && !yes(&m["deleted"])
                    && !yes(&m["bodyDeleted"])
                    && r.get::<_, bool>(2)?
            );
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
    let parent = if topic::valid(&op["threadId"]) {
        // In a Feishu thread parent_id and root_id can both name the root,
        // even when the reply command addressed a particular child.
        platform_id(&op["threadRootId"], "om_")
            && m["rootId"] == op["threadRootId"]
            && (m["parentId"] == op["parentMessageId"] || m["parentId"] == op["threadRootId"])
    } else {
        op["threadId"].is_null()
            && (m["parentId"] == op["parentMessageId"]
                || m["parentId"] == "" && op["parentMessageId"].is_null())
    };
    m["chatId"] == op["chatId"]
        && crate::topic::same(op, m)
        && m["msgType"] == "text"
        && content
        && parent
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
    pub(crate) fn inbox_init(&mut self, source: &Path) -> Result<()> {
        self.recover_account_change(source)?;
        let mut q = self
            .db
            .prepare("SELECT account_key,binding_json FROM accounts ORDER BY account_key")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let binding = parse(&row.get::<_, String>(1)?)?;
            let store = Store::open(&self.root, &key, &binding, self.now())?;
            self.inbox.stores.insert(key, store);
        }
        let key = self.active_key()?;
        if !key.is_empty() && !self.inbox.stores.contains_key(&key) {
            return Err(invalid_store());
        }
        self.init_unread()?;
        Ok(())
    }
    pub(super) fn current_store(&self) -> Result<&Store> {
        self.inbox
            .stores
            .get(&self.active_key()?)
            .ok_or_else(invalid_store)
    }
    // Historic rows may outlive an earlier grant. Match the collector's
    // inclusive history limit and strictly later automatic-consent instant.
    pub(crate) fn local_read_start_ms(&self, chat: &V, grant: &V) -> Result<i64> {
        if !yes(&chat["actions"]["read_context"])
            || !self.has_message_scope(chat)
            || (grant["scope"] == "global") != (chat["readMode"] == "inherit")
            || !integer(&grant["earliestReadSec"], 0, i64::MAX)
            || yes(&grant["automatic"]) && !integer(&grant["approvedAtMs"], 0, i64::MAX)
        {
            return Err(safe_error("permission"));
        }
        let mut start = n(&grant["earliestReadSec"]);
        if let Some(stored) = self.current_store()?.chat(s(&chat["chatId"]))? {
            if stored["chatType"] != chat["chatType"] {
                return Err(safe_error("permission"));
            }
            start = start.max(n(&stored["historyStartSec"]));
        }
        let mut since = start.saturating_mul(1000);
        if yes(&grant["automatic"]) {
            since = since.max(n(&grant["approvedAtMs"]).saturating_add(1));
        }
        Ok(since)
    }
    // Only a completed history window moves this cursor. Starting a read,
    // a failed page or a mention-only search cannot prove there was no reply.
    pub(crate) fn collected_until_ms(&self, chat: &str) -> Result<i64> {
        Ok(self
            .current_store()?
            .chat(chat)?
            .filter(|c| yes(&c["baselineDone"]))
            .map(|c| n(&c["checkpointSec"]).saturating_mul(1000))
            .unwrap_or_default())
    }
    // A verified send may precede its local echo. Once the echo exists,
    // a withdrawal or changed topic invalidates it as conversation context.
    pub(crate) fn sent_source_current(&self, e: &V) -> Result<bool> {
        Ok(self
            .current_store()?
            .stored_message(s(&e["chatId"]), s(&e["messageId"]))?
            .is_none_or(|m| !yes(&m["deleted"]) && !yes(&m["bodyDeleted"]) && topic::same(&m, e)))
    }

    pub(crate) fn list_messages(&self, chat: &str, ids: Option<&V>) -> Result<Vec<V>> {
        if self.active_key()?.is_empty() {
            return Ok(Vec::new());
        }
        self.current_store()?.messages(chat, ids)
    }
}
