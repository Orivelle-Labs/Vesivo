//! Rank only directory entries that could be proposed for an owner-confirmed
//! expansion. An incoming name is a search hint, never permission to contact it.
use super::*;

pub(in crate::agent::delegation) struct Directory {
    pub contacts: Vec<(V, V)>,
    pub preference_target: Option<String>,
    pub addressed: bool,
    pub ambiguous: bool,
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
        Ok(self
            .delegation_expansion_choices(account, t, messages)?
            .contacts)
    }

    pub(in crate::agent::delegation) fn delegation_expansion_choices(
        &self,
        account: &str,
        t: &V,
        messages: &[V],
    ) -> Result<Directory> {
        if t["accountKey"] != account
            || !contains(&self.connection["scopeGranted"], "im:message.send_as_user")
        {
            return Ok(Directory {
                contacts: Vec::new(),
                preference_target: None,
                addressed: false,
                ambiguous: false,
            });
        }
        let available = scopes(self, account)?;
        let state = &t["delegationState"];
        let contacted = items(&state["contacts"]);
        let chosen = &state["requestedContact"];
        let answer = s(&state["answer"]).to_lowercase();
        let original = s(&t["instruction"]).to_lowercase();
        // Only the owner's words can refer to personal addresses. A
        // forwarded “问我老板” can never select the owner's boss.
        let mut addresses = if chosen.is_null() {
            addressed(
                &available,
                &self.communication_profiles(account)?,
                if answer.is_empty() {
                    &original
                } else {
                    &answer
                },
            )
        } else {
            HashSet::new()
        };
        if answer.is_empty() || addresses.len() == 1 {
            addresses.retain(|id| !contacted.iter().any(|c| c["chatId"] == *id));
        }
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
        let preferred = |c: &Scope| {
            let name = s(&c.chat["name"]).trim().to_lowercase();
            let id = s(&c.chat["chatId"]);
            if named(&answer, &name) || (!answer.is_empty() && addresses.contains(id)) {
                4
            } else if named(&original, &name) || addresses.contains(id) {
                3
            } else if mentioned.contains(id) {
                2
            } else if named(&peer_text, &name) {
                1
            } else {
                0
            }
        };
        let subject = Query::new(&format!(
            "{answer}\n{original}\n{peer_text}\n{}\n{}\n{}",
            s(&t["title"]),
            s(&t["completionCriteria"]),
            s(&t["delegation"]["blocker"])
        ));
        choices.sort_by_cached_key(|c| {
            let name = s(&c.chat["name"]).trim().to_lowercase();
            let id = s(&c.chat["chatId"]);
            (
                Reverse(preferred(c)),
                Reverse(subject.overlap(&name)),
                Reverse(n(&c.chat["lastMessageAtMs"])),
                id.to_owned(),
            )
        });
        let first = choices.first();
        let unique = first.is_some_and(|c| {
            preferred(c) > 0
                && choices
                    .get(1)
                    .is_none_or(|other| preferred(c) > preferred(other))
        });
        let ambiguous = addresses.len() > 1
            || !addresses.is_empty()
                && (!unique || !first.is_some_and(|c| addresses.contains(s(&c.chat["chatId"]))));
        let preference_target = chosen.as_str().map(str::to_owned).or_else(|| {
            first
                .filter(|c| unique && !ambiguous && preferred(c) >= 2)
                .map(|c| s(&c.chat["chatId"]).to_owned())
        });
        Ok(Directory {
            contacts: choices
                .into_iter()
                .take(MAX_CHATS)
                .map(|c| (c.policy, c.chat))
                .collect(),
            preference_target,
            addressed: !answer.is_empty() && !addresses.is_empty(),
            ambiguous,
        })
    }
}
