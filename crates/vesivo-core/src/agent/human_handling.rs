//! A reply and the work that prompted it have distinct completion conditions.
//! Only an explicit owner action can request help writing for a held turn.
use super::*;

pub(super) fn active(t: &V) -> bool {
    is_reply_task(t) && t["humanHandling"].is_object()
}

pub(super) fn held(t: &V) -> bool {
    active(t) && !yes(&t["humanAssistance"])
}

// Retire the outgoing plan. Preserve a private edit only when the model
// stopped mid-rewrite and the owner may still choose to continue that edit.
fn hold(t: &mut V, now: i64, preserve_input: bool) {
    let mut input = if preserve_input {
        selected(
            t,
            &["ownerNote", "ownerQuestion", "priorOwnerAnswers", "rewrite"],
        )
    } else {
        json!({})
    };
    if input["rewrite"].is_object() {
        inc(&mut input["rewrite"], "reviewSteps", 1);
        // A private edit remains bound to the complete original source set.
        // Losing its attachment IDs could silently change the next draft.
        input["documentEvidence"] = t["documentEvidence"].clone();
    }
    let (review, reason) = if yes(&t["humanReplied"]) {
        ("handling", "已回复，事项仍待你处理。")
    } else if yes(&t["humanAccepted"]) {
        ("handling", "你已接手，事项仍待处理。")
    } else if t["humanHandling"]["necessity"] == "required" {
        ("human", "需要你亲自处理。")
    } else {
        ("human", "建议你亲自处理。")
    };
    hold_for_owner(t, review, reason, now);
    extend(t, input);
    remove(
        t,
        &[
            "humanAssistance",
            "requiresOwnerFact",
            "draftCheck",
            "ownerReactions",
        ],
    );
    if !t["rewrite"].is_object() {
        remove(
            t,
            &[
                "contextMessageIds",
                "imageSources",
                "cloudGeneration",
                "cloudDocuments",
                "cloudSources",
            ],
        );
    }
}

impl Service {
    pub(super) fn suggest_human(&self, t: &mut V, choice: &V) -> Result<()> {
        self.agent_tx(|| {
            if !active(t) {
                check(
                    owner_decision::can_suggest_human(t),
                    "protocol",
                    "当前任务不支持转为本人处理。",
                )?;
                // reply_choice has validated the exact shape. Do not accept
                // changes to an existing card from an assistance attempt.
                t["humanHandling"] = selected(choice, &["kind", "necessity", "summary", "reason"]);
            }
            self.return_to_human(t, true)
        })?;
        self.changed()
    }

    // The caller owns the transaction, including any receipt or new event.
    pub(super) fn return_to_human(&self, t: &mut V, preserve_input: bool) -> Result<()> {
        let id = s(&t["taskId"]);
        check(
            active(t) && !self.uncertain(id)?,
            "conflict",
            "请先核对已有结果。",
        )?;
        self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(id))?;
        self.save_context(id, &json!([]))?;
        if let Some(follow_ups) = t
            .as_object_mut()
            .and_then(|row| row.remove("humanFollowUps"))
        {
            for mid in items(&follow_ups) {
                push(&mut t["source"]["messageIds"], mid.clone())?;
                inc(t, "messageGeneration", 1);
            }
            if let Some(m) = self
                .list_messages(s(&t["chatId"]), Some(&json!([latest(t)])))?
                .into_iter()
                .find(|m| !yes(&m["deleted"]) && !yes(&m["bodyDeleted"]))
            {
                t["incoming"] = json!(head(vision::content(&m), 600));
                t["lastMessageMs"] = m["createTimeMs"].clone();
            }
        }
        hold(t, self.now(), preserve_input);
        self.save_task(t)
    }
}
