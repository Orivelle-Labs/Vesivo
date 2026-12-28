//! Resolve only the selected pending proposal. Quotes stay out of snapshots,
//! persisted memories and the learning prompt.
use super::*;

enum Origin {
    Sample(V),
    Review(V),
    Messages(V),
}

// An edited reply can be verified before it reaches the local inbox.
pub(super) struct SentReply {
    pub(super) id: V,
    pub(super) text: String,
    pub(super) at: i64,
}

#[derive(Default)]
struct Conversation {
    ids: Vec<V>,
    feedback: Vec<V>,
    selected: bool,
    sent: Option<SentReply>,
    // For an edited reply only the approved incoming turn belongs in the quote.
    incoming: Option<String>,
}

impl Service {
    pub(crate) fn proposal_source(&self, account: &str, id: &str) -> Result<V> {
        let raw: Option<String> = self.db.query_row(
            "SELECT memory_json FROM agent_memory_proposals WHERE account_key=? AND memory_id=?",
            params![account,id], |r| r.get(0),
        ).optional()?;
        let Some(raw) = raw else { return Ok(json!({})) };
        let note = parse(&raw)?;
        if note["accountKey"] != account
            || note["memoryId"] != id
            || !yes(&note["pending"])
            || yes(&note["disabled"])
        {
            return Ok(json!({}));
        }
        let chat = s(&note["chatId"]);
        let mut view = json!({"memoryId":id,"chatId":chat,"updatedAtMs":note["updatedAtMs"],
            "messages":[],"reason":"unavailable"});
        let Some(c) = self
            .chats()?
            .into_iter()
            .find(|c| c["chatId"] == chat && chat_ok(c))
        else {
            return Ok(view);
        };
        let expires = c["expiresAtMs"].as_i64().unwrap_or(i64::MAX);
        if !self.verified_connection() || expires <= self.now() {
            return Ok(view);
        }

        let src = &note["source"];
        let Some(origin) = self.proposal_origin(account, chat, &note)? else {
            return Ok(view);
        };
        let grant_id = match &origin {
            Origin::Sample(s) | Origin::Review(s) => &s["grantId"],
            Origin::Messages(policy) => &policy["readGrantId"],
        };
        let Some(g) = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == *grant_id && self.learning_grant(g, chat))
        else {
            return Ok(view);
        };
        let deadline = expires.min(inbox::read_deadline(&g));
        if deadline != i64::MAX {
            view["expiresAtMs"] = json!(deadline)
        }
        let mut after = n(&g["earliestReadSec"]).saturating_mul(1000);
        if src["type"] == "conversation_summary" {
            after = self.local_read_start_ms(&c, &g)?;
        }
        let conversation = match origin {
            Origin::Sample(sample) => {
                let cfg = self.learning_config(account)?;
                after = after.max(n(&cfg["since"]));
                if !yes(&cfg["enabled"])
                    || cfg["modelFingerprint"] != self.model["fingerprint"]
                    || n(&sample["at"]) < after
                {
                    return Ok(view);
                }
                if sample["source"] == "outcome" {
                    view["reason"] = json!("outcome");
                    return Ok(view);
                }
                self.sample_conversation(account, chat, &cfg, &sample, &src["feedback"], &mut view)?
            }
            Origin::Review(review) => self.review_conversation(account, chat, src, &review)?,
            Origin::Messages(_) => Some(Conversation {
                ids: items(&src["messageIds"]).to_vec(),
                selected: src["type"] == "conversation_summary",
                ..Default::default()
            }),
        };
        if let Some(conversation) = conversation {
            self.quote_conversation(account, &c, after, conversation, &mut view)?;
        }
        Ok(view)
    }

    fn proposal_origin(&self, account: &str, chat: &str, note: &V) -> Result<Option<Origin>> {
        let src = &note["source"];
        // A merged summary can refer to several turns. Prefer the most recent
        // referenced conversation over task outcomes, never adjacent messages.
        Ok(match s(&src["type"]) {
            "scheduled" => self
                .db
                .query_row(
                    "SELECT * FROM agent_samples WHERE account_key=? AND chat_id=?
                 AND status='processed' AND ref IN (SELECT value FROM json_each(?))
                 ORDER BY source='outcome', ref=? DESC, created_ms DESC, rowid DESC LIMIT 1",
                    params![
                        account,
                        chat,
                        src["messageIds"].to_string(),
                        s(&src["feedback"]["ref"])
                    ],
                    row,
                )
                .optional()?
                .map(Origin::Sample),
            "reply_review" => {
                let task = self.agent_task(s(&src["taskId"]))?;
                let review = &task["review"];
                (task["accountKey"] == account
                    && task["chatId"] == chat
                    && !yes(&task["bodyDeleted"])
                    && task["status"] == "completed"
                    && review["modelFingerprint"] == self.model["fingerprint"])
                    .then(|| Origin::Review(review.clone()))
            }
            "conversation_summary" => {
                let t = self.agent_task(s(&src["taskId"]))?;
                (t["accountKey"] == account
                    && t["chatId"] == chat
                    && t["status"] == "completed"
                    && !yes(&t["bodyDeleted"])
                    && t["learning"]["selection"].is_object()
                    && conversation::summary_cites(&t, note))
                .then(|| Origin::Messages(json!({"readGrantId":t["learning"]["grantId"]})))
            }
            "message" => Some(Origin::Messages(self.policy(account, chat)?)),
            _ => None,
        })
    }

    fn sample_conversation(
        &self,
        account: &str,
        chat: &str,
        cfg: &V,
        sample: &V,
        feedback: &V,
        view: &mut V,
    ) -> Result<Option<Conversation>> {
        // Apply the same attribution checks as learning, including uncertain sends.
        let through = feedback["through"]
            .as_i64()
            .unwrap_or_else(|| self.now())
            .min(self.now());
        let examples = self.sample_items(chat, cfg, std::slice::from_ref(sample), through)?;
        let Some(example) = examples.first() else {
            let ids = if sample["source"] == "edit" {
                let op = self.agent_operation(s(&sample["ref"]))?;
                let sent = verified_reply(&op, account, chat);
                json!([
                    op["arguments"]["parentMessageId"],
                    sent.map(|reply| reply.id)
                ])
            } else {
                json!([sample["ref"]])
            };
            if self.list_messages(chat, Some(&ids))?.iter().any(removed) {
                view["reason"] = json!("cleared");
            }
            return Ok(None);
        };
        let mut result = Conversation::default();
        if sample["ref"] == feedback["ref"] {
            // A later reply must never be presented as evidence for an
            // earlier proposal, even when it quotes the same message.
            for row in items(&feedback["rows"]) {
                if items(&example["feedbackSources"]).contains(row) {
                    result.feedback.push(row["id"].clone());
                }
            }
        }
        let incoming = example["sample"]["incoming"].as_str();
        match s(&sample["source"]) {
            "manual" => {
                if incoming.is_some() {
                    result.ids.push(sample["related"].clone());
                }
                result.ids.push(sample["ref"].clone());
            }
            "edit" => {
                let op = self.agent_operation(s(&sample["ref"]))?;
                let task = self.agent_task(s(&op["taskId"]))?;
                if task["accountKey"] != account
                    || task["chatId"] != chat
                    || yes(&task["bodyDeleted"])
                {
                    return Ok(None);
                }
                let Some(reply) = verified_reply(&op, account, chat) else {
                    return Ok(None);
                };
                result.sent = Some(reply);
                if let Some(incoming) = incoming {
                    result.incoming = Some(incoming.to_owned());
                    let parent = &op["arguments"]["parentMessageId"];
                    result.ids = if stable_id(parent) {
                        vec![parent.clone()]
                    } else {
                        items(&task["source"]["messageIds"]).to_vec()
                    };
                }
            }
            _ => return Ok(None),
        }
        Ok(Some(result))
    }

    fn review_conversation(
        &self,
        account: &str,
        chat: &str,
        src: &V,
        review: &V,
    ) -> Result<Option<Conversation>> {
        let mut result = Conversation {
            ids: items(&review["sourceIds"]).to_vec(),
            ..Default::default()
        };
        if stable_id(&review["messageId"])
            && items(&src["messageIds"]).contains(&review["messageId"])
        {
            result.ids.push(review["messageId"].clone());
        } else {
            let op = self.agent_operation(s(&review["operationId"]))?;
            if op["taskId"] != review["origin"]
                || body(&op["arguments"]["text"]) != s(&review["actual"])
            {
                return Ok(None);
            }
            let Some(reply) = verified_reply(&op, account, chat) else {
                return Ok(None);
            };
            result.sent = Some(reply);
        }
        Ok(Some(result))
    }

    fn quote_conversation(
        &self,
        account: &str,
        chat: &V,
        after: i64,
        mut conversation: Conversation,
        view: &mut V,
    ) -> Result<()> {
        if let Some(reply) = &conversation.sent {
            if reply.at < after {
                return Ok(());
            }
            conversation.ids.push(reply.id.clone());
        }
        conversation
            .ids
            .extend(conversation.feedback.iter().cloned());
        let mut messages = if conversation.selected {
            self.summary_rows(
                s(&chat["chatId"]),
                after,
                self.now(),
                Some(&json!(conversation.ids)),
            )?
        } else {
            let mut messages =
                self.list_messages(s(&chat["chatId"]), Some(&json!(conversation.ids)))?;
            self.include_cached_quotes(
                s(&chat["chatId"]),
                &mut messages,
                &json!(conversation.ids),
            )?;
            messages.retain(|m| conversation.ids.contains(&m["messageId"]));
            for m in &mut messages {
                if m["source"] == "peer" && m["msgType"] == "post" {
                    m["text"] = m["richText"].clone();
                }
            }
            messages
        };
        messages.sort_by_key(|m| n(&m["createTimeMs"]));
        let owner = self.binding()?;
        let owner = s(&owner["userOpenId"]);
        let echoes = if conversation.selected {
            self.possible_reply_echoes(account, s(&chat["chatId"]), messages.iter())?
        } else {
            HashSet::new()
        };
        let names = self.contact_names()?;
        let mut lines = Vec::new();
        let mut seen_sent = false;
        for m in &messages {
            let sent = conversation
                .sent
                .as_ref()
                .filter(|reply| reply.id == m["messageId"]);
            // Even a removed or changed local message supersedes a send receipt.
            seen_sent |= sent.is_some();
            if !usable(m, after)
                || n(&m["createTimeMs"]) <= 0
                || conversation.selected && n(&m["createTimeMs"]) > self.now()
                || s(&m["text"]).trim().is_empty()
            {
                continue;
            }
            let (sender, text) = if let Some(reply) = sent {
                if m["sender"]["id"] != owner
                    || m["sender"]["type"] != "user"
                    || body(&m["text"]) != reply.text
                {
                    continue;
                }
                ("我", body(&m["text"]))
            } else if conversation.selected && conversation::unverified_sender(m, owner, &echoes) {
                ("来源待核对", s(&m["text"]))
            } else if m["source"] == "peer" {
                if !conversation.feedback.contains(&m["messageId"])
                    && conversation.incoming.as_ref().is_some_and(|incoming| {
                        experience::sample_text(s(&m["text"]), 300) != *incoming
                    })
                {
                    continue;
                }
                let sender = if chat["chatType"] == "group" {
                    names
                        .get(s(&m["sender"]["id"]))
                        .map(String::as_str)
                        .unwrap_or("群成员")
                } else {
                    chat["name"].as_str().unwrap_or("对方")
                };
                (sender, s(&m["text"]))
            } else if conversation.selected && m["source"] == "agent_echo" {
                ("代理代发", s(&m["text"]))
            } else if conversation.selected && m["source"] == "self_unattributed" {
                ("我", s(&m["text"]))
            } else if conversation.sent.is_none() && manual_message(m, owner) {
                ("我", body(&m["text"]))
            } else {
                continue;
            };
            let text = inbox::display_mentions(text, m, owner, &names);
            lines.push(line(sender, &text, &m["createTimeMs"]));
        }
        if !seen_sent && let Some(reply) = conversation.sent {
            // A send receipt proves the text, not the platform timestamp.
            let index = lines.partition_point(|line| n(&line["createTimeMs"]) <= reply.at);
            lines.insert(index, line("我", &reply.text, &V::Null));
        }
        lines.drain(
            ..lines.len().saturating_sub(if conversation.selected {
                LEARNING_BATCH_LIMIT
            } else {
                2 + conversation.feedback.len()
            }),
        );
        if !lines.is_empty() {
            view["messages"] = V::Array(lines);
            view["reason"] = V::Null;
        } else if messages.iter().any(removed) {
            view["reason"] = json!("cleared");
        }
        Ok(())
    }
}

fn removed(m: &V) -> bool {
    yes(&m["deleted"]) || yes(&m["bodyDeleted"])
}

pub(super) fn verified_reply(op: &V, account: &str, chat: &str) -> Option<SentReply> {
    let result = &op["result"];
    let mid = [
        &result["data"]["platformMessageId"],
        &result["evidence"]["platformMessageId"],
        &result["platformMessageId"],
    ]
    .into_iter()
    .find(|id| stable_id(id))?;
    let text = body(&op["arguments"]["text"]);
    (op["status"] == "verified"
        && op["toolName"] == "messages_reply"
        && op["accountKey"] == account
        && op["chatId"] == chat
        && !text.is_empty())
    .then(|| SentReply {
        id: mid.clone(),
        text: text.to_owned(),
        at: n(&op["createdAtMs"]),
    })
}

fn line(sender: &str, text: &str, at: &V) -> V {
    let excerpt = clip(text, 600);
    json!({"sender":sender,"text":excerpt,"truncated":excerpt.len()<text.len(),"createTimeMs":at})
}
