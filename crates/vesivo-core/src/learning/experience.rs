//! Keep the original request, actual owner response and any directly
//! attributed feedback together. The model receives no platform identifiers.
use super::*;

pub(super) fn message_text(m: &V) -> Option<&str> {
    let value = match s(&m["msgType"]) {
        "text" => &m["text"],
        "post" => &m["richText"],
        _ => return None,
    };
    nonempty_text(value, 16_000).then(|| s(value))
}

// Normalize inline Feishu mentions before truncation so a cut cannot leave
// part of an identifier in a sample. Keep both the symptom and final action.
pub(super) fn sample_text(text: &str, limit: usize) -> String {
    let anonymous = inbox::model_mentions(text, &V::Null, &HashMap::new());
    crate::agent::excerpt(&anonymous, limit)
}

fn acknowledgement(text: &str) -> bool {
    // A Feishu mention may surround a simple acknowledgement. Discard
    // only address tokens for this check, never from the evidence itself.
    let text = inbox::without_mentions(text);
    text.len() <= 100
        && matches!(
            dedup::normalize(&text).as_str(),
            "" | "好"
                | "好的"
                | "收到"
                | "已收到"
                | "收到谢谢"
                | "好的谢谢"
                | "知道了"
                | "明白"
                | "明白了"
                | "谢谢"
                | "感谢"
                | "辛苦了"
                | "ok"
                | "thanks"
                | "thankyou"
                | "👍"
        )
}

pub(super) struct Turn {
    row: usize,
    reply: V,
    request: V,
    at: i64,
}

impl Turn {
    pub(super) fn new(row: usize, reply: &V, request: &V, at: i64) -> Self {
        Self {
            row,
            reply: reply.clone(),
            request: request.clone(),
            at,
        }
    }
}

impl Service {
    pub(super) fn attach_feedback(
        &self,
        chat: &str,
        samples: &mut [V],
        turns: &[Turn],
        context: &events::Context<'_>,
        since: i64,
        through: i64,
    ) -> Result<()> {
        if turns.is_empty() {
            return Ok(());
        }
        let replies = json!(turns.iter().map(|t| &t.reply).collect::<Vec<_>>());
        let received = self.local_replies(chat, &replies, through)?;
        if received.is_empty() {
            return Ok(());
        }
        let mut by_reply: HashMap<&str, Vec<&V>> = HashMap::new();
        for m in &received {
            if m["source"] == "peer"
                && m["sender"]["type"] == "user"
                && usable(m, since)
                && stable_id(&m["messageId"])
                && n(&m["firstSeenMs"]) <= through
                && context.usable(m)
                && (events::image_allowed(context.cfg, m)
                    || message_text(m).is_some_and(|text| !acknowledgement(text)))
            {
                by_reply.entry(s(&m["parentId"])).or_default().push(m);
            }
        }
        for t in turns {
            let Some(request) = context.known.get(s(&t.request)) else {
                continue;
            };
            let Some(original) = events::text(context.cfg, request) else {
                continue;
            };
            let item = &mut samples[t.row];
            if !usable(request, since)
                || !topic::same(request, item)
                || request["source"] != "peer"
                || request["sender"]["type"] != "user"
                || n(&request["createTimeMs"]) > t.at
                || sample_text(original, 300) != item["sample"]["incoming"]
            {
                continue;
            }
            let mut at = t.at;
            if let Some(reply) = context.known.get(s(&t.reply)) {
                if !usable(reply, since)
                    || !topic::same(reply, item)
                    || !matches!(s(&reply["source"]), "self_unattributed" | "agent_echo")
                    || sample_text(body(&reply["text"]), 400) != item["sample"]["actual"]
                {
                    continue;
                }
                at = at.max(n(&reply["createTimeMs"]));
            }
            let Some(mut matches) = by_reply.remove(s(&t.reply)) else {
                continue;
            };
            matches.retain(|m| {
                m["sender"]["id"] == request["sender"]["id"]
                    && topic::same(m, item)
                    && n(&m["createTimeMs"]) > at
                    && n(&m["createTimeMs"]) <= through
            });
            matches.sort_by_key(|m| (n(&m["createTimeMs"]), n(&m["firstSeenMs"])));
            if matches.is_empty() {
                continue;
            }
            // Keep both an initial failed attempt and the latest correction.
            if matches.len() > 2 {
                matches.drain(1..matches.len() - 1);
            }
            let mut evidence = vec![];
            let mut feedback = vec![];
            for m in matches {
                let text = inbox::model_mentions(
                    events::text(context.cfg, m).unwrap(),
                    m,
                    &HashMap::new(),
                );
                let excerpt = crate::agent::excerpt(&text, 240);
                let mut entry = json!({"text":excerpt,"truncated":excerpt.len()<text.len()});
                if events::image_allowed(context.cfg, m) {
                    attach_image(item, m);
                    entry["imageCount"] = json!(vision::count(m));
                }
                feedback.push(entry);
                evidence.push(json!({"id":m["messageId"],"hash":feedback_hash(m)}));
            }
            item["sample"]["feedback"] = V::Array(feedback);
            item["feedbackSources"] = V::Array(evidence);
        }
        Ok(())
    }
}

pub(super) fn feedback_hash(m: &V) -> String {
    digest(&json!([
        m["messageId"],
        m["parentId"],
        m["sender"]["id"],
        m["createTimeMs"],
        message_text(m)
    ]))
}

// A suggestion and a selected conversation share one knowledge format.
// No follow-up in a learning sample means there is no verified outcome.
pub(super) fn note_text(note: &V, has_feedback: bool) -> Option<V> {
    let Some(case) = note.get("case") else {
        return Some(note["text"].clone());
    };
    if note["category"] != "knowledge" || note.get("text").is_some() {
        return None;
    }
    knowledge_text(case, 500, (!has_feedback).then_some("尚无后续验证")).map(V::String)
}

pub(super) fn knowledge_text(
    fields: &V,
    max_bytes: usize,
    result_override: Option<&str>,
) -> Option<String> {
    let labels = [
        ("problem", "问题"),
        ("conditions", "适用条件"),
        ("action", "做法"),
        ("result", "结果"),
    ];
    if fields.as_object()?.len() != labels.len() {
        return None;
    }
    let mut lines = Vec::new();
    for (field, label) in labels {
        let value = &fields[field];
        if !nonempty_text(value, max_bytes) || s(value).contains(['\r', '\n']) {
            return None;
        }
        let mut text = s(value).trim();
        if field == "result" {
            text = result_override.unwrap_or(text);
        }
        lines.push(format!("{label}　{text}"));
    }
    let text = lines.join("\n");
    (text.len() <= max_bytes).then_some(text)
}

// A pending suggestion displays one supporting exchange. Retain only IDs
// and digests for the latest cited exchange with feedback, never its text.
pub(super) fn merge_feedback(source: &mut V, other: &V) {
    if source["type"] != "scheduled" {
        return;
    }
    let latest = [&source["feedback"], &other["feedback"]]
        .into_iter()
        .filter(|f| f.is_object() && items(&source["messageIds"]).contains(&f["ref"]))
        .max_by_key(|f| n(&f["at"]))
        .cloned();
    if let Some(f) = latest {
        source["feedback"] = f
    } else if let Some(map) = source.as_object_mut() {
        map.remove("feedback");
    }
}
