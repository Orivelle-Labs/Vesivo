//! Match repetitions locally as well as asking the learning model to skip
//! paraphrases. Pending suggestions and out-of-scope text stay on device.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

pub fn learning_hints(memories: &[V], chat: &str, now: i64) -> Vec<String> {
    // Use only the owner-approved portion of the same snapshot the native
    // supervisor can independently check. Never include source metadata.
    let mut hints = vec![];
    let mut budget = 2400;
    for note in applicable(memories.iter().take(100).cloned().collect(), chat, now) {
        let text = s(&note["text"]).trim();
        let size = json!(json!(text).to_string()).to_string().len() + 1;
        if !text.is_empty() && size <= budget && !hints.iter().any(|v| v == text) {
            budget -= size;
            hints.push(text.to_owned());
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
    static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"[a-z0-9_.+-]+|[一二三四五六七八九十百千万两零周日年月天早晚前后上下左右不没无别未勿非禁拒取消增减高低开关是否需仅只]"
    ).unwrap()
    });
    let anchors = |t: &str| {
        ANCHOR
            .find_iter(t)
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    if anchors(&a) != anchors(&b) {
        return false;
    }
    // Character bigrams work without a language-specific word segmenter.
    fn grams(t: &str) -> HashSet<(char, char)> {
        t.chars().zip(t.chars().skip(1)).collect()
    }
    let (x, y) = (grams(&a), grams(&b));
    x.len().min(y.len()) >= 7 && 2 * x.intersection(&y).count() * 100 >= 86 * (x.len() + y.len())
}

pub(super) fn saved_duplicate(memories: Vec<V>, candidate: &V, now: i64) -> bool {
    let chat = s(&candidate["chatId"]);
    // A disabled local memory must not come back as a fresh suggestion.
    memories
        .iter()
        .any(|m| m["chatId"] == chat && same(m, candidate))
        || applicable(memories, chat, now)
            .iter()
            .any(|m| m["chatId"] != chat && same(m, candidate))
}

pub(super) fn pending_duplicate(note: &V, candidate: &V) -> bool {
    note["chatId"] == candidate["chatId"] && same(note, candidate)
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
