//! Match repetitions locally as well as asking the learning model to skip
//! paraphrases. Pending suggestions and out-of-scope text stay on device.
use super::*;

pub fn learning_hints(memories: &[V], chat: &str, now: i64) -> Vec<V> {
    // Use only the owner-approved portion of the same snapshot the native
    // supervisor can independently check. Never include source metadata.
    let mut hints = vec![];
    let mut budget = HINT_BYTES;
    for note in applicable(memories.iter().take(100).cloned().collect(), chat, now) {
        let text = s(&note["text"]).trim();
        let hint = model_note(&note, text);
        // The JSON user message is itself escaped in the request frame.
        let size = json!(hint.to_string()).to_string().len() + 1;
        if !text.is_empty() && size <= budget && !hints.contains(&hint) {
            budget -= size;
            hints.push(hint);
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
    if a == b {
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

pub(super) fn saved_duplicate(memories: Vec<V>, candidate: &V, now: i64) -> bool {
    let chat = s(&candidate["chatId"]);
    // Identical wording can express a rule and a personal preference.
    // Continue suppressing disabled local content even if reclassified.
    memories.iter().any(|m| {
        m["chatId"] == chat
            && (yes(&m["disabled"]) || m["category"] == candidate["category"])
            && same(m, candidate)
    }) || applicable(memories, chat, now).iter().any(|m| {
        m["chatId"] != chat && m["category"] == candidate["category"] && same(m, candidate)
    })
}

pub(super) fn pending_duplicate(note: &V, candidate: &V) -> bool {
    // A context-free reply may support a preference but cannot supply
    // evidence for a knowledge note with similar wording.
    note["chatId"] == candidate["chatId"]
        && note["category"] == candidate["category"]
        && same(note, candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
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
