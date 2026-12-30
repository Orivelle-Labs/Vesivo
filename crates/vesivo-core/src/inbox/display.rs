//! Display projection only. Never infer reply eligibility from message text.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

static MENTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"@_user_[0-9]+|@_all|",
        r#"<at\s+(?:user_id|ids?|email)\s*=\s*["']?([^"'<>\s]+)["']?\s*>([^<]*)</at>"#
    ))
    .unwrap()
});

pub(crate) fn without_mentions(text: &str) -> std::borrow::Cow<'_, str> {
    MENTION.replace_all(text, "")
}

pub(super) fn missing_details(m: &V) -> bool {
    !yes(&m["deleted"])
        && !yes(&m["bodyDeleted"])
        && match s(&m["msgType"]) {
            "interactive" | "post" => !required(&m["richText"]),
            "text" => m["mentionRefs"].is_null() && s(&m["text"]).contains("@_user_"),
            _ => false,
        }
}

// Legacy messages may already resolve every mention from ordered IDs.
// The repair action must select the same missing content as the UI.
pub(super) fn can_restore_details(m: &V, owner: &str, names: &HashMap<String, String>) -> bool {
    missing_details(m)
        && (m["msgType"] != "text" || resolve(s(&m["text"]), m, owner, names).contains("@群成员"))
}

pub(crate) fn resolve(text: &str, m: &V, owner: &str, names: &HashMap<String, String>) -> String {
    render_mentions(&feishu_paragraph_text(text), m, owner, names, false)
}

// Normalize incoming paragraphs before reply selection and truncation, without
// changing owner statements or the projection used to bind learning evidence.
pub(crate) fn reply_mentions(text: &str, m: &V, aliases: &HashMap<String, String>) -> String {
    if m["source"] == "peer" {
        model_mentions(&feishu_paragraph_text(text), m, aliases)
    } else {
        model_mentions(text, m, aliases)
    }
}

// Keep the same token boundaries as the UI. For inference trust only mapped
// identities, never the display name, an inline label or a guessed position.
pub(crate) fn model_mentions(text: &str, m: &V, aliases: &HashMap<String, String>) -> String {
    render_mentions(text, m, "", aliases, true)
}

fn render_mentions(
    text: &str,
    m: &V,
    owner: &str,
    names: &HashMap<String, String>,
    anonymous: bool,
) -> String {
    let refs = items(&m["mentionRefs"]);
    let ids = items(&m["mentionOpenIds"]);
    // Older stores retained only ordered, deduplicated open IDs. Do not
    // guess an index if repeated mentions or missing IDs broke that mapping.
    let legacy = !anonymous && refs.is_empty() && !ids.is_empty() && {
        let keys: HashSet<_> = MENTION
            .find_iter(text)
            .filter_map(|t| t.as_str().strip_prefix("@_user_")?.parse::<usize>().ok())
            .collect();
        keys.len() == ids.len() && (1..=ids.len()).all(|i| keys.contains(&i))
    };
    let label = |key: &str, inline: &str| {
        if matches!(key, "@_all" | "all") {
            if anonymous {
                return "@_all".to_owned();
            }
            return "@所有人".to_owned();
        }
        let r = refs
            .iter()
            .find(|r| r["key"] == key || r["openId"] == key)
            .unwrap_or(&V::Null);
        let id = if key.starts_with("ou_") {
            key
        } else if legacy {
            key.strip_prefix("@_user_")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| ids.get(n.checked_sub(1)?))
                .map(s)
                .unwrap_or_default()
        } else {
            s(&r["openId"])
        };
        if anonymous {
            return if ids.iter().any(|v| v == id)
                && let Some(alias) = names.get(id)
            {
                format!("@{alias}")
            } else {
                "@群成员".to_owned()
            };
        }
        if !owner.is_empty() && id == owner {
            return "@我".to_owned();
        }
        let name = [
            s(&r["name"]),
            inline,
            names.get(id).map_or("", String::as_str),
        ]
        .into_iter()
        .map(|v| v.trim().trim_start_matches('@'))
        .find(|v| !v.is_empty() && !v.starts_with("ou_") && !v.starts_with("_user_"))
        .unwrap_or("群成员");
        format!("@{name}")
    };
    MENTION
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let key = caps.get(1).unwrap_or_else(|| caps.get(0).unwrap()).as_str();
            if key.contains(',') {
                return key
                    .split(',')
                    .filter(|id| !id.is_empty())
                    .map(|id| label(id, ""))
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            label(key, caps.get(2).map_or("", |t| t.as_str()))
        })
        .into_owned()
}

impl Service {
    // Resolve the short quoted message in pending and handled rows too.
    // Only mutate the response copies, never signed approvals or task input.
    pub(crate) fn present_incoming<'a>(&self, rows: impl Iterator<Item = &'a mut V>) -> Result<()> {
        if !self.verified_connection() || self.active_key()?.is_empty() {
            return Ok(());
        }
        let store = self.current_store()?;
        let mut names = None;
        for row in rows {
            let text = s(&row["incoming"]);
            if !text.contains('<') && !MENTION.is_match(text) {
                continue;
            }
            let mid = row["arguments"]["parentMessageId"]
                .as_str()
                .or_else(|| items(&row["source"]["messageIds"]).last()?.as_str());
            let Some(mid) = mid else {
                continue;
            };
            let Some(m) = store.stored_message(s(&row["chatId"]), mid)? else {
                continue;
            };
            if yes(&m["bodyDeleted"]) || yes(&m["deleted"]) {
                continue;
            }
            let preview = paragraphs::preview(text, vision::content(&m));
            if !MENTION.is_match(&preview) {
                row["incoming"] = json!(preview);
                continue;
            }
            if names.is_none() {
                names = Some(self.contact_names()?);
            }
            row["incoming"] = json!(render_mentions(
                &preview,
                &m,
                &store.owner,
                names.as_ref().unwrap(),
                false
            ));
        }
        Ok(())
    }
}
