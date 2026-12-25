//! Local housekeeping only, after startup acceptance. No CLI/model calls,
//! changes to read allowances, or activation of paused work.
use super::*;
use crate::agent::retention::Retained;

const DAY: i64 = 86_400_000;
const INTERVAL: i64 = 15 * 60_000;
const MAX_RUNS: i64 = 1_000;
const RECLAIM_BYTES: i64 = 8 * 1024 * 1024;

// Reuse free pages for normal turnover. Repack a substantially shrunken
// database only outside the cleanup transaction. A busy reader or low free
// space must not turn a successful deletion into a worker failure.
fn reclaim_space(db: &Connection) -> rusqlite::Result<()> {
    let (free,total,bytes) = db.query_row(
        "SELECT freelist_count,page_count,page_size FROM pragma_freelist_count, pragma_page_count, pragma_page_size",
        [],|r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?)),
    )?;
    if free * bytes >= RECLAIM_BYTES && free * 4 >= total {
        db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(())
}

pub(super) fn cutoff(now: i64) -> i64 {
    now.saturating_sub(7 * DAY)
}

pub(super) fn strip_body(value: &mut V) -> Result<()> {
    let map = value.as_object_mut().ok_or_else(|| safe_error("storage"))?;
    if let Some(V::String(text)) = map.remove("text") {
        map.insert("contentSha256".to_string(), json!(sha256(text)));
    }
    if let Some(V::Object(auth)) = map.get_mut("authorization") {
        auth.remove("text");
    }
    map.remove("cloudLinks");
    map.insert("bodyDeleted".to_string(), json!(true));
    Ok(())
}

