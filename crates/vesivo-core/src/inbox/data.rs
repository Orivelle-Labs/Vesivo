use super::*;
use chrono::{Days, Duration, Local, NaiveDate, TimeZone, Timelike};

mod topics;

// Count a message only on first insertion. UTC quarter hours preserve local
// hour boundaries across DST and half/quarter-hour time zones.
const BUCKET: i64 = 15 * 60_000;
type TrafficKey = (i64, i32);
pub(super) struct Traffic {
    key: TrafficKey,
    at: i64,
    next: i64,
    value: V,
}

fn midnight(date: NaiveDate) -> Result<i64> {
    // Pick the earlier instant in overlaps, the next valid local instant in
    // a midnight gap. Never assume 86,400 seconds between local day starts.
    let start = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| safe_error("storage"))?;
    for minute in 0..=1440 {
        if let Some(t) = Local
            .from_local_datetime(&(start + Duration::minutes(minute)))
            .earliest()
        {
            return Ok(t.timestamp_millis());
        }
    }
    Err(safe_error("storage"))
}

impl Store {
    // The account store has a single writer. In a window, newly inserted
    // rows form a contiguous suffix. A legacy backfill uses the same query
    // inside the transaction that creates the table.
    pub(super) fn count_incoming(
        tx: &rusqlite::Transaction<'_>,
        account: &str,
        owner: &str,
        first: i64,
    ) -> Result<()> {
        tx.execute(
            "INSERT INTO inbox_traffic(account_key,bucket_ms,chat_id,messages,mentions)
             SELECT m.account_key, json_extract(m.message_json,'$.createTimeMs') / ?1 * ?1,
                    m.chat_id, count(*), sum(CASE WHEN c.chat_type='group' AND (
                        coalesce(json_extract(m.message_json,'$.mentionsAll'),0)=1 OR EXISTS (
                            SELECT 1 FROM json_each(m.message_json,'$.mentionOpenIds') WHERE value=?2
                        )) THEN 1 ELSE 0 END)
             FROM messages m NOT INDEXED JOIN chats c ON c.account_key=m.account_key AND c.chat_id=m.chat_id
             WHERE m.rowid>=?3 AND m.account_key=?4 AND m.baseline=0 AND c.chat_type IN ('p2p','group')
               AND json_extract(m.message_json,'$.msgType')!='system'
               AND NOT (json_extract(m.message_json,'$.sender.id')=?2 AND json_extract(m.message_json,'$.sender.type')='user')
               AND NOT coalesce(json_extract(m.message_json,'$.deleted'),0)
               AND NOT coalesce(json_extract(m.message_json,'$.bodyDeleted'),0)
             GROUP BY 1,2,3
             ON CONFLICT(account_key,bucket_ms,chat_id) DO UPDATE
             SET messages=messages+excluded.messages, mentions=mentions+excluded.mentions",
            params![BUCKET, owner, first, account],
        )?;
        Ok(())
    }
    fn traffic_counts(&self, now: i64) -> Result<V> {
        let local = Local
            .timestamp_millis_opt(now)
            .single()
            .ok_or_else(|| safe_error("storage"))?;
        let today = local.date_naive();
        let key = (midnight(today)?, local.offset().local_minus_utc());
        if let Some(t) = self
            .traffic
            .borrow()
            .as_ref()
            .filter(|t| t.key == key && t.at <= now && now < t.next)
        {
            return Ok(t.value.clone());
        }
        let mut days = Vec::with_capacity(7);
        for delta in (0..7).rev() {
            let date = today
                .checked_sub_days(Days::new(delta))
                .ok_or_else(|| safe_error("storage"))?;
            days.push(json!({"p2p":0,"group":0,"mentions":0,"start":midnight(date)?}));
        }
        let mut hours = vec![json!({"p2p":0,"group":0,"mentions":0}); 24];
        let mut active = HashSet::new();
        let mut recent = HashSet::new();
        let mut next = i64::MAX;
        let week_start = n(&days[0]["start"]);
        let mut q = self.db.prepare(
            "SELECT t.chat_id,c.chat_type,t.bucket_ms,t.mentions,t.messages
             FROM inbox_traffic t JOIN chats c ON c.account_key=t.account_key AND c.chat_id=t.chat_id
             WHERE t.account_key=? AND t.bucket_ms>=?",
        )?;
        let mut rows = q.query(params![self.key, week_start])?;
        while let Some(row) = rows.next()? {
            let at: i64 = row.get(2)?;
            if at > now {
                next = next.min(at);
                continue;
            }
            let chat: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let mentioned: i64 = row.get(3)?;
            let count: i64 = row.get(4)?;
            let add = |bucket: &mut V| {
                bucket[kind.as_str()] = json!(n(&bucket[kind.as_str()]) + count);
                bucket["mentions"] = json!(n(&bucket["mentions"]) + mentioned);
            };
            let index = days
                .iter()
                .rposition(|d| at >= n(&d["start"]))
                .ok_or_else(|| safe_error("storage"))?;
            add(&mut days[index]);
            active.insert(chat.clone());
            if index == 6 {
                let hour = Local
                    .timestamp_millis_opt(at)
                    .single()
                    .ok_or_else(|| safe_error("storage"))?
                    .hour();
                add(&mut hours[hour as usize]);
                recent.insert(chat);
            }
        }
        let value =
            json!({"days":days,"hours":hours,"activeToday":recent.len(),"activeWeek":active.len()});
        self.traffic.replace(Some(Traffic {
            key,
            at: now,
            next,
            value: value.clone(),
        }));
        Ok(value)
    }

