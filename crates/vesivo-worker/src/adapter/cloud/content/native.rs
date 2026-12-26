//! System libraries only. Open in-memory, never extract an archive to disk
//! or pass the bytes to a program selected by file name.
use super::documents::{MAX_ENTRIES, MAX_PAGES, Office, Part, PdfPages, part};
use super::*;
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
        if locked || !permitted || !(1..=MAX_PAGES).contains(&count) {
            return None;
        }
        let mut pages = PdfPages::new();
        for index in 0..count {
            if cancelled() {
                return None;
            }
            autoreleasepool(|_| -> Option<()> {
                let page: Option<Retained<AnyObject>> = msg_send![&*doc, pageAtIndex:index];
                let page = page?;
                let text: Option<Retained<NSString>> = msg_send![&*page, string];
                let text = text.map(|v| v.to_string()).unwrap_or_default();
                pages.push(&text, || {
                    let bitmap: Option<Retained<AnyObject>> = msg_send![&*page, thumbnailOfSize:NSSize::new(1600.0,1600.0), forBox:1isize];
                    let tiff: Option<Retained<NSData>> =
                        bitmap.and_then(|img| msg_send![&*img, TIFFRepresentation]);
                    tiff.and_then(|v| crate::adapter::images::pdf_bitmap(v.as_bytes_unchecked()))
                })
            })?;
        }
        pages.finish()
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
        let mut doc = Office::new();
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
            if entries > MAX_ENTRIES {
                return None;
            }
            let path = archive_entry_pathname(entry);
            if path.is_null() {
                return None;
            }
            let name = CStr::from_ptr(path).to_str().ok()?;
            let member = part(name)?;
            if matches!(member, Part::Other) {
                continue;
            }
            let size = usize::try_from(archive_entry_size(entry)).ok()?;
            doc.read(member, size, cancelled, |buf| {
                usize::try_from(archive_read_data(a.0, buf.as_mut_ptr(), buf.len())).ok()
            })?;
        }
        doc.finish()
    }
}