impl Store {
    // A cached quote is reviewable only through a live reply. Keep one
    // such link per selected quote without adding it to the selection.
    fn retain_summary_links(&self, keep: &mut Retained, now: i64) -> Result<()> {
        if keep.summary_sources.is_empty() {
            return Ok(());
        }
        let mut links = self.db.prepare(
            "SELECT m.message_json,json_extract(q.message_json,'$.createTimeMs')
             FROM messages m JOIN message_quotes q ON q.account_key=m.account_key
             AND q.chat_id=m.chat_id AND q.message_id=json_extract(m.message_json,'$.parentId')
             WHERE m.account_key=? AND m.chat_id=? AND m.baseline=0 AND m.first_seen_ms<=?
             AND q.message_id IN (SELECT value FROM json_each(?))
             ORDER BY m.rowid DESC",
        )?;
        for (chat, selected) in &mut keep.summary_sources {
            let mut rows =
                links.query(params![self.key, chat, now, json!(selected).to_string()])?;
            while let Some(row) = rows.next()? {
                let mut m = parse(&row.get::<_, String>(0)?)?;
                m["source"] = json!(self.classify(&m)?);
                if crate::learning::conversation::eligible(&m, chat, row.get(1)?, now)
                    && selected.remove(s(&m["parentId"]))
                {
                    keep.messages.insert(s(&m["messageId"]).to_owned());
                    if selected.is_empty() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn extend_references(&self, keep: &mut Retained) -> Result<()> {
        let mut q = self.db.prepare(
            "SELECT platform_message_id,json_extract(operation_json,'$.parentMessageId')
             FROM operations WHERE account_key=? AND (status NOT IN ('verified','rejected')
             OR operation_id IN (SELECT value FROM json_each(?)))",
        )?;
        let mut rows = q.query(params![self.key, json!(keep.operations).to_string()])?;
        while let Some(row) = rows.next()? {
            for col in [0, 1] {
                if let Some(id) = row.get::<_, Option<String>>(col)? {
                    keep.messages.insert(id);
                }
            }
        }
        // A queued reply may not have a task or model context yet. Keep
        // the quoted message and thread root, never the entire conversation.
        let mut quoted = self.db.prepare(
            "SELECT parent.message_id FROM messages m JOIN messages parent
             ON parent.account_key=m.account_key AND parent.chat_id=m.chat_id
             AND parent.message_id IN (json_extract(m.message_json,'$.parentId'),
                                       json_extract(m.message_json,'$.rootId'))
             WHERE m.account_key=?1 AND m.message_id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT q.message_id FROM messages m JOIN message_quotes q
             ON q.account_key=m.account_key AND q.chat_id=m.chat_id
             AND q.message_id=json_extract(m.message_json,'$.parentId')
             WHERE m.account_key=?1 AND m.message_id IN (SELECT value FROM json_each(?2))",
        )?;
        for id in quoted.query_map(params![self.key, json!(keep.messages).to_string()], |row| {
            row.get::<_, String>(0)
        })? {
            keep.messages.insert(id?);
        }
        Ok(())
    }

    fn expire_sent_text(&self, before: i64, messages: &str, operations: &str) -> Result<usize> {
        // Keep the one-use UUID, status and content hash for deduplication.
        let mut select = self.db.prepare(
            "SELECT rowid,operation_json FROM operations WHERE account_key=?1 AND rowid>?5
             AND status IN ('verified','rejected') AND created_at_ms<?2
             AND NOT coalesce(json_extract(operation_json,'$.bodyDeleted'),0)
             AND operation_id NOT IN (SELECT value FROM json_each(?3))
             AND coalesce(platform_message_id,'') NOT IN (SELECT value FROM json_each(?4))
             AND coalesce(json_extract(operation_json,'$.parentMessageId'),'') NOT IN
                 (SELECT value FROM json_each(?4)) ORDER BY rowid LIMIT 250",
        )?;
        let mut redact = self.db.prepare(
            "UPDATE operations SET operation_json=?,last_result_json=NULL WHERE account_key=? AND rowid=?",
        )?;
        let mut after = 0_i64;
        let mut count = 0;
        loop {
            let batch = select
                .query_map(
                    params![self.key, before, operations, messages, after],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if batch.is_empty() {
                return Ok(count);
            }
            for (id, raw) in batch {
                let mut op = parse(&raw)?;
                strip_body(&mut op)?;
                count += redact.execute(params![op.to_string(), self.key, id])?;
                after = id;
            }
        }
    }
}

impl Service {
    pub(crate) fn retention_tick(&mut self) -> Result<()> {
        let now = self.now();
        if (1..=INTERVAL).contains(&self.inbox.next_cleanup.saturating_sub(now))
            || self.inbox.reading
            || self.retention_busy()
        {
            return Ok(());
        }
        let before = cutoff(now);
        let mut changed = false;
        for store in self.inbox.stores.values() {
            if self.cancelled() {
                break;
            }
            changed |= self.prune_account(store, before)?;
            if !self.cancelled() {
                let _ = reclaim_space(&store.db);
            }
        }
        if changed {
            self.changed()?;
        }
        if self.cancelled() {
            return Ok(());
        }
        // Successful API calls can store just the totals. Codex records an
        // explicit known flag. Both are already counted in policy usage.
        self.db.execute(
            "DELETE FROM agent_calls WHERE created_ms<? AND status='completed'
             AND coalesce(json_extract(usage_json,'$.known'),json_type(usage_json,'$.totalTokens')='integer')=1
             AND NOT EXISTS
                 (SELECT 1 FROM agent_tasks t WHERE t.task_id=agent_calls.task_id)",
            [before],
        )?;
        let _ = reclaim_space(&self.db);
        self.inbox.next_cleanup = now.saturating_add(INTERVAL);
        Ok(())
    }

    fn prune_account(&self, store: &Store, before: i64) -> Result<bool> {
        let account = &store.key;
        let mut keep = self.retained_sources(account)?;
        store.extend_references(&mut keep)?;
        store.retain_summary_links(&mut keep, self.now())?;
        let messages = json!(keep.messages).to_string();
        let operations = json!(keep.operations).to_string();
        let tx = store.db.unchecked_transaction()?;
        let removed_quotes = tx.execute(
            "DELETE FROM message_quotes WHERE account_key=? AND json_extract(message_json,'$.createTimeMs')<?
             AND message_id NOT IN (SELECT value FROM json_each(?))",
            params![account,before,messages],
        )?;
        let removed = tx.execute(
            "DELETE FROM messages WHERE account_key=? AND json_extract(message_json,'$.createTimeMs')<?
             AND message_id NOT IN (SELECT value FROM json_each(?))",
            params![account,before,messages],
        )?;
        // One extra day covers a local midnight/offset change. Only counts
        // are kept here, never a message ID, sender or body.
        tx.execute(
            "DELETE FROM inbox_traffic WHERE account_key=? AND bucket_ms<?",
            params![account, before.saturating_sub(DAY)],
        )?;
        tx.execute(
            "DELETE FROM sync_runs WHERE account_key=?1 AND
             (coalesce(json_extract(summary_json,'$.completedAtMs'),json_extract(summary_json,'$.startedAtMs'),
                       json_extract(summary_json,'$.endTimeSec')*1000,0)<?2
              OR id IN (SELECT id FROM sync_runs WHERE account_key=?1 ORDER BY id DESC LIMIT -1 OFFSET ?3))",
            params![account,before,MAX_RUNS],
        )?;
        let redacted = store.expire_sent_text(before, &messages, &operations)?;
        // Commit the message store first. If interrupted at this boundary the
        // next sweep can remove stale indexes, never replay a retained message.
        let changed = self.atomic(|| {
            self.db.execute(
                "DELETE FROM runs WHERE account_key=?1 AND status<>'running' AND
                 (coalesce(completed_ms,started_ms)<?2 OR rowid IN
                   (SELECT rowid FROM runs WHERE account_key=?1 AND status<>'running'
                    ORDER BY started_ms DESC,rowid DESC LIMIT -1 OFFSET ?3))",
                params![account, before, MAX_RUNS],
            )?;
            let unread = self.expire_unread(account, before, &messages)?;
            let agent = self.expire_agent_sources(account, before, &keep, &messages, &tx)?;
            tx.commit()?;
            Ok(unread || agent)
        })?;
        Ok(changed || removed != 0 || removed_quotes != 0 || redacted != 0)
    }

    fn expire_unread(&self, account: &str, before: i64, keep: &str) -> Result<bool> {
        let mut remove = self.db.prepare(
            "DELETE FROM inbox_unread WHERE account_key=? AND created_ms<?
             AND message_id NOT IN (SELECT value FROM json_each(?)) RETURNING chat_id",
        )?;
        let mut counts = HashMap::new();
        for chat in remove.query_map(params![account, before, keep], |row| {
            row.get::<_, String>(0)
        })? {
            *counts.entry(chat?).or_insert(0_i64) += 1;
        }
        for (chat, count) in &counts {
            self.db.execute(
                "UPDATE discovered SET chat_json=json_set(chat_json,'$.activity.unreadCount',
                    max(0,json_extract(chat_json,'$.activity.unreadCount')-?))
                 WHERE account_key=? AND chat_id=? AND json_extract(chat_json,'$.activity.kind')='message'",
                params![count,account,chat],
            )?;
        }
        Ok(!counts.is_empty())
    }
}