    fn delete_bodies(&self) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for (table, id, body, extra) in [
            ("message_quotes", "message_id", "message_json", ""),
            ("messages", "message_id", "message_json", ""),
            (
                "operations",
                "operation_id",
                "operation_json",
                ",last_result_json=NULL",
            ),
        ] {
            let mut update = tx.prepare(&format!(
                "UPDATE {table} SET {body}=?{extra} WHERE account_key=? AND {id}=?"
            ))?;
            // Only page keys and the current batch into memory. This also
            // avoids mutating rows under a live scan of the same table.
            let mut after = 0i64;
            loop {
                let batch=tx.prepare(&format!("SELECT rowid,{id},{body} FROM {table} WHERE account_key=? AND rowid>? ORDER BY rowid LIMIT 250"))?
                    .query_map(params![self.key,after],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                if batch.is_empty() {
                    break;
                }
                for (rowid, id, raw) in batch {
                    let mut value = parse(&raw)?;
                    // Keep only the deduplication marker, so a new reply
                    // cannot fetch the same cleared body a second time.
                    if table == "message_quotes" {
                        let deleted = yes(&value["deleted"]);
                        value = store::message_identity(&value);
                        if deleted {
                            value["deleted"] = json!(true);
                        }
                    }
                    let map = value.as_object_mut().ok_or_else(|| safe_error("storage"))?;
                    map.remove("richText");
                    map.remove("cloudLinks");
                    map.remove("imageKeys");
                    map.remove("mentionRefs");
                    super::retention::strip_body(&mut value)?;
                    update.execute(params![value.to_string(), self.key, id])?;
                    after = rowid;
                }
            }
        }
        tx.commit()?;
        self.db.execute_batch(
            "PRAGMA wal_checkpoint(TRUNCATE);VACUUM;PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        Ok(())
    }
}

fn page_range(p: &V, msg: &str) -> Result<(usize, usize)> {
    let offset = present(p, "offset", json!(0));
    let limit = present(p, "limit", json!(50));
    if !integer(&offset, 0, i64::MAX) || !integer(&limit, 1, 100) {
        return fail("validation", msg);
    }
    Ok((n(&offset) as usize, n(&limit) as usize))
}

impl Service {
    pub(crate) fn data_counts(&self) -> Result<V> {
        if self.active_key()?.is_empty() {
            return Ok(json!({"messageCount":0,"bodyCount":0,"operationCount":0,"unknownCount":0}));
        }
        let store = self.current_store()?;
        let (messages,bodies)=store.db.query_row(
            "SELECT count(*),(SELECT count(*) FROM message_quotes WHERE account_key=?1 AND
                (json_type(message_json,'$.text')='text' OR json_type(message_json,'$.richText')='text'))
                + count(*) FILTER(WHERE json_type(message_json,'$.text')='text'
                OR json_type(message_json,'$.richText')='text' OR json_array_length(message_json,'$.imageKeys')>0 OR json_array_length(message_json,'$.cloudLinks')>0)
                FROM messages WHERE account_key=?1",
            [&store.key],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?)))?;
        let (ops,unknown)=store.db.query_row("SELECT count(*),count(*) FILTER(WHERE status IN ('sending','accepted','unknown')) FROM operations WHERE account_key=?",[&store.key],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?)))?;
        let mut value = json!({"messageCount":messages,"bodyCount":bodies,"operationCount":ops,"unknownCount":unknown});
        if self.verified_connection() {
            value["traffic"] = store.traffic_counts(self.now())?;
        }
        Ok(value)
    }
    pub(super) fn message_page(&self, p: &V) -> Result<V> {
        let Some(chat) = p["chatId"].as_str() else {
            return fail("validation", "消息查看范围无效。");
        };
        let locating = ["query", "hitIndex", "anchorMessageId"]
            .iter()
            .any(|key| p.get(key).is_some());
        if locating && (p.get("threadId").is_none() || p.get("offset").is_some()) {
            return fail("validation", "请选择话题后定位消息。");
        }
        if let Some(filter) = p.get("summary") {
            if p.get("offset").is_some() || p.get("limit").is_some() || p.get("threadId").is_some()
            {
                return fail("validation", "总结范围和消息分页不能同时指定。");
            }
            return self.conversation_preview(chat, filter);
        }
        let (offset, limit) = page_range(p, "消息查看范围无效。")?;
        if let Some(thread) = p.get("threadId") {
            if !topic::valid(thread) {
                return fail("validation", "话题标识无效。");
            }
            return self.topic_messages(p, offset, limit);
        }
        if self.active_key()?.is_empty() {
            return Ok(json!({"messages":[],"total":0}));
        }
        self.message_views(chat, None, offset, limit)
    }
    // Use the same redaction and display-name rules for references on a task.
    pub(crate) fn message_views(
        &self,
        chat: &str,
        ids: Option<&V>,
        offset: usize,
        limit: usize,
    ) -> Result<V> {
        let store = self.current_store()?;
        let mut all = store.messages(chat, ids)?;
        let group = self
            .chats()?
            .iter()
            .any(|c| c["chatId"] == chat && c["chatType"] == "group");
        let mut names = if group
            || all
                .iter()
                .any(|m| m["mentionOpenIds"].is_array() || quotes::parent(m).is_some())
        {
            self.contact_names()?
        } else {
            HashMap::new()
        };
        if group {
            let mut seq = 0;
            for m in all
                .iter()
                .filter(|m| m["source"] == "peer" && required(&m["sender"]["id"]))
            {
                names
                    .entry(s(&m["sender"]["id"]).to_owned())
                    .or_insert_with(|| {
                        seq += 1;
                        format!("群成员 {seq}")
                    });
            }
        }
        let titles = topic::titles(&all, |m| {
            display::resolve(topics::body(m), m, &store.owner, &names)
        });
        let total = all.len();
        all.sort_by_key(|m| std::cmp::Reverse((n(&m["createTimeMs"]), n(&m["firstSeenMs"]))));
        let messages = store.display_messages(
            all.into_iter().skip(offset).take(limit),
            group,
            &names,
            &titles,
            ids.is_none(),
            None,
        )?;
        Ok(json!({"messages":messages,"total":total}))
    }
}

