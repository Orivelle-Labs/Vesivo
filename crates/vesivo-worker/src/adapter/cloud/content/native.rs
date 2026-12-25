//! System libraries only. Open in-memory, never extract an archive to disk
//! or pass the bytes to a program selected by file name.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_foundation::{NSData, NSSize, NSString};
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;

pub(super) fn read(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    if bytes.starts_with(b"%PDF-") {
        pdf(bytes, cancelled)
    } else {
        office(bytes, cancelled)
    }
}

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

fn pdf(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    // SAFETY: PDFKit's document is retained for the entire page loop. Each
    // ObjC selector uses its declared NSUInteger, NSInteger, BOOL or object
    // signature. All borrowed image bytes are consumed inside the page pool.
    autoreleasepool(|_| unsafe {
        let data = NSData::with_bytes(bytes);
        let alloc: Allocated<AnyObject> = msg_send![class!(PDFDocument), alloc];
        let doc: Option<Retained<AnyObject>> = msg_send![alloc, initWithData:&*data];
        let doc = doc?;
        let locked: bool = msg_send![&*doc, isLocked];
        let permitted: bool = msg_send![&*doc, allowsCopying];
        let count: usize = msg_send![&*doc, pageCount];
        if locked || !permitted || !(1..=2048).contains(&count) {
            return None;
        }
        let mut result = Extract {
            title: "PDF 文件".into(),
            ..Default::default()
        };
        let mut image_bytes = 0;
        let mut empty = 0;
        for index in 0..count {
            if cancelled() {
                return None;
            }
            autoreleasepool(|_| -> Option<()> {
                let page: Option<Retained<AnyObject>> = msg_send![&*doc, pageAtIndex:index];
                let page = page?;
                let text: Option<Retained<NSString>> = msg_send![&*page, string];
                let text = text.map(|v| v.to_string()).unwrap_or_default();
                let text = text.trim();
                result.text.push_str(&format!("\n# 第 {} 页\n", index + 1));
                if !text.is_empty() {
                    result.text.push_str(text);
                } else if image_bytes < 12 * 1024 * 1024 {
                    let bitmap: Option<Retained<AnyObject>> = msg_send![&*page, thumbnailOfSize:NSSize::new(1600.0,1600.0), forBox:1isize];
                    let tiff: Option<Retained<NSData>> =
                        bitmap.and_then(|img| msg_send![&*img, TIFFRepresentation]);
                    let jpeg = tiff
                        .and_then(|v| crate::adapter::images::pdf_bitmap(v.as_bytes_unchecked()));
                    if let Some(jpeg) = jpeg {
                        let image = STANDARD.encode(jpeg);
                        image_bytes += image.len();
                        result.pictures.push(image);
                        result
                            .text
                            .push_str(&format!("[附图 {}]", result.pictures.len()));
                    } else {
                        empty += 1;
                        result.text.push_str("[本页无法读取]");
                    }
                } else {
                    empty += 1;
                    result.text.push_str("[本页超过图片预算]");
                }
                Some(())
            })?;
            if result.text.len() > LIMIT {
                return None;
            }
        }
        if empty == count {
            return None;
        }
        if empty > 0 {
            result.note = format!("有 {empty} 页未能读取。");
        } else if result.pictures.len() < count {
            result.note = "已提取文字，文字页中的插图未单独识别。".into();
        }
        Some(result)
    })
}

type Raw = *mut c_void;
#[link(name = "archive")]
unsafe extern "C" {
    fn archive_read_new() -> Raw;
    fn archive_read_support_format_zip(a: Raw) -> i32;
    fn archive_read_open_memory(a: Raw, p: *const u8, n: usize) -> i32;
    fn archive_read_next_header(a: Raw, entry: *mut Raw) -> i32;
    fn archive_entry_pathname(entry: Raw) -> *const c_char;
    fn archive_entry_size(entry: Raw) -> i64;
    fn archive_read_data(a: Raw, p: *mut u8, n: usize) -> isize;
    fn archive_read_free(a: Raw) -> i32;
}
struct Archive(Raw);
impl Drop for Archive {
    fn drop(&mut self) {
        unsafe {
            archive_read_free(self.0);
        }
    }
}

fn office(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    // SAFETY: libarchive borrows an immutable slice which outlives Archive.
    // The entry pointer is used only until the next header, the read buffer
    // is bounded and no extraction, encryption or external filter is enabled.
    unsafe {
        let raw = archive_read_new();
        if raw.is_null() {
            return None;
        }
        let a = Archive(raw);
        if archive_read_support_format_zip(a.0) != 0
            || archive_read_open_memory(a.0, bytes.as_ptr(), bytes.len()) != 0
        {
            return None;
        }
        let mut word = None;
        let mut slides = std::collections::BTreeMap::new();
        let mut remaining = LIMIT;
        let mut entries = 0;
        loop {
            if cancelled() {
                return None;
            }
            let mut entry = null_mut();
            match archive_read_next_header(a.0, &mut entry) {
                1 => break,
                0 if !entry.is_null() => {}
                _ => return None,
            }
            entries += 1;
            if entries > 8192 {
                return None;
            }
            let path = archive_entry_pathname(entry);
            if path.is_null() {
                return None;
            }
            let name = CStr::from_ptr(path).to_str().ok()?;
            let number = if name == "word/document.xml" {
                0
            } else if let Some(part) = name
                .strip_prefix("ppt/slides/slide")
                .and_then(|n| n.strip_suffix(".xml"))
            {
                part.parse::<usize>()
                    .ok()
                    .filter(|n| (1..=2048).contains(n))?
            } else {
                continue;
            };
            let size = usize::try_from(archive_entry_size(entry)).ok()?;
            remaining = remaining.checked_sub(size)?;
            let mut buffer = Zeroizing::new(vec![0u8; size + 1]);
            let mut total = 0;
            loop {
                let amt =
                    archive_read_data(a.0, buffer[total..].as_mut_ptr(), buffer.len() - total);
                if amt == 0 {
                    break;
                }
                total = total.checked_add(usize::try_from(amt).ok()?)?;
                if total > size || cancelled() {
                    return None;
                }
            }
            if total != size {
                return None;
            }
            let raw = std::str::from_utf8(&buffer[..size]).ok()?;
            if number == 0 {
                if word.is_some() || !slides.is_empty() {
                    return None;
                }
                word = xml(raw, "document")?.pages.pop();
            } else if word.is_some()
                || slides
                    .insert(number, xml(raw, "sld")?.pages.pop()?)
                    .is_some()
            {
                return None;
            }
        }
        if let Some(body) = word {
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
        let mut result = Extract {
            title: "PowerPoint 文件".into(),
            note: "按幻灯片文件编号提取文字，未核对播放顺序和插图。".into(),
            ..Default::default()
        };
        if !slides.values().any(|p| !p.text.trim().is_empty()) {
            return None;
        }
        for (number, slide) in slides {
            result
                .text
                .push_str(&format!("\n# 幻灯片 {number}\n{}", slide.text));
        }
        Some(result)
    }
}
