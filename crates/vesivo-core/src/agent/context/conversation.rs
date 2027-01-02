//! Restrict rows, captions, cached quotes and aliases to the authorized Feishu turn.
use super::*;

// Attachments are validated by message ID even when a long burst would
// otherwise fill the text transcript with identical "[图片]" rows.
pub(super) fn context_ids<'a>(t: &mut V, messages: impl Iterator<Item = &'a V>) {
    let mut seen = std::collections::HashSet::new();
    let ids = messages
        .map(|m| &m["messageId"])
        .chain(items(&t["imageSources"]))
        .chain(items(&t["cloudSources"]))
        .filter(|id| seen.insert(s(id)))
        .cloned()
        .collect();
    t["contextMessageIds"] = V::Array(ids);
}

// A result may quote our request, which in turn quotes the original problem.
// Follow those links only within the already authorized, chronological rows.
fn reply_links<'a>(current: &[&'a V], background: &[&'a V]) -> HashMap<&'a str, u8> {
    let mut links = HashMap::new();
    for m in current {
        if stable_id(&m["parentId"]) {
            links.insert(s(&m["parentId"]), 0);
        }
        if stable_id(&m["rootId"]) {
            links.entry(s(&m["rootId"])).or_insert(1);
        }
    }
    // Without an explicit quote, keep at most one recent exchange that
    // actually addressed this sender. It never becomes a reply target.
    if links.is_empty()
        && let Some(first) = current.first()
        && stable_id(&first["sender"]["id"])
        && !current
            .iter()
            .any(|m| stable_id(&m["threadId"]) || inbox_queue::starts_new_topic(m))
    {
        let sender = &first["sender"]["id"];
        let at = n(&first["createTimeMs"]);
        let mut recent = background
            .iter()
            .rev()
            .skip_while(|m| n(&m["createTimeMs"]) > at)
            .take_while(|m| at - n(&m["createTimeMs"]) < 30 * 60_000);
        let prior: HashSet<_> = recent
            .clone()
            .filter(|m| m["source"] == "peer" && m["sender"]["id"] == *sender)
            .map(|m| s(&m["messageId"]))
            .collect();
        if let Some(m) = recent.find(|m| {
            one_of(&m["source"], &["self_unattributed", "agent_echo"])
                && (prior.contains(s(&m["parentId"]))
                    || !stable_id(&m["parentId"]) && has(&m["mentionOpenIds"], sender))
        }) {
            links.insert(s(&m["messageId"]), 1);
            // A standalone @mention can answer the immediately preceding
            // question without having a Feishu parent ID.
            if !stable_id(&m["parentId"])
                && let Some(prev) = recent.next()
                && prior.contains(s(&prev["messageId"]))
            {
                links.insert(s(&prev["messageId"]), 2);
            }
        }
    }
    for m in background.iter().rev() {
        if links.get(s(&m["messageId"])).is_some_and(|rank| *rank < 2) && stable_id(&m["parentId"])
        {
            links.entry(s(&m["parentId"])).or_insert(2);
        }
    }
    links
}

pub(super) fn reply_window<'a>(
    current: &[&'a V],
    mut background: Vec<&'a V>,
    max_background: usize,
    target: &V,
    reactions: &V,
) -> Vec<&'a V> {
    const MAX_LINES: usize = 16;
    let target_parent = current
        .iter()
        .find(|m| m["messageId"] == *target)
        .and_then(|m| {
            background
                .iter()
                .copied()
                .find(|p| p["messageId"] == m["parentId"])
        });
    if current.len() < MAX_LINES || current.len() == MAX_LINES && target_parent.is_none() {
        let budget = max_background.min(MAX_LINES - current.len());
        if budget == 0 {
            return current.to_vec();
        }
        if background.len() > budget {
            let links = reply_links(current, &background);
            let mut ranked: Vec<_> = (0..background.len()).rev().collect();
            ranked.sort_by_cached_key(|&i| {
                let m = background[i];
                if let Some(rank) = links.get(s(&m["messageId"])) {
                    *rank
                } else if current.iter().any(|c| {
                    ["threadId", "rootId", "parentId"]
                        .iter()
                        .any(|&key| stable_id(&m[key]) && c[key] == m[key])
                }) {
                    3
                } else {
                    4
                }
            });
            ranked.truncate(budget);
            ranked.sort_unstable();
            background = ranked.into_iter().map(|i| background[i]).collect();
        }
        background.extend_from_slice(current);
        return background;
    }
    // Even when the quote is part of this same long burst, keep it next to
    // the evidence for the reply. Return rows in their original order below.
    let mut keep = std::collections::HashSet::new();
    keep.insert(s(&current[0]["messageId"]));
    if let Some(parent) = target_parent {
        keep.insert(s(&parent["messageId"]));
    }
    for m in current
        .last()
        .into_iter()
        .chain(current.iter().find(|m| m["messageId"] == *target))
    {
        keep.insert(s(&m["messageId"]));
        if stable_id(&m["parentId"]) && current.iter().any(|p| p["messageId"] == m["parentId"]) {
            keep.insert(s(&m["parentId"]));
        }
    }
    for m in current
        .iter()
        .rev()
        .filter(|m| !items(&reactions[s(&m["messageId"])]).is_empty())
        .take(MAX_LINES - keep.len())
    {
        keep.insert(s(&m["messageId"]));
    }
    for m in current.iter().rev() {
        if keep.len() == MAX_LINES {
            break;
        }
        if vision::content(m) != "[图片]" {
            keep.insert(s(&m["messageId"]));
        }
    }
    target_parent
        .into_iter()
        .chain(current.iter().copied())
        .filter(|m| keep.contains(s(&m["messageId"])))
        .collect()
}

