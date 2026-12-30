//! Only the first, narrow permission is requested for each read operation.
//! The others are already supported by the corresponding document readers.
pub(crate) const DOCX: &[&str] = &["docx:document:readonly", "docx:document"];
pub(crate) const LEGACY: &[&str] = &["docs:doc:readonly", "docs:doc", "drive:drive:readonly"];
pub(crate) const SHEET: &[&str] = &[
    "sheets:spreadsheet:readonly",
    "sheets:spreadsheet",
    "drive:drive:readonly",
];
pub(crate) const BASE: &[&str] = &["bitable:app:readonly", "bitable:app"];
pub(crate) const MEDIA: &[&str] = &["docs:document.media:download", "drive:drive:readonly"];
pub(crate) const FILE: &[&str] = &[
    "drive:file:download",
    "drive:file:readonly",
    "drive:file",
    "drive:drive:readonly",
    "drive:drive",
];

pub(super) fn alternatives(scope: &str) -> &'static [&'static str] {
    [DOCX, LEGACY, SHEET, BASE, MEDIA, FILE]
        .into_iter()
        .find(|group| group[0] == scope)
        .map_or(&[], |group| &group[1..])
}