impl Store {
    fn display_messages(
        &self,
        page: impl IntoIterator<Item = V>,
        group: bool,
        names: &HashMap<String, String>,
        titles: &HashMap<String, String>,
        quotes: bool,
        since: Option<i64>,
    ) -> Result<Vec<V>> {
        let mut messages = Vec::new();
        for mut m in page {
            let me = group && mentions_owner(&m, &self.owner);
            if group && m["source"] == "peer" {
                m["senderName"] = json!(
                    names
                        .get(s(&m["sender"]["id"]))
                        .map(String::as_str)
                        .unwrap_or("群成员")
                );
                m["mentionedMe"] = json!(me);
            }
            m["eligibleForReply"] = json!(yes(&m["eligibleForReply"]) && (!group || me));
            if !yes(&m["bodyDeleted"]) && !yes(&m["deleted"]) {
                if let Some(title) = titles.get(s(&m["threadId"])) {
                    m["threadTitle"] = json!(title);
                }
                if display::can_restore_details(&m, &self.owner, names) {
                    m["canRestore"] = json!(true);
                }
                // An explicit task selection must not silently expand its scope.
                if quotes && let Some(quote) = self.scoped_quote(&m, group, names, since)? {
                    m["quote"] = quote;
                }
                for key in ["text", "richText"] {
                    if let Some(text) = m[key].as_str() {
                        m[key] = json!(display::resolve(text, &m, &self.owner, names));
                    }
                }
            }
            if let Some(map) = m.as_object_mut() {
                for key in [
                    "sender",
                    "firstSeenMs",
                    "mentionOpenIds",
                    "mentionRefs",
                    "mentionEnabledAtMs",
                    "mentionAwaitingHistory",
                    "unverifiedAll",
                    "imageKeys",
                ] {
                    map.remove(key);
                }
                if !group {
                    map.remove("mentionsAll");
                }
                if map.get("deleted").is_some_and(yes) || map.get("bodyDeleted").is_some_and(yes) {
                    map.remove("text");
                    map.remove("richText");
                }
            }
            messages.push(m);
        }
        Ok(messages)
    }
}

