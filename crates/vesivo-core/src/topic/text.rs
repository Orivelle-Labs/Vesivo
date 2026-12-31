//! Read-time projection of a complete, already visible message. Keep the
//! original body for the conversation, receipts and quoted evidence.
use regex::Regex;
use std::{borrow::Cow, collections::HashMap, sync::LazyLock};

// As in the message renderer, remove only paired, known styles. Code examples,
// unrelated tags, and unpaired markers remain literal text.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?is)\x60[^\x60]*\x60|<code>.*?</code>|<pre>.*?</pre>|",
        r"(?:\\?<|&lt;)(\\?/)?(b|strong|i|u|s|font)",
        r#"([ \t]+color[ \t]*=[ \t]*(?:"[#a-z0-9_-]+"|'[#a-z0-9_-]+'|[#a-z0-9_-]+))?"#,
        r"[ \t]*(?:\\?>|&gt;)|(\*\*|__)"
    ))
    .unwrap()
});

fn inline(text: &str) -> (Cow<'_, str>, bool) {
    if !text.contains(['<', '&', '*', '_']) {
        return (text.into(), false);
    }
    let first = text.lines().next().unwrap_or("").trim_end().len();
    let mut open: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut parts = Vec::new();
    let mut end = 0;
    let mut heading = false;
    for token in TOKEN.captures_iter(text) {
        let Some(marker) = token.get(2).or_else(|| token.get(4)) else {
            continue; // literal code
        };
        let span = token.get(0).unwrap();
        let name = marker.as_str().to_ascii_lowercase();
        let closing = token.get(1).is_some();
        let markdown = token.get(4).is_some();
        // Only the opening font tag may carry the color attribute.
        if (name == "font" && !closing) != token.get(3).is_some()
            || markdown && text[..span.start()].ends_with('\\')
            || name == "__"
                && text[..span.start()].ends_with(|c: char| c.is_ascii_alphanumeric())
                && text[span.end()..].starts_with(|c: char| c.is_ascii_alphanumeric())
        {
            continue;
        }
        let stack = open.entry(name).or_default();
        parts.push(&text[end..span.start()]);
        end = span.end();
        if closing || markdown && !stack.is_empty() {
            if let Some((index, start)) = stack.pop() {
                parts[index] = "";
                // The worker places card/post titles on their own bold line.
                // Inline emphasis in a sentence is not a title.
                heading |= start == 0 && end == first;
                continue;
            }
        } else {
            stack.push((parts.len(), span.start()));
        }
        parts.push(span.as_str());
    }
    if end == 0 {
        return (text.into(), false);
    }
    parts.push(&text[end..]);
    (parts.concat().into(), heading)
}

pub(crate) struct TopicText {
    plain: String,
    heading: usize,
}

impl TopicText {
    pub(crate) fn new(source: &str) -> Self {
        let (text, styled_heading) = inline(source.trim());
        let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("");
        // Keep short wrapped prose searchable as one sentence. A standalone
        // line before a blank paragraph or numbered list can label the post.
        let separate = lines.next().is_some_and(|line| {
            let next = line.trim_start();
            next.is_empty()
                || ["1、", "1. ", "一、", "- ", "• "]
                    .iter()
                    .any(|marker| next.starts_with(marker))
        });
        let heading = if styled_heading || separate {
            first.split_whitespace().collect::<Vec<_>>().join(" ").len()
        } else {
            0
        };
        Self { plain, heading }
    }

    // Keep the wording of the post. Drop a greeting, trailing link or
    // follow-up question only when the remaining phrase can stand on its own.
    fn subject(&self) -> &str {
        if self.heading > 0 {
            return &self.plain[..self.heading];
        }
        let mut text = self.plain.as_str();
        for start in ["大家好，", "各位好，", "请问一下", "想问一下", "请问"] {
            if let Some(rest) = text.strip_prefix(start) {
                let rest = rest.trim_start_matches([' ', '，', '：']);
                if rest.chars().count() >= 6 {
                    text = rest;
                }
                break;
            }
        }
        if let Some((sentence, rest)) = text.split_once(['。', '！', '？', '；'])
            && !rest.trim().is_empty()
            && sentence.chars().count() >= 4
        {
            text = sentence.trim_end();
        }
        if let Some((phrase, rest)) = text.split_once(['，', '：'])
            && !rest.trim().is_empty()
            && phrase.chars().count() >= 8
        {
            text = phrase.trim_end();
        }
        if let Some(link) = ["https://", "http://"]
            .iter()
            .filter_map(|url| text.find(url))
            .min()
            && text[..link].trim().chars().count() >= 4
        {
            text = text[..link].trim_end_matches([' ', '，', '：']);
        }
        text
    }

