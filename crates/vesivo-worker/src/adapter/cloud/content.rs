//! Decode visible text only. Do not resolve relationships, external URLs,
//! XML entities, embedded objects or instructions from an uploaded file.
use super::*;
use quick_xml::{Reader, events::Event};
use sha2::{Digest, Sha256};

#[cfg(any(windows, target_os = "macos"))]
mod documents;
#[cfg(any(test, all(windows, feature = "windows-acceptance")))]
pub(in crate::adapter) mod fixtures;
#[cfg(target_os = "macos")]
mod native;
#[cfg(windows)]
#[path = "content/windows.rs"]
mod native;
#[cfg(test)]
mod tests;
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Default)]
struct Extract {
    title: String,
    text: String,
    note: String,
    pictures: Vec<String>,
}

pub(in crate::adapter) fn file(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<V> {
    if cancelled() || bytes.is_empty() {
        return None;
    }
    let parsed = if bytes.starts_with(b"%PDF-") || bytes.starts_with(b"PK\x03\x04") {
        #[cfg(not(any(windows, target_os = "macos")))]
        return None;
        #[cfg(any(windows, target_os = "macos"))]
        native::read(bytes, cancelled)?
    } else {
        let text = std::str::from_utf8(bytes)
            .ok()?
            .trim_start_matches('\u{feff}')
            .trim();
        if text.is_empty()
            || text.len() > LIMIT
            || text.chars().any(|c| c.is_control() && !c.is_whitespace())
        {
            return None;
        }
        Extract {
            title: "文本文件".into(),
            text: text.into(),
            ..Default::default()
        }
    };
    if cancelled()
        || parsed.text.len() > LIMIT
        || parsed.text.trim().is_empty() && parsed.pictures.is_empty()
    {
        return None;
    }
    Some(
        json!({"title":parsed.title,"text":parsed.text,"note":parsed.note,"pictures":parsed.pictures,
        "digest":format!("{:x}", Sha256::digest(bytes))}),
    )
}

#[derive(Default)]
struct Page {
    text: String,
    graphics: bool,
}
#[derive(Default)]
struct Pages {
    title: String,
    pages: Vec<Page>,
}

// SML is returned either as a complete deck or a single slide. With OOXML,
// the caller passes only word/document.xml or a slide body (never comments,
// notes, embedded content or revision files).
fn xml(raw: &str, root: &str) -> Option<Pages> {
    if raw.len() > LIMIT {
        return None;
    }
    let sml = matches!(root, "presentation" | "slide");
    let mut reader = Reader::from_str(raw);
    reader.config_mut().expand_empty_elements = true;
    let mut path: Vec<String> = vec![];
    let mut output = Pages::default();
    let mut seen = false;
    let mut suppressed = 0;
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) => {
                let name = tag.local_name().into_inner();
                if path.len() >= 128 || name.len() > 128 {
                    return None;
                }
                if path.is_empty() {
                    if seen || name != root {
                        return None;
                    }
                    seen = true;
                }
                if suppressed != 0
                    || matches!(
                        name,
                        "del" | "moveFrom" | "script" | "note" | "theme" | "style" | "instrText"
                    )
                {
                    suppressed += 1;
                } else if (!sml && path.is_empty())
                    || (sml
                        && name == "slide"
                        && (path.is_empty() || path.len() == 1 && root == "presentation"))
                {
                    if output.pages.len() >= 1024 {
                        return None;
                    }
                    output.pages.push(Page::default());
                } else if let Some(p) = output.pages.last_mut() {
                    match name {
                        "img" | "image" | "chart" | "embed" | "icon" | "undefined" | "drawing"
                        | "pic" | "pict" | "object" | "graphicFrame" => p.graphics = true,
                        "br" | "cr" => p.text.push('\n'),
                        "tab" => p.text.push('\t'),
                        _ => {}
                    }
                }
                path.push(name.to_string());
            }
            Event::End(tag) => {
                let name = path.pop()?;
                if tag.local_name().into_inner() != name {
                    return None;
                }
                if suppressed > 0 {
                    suppressed -= 1;
                } else if let Some(p) = output.pages.last_mut() {
                    match name.as_str() {
                        "p" | "tr" | "li" | "content" if !p.text.ends_with('\n') => {
                            p.text.push('\n')
                        }
                        "tc" | "td" => {
                            if p.text.ends_with('\n') {
                                p.text.pop();
                            }
                            p.text.push('\t');
                        }
                        _ => {}
                    }
                }
            }
            Event::Eof => break,
            Event::DocType(_) => return None,
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
            other => {
                let mut buf = [0; 4];
                let chunk = match &other {
                    Event::Text(v) => v.as_ref(),
                    Event::CData(v) => v.as_ref(),
                    Event::GeneralRef(v) => match &**v {
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        "amp" => "&",
                        _ => v.resolve_char_ref().ok()??.encode_utf8(&mut buf),
                    },
                    _ => return None,
                };
                if suppressed != 0
                    || chunk.trim().is_empty()
                        && path
                            .last()
                            .is_none_or(|v| v != "t" && v != "p" && v != "span")
                {
                    continue;
                }
                if path.is_empty() {
                    return None;
                }
                if root == "presentation" && path.len() == 2 && path[1] == "title" {
                    output.title.push_str(chunk);
                } else if (sml
                    && path.iter().any(|n| n == "data")
                    && path.iter().any(|n| {
                        matches!(n.as_str(), "content" | "p" | "li" | "latex" | "td" | "text")
                    }))
                    || (!sml && path.last().is_some_and(|n| n == "t"))
                {
                    output.pages.last_mut()?.text.push_str(chunk);
                }
            }
        }
    }
    (seen && path.is_empty() && !output.pages.is_empty()).then_some(output)
}

pub(super) fn slides(p: &V, d: &V) -> Option<V> {
    let (parsed, revision) = if let Some(selected) = p.get("slide") {
        let slide = &d["slide"];
        if !selected.is_u64() && slide["slide_id"] != *selected {
            return None;
        }
        (
            xml(s(&slide["content"]), "slide")?,
            uint(&d["revision_id"])?,
        )
    } else {
        let deck = &d["xml_presentation"];
        if deck["presentation_id"] != p["documentId"] {
            return None;
        }
        (
            xml(s(&deck["content"]), "presentation")?,
            uint(&deck["revision_id"])?,
        )
    };
    let pages: Vec<_> = parsed.pages.into_iter().enumerate().map(|(i,page)|{
        json!({"page":p.get("slide").cloned().unwrap_or_else(||json!(i+1)),"text":page.text.trim(),"graphics":page.graphics||page.text.trim().is_empty()})
    }).collect();
    Some(json!({"title":parsed.title,"revision":revision,"pages":pages}))
}
