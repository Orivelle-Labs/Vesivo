//! Pending incoming messages are private to the worker. Keep the index and
//! the public counter in the same database and change them in one transaction.
use super::*;

pub(super) const BATCH: usize = 50;

impl Service {
    // Runs inside the startup transaction. Old versions counted each new
    // peer once, and could only acknowledge the entire count. Reconstruct
    // that suffix in insertion order, including late and tied timestamps.
    pub(super) fn init_unread(&self) -> Result<()> {
        if self.db.table_exists(None, "inbox_unread")? {
            return Ok(());
        }
        self.db.execute_batch(
            "CREATE TABLE inbox_unread(
                account_key TEXT NOT NULL, chat_id TEXT NOT NULL,
                message_id TEXT NOT NULL, created_ms INTEGER NOT NULL,
                PRIMARY KEY(account_key,chat_id,message_id),
                FOREIGN KEY(account_key,chat_id) REFERENCES discovered(account_key,chat_id) ON DELETE CASCADE
            );",
        )?;
        let mut chats = self.db.prepare(
            "SELECT account_key,chat_id,json_extract(chat_json,'$.activity.unreadCount'),
                    json_extract(chat_json,'$.activity.atMs')
             FROM discovered WHERE json_extract(chat_json,'$.activity.kind')='message'
             AND json_type(chat_json,'$.activity.unreadCount')='integer'
             AND json_extract(chat_json,'$.activity.unreadCount')>0
             AND json_type(chat_json,'$.activity.atMs')='integer' ORDER BY account_key,chat_id",
        )?;
        let mut rows = chats.query([])?;
        while let Some(row) = rows.next()? {
            let account: String = row.get(0)?;
            let chat: String = row.get(1)?;
            let count: i64 = row.get(2)?;
            let latest: i64 = row.get(3)?;
            let Some(store) = self.inbox.stores.get(&account) else {
                continue;
            };
            let mut recent = store.db.prepare_cached(
                "SELECT message_id,json_extract(message_json,'$.createTimeMs')
                 FROM messages WHERE account_key=? AND chat_id=? AND baseline=0
                 AND json_extract(message_json,'$.msgType')<>'system'
                 AND NOT (json_extract(message_json,'$.sender.type')='user'
                          AND json_extract(message_json,'$.sender.id')=?)
                 AND NOT coalesce(json_extract(message_json,'$.deleted'),0)
                 AND NOT coalesce(json_extract(message_json,'$.bodyDeleted'),0)
                 ORDER BY rowid DESC LIMIT ?",
            )?;
            let peers = recent
                .query_map(params![account, chat, store.owner, count], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // Never clear a counter we cannot match to the stored history.
            if peers.len() as i64 == count && peers.iter().map(|(_, at)| *at).max() == Some(latest)
            {
                self.track_unread(&account, &chat, &peers)?;
            }
        }
        Ok(())
    }

    pub(super) fn track_unread(
        &self,
        account: &str,
        chat: &str,
        messages: &[(String, i64)],
    ) -> Result<()> {
        let mut save = self.db.prepare_cached(
            "INSERT INTO inbox_unread(account_key,chat_id,message_id,created_ms) VALUES (?,?,?,?)",
        )?;
        for (mid, at) in messages {
            save.execute(params![account, chat, mid, at])?;
        }
        Ok(())
    }