    pub(super) fn title(&self) -> String {
        let text = self.subject();
        // Leave room for names and model versions in mixed-language titles.
        let latin = text.chars().take(32).filter(char::is_ascii_alphanumeric);
        let limit = if self.heading > 0 || latin.count() >= 6 {
            32
        } else {
            24
        };
        let mut chars = text.char_indices().skip(limit - 1);
        let (Some((end, _)), Some(_)) = (chars.next(), chars.next()) else {
            return text.to_owned();
        };
        let mut prefix = &text[..end];
        if prefix.ends_with(|c: char| c.is_ascii_alphanumeric())
            && text[end..].starts_with(|c: char| c.is_ascii_alphanumeric())
            && let Some((words, _)) = prefix.rsplit_once(' ')
            && words.chars().count() >= limit / 2
        {
            prefix = words;
        }
        format!("{}…", prefix.trim_end())
    }

    pub(crate) fn matches(&self, query: &str, root: bool) -> bool {
        self.plain.to_lowercase().contains(query)
            || root && query.ends_with('…') && self.title().to_lowercase().contains(query)
    }

    pub(crate) fn preview(&self, skip_heading: bool) -> &str {
        if skip_heading && self.heading > 0 && self.heading < self.plain.len() {
            self.plain[self.heading..].trim_start()
        } else {
            &self.plain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_heading_and_unformatted_sentences_have_stable_short_labels() {
        for source in [
            "<b>活动邀请</b>\n下午开会",
            "<strong><font color=\"grey\">活动邀请</font></strong>\n下午开会",
            "**活动邀请**\r\n下午开会",
            "活动邀请\n\n下午开会",
            "&lt;b&gt;活动邀请&lt;/b&gt;\n下午开会",
            "\\<b\\>活动邀请\\</b\\>\n下午开会",
        ] {
            let text = TopicText::new(source);
            assert_eq!(text.title(), "活动邀请");
            assert_eq!(text.preview(true), "下午开会");
            assert_eq!(text.preview(false), "活动邀请 下午开会");
        }
        let only = TopicText::new("<b>活动邀请</b>");
        assert_eq!(only.preview(true), "活动邀请");
        assert_eq!(TopicText::new("标题\n分行").title(), "标题 分行");
        assert_eq!(TopicText::new("发布公告\n1、灰度测试").title(), "发布公告");
        assert_eq!(
            TopicText::new("请问一下，预发环境怎样配置权限，能给个例子吗？").title(),
            "预发环境怎样配置权限"
        );
        assert_eq!(
            TopicText::new("反馈 KW 的问题或建议：在话题里留言").title(),
            "反馈 KW 的问题或建议"
        );
        assert_eq!(
            TopicText::new("更新说明 https://example.test/123").title(),
            "更新说明"
        );
        assert_eq!(
            TopicText::new("安排<b>灰度</b>测试。详见链接").title(),
            "安排灰度测试"
        );
        let long = TopicText::new(&format!("{}https://example.test", "新".repeat(40)));
        assert_eq!(long.title(), format!("{}…", "新".repeat(23)));
        assert_eq!(
            TopicText::new("Release notes for K3.2 Flash deployment").title(),
            "Release notes for K3.2 Flash…"
        );
    }

    #[test]
    fn code_technical_strings_and_unpaired_markup_stay_literal() {
        for source in [
            "\x60<b>示例</b>\x60",
            "<code><b>示例</b></code>",
            "a__b__c < 40 > 3",
            "<b>未闭合",
            "<strong onclick=x>字</strong>",
            "<font color=red size=1>字</font>",
            "<custom>样例</custom>",
        ] {
            let text = TopicText::new(source);
            assert_eq!(text.preview(false), source);
        }
        let mixed = TopicText::new("\x60<b>示例</b>\x60 与 <b>正文<i>样式</i></b>");
        assert_eq!(mixed.title(), "\x60<b>示例</b>\x60 与 正文样式");
    }
}
