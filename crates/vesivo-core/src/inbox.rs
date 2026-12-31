//! The only owner of the per-account stores. A window consumes its allowance
//! before the first read. A complete, authorized page chain is required to
//! advance the cursor; message writes have a separate one-use ledger.
use crate::*;
use std::collections::{HashMap, HashSet};
use std::fs;

mod accounts;
mod chats;
mod communication;
pub(crate) use chats::supported as supported_chat;
mod data;
mod display;
mod grants;
mod mention_settings;
mod monitor;
mod paragraphs;
mod poll;
mod quotes;
mod reaction_send;
mod retention;
mod send;
mod store;
mod unread;

pub use accounts::reconcile_account_set;
pub(crate) use display::{
    model_mentions, reply_mentions, resolve as display_mentions, without_mentions,
};
pub(crate) use grants::{continuous_inbox, has_read_window, read_deadline};
use monitor::Monitor;
pub use paragraphs::feishu_paragraph_text;
use store::Store;

#[derive(Default)]
pub(crate) struct Inbox {
    stores: HashMap<String, Store>,
    monitor: Monitor,
    mention_schedule: mention_settings::Schedule,
    mute_cursor: usize,
    reaction_retry_at: i64,
    reading: bool,
    next_cleanup: i64,
    // Empty cycles can publish several revisions while a click is in flight.
    // Only adjacent bookkeeping events extend this span. A real change breaks it.
    idle_read: Option<(i64, i64)>,
}

fn required(v: &V) -> bool {
    !s(v).trim().is_empty()
}
pub(crate) fn has_mention(m: &V) -> bool {
    yes(&m["mentionsAll"]) || !items(&m["mentionOpenIds"]).is_empty()
}
pub(crate) fn mentions_owner(m: &V, owner: &str) -> bool {
    !owner.is_empty()
        && (yes(&m["mentionsAll"]) || items(&m["mentionOpenIds"]).iter().any(|id| id == owner))
}
fn integer(v: &V, min: i64, max: i64) -> bool {
    v.as_i64()
        .is_some_and(|i| i >= min && i <= max.min(9_007_199_254_740_991))
}
// Intersect the platform timestamp with the possible time of the action.
// Only second-resolution values have an upper bound, never beyond that second.
pub(crate) fn reaction_time(
    row: &V,
    from: i64,
    until: i64,
) -> Option<std::ops::RangeInclusive<i64>> {
    let raw = &row["actionTimeMs"];
    if !integer(raw, 1, until) {
        return None;
    }
    let at = n(raw);
    let last = match row.get("actionTimeMaxMs") {
        None => at,
        Some(max) if at % 1000 == 0 && integer(max, at, at + 999) => n(max),
        _ => return None,
    };
    let range = at.max(from)..=last.min(until);
    (!range.is_empty()).then_some(range)
}
pub(crate) fn platform_id(value: &V, prefix: &str) -> bool {
    s(value).strip_prefix(prefix).is_some_and(|v| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}
pub fn valid_chat_pin(p: &V) -> bool {
    p.as_object().is_some_and(|fields| fields.len() == 2)
        && platform_id(&p["chatId"], "oc_")
        && s(&p["chatId"]).len() <= 160
        && matches!(p["hours"].as_i64(), Some(0 | 2 | 24 | 168))
}
fn fingerprint(v: &V) -> bool {
    s(v).len() == 64
        && s(v)
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn present(v: &V, key: &str, fallback: V) -> V {
    v.get(key)
        .filter(|x| !x.is_null())
        .cloned()
        .unwrap_or(fallback)
}

impl Service {
    pub(crate) fn only_read_progress(&self, expected: i64, current: i64) -> bool {
        self.inbox.idle_read.is_some_and(|(start, end)| {
            end == current && (start..end).contains(&expected) && self.verified_connection()
        })
    }

    // Only collector bookkeeping may advance this span. Keep the original
    // interruption handoff when a queued stop has cancelled a read.
    fn publish_read_progress(&mut self, publish: fn(&Self) -> Result<()>) -> Result<()> {
        let before = self.revision()?;
        let start = match self.inbox.idle_read {
            Some((start, end)) if end == before => start,
            _ => before,
        };
        publish(self)?;
        self.inbox.idle_read = Some((start, before + 1));
        Ok(())
    }

    pub(crate) fn inbox_handle(&mut self, method: &str, p: &V) -> Result<V> {
        match method {
            "chats.discover" => {
                // The renderer also refreshes the directory when automatic
                // reading is off. Include its one receipt only if discovery
                // succeeded without changing the directory or binding.
                let receipt = self.revision()?;
                let previous = self.inbox.idle_read;
                let page = self.discover(p)?;
                if let Some((start, _)) = &mut self.inbox.idle_read
                    && *start == receipt
                    && receipt > 0
                {
                    *start = match previous {
                        Some((first, last)) if last == receipt - 1 => first,
                        _ => receipt - 1,
                    };
                }
                return Ok(page);
            }
            "chats.markRead" => self.mark_read(p)?,
            "chats.pin" => self.pin_chat(p)?,
            "chats.update" => self.update_chat(p)?,
            "reading.inbox" => self.start_inbox(p)?,
            "reading.pause" => self.pause_inbox(p)?,
            "reading.mentions" => self.configure_mentions(p)?,
            "reading.grant" => self.create_grant(p)?,
            "reading.revoke" => self.revoke_grant(p)?,
            "reading.run" => {
                self.run_window(s(&p["grantId"]), s(&p["chatId"]), p.get("restoreMessageId"))?
            }
            "data.messages" => return self.message_page(p),
            "data.topics" => return self.topic_page(p),
            "data.operations" => return self.operation_page(p),
            "data.deleteBodies" => self.cleanup_data(false, false)?,
            "data.clearConfiguration" | "data.eraseAll" => {
                let erase = method == "data.eraseAll";
                if p["confirm"]
                    != if erase {
                        "ERASE_ALL_LOCAL_DATA"
                    } else {
                        "CLEAR_LOCAL_CONFIGURATION"
                    }
                {
                    return fail(
                        "permission",
                        if erase {
                            "请明确确认彻底清除的后果。"
                        } else {
                            "请明确确认清除本地配置。"
                        },
                    );
                }
                self.cleanup_data(true, erase)?
            }
            _ => return fail("validation", "不支持的会话操作。"),
        }
        Ok(V::Null)
    }

    pub(crate) fn reading(&self) -> bool {
        self.inbox.reading
    }

    fn has_scope(&self, scope: &str) -> bool {
        items(&self.connection["scopeGranted"])
            .iter()
            .any(|x| x == scope)
    }

    // Grant, permission and policy changes are one transaction. A savepoint
    // also permits calls from the startup migration's outer transaction.
    fn inbox_atomic<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.db.execute_batch("SAVEPOINT vesivo_inbox")?;
        let result = work(self).and_then(|value| {
            self.db.execute_batch("RELEASE vesivo_inbox")?;
            Ok(value)
        });
        if result.is_err() && !self.db.is_autocommit() {
            self.db
                .execute_batch("ROLLBACK TO vesivo_inbox; RELEASE vesivo_inbox")?;
        }
        result
    }
}

#[cfg(test)]
mod tests;
