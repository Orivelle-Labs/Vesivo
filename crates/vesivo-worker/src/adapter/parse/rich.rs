//! Extract only readable content. Card callbacks, form values, URLs and
//! resource keys must never become message bodies.
use super::*;
use vesivo_core::items;

pub(super) fn mention_key(key: &str) -> bool {
    key == "@_all"
        || key
            .strip_prefix("@_user_")
            .is_some_and(|n| (1..=9).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
}

fn localized(v: &V) -> &V {
    v.get("zh_cn").or_else(|| v.get("en_us")).unwrap_or(v)
}

pub(super) fn all_placeholder(text: &str) -> bool {
    static ALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?:^|[\s\p{Han}，。！？、：；,.:;!?])@_all(?:$|[\s\p{Han}，。！？、：；,.:;!?])|",
            r#"<at\s+(?:user_id|id)\s*=\s*(?:"all"|'all'|all)\s*>[^<>]*</at>"#
        ))
        .unwrap()
    });
    ALL.is_match(text)
}

pub(super) fn post_mentions_all(content: &V) -> bool {
    let post = localized(content.get("post").unwrap_or(content));
    items(&post["content"]).iter().flat_map(items).any(|node| {
        node["visible"] != false
            && node["tag"] == "at"
            && matches!(s(&node["user_id"]), "all" | "@_all")
    })
}

// Only the visible inline image nodes of the selected post locale are
// attachments. Do not traverse card actions, link previews or hidden blocks.
pub(super) fn post_images(content: &V) -> Option<V> {
    let post = localized(content.get("post").unwrap_or(content));
    let mut keys = vec![];
    for node in items(&post["content"]).iter().flat_map(items) {
        if node["visible"] == false || !matches!(s(&node["tag"]), "img" | "image") {
            continue;
        }
        let key = &node["image_key"];
        if !vesivo_core::vision::key(s(key)) {
            // Keep an explicit unavailable marker. Never send a partial post.
            return Some(json!([]));
        }
        keys.push(key.clone());
    }
    (!keys.is_empty()).then_some(V::Array(keys))
}

fn line(out: &mut String, sources: Option<&mut Sources<'_>>) {
    if let Some(sources) = sources {
        sources.flush();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

// Inline formatting can split a URL anywhere, including just before the
// selected sheet or range. Join adjacent text but never append link labels.
struct Sources<'a> {
    plain: String,
    urls: &'a mut Vec<String>,
}

impl Sources<'_> {
    fn flush(&mut self) {
        if !self.plain.is_empty() {
            vesivo_core::cloud::extract(
                &vesivo_core::feishu_paragraph_text(&self.plain),
                self.urls,
            );
            self.plain.clear();
        }
    }

    fn target(&mut self, v: &V) {
        if let Some(link) = vesivo_core::cloud::parse(s(v))
            && !self.urls.contains(&link.url)
        {
            self.urls.push(link.url);
        }
    }
}

