//! Resolve only the selected pending proposal. Quotes stay out of snapshots,
//! persisted memories and the learning prompt.
use super::*;

enum Origin {
    Review(V),
    Messages(V),
}

pub(crate) fn review_link(m: &V) -> V {
    json!({"id":m["messageId"],"hash":digest(&json!([images::image_hash(m), m["text"]]))})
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
    stamp: String,
    // Original selection descriptors or independently checked picture links.
    bindings: Vec<V>,
    review_links: Option<Vec<V>>,
    review_actual: Option<String>,
    context: Vec<V>,
    detailed: bool,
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
        if src["type"] == "scheduled" {
            self.learning_sources(account, &c, &note, &mut view)?;
            return Ok(view);
        }
        let Some(origin) = self.proposal_origin(account, chat, &note)? else {
            return Ok(view);
        };
        let grant_id = match &origin {
            Origin::Review(s) => &s["grantId"],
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
            Origin::Messages(policy) => Some(Conversation {
                ids: items(&src["messageIds"]).to_vec(),
                selected: src["type"] == "conversation_summary",
                stamp: s(&policy["stamp"]).to_owned(),
                bindings: items(&policy["bindings"]).to_vec(),
                detailed: note.get("knowledgeType").is_some(),
                ..Default::default()
            }),
            Origin::Review(review) => {
                self.review_conversation(account, chat, src, &review)?
                    .map(|mut c| {
                        c.detailed = note.get("knowledgeType").is_some();
                        c
                    })
            }
        };
        if let Some(conversation) = conversation {
            let expected = conversation.ids.len() + usize::from(conversation.sent.is_some());
            self.quote_conversation(
                account,
                &c,
                after,
                conversation,
                &mut view,
                &mut HashSet::new(),
            )?;
            if matches!(s(&src["type"]), "conversation_summary" | "reply_review") {
                view["unavailableCount"] =
                    json!(expected.saturating_sub(items(&view["messages"]).len()));
            }
        }
        Ok(view)
    }

    fn proposal_origin(&self, account: &str, chat: &str, note: &V) -> Result<Option<Origin>> {
        let src = &note["source"];
        Ok(match s(&src["type"]) {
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
                .then(|| Origin::Messages(json!({"readGrantId":t["learning"]["grantId"],"bindings":t["learning"]["selection"]["samples"],"stamp":t["learning"]["selection"]["scope"]})))
            }
            "message" => Some(Origin::Messages(self.policy(account, chat)?)),
            _ => None,
        })
    }

    // Resolve the actual samples in this proposal, including task records.
    // Samples from the same request are read together. A missing source is
    // never replaced by a more recent message from the same conversation.
    fn learning_sources(&self, account: &str, chat: &V, note: &V, view: &mut V) -> Result<()> {
        let src = &note["source"];
        let cfg = self.learning_config(account)?;
        if !yes(&cfg["enabled"]) || cfg["modelFingerprint"] != self.model["fingerprint"] {
            return Ok(());
        }
        let id = s(&chat["chatId"]);
        let rows = self
            .db
            .prepare(
                "SELECT * FROM agent_samples WHERE account_key=? AND chat_id=?
            AND status='processed' AND ref IN (SELECT value FROM json_each(?))
            ORDER BY created_ms,rowid",
            )?
            .query_map(params![account, id, src["messageIds"].to_string()], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let grants = self.grants()?;
        let mut batches = std::collections::BTreeMap::<(i64, String), Vec<V>>::new();
        let mut missing = items(&src["messageIds"]).len().saturating_sub(rows.len());
        let mut unavailable_ids = Vec::new();
        let mut seen = HashSet::new();
        for sample in rows {
            let Some(grant) = grants
                .iter()
                .find(|g| g["grantId"] == sample["grantId"] && self.learning_grant(g, id))
            else {
                missing += 1;
                continue;
            };
            let start = self.local_read_start_ms(chat, grant)?.max(n(&cfg["since"]));
            if n(&sample["at"]) < start {
                missing += 1;
                continue;
            }
            let deadline = chat["expiresAtMs"]
                .as_i64()
                .unwrap_or(i64::MAX)
                .min(inbox::read_deadline(grant));
            if deadline < view["expiresAtMs"].as_i64().unwrap_or(i64::MAX) {
                view["expiresAtMs"] = json!(deadline);
            }
            let link = items(&src["citations"])
                .iter()
                .find(|m| m["ref"] == sample["ref"]);
            let through = link
                .and_then(|l| l["through"].as_i64())
                .or_else(|| src["feedback"]["through"].as_i64())
                .unwrap_or_else(|| self.now())
                .min(self.now());
            batches
                .entry((through, s(&sample["grantId"]).to_owned()))
                .or_default()
                .push(sample);
        }
        for ((through, _), batch) in batches {
            let examples = self.sample_items(id, &cfg, &batch, through)?;
            for sample in batch {
                let link = items(&src["citations"])
                    .iter()
                    .find(|m| m["ref"] == sample["ref"]);
                let Some(example) = examples.iter().find(|e| e["id"] == sample["id"]) else {
                    missing += 1;
                    // Query deletion flags only inside the authorized chat.
                    // A changed or expired message isn't necessarily deleted.
                    if sample["source"] == "manual" {
                        unavailable_ids.push(sample["ref"].clone());
                    } else if sample["source"] == "edit" {
                        let op = self.agent_operation(s(&sample["ref"]))?;
                        if let Some(sent) = verified_reply(&op, account, id) {
                            unavailable_ids.push(sent.id);
                        }
                    }
                    if let Some(request) = link.and_then(|l| l.get("requestId")) {
                        unavailable_ids.push(request.clone());
                    }
                    continue;
                };
                let mut conversation = Conversation {
                    detailed: note.get("knowledgeType").is_some(),
                    ..Default::default()
                };
                let mut feedback = &V::Null;
                if let Some(link) = link {
                    let current = events::citation(example, through);
                    if [
                        "hash",
                        "imageRefs",
                        "contextSources",
                        "paired",
                        "requestId",
                        "anchors",
                    ]
                    .iter()
                    .any(|k| link[*k] != current[*k])
                    {
                        missing += 1;
                        continue;
                    }
                    conversation.bindings = items(&link["imageRefs"]).to_vec();
                    conversation.context = items(&link["contextSources"])
                        .iter()
                        .map(|m| m["id"].clone())
                        .collect();
                    conversation.ids = conversation.context.clone();
                    feedback = &link["feedbackSources"];
                } else if sample["ref"] == src["feedback"]["ref"] {
                    feedback = &src["feedback"]["rows"];
                }
                for entry in items(feedback) {
                    if items(&example["feedbackSources"]).contains(entry) {
                        conversation.feedback.push(entry["id"].clone());
                    } else {
                        missing += 1;
                    }
                }
                let data = &example["sample"];
                match s(&sample["source"]) {
                    "outcome" => {
                        if link.is_none() {
                            view["reason"] = json!("outcome");
                            continue;
                        }
                        let body = ["task", "progress", "outcome"]
                            .iter()
                            .filter_map(|k| data[*k].as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        let task = merged(
                            line("任务", &body, &sample["at"]),
                            &json!({"kind":"task","role":"任务记录"}),
                        );
                        view["messages"].as_array_mut().unwrap().push(task);
                    }
                    "manual" => {
                        if data["incoming"].is_string() {
                            conversation
                                .ids
                                .push(example.get("paired").unwrap_or(&sample["related"]).clone());
                        }
                        conversation.ids.push(sample["ref"].clone());
                    }
                    "edit" => {
                        let op = self.agent_operation(s(&sample["ref"]))?;
                        let task = self.agent_task(s(&op["taskId"]))?;
                        let Some(reply) = verified_reply(&op, account, id) else {
                            missing += 1;
                            continue;
                        };
                        if task["accountKey"] != account
                            || task["chatId"] != id
                            || yes(&task["bodyDeleted"])
                        {
                            missing += 1;
                            continue;
                        }
                        conversation.sent = Some(reply);
                        if let Some(incoming) = data["incoming"].as_str() {
                            conversation.incoming = Some(incoming.to_owned());
                            if let Some(parent) = example.get("requestId") {
                                conversation.ids.push(parent.clone());
                            } else {
                                conversation
                                    .ids
                                    .extend_from_slice(items(&task["source"]["messageIds"]));
                            }
                        }
                    }
                    _ => continue,
                }
                self.quote_conversation(
                    account,
                    chat,
                    n(&cfg["since"]),
                    conversation,
                    view,
                    &mut seen,
                )?;
            }
        }
        if !items(&view["messages"]).is_empty() {
            view["reason"] = V::Null;
            view["messages"]
                .as_array_mut()
                .unwrap()
                .sort_by_key(|line| line["createTimeMs"].as_i64().unwrap_or(i64::MAX));
        } else if !unavailable_ids.is_empty()
            && self
                .list_messages(id, Some(&V::Array(unavailable_ids)))?
                .iter()
                .any(removed)
        {
            view["reason"] = json!("cleared");
        }
        if missing > 0 {
            view["unavailableCount"] = json!(missing);
        }
        Ok(())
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
            review_links: src["citations"].as_array().cloned(),
            review_actual: review["actual"].as_str().map(str::to_owned),
            ..Default::default()
        };
        if let Some(links) = &result.review_links {
            result
                .ids
                .retain(|id| links.iter().any(|link| link["id"] == *id));
        }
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
        seen: &mut HashSet<String>,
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
                if conversation
                    .bindings
                    .iter()
                    .any(|b| b["id"] == m["messageId"])
                    && images::available(m)
                {
                    m["text"] = json!(vision::content(m));
                } else if m["source"] == "peer" && m["msgType"] == "post" {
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
                if conversation
                    .review_links
                    .as_ref()
                    .is_some_and(|links| !links.contains(&review_link(m)))
                {
                    continue;
                }
                if !conversation.feedback.contains(&m["messageId"])
                    && !conversation.context.contains(&m["messageId"])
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
            } else if (conversation.sent.is_none()
                || conversation.context.contains(&m["messageId"]))
                && manual_message(m, owner)
            {
                if conversation
                    .review_actual
                    .as_ref()
                    .is_some_and(|actual| body(&m["text"]) != actual)
                {
                    continue;
                }
                ("我", body(&m["text"]))
            } else {
                continue;
            };
            let text = inbox::display_mentions(text, m, owner, &names);
            let binding = conversation
                .bindings
                .iter()
                .find(|b| b["id"] == m["messageId"]);
            if conversation.selected
                && !binding.is_some_and(|b| {
                    conversation::project_row(m, &echoes, chat, owner, &conversation.stamp)
                        .is_some_and(|row| {
                            b["hash"] == digest(&row)
                                && row.get("imageCount") == b.get("imageCount")
                        })
                })
            {
                continue;
            }
            let has_image =
                binding.is_some_and(|b| b["imageHash"].is_string() || b["count"].is_number());
            if has_image
                && !binding.is_some_and(|b| {
                    images::available(m)
                        && b.get("imageHash").unwrap_or(&b["hash"]) == &images::image_hash(m)
                })
            {
                continue;
            }
            if !seen.insert(s(&m["messageId"]).to_owned()) {
                continue;
            }
            let mut entry = line(sender, &text, &m["createTimeMs"]);
            if has_image {
                entry["kind"] = json!("image");
                entry["role"] = json!("图片");
                entry["imageCount"] = json!(vision::count(m));
            } else if conversation.detailed {
                entry["kind"] = json!("message");
                entry["role"] = json!(if conversation.feedback.contains(&m["messageId"]) {
                    "反馈"
                } else if conversation.context.contains(&m["messageId"]) {
                    "关联上下文"
                } else if sender == "我" {
                    "本人回复"
                } else if conversation.selected {
                    "引用原文"
                } else {
                    "关联来信"
                });
            }
            lines.push(entry);
        }
        if !seen_sent
            && let Some(reply) = conversation.sent
            && seen.insert(s(&reply.id).to_owned())
        {
            // A send receipt proves the text, not the platform timestamp.
            let index = lines.partition_point(|line| n(&line["createTimeMs"]) <= reply.at);
            lines.insert(index, line("我", &reply.text, &V::Null));
        }
        if !lines.is_empty() {
            view["messages"].as_array_mut().unwrap().extend(lines);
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
