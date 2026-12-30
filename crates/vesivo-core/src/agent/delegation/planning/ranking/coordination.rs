//! Rank only directory entries that could be proposed for an owner-confirmed
//! expansion. An incoming name is a search hint, never permission to contact it.
use super::*;

fn named(text: &str, name: &str) -> bool {
    if name.chars().count() < 2 {
        return false;
    }
    // "ops" is not a reference to an Ops chat when it occurs in "DevOps".
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(name).any(|(start, _)| {
        !(name.starts_with(word) && text[..start].ends_with(word)
            || name.ends_with(word) && text[start + name.len()..].starts_with(word))
    })
}

fn display_key(chat: &V) -> (&str, String) {
    let visible = excerpt(s(&chat["name"]), 80);
    let normalized = visible
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    (s(&chat["chatType"]), normalized)
}

// Resolve actual platform mentions locally, not names embedded in markup.
// Chat views intentionally omit target user IDs. Only intersect IDs from
// these source messages with the eligible direct chats of this account.
fn mentioned_chats(
    v: &Service,
    account: &str,
    choices: &[Scope],
    ids: &HashSet<&str>,
) -> Result<HashSet<String>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let direct: Vec<_> = choices
        .iter()
        .filter(|c| c.chat["chatType"] == "p2p")
        .map(|c| &c.chat["chatId"])
        .collect();
    if direct.is_empty() {
        return Ok(HashSet::new());
    }
    let mut stmt = v.db.prepare(
        "SELECT chat_id FROM discovered WHERE account_key=?1
         AND chat_id IN (SELECT value FROM json_each(?2))
         AND json_extract(chat_json,'$.p2pTargetId') IN (SELECT value FROM json_each(?3))",
    )?;
    Ok(stmt
        .query_map(
            params![account, json!(direct).to_string(), json!(ids).to_string()],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?)
}

impl Service {
    pub(in crate::agent) fn delegation_coordination_directory(
        &self,
        account: &str,
        t: &V,
        messages: &[V],
    ) -> Result<Vec<(V, V)>> {
        if t["accountKey"] != account
            || !contains(&self.connection["scopeGranted"], "im:message.send_as_user")
        {
            return Ok(Vec::new());
        }
        let available = scopes(self, account)?;
        let state = &t["delegationState"];
        let contacted = items(&state["contacts"]);
        let chosen = &state["requestedContact"];
        let mut names = HashMap::new();
        for c in available.values() {
            let (kind, name) = display_key(&c.chat);
            *names.entry((kind.to_owned(), name)).or_insert(0) += 1;
        }
        let mut peer_text = String::new();
        let mut mentions = HashSet::new();
        for m in messages {
            if m["source"] != "peer"
                || !contacted
                    .iter()
                    .any(|c| c["chatId"] == m["chatId"] && topic::same(c, m))
                || !available
                    .get(s(&m["chatId"]))
                    .is_some_and(|c| c.readable(m, self.now()))
                || untrusted_instruction(vision::content(m))
            {
                continue;
            }
            peer_text.push_str(&inbox::without_mentions(vision::content(m)).to_lowercase());
            peer_text.push('\n');
            mentions.extend(items(&m["mentionOpenIds"]).iter().filter_map(V::as_str));
        }
        // Ambiguity is measured before filtering or truncating. Declining
        // one of two same-name chats must not nominate the other by default.
        let mut choices = available
            .into_values()
            .filter(|c| {
                let id = &c.chat["chatId"];
                let name = s(&c.chat["name"]);
                let (kind, visible) = display_key(&c.chat);
                !topic::required(&c.chat)
                    && !yes(&c.policy["takenOver"])
                    && contains(&c.policy["actions"], "reply")
                    && !has(&state["excluded"], id)
                    && !contacted.iter().any(|old| old["chatId"] == *id)
                    && *id != t["delegation"]["originChatId"]
                    && !name.is_empty()
                    && name != "未命名会话"
                    && !untrusted_instruction(name)
                    && if chosen.is_null() {
                        names.get(&(kind.to_owned(), visible)) == Some(&1)
                    } else {
                        chosen == id
                    }
            })
            .collect::<Vec<_>>();
        let mentioned = mentioned_chats(self, account, &choices, &mentions)?;
        let answer = s(&state["answer"]).to_lowercase();
        let original = s(&t["instruction"]).to_lowercase();
        let subject = Query::new(&format!(
            "{answer}\n{original}\n{peer_text}\n{}\n{}\n{}",
            s(&t["title"]),
            s(&t["completionCriteria"]),
            s(&t["delegation"]["blocker"])
        ));
        choices.sort_by_cached_key(|c| {
            let name = s(&c.chat["name"]).trim().to_lowercase();
            let id = s(&c.chat["chatId"]);
            let priority = if named(&answer, &name) {
                4
            } else if named(&original, &name) {
                3
            } else if mentioned.contains(id) {
                2
            } else if named(&peer_text, &name) {
                1
            } else {
                0
            };
            (
                Reverse(priority),
                Reverse(subject.overlap(&name)),
                Reverse(n(&c.chat["lastMessageAtMs"])),
                id.to_owned(),
            )
        });
        Ok(choices
            .into_iter()
            .take(MAX_CHATS)
            .map(|c| (c.policy, c.chat))
            .collect())
    }
}
