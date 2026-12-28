//! Shared image gates. Only deterministic rejections carry a more specific
//! reason. Native codec errors and malformed inputs do not expose details.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ImageError {
    Cancelled,
    Decode,
    Format,
    Frames,
    Dimensions,
    EncodeSize,
}

impl ImageError {
    pub(super) fn subtype(self) -> Option<&'static str> {
        Some(match self {
            Self::Decode | Self::Cancelled => return None,
            Self::Format => "image_format",
            Self::Frames => "image_frames",
            Self::Dimensions => "image_dimensions",
            Self::EncodeSize => "image_encode_size",
        })
    }
}

pub(super) enum Format {
    Jpeg,
    Png,
    Webp,
    Heif,
    Gif,
}

// Do not ask the OS to open arbitrary containers, vectors or documents.
pub(super) fn format(bytes: &[u8]) -> Result<Format, ImageError> {
    if bytes.starts_with(&[255, 216, 255]) {
        Ok(Format::Jpeg)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(Format::Png)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok(Format::Webp)
    } else if matches!(
        bytes.get(4..12),
        Some(b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypavif")
    ) {
        Ok(Format::Heif)
    } else if matches!(bytes.get(..6), Some(b"GIF87a" | b"GIF89a")) {
        Ok(Format::Gif)
    } else {
        Err(ImageError::Format)
    }
}

// Some Windows codecs expose only the first frame of an animated container.
// Reject APNG's animation control chunk before the first IDAT, even on these hosts.
pub(super) fn static_png(mut chunks: &[u8]) -> Result<(), ImageError> {
    while let Some(header) = chunks.get(..8) {
        match &header[4..] {
            b"acTL" => return Err(ImageError::Frames),
            b"IEND" => return Err(ImageError::Decode),
            b"IDAT" => return Ok(()),
            _ => (),
        }
        let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let Some(rest) = len.checked_add(12).and_then(|n| chunks.get(n..)) else {
            return Err(ImageError::Decode);
        };
        chunks = rest;
    }
    Err(ImageError::Decode)
}

pub(super) fn frames(count: u64) -> Result<(), ImageError> {
    match count {
        0 => Err(ImageError::Decode),
        1 => Ok(()),
        _ => Err(ImageError::Frames),
    }
}

pub(super) fn dimensions(w: i64, h: i64) -> Result<(), ImageError> {
    bounded_dimensions(w, h, 64_000_000)
}

pub(super) fn bounded_dimensions(w: i64, h: i64, pixels: i64) -> Result<(), ImageError> {
    if w <= 0 || h <= 0 {
        return Err(ImageError::Decode);
    }
    if w > 32_768 || h > 32_768 || w * h > pixels {
        return Err(ImageError::Dimensions);
    }
    Ok(())
}
