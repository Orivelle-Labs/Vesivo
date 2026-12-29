//! A Feishu thread belongs to one account and one chat. Callers establish
//! those two boundaries before comparing the thread of a message or task.
use crate::{V, s, stable_id, yes};
use std::collections::HashMap;

pub fn valid(value: &V) -> bool {
    let value = s(value);
    value.len() <= 160
        && value.strip_prefix("omt_").is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

// Local fixtures and older stores may contain opaque thread keys. Preserve
// their isolation but never use them as platform IDs without validating them.
pub(crate) fn id(row: &V) -> Option<&str> {
    stable_id(&row["threadId"]).then(|| s(&row["threadId"]))
}

pub(crate) fn same(a: &V, b: &V) -> bool {
    a["threadId"] == b["threadId"]
}

pub(crate) fn required(chat: &V) -> bool {
    chat["chatMode"] == "topic"
        || chat["chatMode"] == "group" && chat["groupMessageType"] == "thread"
}

// Explicit owner handoff covers the entire chat. A temporary handoff
// following a regular (non-thread) message is local to that conversation.
pub(crate) fn taken_over(policy: &V, row: &V) -> bool {
    yes(&policy["takenOver"])
        && (policy["autoUntil"].as_i64().is_none_or(|until| until <= 0) || !valid(&row["threadId"]))
}

// Only derive display labels from readable roots inside the caller's scope.
// Never store a second copy of the body or treat an arbitrary reply as a root.
pub(crate) fn titles(rows: &[V], render: impl Fn(&V) -> String) -> HashMap<String, String> {
    rows.iter()
        .filter_map(|m| {
            let thread = id(m)?;
            if yes(&m["bodyDeleted"])
                || yes(&m["deleted"])
                || stable_id(&m["parentId"])
                || stable_id(&m["rootId"]) && m["rootId"] != m["messageId"]
            {
                return None;
            }
            let title = render(m).split_whitespace().collect::<Vec<_>>().join(" ");
            (!title.is_empty()).then(|| (thread.to_owned(), crate::agent::excerpt(&title, 52)))
        })
        .collect()
}
