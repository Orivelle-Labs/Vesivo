//! Memory-only document readers. Windows.Data.Pdf supplies pixels but no
//! selectable text or copy policy. Only process unprotected PDFs when the
//! text reader and renderer agree on the page count.
use super::documents::{MAX_ENTRIES, MAX_PAGES, Office, Part, PdfPages, part};
use super::{Extract, LIMIT};
use crate::adapter::images::PdfRaster;
use flate2::bufread::DeflateDecoder;
use lopdf::{Document, LoadOptions};
use rawzip::{CompressionMethod, ZipArchive};
use std::io::Read;

pub(super) fn read(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    if bytes.starts_with(b"%PDF-") {
        pdf(bytes, cancelled)
    } else {
        office(bytes, cancelled)
    }
}

fn pdf(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    let mut options = LoadOptions::with_max_decompressed_size(LIMIT);
    options.strict = true;
    let doc = Document::load_mem_with_options(bytes, options).ok()?;
    // Empty-password documents may have been opened by the reader. Do not
    // export text or request pixels for these documents either.
    if cancelled() || doc.trailer.has(b"Encrypt") || doc.was_encrypted() || doc.is_encrypted() {
        return None;
    }
    let count = doc.page_iter().take(MAX_PAGES + 1).count();
    if !(1..=MAX_PAGES).contains(&count) {
        return None;
    }
    let render = PdfRaster::open(bytes, count)?;
    let mut pages = PdfPages::new();
    for i in 0..count {
        if cancelled() {
            return None;
        }
        let text = doc.extract_text_with_limit(&[i as u32 + 1], LIMIT).ok()?;
        if cancelled() {
            return None;
        }
        pages.push(&text, || render.page(i))?;
    }
    pages.finish()
}

fn office(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Option<Extract> {
    let archive = ZipArchive::from_slice(bytes).ok()?;
    if archive.entries_hint() > MAX_ENTRIES as u64 {
        return None;
    }
    let mut parts = Office::new();
    let mut entries = archive.entries();
    let mut ranges = Vec::new();
    while let Some(header) = entries.next_entry().ok()? {
        if cancelled() || ranges.len() >= MAX_ENTRIES {
            return None;
        }
        let entry = archive.get_entry(header.wayfinder()).ok()?;
        let local = entry.local_header();
        let raw = header.file_path().as_bytes();
        if raw != local.file_path().as_bytes()
            || header.compression_method() != local.compression_method()
            || [header.flags(), local.flags()]
                .iter()
                .any(|f| f.is_encrypted() || f.is_masked())
            || header.mode().is_symlink()
        {
            return None;
        }
        let (start, end) = entry.compressed_data_range();
        if header.local_header_offset() >= start || end > archive.directory_offset() {
            return None;
        }
        ranges.push((header.local_header_offset(), end));
        let member = part(std::str::from_utf8(raw).ok()?)?;
        if matches!(member, Part::Other) {
            continue;
        }
        let size = usize::try_from(header.uncompressed_size_hint()).ok()?;
        // The size hint only bounds allocation. Require a matching number of
        // bytes, decompressor EOF and CRC before trusting the selected body.
        match header.compression_method() {
            CompressionMethod::STORE => {
                let mut reader = entry.verifying_reader(entry.data());
                parts.read(member, size, cancelled, |buf| reader.read(buf).ok())?;
            }
            CompressionMethod::DEFLATE => {
                let mut reader = entry.verifying_reader(DeflateDecoder::new(entry.data()));
                parts.read(member, size, cancelled, |buf| reader.read(buf).ok())?;
            }
            _ => return None,
        }
    }
    ranges.sort_unstable();
    if ranges.len() as u64 != archive.entries_hint()
        || ranges.windows(2).any(|pair| pair[0].1 > pair[1].0)
    {
        return None;
    }
    parts.finish()
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::*;

    #[test]
    fn windows_office_rejects_inconsistent_headers_sizes_and_crc() {
        let doc = docx_fixture();
        let index = doc.windows(4).position(|v| v == b"PK\x01\x02").unwrap();
        for (pos, mask) in [(30, 1), (index + 8, 1), (index + 16, 1), (index + 27, 1)] {
            let mut damaged = doc.clone();
            damaged[pos] ^= mask;
            assert!(office(&damaged, &|| false).is_none(), "byte {pos}");
        }
        assert!(office(&doc, &|| true).is_none());
    }
}