// Aliases have request scope. Assign speakers first, then mentioned people,
// so a later speaker and an earlier @mention of them use the same alias.
pub(super) fn add_relationships(chosen: &[&V], rows: &mut [V], owner: &str) {
    let mut aliases = HashMap::new();
    if !owner.is_empty() {
        aliases.insert(owner.to_owned(), "me".to_owned());
    }
    let mut next = 0;
    let mut alias = |id: &V| {
        if !stable_id(id) {
            return "unknown".to_owned();
        }
        aliases
            .entry(s(id).to_owned())
            .or_insert_with(|| {
                next += 1;
                format!("peer{next}")
            })
            .clone()
    };
    for (m, row) in chosen.iter().zip(rows.iter_mut()) {
        row["speaker"] = if one_of(&m["source"], &["self_unattributed", "agent_echo"]) {
            json!("me")
        } else {
            json!(alias(&m["sender"]["id"]))
        };
    }
    let mut topics = HashMap::new();
    for (i, (m, row)) in chosen.iter().zip(rows.iter_mut()).enumerate() {
        let mentions: Vec<_> = items(&m["mentionOpenIds"])
            .iter()
            .filter(|id| stable_id(id))
            .take(16)
            .map(&mut alias)
            .collect();
        if !mentions.is_empty() {
            row["mentions"] = json!(mentions);
        }
        if stable_id(&m["parentId"]) {
            if let Some(parent) = chosen[..i]
                .iter()
                .position(|p| p["messageId"] == m["parentId"])
            {
                row["replyTo"] = chosen[parent]["messageId"].clone();
            } else {
                row["quoteUnavailable"] = json!(true);
            }
        }
        if let Some(key) = ["threadId", "rootId"]
            .into_iter()
            .find(|&key| stable_id(&m[key]))
        {
            let next = topics.len() + 1;
            row["topic"] = json!(topics.entry(s(&m[key])).or_insert(next));
        }
        if i > 0 {
            let gap =
                n(&m["createTimeMs"]).saturating_sub(n(&chosen[i - 1]["createTimeMs"])) / 60000;
            if gap > 0 {
                row["gapMinutes"] = json!(gap);
            }
        }
    }
    for (m, row) in chosen.iter().zip(rows) {
        row["text"] = json!(inbox::reply_mentions(s(&m["text"]), m, &aliases));
    }
}

impl Service {
    // An older plan can contain background from the whole group, including
    // archived quotes and attachments. Never send it to the model again or
    // release a draft if the locally stored evidence crosses thread boundaries.
    pub(in crate::agent) fn check_reply_topic(&self, t: &V) -> Result<()> {
        let chat_id = s(&t["chatId"]);
        let chat = self.agent_chat(chat_id)?;
        if chat["chatType"] != "group" && t["threadId"].is_null() {
            return Ok(());
        }
        let sources = approvals::reply_sources(t);
        let ids: HashSet<_> = items(&sources)
            .iter()
            .chain(items(&t["contextMessageIds"]))
            .map(s)
            .collect();
        allow(
            if t["threadId"].is_null() {
                !is_reply_task(t) || !topic::required(&chat)
            } else {
                topic::valid(&t["threadId"]) && stable_id(latest(t))
            },
            "无法核对原话题，请查看原消息。",
        )?;
        if ids.is_empty() {
            return Ok(());
        }
        let mut rows = self.list_messages(chat_id, Some(&json!(ids)))?;
        self.include_cached_quotes(chat_id, &mut rows, &sources)?;
        let visible: HashSet<_> = rows
            .iter()
            .filter(|m| topic::same(m, t))
            .map(|m| s(&m["messageId"]))
            .collect();
        allow(
            ids.is_subset(&visible),
            "原消息或话题上下文已变化，请重新起草。",
        )
    }

