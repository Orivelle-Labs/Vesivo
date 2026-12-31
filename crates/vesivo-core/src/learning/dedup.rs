//! Match repetitions locally as well as asking the learning model to skip
//! paraphrases. Pending suggestions and out-of-scope text stay on device.
use super::*;

pub fn learning_hints(memories: &[V], chat: &str, now: i64) -> Vec<V> {
    learning_hint_origins(memories, chat, now)
        .into_iter()
        .map(|(hint, _)| hint)
        .collect()
}

// Bind each transient index to the complete original row for local review.
// The model and native wire check receive the first element only.
pub(crate) fn learning_hint_origins(memories: &[V], chat: &str, now: i64) -> Vec<(V, V)> {
    // Use only the owner-approved portion of the same snapshot the native
    // supervisor can independently check. Never include source metadata.
    let mut hints = vec![];
    let mut budget = HINT_BYTES;
    for note in applicable_rows(memories.iter().take(100).cloned().collect(), chat, now) {
        let text = s(&note["text"]).trim();
        let hint = model_note(&note, text);
        // The JSON user message is itself escaped in the request frame.
        let size = json!(hint.to_string()).to_string().len() + 1;
        if !text.is_empty() && size <= budget && !hints.iter().any(|(item, _)| *item == hint) {
            budget -= size;
            hints.push((hint, note));
        }
    }
    hints
}

pub(super) fn normalize(text: &str) -> String {
    let text = text.to_lowercase();
    let mut folded = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '.' && chars.peek().is_some_and(char::is_ascii_digit)
            || !c.is_whitespace() && !"。！.!，,、；;？?「」“”".contains(c)
        {
            folded.push(c)
        }
    }
    for (from, to) in [
        ("倾向于", "偏好"),
        ("更喜欢", "偏好"),
        ("喜欢", "偏好"),
        ("简洁明了", "简洁"),
        ("简短", "简洁"),
        ("简明", "简洁"),
        ("首先", "先"),
        ("先给出", "先给"),
        ("先说结论", "先给结论"),
        ("先讲结论", "先给结论"),
        ("然后", "再"),
        ("随后", "再"),
    ] {
        folded = folded.replace(from, to);
    }
    folded
}

// Only merge close phrasing. Changed values, negations, identifiers and
// explicit conflicts should still reach the owner's review.
fn same(left: &V, right: &V) -> bool {
    let a = normalize(s(&left["text"]));
    let b = normalize(s(&right["text"]));
    if a == b || same_knowledge_text(left, right) {
        return !a.is_empty();
    }
    if yes(&left["conflict"]) || yes(&right["conflict"]) {
        return false;
    }
    // A high overlap can hide a changed recipient or channel. Beyond the
    // known paraphrases above, tolerate only an optional possessive particle.
    let without_particle = |c: &char| *c != '的';
    a.chars().filter(without_particle).count() >= 8
        && a.chars()
            .filter(without_particle)
            .eq(b.chars().filter(without_particle))
}

// Identical wording sometimes has a new, directly supported outcome. This
// exception applies to one exact local row and a fresh cited sample only.
// Re-check the same binding at confirmation, after any owner edits.
fn advances_evidence(old: &V, candidate: &V) -> bool {
    let link = &candidate["relatedMemory"];
    let status_change = matches!(
        (s(&old["verification"]), s(&candidate["verification"])),
        ("" | "pending", "executed" | "verified") | ("executed", "verified")
    );
    status_change
        && old["category"] == "knowledge"
        && candidate["category"] == "knowledge"
        && old["accountKey"] == candidate["accountKey"]
        && old["memoryId"] == link["memoryId"]
        && old["trust"] == "owner"
        && !yes(&old["disabled"])
        && !yes(&old["pending"])
        && old["scope"] != "global"
        && old["allowedChatIds"] == json!([candidate["chatId"]])
        && candidate
            .get("allowedChatIds")
            .is_none_or(|ids| ids == &old["allowedChatIds"])
        && old.get("expiresAtMs") == Some(&V::Null)
        && candidate["expiresAtMs"].is_null()
        && usable_knowledge(old)
        && usable_knowledge(candidate)
        && old
            .get("knowledgeType")
            .is_none_or(|kind| kind == &candidate["knowledgeType"])
        && same_knowledge_text(old, candidate)
        && link["relation"] == "complement"
        && candidate["source"]["type"] == "scheduled"
        && items(&candidate["source"]["messageIds"])
            .iter()
            .any(|id| stable_id(id) && !items(&old["source"]["messageIds"]).contains(id))
        && link["hash"] == digest(old)
}