    pub(super) fn clear_unread(&self, account: &str, chat: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM inbox_unread WHERE account_key=? AND chat_id=?",
            params![account, chat],
        )?;
        Ok(())
    }

    pub(super) fn refresh_unread(&mut self, grant: &V, chats: &[V]) -> Result<()> {
        if !continuous_inbox(grant)
            || self.now() < self.inbox.monitor.status_retry_at
            || !integer(&grant["approvedAtMs"], 0, i64::MAX)
            || !integer(&grant["earliestReadSec"], 0, i64::MAX)
        {
            return Ok(());
        }
        let eligible: HashMap<_, _> = chats
            .iter()
            .filter(|c| {
                !yes(&c["muted"])
                    && n(&c["activity"]["unreadCount"]) > 0
                    && self.has_message_scope(c)
            })
            .map(|c| (s(&c["chatId"]), c))
            .collect();
        if eligible.is_empty() {
            return Ok(());
        }
        let account = self.active_key()?;
        // Rotate past unavailable and still-unread messages instead of
        // repeatedly asking about just the newest 50. Wrap at the oldest.
        let cursor = self.inbox.monitor.unread_cursor.unwrap_or(i64::MAX);
        let batch = self
            .db
            .prepare(
                "SELECT rowid,chat_id,message_id FROM inbox_unread
                 WHERE account_key=? AND chat_id IN (SELECT value FROM json_each(?))
                   AND created_ms>? AND created_ms>=?
                 ORDER BY (rowid>=?),rowid DESC LIMIT ?",
            )?
            .query_map(
                params![
                    account,
                    json!(eligible.keys().collect::<Vec<_>>()).to_string(),
                    n(&grant["approvedAtMs"]),
                    n(&grant["earliestReadSec"]).saturating_mul(1000),
                    cursor,
                    BATCH
                ],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let Some(last) = batch.last() else {
            return Ok(());
        };
        self.inbox.monitor.unread_cursor = Some(last.0);
        let pairs: Vec<_> = batch
            .iter()
            .filter_map(|(_, chat, id)| Some((*eligible.get(chat.as_str())?, id.as_str())))
            .collect();
        self.reconcile_unread(grant, &account, &pairs)
    }

    // Both callers just checked the Feishu binding and selected only peers
    // within the live continuous grant. Never rely on a result after a stop.
    pub(super) fn reconcile_unread(
        &mut self,
        grant: &V,
        account: &str,
        batch: &[(&V, &str)],
    ) -> Result<()> {
        let epoch = self.epoch;
        let current = |svc: &Self| -> Result<bool> {
            Ok(svc.epoch == epoch
                && svc.active_key()? == account
                && svc.current_inbox()?.as_ref() == Some(grant))
        };
        if self.now() < self.inbox.monitor.status_retry_at || !current(self)? {
            return Ok(());
        }
        // A permission change advances the epoch, but an inherited chat
        // permission can expire while Feishu is answering a previous page.
        let started = self.now();
        let live = |chat: &V, now| chat["expiresAtMs"].is_null() || n(&chat["expiresAtMs"]) > now;
        let ids: Vec<_> = batch
            .iter()
            .filter_map(|&(chat, id)| live(chat, started).then_some(id))
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let response = match self.feishu("messageReadStatus", &json!({"messageIds":ids})) {
            Ok(r) if r["ok"] == true && r["identity"] == "user" && r["data"].is_object() => r,
            result => {
                let delay = match result {
                    Ok(r) if r["kind"] == "rate_limit" => n(&r["retryAfterMs"]).max(60_000),
                    _ => 30_000,
                };
                self.inbox.monitor.status_retry_at = self.now().saturating_add(delay);
                return Ok(());
            }
        };
        if !current(self)? {
            return Ok(());
        }
        let finished = self.now().max(started);
        let confirmed: Vec<_> = batch
            .iter()
            .filter_map(|&(chat, id)| live(chat, finished).then(|| (s(&chat["chatId"]), id)))
            .collect();
        self.apply_read_status(account, &confirmed, &response["data"])
    }

    pub(super) fn apply_read_status(
        &self,
        account: &str,
        batch: &[(&str, &str)],
        status: &V,
    ) -> Result<()> {
        self.atomic(|| {
            let mut remove = self.db.prepare(
                "DELETE FROM inbox_unread WHERE account_key=? AND chat_id=? AND message_id=?",
            )?;
            let mut counts = HashMap::new();
            for &(chat, mid) in batch {
                if status[mid] == true && remove.execute(params![account, chat, mid])? == 1 {
                    *counts.entry(chat).or_insert(0_i64) += 1;
                }
            }
            // Only subtract rows still pending. A local acknowledgement or
            // a new arrival during a lookup cannot be overwritten.
            for (chat, count) in counts {
                self.db.execute(
                    "UPDATE discovered SET chat_json=json_set(chat_json,'$.activity.unreadCount',
                        max(0,json_extract(chat_json,'$.activity.unreadCount')-?))
                     WHERE account_key=? AND chat_id=? AND json_extract(chat_json,'$.activity.kind')='message'",
                    params![count, account, chat],
                )?;
            }
            Ok(())
        })
    }
}
