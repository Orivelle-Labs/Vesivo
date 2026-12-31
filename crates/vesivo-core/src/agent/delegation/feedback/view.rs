use super::*;

// Reconstruct excerpts from the original body, under the current grant.
// Changing/withdrawing the body invalidates both the excerpt and its verdict.
pub(super) fn facts(t: &V, scope: &Scope, all: &[V], now: i64) -> Vec<V> {
    let route = origin_route(t);
    let mut facts = Vec::new();
    for e in items(&t["delegationState"]["feedback"]["items"]) {
        let Some(m) = all.iter().find(|m| e["messageId"] == m["messageId"]) else {
            continue;
        };
        if !scope.readable(m, now)
            || !topic::same(m, &route)
            || !peer(m, &route)
            || !evidence::same(e, m)
            || n(&m["createTimeMs"]) <= since(t)
        {
            continue;
        }
        let Some(proof) = s(&m["text"])
            .get(n(&e["start"]) as usize..n(&e["end"]) as usize)
            .filter(|text| !text.trim().is_empty())
        else {
            continue;
        };
        let mut fact = e.clone();
        fact["proof"] = json!(proof);
        facts.push(fact);
    }
    facts.sort_by(|a, b| order(a).cmp(&order(b)));
    facts
}

pub(super) fn latest(facts: &[V]) -> Option<&V> {
    // A courtesy acknowledgment never supersedes a more informative result.
    facts
        .iter()
        .rev()
        .find(|e| !one_of(&e["state"], &["clue", "acknowledged"]))
        .or_else(|| facts.iter().rev().find(|e| e["state"] != "clue"))
        .or_else(|| facts.last())
}

fn conclusion(fact: &V) -> String {
    let label = match s(&fact["state"]) {
        "acknowledged" => "对方已确认知悉，尚未说明实际结果。",
        "planned" => "对方说明了后续安排，尚未确认完成。",
        "reported" => "对方反馈了实际结果。",
        "blocked" => "对方遇到问题，请查看原会话。",
        "question" => "对方提出了问题，请查看原会话。",
        "clue" => return "有可能相关的消息，尚未用作结论依据。".into(),
        _ => "对方补充了进展。",
    };
    format!("{label}“{}”", s(&fact["proof"]))
}

impl Service {
    fn feedback_facts(&self, t: &V, scope: &Scope) -> Result<Vec<V>> {
        let ids = items(&t["delegationState"]["feedback"]["items"])
            .iter()
            .map(|e| &e["messageId"])
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let rows = self.list_messages(s(&scope.chat["chatId"]), Some(&json!(ids)))?;
        Ok(facts(t, scope, &rows, self.now()))
    }

    pub(in crate::agent::delegation) fn present_feedback(
        &self,
        t: &mut V,
        detail: bool,
        scopes: &HashMap<String, Scope>,
    ) -> Result<()> {
        if !eligible(t) {
            return Ok(());
        }
        let id = s(&t["delegation"]["originChatId"]);
        let recipient = self.delegation_recipient(s(&t["accountKey"]), id)?;
        let scope = if let Some(scope) = scopes.get(id)
            && current(self, t, &scope.policy, &recipient)?
        {
            scope
        } else {
            t["delegation"]["feedback"] = json!({"canReview":false,"unread":false});
            remove(&mut t["delegationState"], &["feedback"]);
            return Ok(());
        };
        let facts = self.feedback_facts(t, scope)?;
        let f = &t["delegationState"]["feedback"];
        let mut out = json!({"canReview":true,"unread":facts.iter().any(|e|yes(&e["unread"]))});
        if !items(&f["queue"]).is_empty() {
            out["pending"] = json!(true);
        }
        extend(&mut out, selected(f, &["more", "error"]));
        if let Some(row) = latest(&facts) {
            out["state"] = row["state"].clone();
            out["atMs"] = facts.last().unwrap()["atMs"].clone();
            if detail {
                out["summary"] = json!(conclusion(row));
            }
        }
        t["delegation"]["feedback"] = out;
        if detail && !facts.is_empty() {
            for e in facts {
                let dest = if e["kind"] == "clue" {
                    "clues"
                } else {
                    "history"
                };
                if !t["delegationState"][dest].is_array() {
                    t["delegationState"][dest] = json!([]);
                }
                push(&mut t["delegationState"][dest], e)?;
            }
        }
        Ok(())
    }

    // Seed a distinct plan with a pinned chat/thread. The planner receives
    // context as data, never as a replacement for the owner's new instruction.
    pub(in crate::agent::delegation) fn feedback_origin(
        &self,
        account: &str,
        id: &str,
    ) -> Result<(V, V, V)> {
        let t = self.agent_task(id)?;
        check(
            eligible(&t) && t["accountKey"] == account && t["taskId"] == id,
            "conflict",
            INVALID,
        )?;
        let scope = self.feedback_scope(&t)?;
        let route = origin_route(&t);
        let mut pin = selected(&route, &["chatId"]);
        pin["threadId"] = route["threadId"].clone();
        let mut context = selected(&t, &["title"]);
        let sent = matching::sent_text(self, &t, &route)?;
        if !sent.is_empty() && !planning::untrusted_instruction(&sent) {
            context["sent"] = json!(excerpt(&sent, 340));
        }
        let facts = self.feedback_facts(&t, &scope)?;
        let latest = latest(&facts).filter(|e| e["kind"] != "clue");
        if let Some(e) = latest {
            context["feedback"] = selected(e, &["state", "proof", "atMs"]);
            pin["messageId"] = e["messageId"].clone();
        } else if stable_id(&route["messageId"]) {
            pin["messageId"] = route["messageId"].clone();
        }
        let revision = json!(digest(&json!([
            id,
            pin,
            context,
            route["binding"],
            route["recipient"],
            latest.map(|e| &e["fingerprint"])
        ])));
        Ok((pin, context, revision))
    }
}
