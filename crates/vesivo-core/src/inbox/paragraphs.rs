//! Interpret the narrow paragraph envelope that some Feishu clients leave in
//! text. This is not an HTML parser. The stored body and receipts stay raw.
use regex::Regex;
use std::{borrow::Cow, sync::LazyLock};

static PARAGRAPH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</?p[ \t]*>").unwrap());
static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br[ \t]*/?[ \t]*>").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\x60|<(?:pre|code)\b").unwrap());

fn breaks(text: &str, wrapped: bool) -> Cow<'_, str> {
    if !BREAK.is_match(text) || CODE.is_match(text) {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    for tag in BREAK.find_iter(text) {
        let left = &text[..tag.start()];
        let right = &text[tag.end()..];
        if left.ends_with('\\')
            || !wrapped
                && (left.is_empty()
                    || right.is_empty()
                    || left.ends_with([' ', '\t'])
                    || right.starts_with([' ', '\t']))
        {
            continue;
        }
        out.push_str(&text[start..tag.start()]);
        if !left.ends_with(['\r', '\n'])
            && !right.starts_with(['\r', '\n'])
            && !out.ends_with("\n\n")
        {
            out.push('\n');
        }
        start = tag.end();
    }
    if start == 0 {
        return text.into();
    }
    out.push_str(&text[start..]);
    out.into()
}

/// Resolve whole, balanced paragraph blocks or unambiguous line breaks only.
/// Never unescape entities, interpret attributes, or remove arbitrary markup.
pub fn feishu_paragraph_text(text: &str) -> Cow<'_, str> {
    if !text.contains('<') {
        return text.into();
    }
    let mut tags = PARAGRAPH.find_iter(text).peekable();
    if tags.peek().is_none() {
        return breaks(text, false);
    }
    let mut out = String::with_capacity(text.len());
    let mut end = 0;
    let mut blank = false;
    while let Some(open) = tags.next() {
        let Some(close) = tags.next() else {
            return text.into();
        };
        let gap = &text[end..open.start()];
        if open.as_str().starts_with("</")
            || !close.as_str().starts_with("</")
            || !gap.trim().is_empty()
        {
            return text.into();
        }
        let body = breaks(&text[open.end()..close.start()], true);
        let line = body.trim();
        if line.is_empty() {
            blank = true;
        } else {
            if !out.is_empty() {
                out.push('\n');
                if blank || gap.bytes().filter(|&b| b == b'\n').count() > 1 {
                    out.push('\n');
                }
            }
            out.push_str(line);
            blank = false;
        }
        end = close.end();
    }
    if out.is_empty() || !text[end..].trim().is_empty() {
        return text.into();
    }
    out.into()
}

// Older turns contain a 600-unit prefix, approvals a 420-unit prefix and an
// ellipsis. Confirm the enclosing structure against the same local message,
// but never fill in content past the original visible prefix.
pub(super) fn preview<'a>(text: &'a str, original: &str) -> Cow<'a, str> {
    let (prefix, suffix) = match text.encode_utf16().count() {
        420 | 421 if text.ends_with('…') => (text.strip_suffix('…').unwrap(), "…"),
        599 | 600 => (text, ""),
        _ => return feishu_paragraph_text(text),
    };
    if text == original
        || !original.starts_with(prefix)
        || !matches!(feishu_paragraph_text(original), Cow::Owned(_))
    {
        return feishu_paragraph_text(text);
    }
    let mut clipped = prefix.to_owned();
    if let Some(at) = prefix.rfind('<')
        && [&*PARAGRAPH, &*BREAK].iter().any(|tag| {
            tag.find_at(original, at)
                .is_some_and(|m| m.start() == at && m.end() > prefix.len())
        })
    {
        clipped.truncate(at);
    }
    if PARAGRAPH
        .find_iter(&clipped)
        .last()
        .is_some_and(|tag| !tag.as_str().starts_with("</"))
    {
        clipped.push_str("</p>");
    }
    format!("{}{suffix}", feishu_paragraph_text(&clipped)).into()
}

#[cfg(test)]
#[test]
fn feishu_paragraphs_match_the_shared_client_examples_and_are_idempotent() {
    let examples = crate::parse(include_str!(
        "../../../../test/fixtures/feishu-paragraphs.json"
    ))
    .unwrap();
    for case in examples.as_array().unwrap() {
        let raw = case["text"].as_str().unwrap();
        let result = feishu_paragraph_text(raw);
        assert_eq!(result, case["expected"].as_str().unwrap(), "{raw:?}");
        assert_eq!(feishu_paragraph_text(&result), result, "{raw:?}");
    }
}

#[cfg(test)]
#[test]
fn feishu_paragraphs_repair_only_bound_prefixes_and_never_extend_a_quote() {
    let body = "一".repeat(415);
    let original = format!("<p>{body}</p><p>隐藏尾文</p>");
    let short = format!("<p>{body}</…");
    assert_eq!(preview(&short, &original), format!("{body}…"));
    assert_eq!(preview(&short, "另一条消息"), short);
    assert_eq!(preview(&short, &format!("<p>{body}</p><p>残缺")), short);
    let body = "二".repeat(596);
    let original = format!("<p>{body}🙂尾文</p>");
    let short = format!("<p>{body}");
    assert_eq!(preview(&short, &original), body);
}
