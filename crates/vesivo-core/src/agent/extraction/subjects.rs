//! The model resolves the referent. Only a verbatim phrase from an allowed
//! message can fill the subject slot. Never guess from adjacent messages.
use super::*;

const SLOT: &str = "{object}";

pub(super) fn title(value: &V, object: &str) -> Result<String> {
    if !text(value, 240) || object.contains(SLOT) {
        return Err(bad());
    }
    let template = s(value).trim();
    // Accept a fully expanded title under the same evidence requirement.
    let (before, after) = template
        .split_once(SLOT)
        .or_else(|| template.split_once(object))
        .ok_or_else(bad)?;
    if before.contains(['{', '}'])
        || after.contains(['{', '}'])
        || !before
            .chars()
            .chain(after.chars())
            .any(char::is_alphanumeric)
    {
        return Err(bad());
    }
    let title = format!("{before}{object}{after}");
    if title.len() > 240 || title.chars().count() > 58 || title.chars().any(char::is_control) {
        return Err(bad());
    }
    Ok(title)
}

// This is a veto, never an extractor. A bare reference is not a subject,
// even if copied exactly. Check the title too: a recipient in the object
// field can otherwise mask an unresolved reference elsewhere in the title.
pub(super) fn specific(object: &str, title: &str) -> bool {
    static GENERIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:[这那此它]|它们|[这那](?:一|几)?[个件项些]|",
            r"事[情项儿]?|问题|东西|情况|内容|任务|需求|",
            r"it|them|(?i:this|that|these|those|issue|matter|thing|task))$"
        ))
        .unwrap()
    });
    static POINTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?:[这那](?:一|几)?[个件项种些]?|该|此|(?:以上|上述|前述|上面|前面|刚才)的?)",
            r"(?:事[情项儿]?|问题|东西|情况|内容|任务|需求)|",
            r"(?:[这那](?:个|些)|它们?)$|",
            r"(?i:\b(?:this|that|these|those)\s+(?:issues?|matters?|things?|tasks?)\b)|",
            r"\b(?:it|them|this|that|these|those)$"
        ))
        .unwrap()
    });
    let trim = |c: char| c.is_whitespace() || "。！？!?.，,、‘’“”「」\"'".contains(c);
    let subject = object.trim_matches(trim);
    // Match the subject and the rest of the title separately. For example,
    // a named "issue tracker" must not be shortened to "this issue".
    !GENERIC.is_match(subject)
        && !POINTER.is_match(subject)
        && !POINTER.is_match(&title.trim_matches(trim).replace(object, SLOT))
}