pub(super) fn saved_duplicate(memories: Vec<V>, candidate: &V, now: i64) -> bool {
    let chat = s(&candidate["chatId"]);
    let mut needs_binding = yes(&candidate["relatedMemory"]["evidenceOnly"]);
    // Identical wording can express a rule and a personal preference.
    // Continue suppressing disabled local content even if reclassified.
    memories.iter().any(|m| {
        let duplicate = m["chatId"] == chat
            && (yes(&m["disabled"]) || m["category"] == candidate["category"])
            && same(m, candidate);
        if duplicate && needs_binding && advances_evidence(m, candidate) {
            needs_binding = false;
            return false;
        }
        duplicate
    }) || needs_binding
        || applicable(memories, chat, now).iter().any(|m| {
            m["chatId"] != chat && m["category"] == candidate["category"] && same(m, candidate)
        })
}

pub(super) fn pending_duplicate(note: &V, candidate: &V) -> bool {
    // A context-free reply may support a preference but cannot supply
    // evidence for a knowledge note with similar wording.
    note["chatId"] == candidate["chatId"]
        && note["category"] == candidate["category"]
        && (!(yes(&note["relatedMemory"]["evidenceOnly"])
            || yes(&candidate["relatedMemory"]["evidenceOnly"]))
            || (note["verification"] == candidate["verification"]
                && note["relatedMemory"]["hash"] == candidate["relatedMemory"]["hash"]))
        && same(note, candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_generated_heading_cannot_reintroduce_a_disabled_claim_or_hide_a_condition() {
        let body = "报销系统由供应商维护。";
        let candidate =
            json!({"chatId":"oc_work", "category":"knowledge","text":body,"knowledgeType":"rule"});
        let mut old = merged(
            candidate.clone(),
            &json!({"disabled":true,"source":{"type":"scheduled"},
            "text":format!("规则　报销系统\n{body}")}),
        );
        assert!(saved_duplicate(vec![old.clone()], &candidate, 1));
        old["source"]["type"] = json!("owner_gui");
        assert!(!saved_duplicate(vec![old.clone()], &candidate, 1));
        old["source"]["type"] = json!("scheduled");
        old["text"] = json!(format!("规则　仅限海外\n{body}"));
        assert!(!saved_duplicate(vec![old], &candidate, 1));
    }

    #[test]
    fn identical_claim_can_advance_once_with_new_evidence_and_an_exact_live_binding() {
        let old = json!({
            "category":"knowledge","knowledgeType":"procedure","verification":"pending",
            "trust":"owner","scope":"chat","accountKey":"a","memoryId":"m1",
            "chatId":"oc_one","allowedChatIds":["oc_one"],"expiresAtMs":null,
            "text":"流程　设备重装\n核对终端状态。","source":{"type":"scheduled","messageIds":["om_old"]}
        });
        let next = merged(
            old.clone(),
            &json!({
                "memoryId":"m2","trust":"third_party","pending":true,"verification":"verified",
                "source":{"type":"scheduled","messageIds":["om_new"]},
                "relatedMemory":{"evidenceOnly":true,"memoryId":"m1","relation":"complement","hash":digest(&old)}
            }),
        );
        assert!(!saved_duplicate(vec![old.clone()], &next, 1));
        assert!(pending_duplicate(&next, &next));
        assert!(saved_duplicate(vec![], &next, 1));
        for patch in [
            json!({"verification":"pending"}),
            json!({"relatedMemory":null}),
            json!({"source":old["source"]}),
            json!({"allowedChatIds":[]}),
            json!({"knowledgeType":"rule"}),
            json!({"category":"preference"}),
        ] {
            assert!(saved_duplicate(
                vec![old.clone()],
                &merged(next.clone(), &patch),
                1
            ));
        }
        for patch in [
            json!({"verification":"verified"}),
            json!({"verification":"invalidated"}),
            json!({"disabled":true}),
            json!({"updatedAtMs":2}),
            json!({"expiresAtMs":1}),
        ] {
            assert!(saved_duplicate(vec![merged(old.clone(), &patch)], &next, 1));
        }
        let extra = merged(old.clone(), &json!({"memoryId":"m3"}));
        assert!(saved_duplicate(vec![old, extra], &next, 1));
    }
    #[test]
    fn close_phrasing_is_not_a_new_rule_but_changed_facts_are() {
        let like = |a: &str, b: &str| same(&json!({"text":a}), &json!({"text":b}));
        assert!(like("偏好简短回复，先给出结论。", "喜欢简洁回复，先给结论"));
        assert!(like(
            "项目进度有变化时先同步当前进度再提供预计完成时间",
            "项目进度有变化时先同步当前的进度再提供预计完成时间"
        ));
        for (a, b) in [
            ("邮件", "电话"),
            ("12.5", "125"),
            ("周一", "周二"),
            ("需要", "不需要"),
            ("启动", "取消"),
            ("A", "B"),
            ("上午", "下午"),
        ] {
            assert!(!like(
                &format!("项目进度有变化时先同步当前进度再提供{a}的计划和时间"),
                &format!("项目进度有变化时先同步当前进度再提供{b}的计划和时间")
            ));
        }
    }
}