// Collect sources while rendering the visible nodes. The flattened display
// text cannot distinguish link labels from destinations or adjacent URLs.
fn append(out: &mut String, v: &V, depth: u8, mut links: Option<&mut Sources<'_>>) {
    if depth > 12 || v.is_null() || v["visible"] == false {
        return;
    }
    if let Some(t) = v.as_str() {
        out.push_str(t);
        if let Some(links) = links {
            links.plain.push_str(t);
        }
        return;
    }
    if let Some(row) = v.as_array() {
        for node in row {
            append(out, node, depth + 1, links.as_deref_mut());
        }
        return;
    }
    let tag = s(&v["tag"]);
    if matches!(
        tag,
        "at" | "button" | "hr" | "img" | "image" | "media" | "emotion" | "a"
    ) && let Some(links) = links.as_deref_mut()
    {
        links.flush();
    }
    let bold = items(&v["style"]).iter().any(|x| x == "bold")
        || v["style"] == "bold"
        || v["bold"] == true
        || v["style"]["bold"] == true
        || matches!(tag, "b" | "strong");
    let start = out.len();
    match tag {
        "at" => {
            let key = s(&v["user_id"]);
            let name = s(&v["user_name"])
                .trim()
                .trim_start_matches('@')
                .replace(['<', '>'], "");
            if matches!(key, "all" | "@_all") {
                out.push_str("@_all");
            } else if mention_key(key) && name.is_empty() {
                out.push_str(key);
            } else if id(&v["user_id"], "ou_") || mention_key(key) {
                out.push_str(&format!("<at id={key}>{name}</at>"));
            } else {
                out.push('@');
                out.push_str(if name.is_empty() { "群成员" } else { &name });
            }
        }
        "button" => {
            out.push('【');
            append(out, &v["text"], depth + 1, None);
            if out.len() == start + '【'.len_utf8() {
                out.truncate(start)
            } else {
                out.push('】');
                if let Some(links) = links {
                    links.target(&v["url"]);
                    links.target(&v["multi_url"]["url"]);
                    for action in items(&v["behaviors"]) {
                        if action["visible"] != false && action["type"] == "open_url" {
                            links.target(&action["default_url"]);
                        }
                    }
                }
            }
        }
        "hr" => out.push_str("——"),
        "img" | "image" => out.push_str("[图片]"),
        "media" => out.push_str("[视频]"),
        "emotion" => out.push_str("[表情]"),
        "plain_text" | "markdown" | "lark_md" | "md" | "text" | "a" | "b" | "strong" => {
            let t = v["text"].as_str().unwrap_or_else(|| s(&v["content"]));
            out.push_str(t);
            if let Some(links) = links {
                if tag == "a" {
                    links.target(&v["href"]);
                } else {
                    links.plain.push_str(t);
                }
            }
        }
        "div" | "note" | "column_set" | "column" | "action" | "collapsible_panel" | "" => {
            append(out, &v["text"], depth + 1, links.as_deref_mut());
            for key in ["fields", "columns", "elements", "actions"] {
                for child in items(&v[key]) {
                    if tag != "note" && out.len() > start {
                        line(out, links.as_deref_mut());
                    }
                    append(out, child, depth + 1, links.as_deref_mut());
                }
            }
        }
        _ => {}
    }
    if bold && out.len() > start {
        out.insert_str(start, "<b>");
        out.push_str("</b>");
    }
}

pub(super) fn extract(content: &V, urls: Option<&mut Vec<String>>) -> Option<String> {
    let card = localized(content.get("post").unwrap_or(content));
    let mut links = urls.map(|urls| Sources {
        plain: String::new(),
        urls,
    });
    let linked = card["card_link"].is_object();
    let mut out = String::new();
    append(
        &mut out,
        card.get("title").unwrap_or(&card["header"]["title"]),
        0,
        links.as_mut().filter(|_| !linked),
    );
    if !out.trim().is_empty() {
        out = format!("<b>{out}</b>");
    }
    // The history API returns rows of inline nodes. Original cards also
    // occur with a flat list of blocks in elements or body.elements.
    let rows = [
        &card["content"],
        &card["elements"],
        &card["body"]["elements"],
        localized(&card["i18n_elements"]),
    ]
    .into_iter()
    .find(|v| v.is_array());
    for row in rows.into_iter().flat_map(items) {
        line(&mut out, links.as_mut());
        append(&mut out, row, 0, links.as_mut());
    }
    if out.trim().is_empty() {
        append(
            &mut out,
            &card["summary"],
            0,
            links.as_mut().filter(|_| !linked),
        );
    }
    if let Some(mut links) = links {
        links.flush();
        if linked && card["card_link"]["visible"] != false {
            links.target(&card["card_link"]["url"]);
            links.target(&card["card_link"]["default_url"]);
        }
    }
    let text = out.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
