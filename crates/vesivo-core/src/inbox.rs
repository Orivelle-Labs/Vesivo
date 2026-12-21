//! The only owner of the per-account stores. A window consumes its allowance
//! before the first read. A complete, authorized page chain is required to
//! advance the cursor; message writes have a separate one-use ledger.
use crate::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};

mod accounts;
mod chats;
mod data;
mod display;
mod grants;
mod monitor;
mod poll;
mod send;
mod store;
mod unread;

pub use accounts::reconcile_account_set;
pub(crate) use display::resolve as display_mentions;
pub(crate) use grants::{continuous_inbox, has_read_window, read_deadline};
use monitor::Monitor;
use store::Store;

#[derive(Default)]
pub(crate) struct Inbox {
    stores: HashMap<String, Store>,
    monitor: Monitor,
    mute_cursor: usize,
    reading: bool,
}

fn required(v: &V) -> bool {
    !s(v).trim().is_empty()
}
fn integer(v: &V, min: i64, max: i64) -> bool {
    v.as_i64()
        .is_some_and(|i| i >= min && i <= max.min(9_007_199_254_740_991))
}
fn platform_id(value: &V, prefix: &str) -> bool {
    s(value).strip_prefix(prefix).is_some_and(|v| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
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
    pub(crate) fn inbox_handle(&mut self, method: &str, p: &V) -> Result<V> {
        match method {
            "chats.discover" => return self.discover(p),
            "chats.markRead" => self.mark_read(p)?,
            "chats.update" => self.update_chat(p)?,
            "reading.inbox" => self.start_inbox(p)?,
            "reading.pause" => self.pause_inbox(p)?,
            "reading.grant" => self.create_grant(p)?,
            "reading.revoke" => self.revoke_grant(p)?,
            "reading.run" => {
                self.run_window(s(&p["grantId"]), s(&p["chatId"]), p.get("restoreMessageId"))?
            }
            "data.messages" => return self.message_page(p),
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