impl Service {
    pub(super) fn operation_page(&self, p: &V) -> Result<V> {
        let (offset, limit) = page_range(p, "执行记录查看范围无效。")?;
        if self.active_key()?.is_empty() {
            return Ok(json!({"operations":[],"total":0}));
        }
        let store = self.current_store()?;
        let total: i64 = store.db.query_row(
            "SELECT count(*) FROM operations WHERE account_key=?",
            [&store.key],
            |r| r.get(0),
        )?;
        let mut q=store.db.prepare("SELECT operation_id,operation_json,uuid,status,platform_message_id,created_at_ms,updated_at_ms FROM operations WHERE account_key=? ORDER BY created_at_ms DESC,operation_id LIMIT ? OFFSET ?")?;
        let mut rows = q.query(params![store.key, limit, offset])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let value = parse(&r.get::<_, String>(1)?)?;
            out.push(json!({"operationId":r.get::<_,String>(0)?,"chatId":value["chatId"],"parentMessageId":value["parentMessageId"],
                "uuid":r.get::<_,String>(2)?,"status":r.get::<_,String>(3)?,"platformMessageId":r.get::<_,Option<String>>(4)?,
                "createdAtMs":r.get::<_,i64>(5)?,"updatedAtMs":r.get::<_,i64>(6)?,"bodyDeleted":yes(&value["bodyDeleted"])}));
        }
        Ok(json!({"operations":out,"total":total}))
    }

    pub(super) fn cleanup_data(&mut self, configuration: bool, erase: bool) -> Result<()> {
        if self.maintenance {
            return fail("conflict", "已有本机数据清理正在进行。");
        }
        #[cfg(windows)]
        if configuration && (self.require_owned().is_err() || !self.host.profile_cleanup_ready()) {
            return fail(
                "unsupported",
                "飞书专用服务未就绪，尚未开始清理。请修复 Vesivo 安装并重新打开应用。",
            );
        }
        self.maintenance = true;
        self.stop();
        self.paused = true;
        let result = (|| -> Result<()> {
            self.set("paused", &json!(true))?;
            if configuration {
                self.connection["identityState"] = json!("unverified");
                self.connection["independentStorageAccepted"] = json!(false);
            }
            self.changed()?;
            if configuration {
                self.clear_local_configuration(erase)?;
            } else {
                for store in self.inbox.stores.values() {
                    store.delete_bodies()?;
                }
                self.atomic(|| {
                    self.db.execute_batch("DELETE FROM inbox_unread;
                        UPDATE discovered SET chat_json=json_remove(chat_json,'$.activity','$.lastMessageAtMs') WHERE json_extract(chat_json,'$.activity.kind')='message';
                        UPDATE discovered SET chat_json=json_remove(chat_json,'$.lastMessageAtMs') WHERE json_extract(chat_json,'$.lastMessageAtMs') IS NOT NULL;")?;
                    Ok(())
                })?;
                self.agent_delete_bodies()?;
                self.cleanup_tools(false)?;
                self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
            }
            self.changed()
        })();
        // Keep writes blocked if an interrupted account operation still owns
        // a recovery record. Its key and request must never be overwritten.
        self.maintenance = result.is_err() && self.account_change_pending().unwrap_or(true);
        if result.is_err() && configuration {
            self.connection["identityState"] = json!("unverified");
            self.connection["independentStorageAccepted"] = json!(false);
            #[cfg(windows)]
            let msg = "Vesivo 本地清理未完成，活动已暂停。请检查飞书专用服务和本地目录，修复安装并重新打开应用后再确认清理。";
            #[cfg(not(windows))]
            let msg = "Vesivo 本地清理未完成，活动已暂停。请检查本地目录访问权限并重新打开应用，再确认是否继续清理。不会重新生成密钥或自动登录。";
            self.connection["reason"] = json!(msg);
            self.changed()?;
            return fail("storage", msg);
        }
        result
    }
    fn clear_local_configuration(&mut self, erase: bool) -> Result<()> {
        // A service can exit between the read-only preflight and the reset.
        // Wait for confirmation before deleting permissions or agent records.
        #[cfg(windows)]
        self.reset_feishu(erase)?;
        self.revoke_all(None)?;
        self.agent_clear(erase)?;
        // Disconnect also revokes agent access, but only an explicit reset
        // deletes owner-authored preferences from all local accounts.
        if erase {
            self.cleanup_tools(true)?;
        } else {
            self.clear_communication_configuration()?;
        }
        self.db.execute_batch("UPDATE grants SET decision='revoked';DELETE FROM permissions;DELETE FROM discovered;DELETE FROM settings WHERE key LIKE 'chatBaseline:%' OR key LIKE 'mentionInbox:%';")?;
        #[cfg(not(windows))]
        self.reset_feishu(erase)?;
        self.set("activeKey", &V::Null)?;
        self.preferences = json!({"appearance":"system","defaultMarker":false});
        self.set("preferences", &self.preferences)?;
        self.inbox.monitor = Monitor::default();
        self.inbox.mention_schedule = Default::default();
        if erase {
            self.clear_diagnostics(true)?;
            self.erase_owned_caches()?;
            // A request receipt and the migration registration survive a
            // thorough erase. A duplicate request cannot erase new data.
            self.set("connection", &self.connection)?;
            self.db.execute_batch("DELETE FROM grants;DELETE FROM usage;DELETE FROM runs;DELETE FROM discovered;DELETE FROM permissions;
                DELETE FROM settings WHERE key IN ('powerEvents','legacySharedConnection','legacySharedConfigInstance','preparationArchives');")?;
            self.erase_accounts()?;
            self.db.execute_batch(
                "PRAGMA wal_checkpoint(TRUNCATE);VACUUM;PRAGMA wal_checkpoint(TRUNCATE);",
            )?;
            self.connection["reason"] = json!(
                "本机消息、去重与执行账本已彻底清除。未来重新批准读取可能重新取得历史；未执行平台退出或撤权。"
            );
        }
        Ok(())
    }
    // Only the explicit local erasure action may visit the old private cache.
    // Do not traverse host profiles or links, even on a partially migrated Mac.
    fn erase_owned_caches(&self) -> Result<()> {
        let mut dir = self.root.clone();
        for segment in ["external", "v1", "node"] {
            dir.push(segment);
            match fs::symlink_metadata(&dir) {
                Ok(meta) if meta.is_dir() => platform::check_owned_dir(&dir)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                _ => return Err(safe_error("storage")),
            }
        }
        for item in fs::read_dir(dir)? {
            let item = item?;
            if item.file_type()?.is_dir() {
                fs::remove_dir_all(item.path())?;
            } else {
                fs::remove_file(item.path())?;
            }
        }
        Ok(())
    }
}
