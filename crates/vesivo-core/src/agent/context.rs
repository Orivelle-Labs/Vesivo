//! Build a single authorized view before selecting the draft or task projection.
//! Attachment observations remain transient and share the same byte budget.
use super::*;
use crate::learning::applicable;
use crate::topic;
use std::collections::HashSet;

mod conversation;
mod draft;
mod memory;
mod task;
use conversation::{add_relationships, context_ids, reply_window};
pub(crate) use memory::{knowledge_score, knowledge_terms, terms};
use memory::{reference, reply_memories};
pub(super) use memory::{reference_excerpt, task_memory};

pub(super) const BUDGET_MESSAGE: &str = "必要上下文已达到本次模型传输上限，请缩小任务范围。";

struct Context<'a> {
    chat: &'a V,
    messages: &'a [V],
    ids: &'a V,
    available: Vec<V>,
    communication: V,
    history: reaction_draft::History,
}

impl Service {
    pub(super) fn initial_context(&self, t: &mut V, policy: &V) -> Result<V> {
        let (grant, chat, earliest) = self.reply_read_scope(t, policy)?;
        let (messages, ids) = self.conversation_messages(t, policy, &grant, &chat, earliest)?;
        let source: Vec<_> = messages
            .iter()
            .filter(|m| has(&ids, &m["messageId"]))
            .collect();
        self.bind_cloud(t, &source)?;
        let sources = vision::sources(source.iter().copied());
        remove(t, &["imageSources"]);
        if !items(&sources).is_empty() {
            t["imageSources"] = sources;
        }
        let available = applicable(
            self.memories(s(&t["accountKey"]))?,
            s(&t["chatId"]),
            self.now(),
        );
        let history = self.reaction_history(t, policy, &grant, &messages)?;
        let communication = if !topic::taken_over(policy, t)
            && (reply_draft(t, policy) || contains(&policy["actions"], "reply"))
        {
            t["communicationVersion"] =
                json!(self.communication_version(s(&t["accountKey"]), s(&t["chatId"]))?);
            self.reply_communication(t, &source, &messages)?
        } else {
            V::Null
        };
        let context = Context {
            chat: &chat,
            messages: &messages,
            ids: &ids,
            available,
            communication,
            history,
        };
        if reply_draft(t, policy) {
            draft::draft_context(t, context, &grant, s(&self.binding()?["userOpenId"]))
        } else {
            self.task_context(t, policy, context, source, earliest)
        }
    }
}

// Keep the original speakers, reply target, ordering, and both ends of a
// caption. Only compact text if the serialized request actually needs it.
pub(super) fn bounded_messages(mut input: V, mut data: V, tools: &[V]) -> Result<V> {
    let mut width = 2048;
    loop {
        input[1]["content"] = json!(data.to_string());
        if input_fits(&input, tools, MODEL_BYTES) {
            return Ok(input);
        }
        allow(width >= 32, BUDGET_MESSAGE)?;
        for field in [
            "messages",
            "incoming",
            "context",
            "prior",
            "memories",
            "references",
            "preferences",
            "imageAnalysis",
            "earlierFindings",
        ] {
            if let Some(rows) = data.get_mut(field).and_then(V::as_array_mut) {
                for row in rows {
                    for k in ["text", "summary", "findings"] {
                        if let Some(v) = row.get_mut(k).filter(|v| v.is_string()) {
                            let clipped = excerpt(s(v), width);
                            if clipped != s(v) {
                                *v = json!(clipped);
                                if field == "messages" && k == "text" {
                                    row["truncated"] = json!(true);
                                }
                            }
                        }
                    }
                }
            }
        }
        width /= 2;
    }
}