    pub(in crate::agent) fn reply_read_scope(&self, t: &V, policy: &V) -> Result<(V, V, i64)> {
        let grant = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == policy["readGrantId"])
            .ok_or_else(|| safe_error("permission"))?;
        let chat = self.agent_chat(s(&t["chatId"]))?;
        let earliest = self.local_read_start_ms(&chat, &grant)?;
        Ok((grant, chat, earliest))
    }
    pub(super) fn conversation_messages(
        &self,
        t: &mut V,
        policy: &V,
        grant: &V,
        chat: &V,
        earliest: i64,
    ) -> Result<(Vec<V>, V)> {
        let mut messages = self.list_messages(s(&t["chatId"]), None)?;
        // Bind legacy tasks from their *stored* incoming message before
        // searching for neighbouring pictures, links, quotes or reactions.
        let anchor = messages.iter().find(|m| m["messageId"] == *latest(t));
        if t["threadId"].is_null()
            && let Some(id) = anchor.and_then(topic::id)
        {
            t["threadId"] = json!(id);
        }
        let requested = approvals::reply_sources(t);
        allow(
            (if t["threadId"].is_null() {
                !is_reply_task(t) || !topic::required(chat)
            } else {
                topic::valid(&t["threadId"]) && anchor.is_some_and(|m| topic::same(m, t))
            }) && messages
                .iter()
                .all(|m| !has(&requested, &m["messageId"]) || topic::same(m, t)),
            "无法核对来信所属话题，请查看原消息。",
        )?;
        messages.retain(|m| topic::same(m, t));
        messages.sort_by_key(|m| n(&m["createTimeMs"]));
        let mut ids = t["source"]["messageIds"].clone();
        let mut supplemental = items(&t["imageFollowUps"]).to_vec();
        let cloud_enabled = !self.cloud_reading(s(&t["accountKey"]))?.is_null();
        // Pair a screenshot sent just before an addressed caption. Do not
        // attach arbitrary pictures from the surrounding conversation.
        if is_inbox(t) {
            for (index, m) in messages
                .iter()
                .enumerate()
                .filter(|(_, m)| has(&ids, &m["messageId"]))
            {
                // Private bursts are already part of the task's source.
                // Only an addressed caption needs the earlier group photos.
                if inbox::has_mention(m) {
                    for prev in vision::preceding_turn(&messages, index).iter().rev() {
                        if inbox::has_mention(prev)
                            || n(&prev["createTimeMs"]) <= n(&grant["approvedAtMs"])
                            || n(&prev["firstSeenMs"]) < n(&policy["activatedAtMs"])
                        {
                            break;
                        }
                        if vision::visual(prev) || cloud_enabled && crate::cloud::attached(prev) {
                            supplemental.push(prev["messageId"].clone());
                        }
                    }
                }
                if stable_id(&m["parentId"])
                    && messages.iter().any(|quoted| {
                        quoted["messageId"] == m["parentId"]
                            && (vision::visual(quoted)
                                || cloud_enabled && crate::cloud::attached(quoted))
                            && quoted["source"] == "peer"
                            && quoted["sender"]["id"] == m["sender"]["id"]
                            && !yes(&quoted["baseline"])
                            && !yes(&quoted["deleted"])
                            && !yes(&quoted["bodyDeleted"])
                            && n(&quoted["createTimeMs"]) > n(&grant["approvedAtMs"])
                            && n(&quoted["firstSeenMs"]) >= n(&policy["activatedAtMs"])
                    })
                {
                    supplemental.push(m["parentId"].clone());
                }
            }
        }
        for mid in supplemental {
            if !has(&ids, &mid) {
                push(&mut ids, mid)?;
            }
        }
        let mut quoted = HashSet::new();
        if is_inbox(t) || reply_draft(t, policy) {
            self.include_cached_quotes(s(&t["chatId"]), &mut messages, &ids)?;
            messages.retain(|m| topic::same(m, t));
            for child in messages.iter().filter(|m| has(&ids, &m["messageId"])) {
                if stable_id(&child["parentId"]) {
                    quoted.insert(s(&child["parentId"]).to_owned());
                }
            }
            // Feishu timestamps can tie. Keep a parent ahead of its reply.
            messages.sort_by_key(|m| (n(&m["createTimeMs"]), !quoted.contains(s(&m["messageId"]))));
        }
        for m in &mut messages {
            if (vision::visual(m)
                || vision::broadcast_post(m)
                || cloud_enabled && crate::cloud::attached(m))
                && has(&ids, &m["messageId"])
                && m["source"] == "peer"
                && m["sender"]["type"] == "user"
            {
                m["text"] = json!(vision::content(m));
            } else if !has(&ids, &m["messageId"])
                && !s(&m["richText"]).trim().is_empty()
                && (quoted.contains(s(&m["messageId"]))
                    && matches!(s(&m["msgType"]), "post" | "interactive")
                    || is_reply_task(t)
                        && m["msgType"] == "post"
                        && m["sender"]["type"] == "user"
                        && one_of(&m["source"], &["self_unattributed", "peer"])
                        && !yes(&m["baseline"])
                        && n(&m["createTimeMs"]) > n(&grant["approvedAtMs"])
                        && !s(&m["richText"]).replace("[图片]", "").trim().is_empty())
            {
                // A short answer may follow a photo caption without quoting
                // it. Background text never authorizes its media or links.
                m["text"] = m["richText"].clone();
                remove(m, &["imageKeys", "cloudLinks"]);
            }
        }
        messages.retain(|m| {
            !yes(&m["bodyDeleted"])
                && !yes(&m["deleted"])
                && m["text"].is_string()
                && (!vision::visual(m) || has(&ids, &m["messageId"]))
                && integer(&m["createTimeMs"], earliest, self.now())
        });
        Ok((messages, ids))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unquoted_followups_only_prefer_a_recent_exchange_with_the_same_sender() {
        let at = HOUR;
        let mut lines = vec![
            json!({"messageId":"om_issue","createTimeMs":at - 1,"sender":{"id":"ou_a"},"source":"peer"}),
            json!({"messageId":"om_request","createTimeMs":at,"source":"self_unattributed","mentionOpenIds":["ou_a"]}),
        ];
        lines.extend(
            (0..5).map(|i| json!({"messageId":format!("om_other{i}"),"createTimeMs":at + 1})),
        );
        let current = json!({"sender":{"id":"ou_a"},"messageId":"om_result","createTimeMs":at+60_000,"text":"试过了"});
        let picked = |m: &V| {
            let rows = reply_window(&[m], lines.iter().collect(), 2, &m["messageId"], &V::Null);
            rows.iter()
                .map(|row| row["messageId"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            picked(&current),
            items(&json!(["om_issue", "om_request", "om_result"]))
        );
        for change in [
            json!({"sender":{"id":"ou_b"}}),
            json!({"text":"换个话题，下周怎么安排？"}),
            json!({"threadId":"omt_other"}),
            json!({"parentId":"om_unavailable"}),
            json!({"createTimeMs":at + 30 * 60_000}),
        ] {
            assert_eq!(
                picked(&merged(current.clone(), &change)),
                items(&json!(["om_other3", "om_other4", "om_result"]))
            );
        }
    }

    #[test]
    fn a_quote_wins_the_last_background_slot_on_custom_inbox_policies() {
        let mut lines: Vec<_> = (0..17)
            .map(|i| json!({"messageId":format!("om_{i}")}))
            .collect();
        lines[16]["parentId"] = json!("om_0");
        let rows = reply_window(
            &lines[6..].iter().collect::<Vec<_>>(),
            lines[..6].iter().collect(),
            6,
            &lines[16]["messageId"],
            &V::Null,
        );
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[0]["messageId"], "om_0");
        assert_eq!(rows[1]["messageId"], "om_2");
        assert_eq!(rows[15]["messageId"], "om_16");
    }
    #[test]
    fn keep_an_early_reacted_message_when_a_burst_fills_the_window() {
        let lines: Vec<_> = (0..20)
            .map(|i| json!({"messageId":format!("om_{i}"),"text":"来信"}))
            .collect();
        let rows = reply_window(
            &lines.iter().collect::<Vec<_>>(),
            vec![],
            4,
            &lines[19]["messageId"],
            &json!({"om_2":["Hmm"]}),
        );
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[1]["messageId"], "om_2");
        assert_eq!(rows[15]["messageId"], "om_19");
    }
}
