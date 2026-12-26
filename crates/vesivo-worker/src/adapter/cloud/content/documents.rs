//! Both platforms consume an in-memory stream. Keep page selection, text,
//! media limits, Office body selection and omission notices identical.
use super::{Extract, LIMIT, Page, xml};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

pub(super) const MAX_PAGES: usize = 2048;
pub(super) const MAX_ENTRIES: usize = 8192;
const IMAGE_BUDGET: usize = 12 * 1024 * 1024;

pub(super) struct PdfPages {
    result: Extract,
    remaining: usize,
    empty: usize,
    count: usize,
}

impl PdfPages {
    pub(super) fn new() -> Self {
        Self {
            result: Extract {
                title: "PDF 文件".into(),
                ..Default::default()
            },
            remaining: IMAGE_BUDGET,
            empty: 0,
            count: 0,
        }
    }

    pub(super) fn push(
        &mut self,
        text: &str,
        raster: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<()> {
        self.count += 1;
        if self.count > MAX_PAGES {
            return None;
        }
        let out = &mut self.result;
        out.text.push_str(&format!("\n# 第 {} 页\n", self.count));
        let text = text.trim();
        if !text.is_empty() {
            if text.len() > LIMIT.checked_sub(out.text.len())? {
                return None;
            }
            out.text.push_str(text);
        } else if self.remaining == 0 {
            self.empty += 1;
            out.text.push_str("[本页超过图片预算]");
        } else if let Some(jpeg) = raster() {
            let bytes = Zeroizing::new(jpeg);
            let len = base64::encoded_len(bytes.len(), true)?;
            if len > self.remaining {
                self.empty += 1;
                out.text.push_str("[本页超过图片预算]");
            } else {
                self.remaining -= len;
                out.pictures.push(STANDARD.encode(bytes.as_slice()));
                out.text.push_str(&format!("[附图 {}]", out.pictures.len()));
            }
        } else {
            self.empty += 1;
            out.text.push_str("[本页无法读取]");
        }
        (out.text.len() <= LIMIT).then_some(())
    }

    pub(super) fn finish(mut self) -> Option<Extract> {
        if self.empty == self.count {
            return None;
        }
        if self.empty > 0 {
            self.result.note = format!("有 {} 页未能读取。", self.empty);
        } else if self.result.pictures.len() < self.count {
            self.result.note = "已提取文字，文字页中的插图未单独识别。".into();
        }
        Some(self.result)
    }
}

pub(super) enum Part {
    Word,
    Slide(usize),
    Other,
}

pub(super) fn part(name: &str) -> Option<Part> {
    if name == "word/document.xml" {
        Some(Part::Word)
    } else if let Some(number) = name
        .strip_prefix("ppt/slides/slide")
        .and_then(|n| n.strip_suffix(".xml"))
    {
        let n = number.parse::<usize>().ok()?;
        ((1..=MAX_PAGES).contains(&n) && number.bytes().all(|v| v.is_ascii_digit()))
            .then_some(Part::Slide(n))
    } else {
        Some(Part::Other)
    }
}

pub(super) struct Office {
    remaining: usize,
    word: Option<Page>,
    slides: BTreeMap<usize, Page>,
}

impl Office {
    pub(super) fn new() -> Self {
        Self {
            remaining: LIMIT,
            word: None,
            slides: BTreeMap::new(),
        }
    }

    // Always reach the reader's EOF for the CRC/length check, even if the
    // declared number of bytes has been obtained. Never unpack to a path.
    pub(super) fn read(
        &mut self,
        part: Part,
        size: usize,
        cancelled: &dyn Fn() -> bool,
        mut read: impl FnMut(&mut [u8]) -> Option<usize>,
    ) -> Option<()> {
        self.remaining = self.remaining.checked_sub(size)?;
        let mut buffer = Zeroizing::new(vec![0u8; size + 1]);
        let mut total: usize = 0;
        loop {
            if cancelled() || total > size {
                return None;
            }
            let end = (total + 65536).min(buffer.len());
            let len = read(&mut buffer[total..end])?;
            if len == 0 {
                break;
            }
            total = total.checked_add(len)?;
        }
        if total != size {
            return None;
        }
        let raw = std::str::from_utf8(&buffer[..size]).ok()?;
        match part {
            Part::Word if self.word.is_none() && self.slides.is_empty() => {
                self.word = Some(xml(raw, "document")?.pages.pop()?);
            }
            Part::Slide(n) if self.word.is_none() && !self.slides.contains_key(&n) => {
                self.slides.insert(n, xml(raw, "sld")?.pages.pop()?);
            }
            _ => return None,
        }
        Some(())
    }

    pub(super) fn finish(self) -> Option<Extract> {
        if let Some(body) = self.word {
            return Some(Extract {
                title: "Word 文档".into(),
                text: body.text,
                note: if body.graphics {
                    "仅提取正文和表格文字，未读取嵌入对象。".into()
                } else {
                    String::new()
                },
                ..Default::default()
            });
        }
        if !self.slides.values().any(|p| !p.text.trim().is_empty()) {
            return None;
        }
        let mut result = Extract {
            title: "PowerPoint 文件".into(),
            note: "按幻灯片文件编号提取文字，未核对播放顺序和插图。".into(),
            ..Default::default()
        };
        for (number, slide) in self.slides {
            result
                .text
                .push_str(&format!("\n# 幻灯片 {number}\n{}", slide.text));
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_charge_whole_base64_images_and_leave_text_searchable() {
        let mut pdf = PdfPages::new();
        pdf.remaining = 4;
        pdf.push(" readable ", || panic!("no pixels on a text page"))
            .unwrap();
        pdf.push("", || Some(vec![42; 4])).unwrap();
        assert_eq!(pdf.remaining, 4);
        pdf.push("\n", || Some(vec![42; 3])).unwrap();
        pdf.push("", || panic!("budget exhausted")).unwrap();
        let out = pdf.finish().unwrap();
        assert_eq!(out.pictures, ["Kioq"]);
        assert!(out.text.contains("readable"));
        assert_eq!(out.text.matches("[本页超过图片预算]").count(), 2);
        assert_eq!(out.note, "有 2 页未能读取。");
        let mut empty = PdfPages::new();
        empty.push("", || None).unwrap();
        assert!(empty.finish().is_none());
    }

    #[test]
    fn office_only_reads_exact_bounded_cancelable_parts() {
        for path in [
            "word/comments.xml",
            "../word/document.xml",
            "ppt/notesSlides/notesSlide1.xml",
        ] {
            assert!(matches!(part(path), Some(Part::Other)));
        }
        for path in [
            "ppt/slides/slide0.xml",
            "ppt/slides/slide2049.xml",
            "ppt/slides/slide+1.xml",
        ] {
            assert!(part(path).is_none());
        }
        for size in [LIMIT + 1, usize::MAX] {
            assert!(
                Office::new()
                    .read(Part::Word, size, &|| false, |_| panic!("oversize"))
                    .is_none()
            );
        }
        assert!(
            Office::new()
                .read(Part::Word, 5, &|| true, |_| panic!("cancelled"))
                .is_none()
        );
        assert!(
            Office::new()
                .read(Part::Word, 5, &|| false, |_| Some(0))
                .is_none()
        );
        assert!(
            Office::new()
                .read(Part::Word, 5, &|| false, |buf| Some(buf.len()))
                .is_none()
        );
    }
}
