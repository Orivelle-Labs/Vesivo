//! Decode from memory, orient, scale and encode pixels only. No source URL,
//! sidecars, EXIF / GPS dictionaries or original thumbnails are copied.
use super::limits::{self, ImageError, ImageError::Decode};
use std::{
    ffi::{c_char, c_void},
    ptr::null,
};
type Ref = *const c_void;
const LONG_LONG: i32 = 4; // kCFNumberSInt64Type
const DOUBLE: i32 = 6; // kCFNumberFloat64Type
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(v: Ref);
    fn CFGetTypeID(v: Ref) -> usize;
    fn CFDataCreate(allocator: Ref, data: *const u8, len: isize) -> Ref;
    fn CFDataCreateMutable(allocator: Ref, capacity: isize) -> Ref;
    fn CFDataGetLength(data: Ref) -> isize;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFStringCreateWithCString(allocator: Ref, s: *const c_char, encoding: u32) -> Ref;
    fn CFNumberCreate(allocator: Ref, kind: i32, value: Ref) -> Ref;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(n: Ref, kind: i32, value: *mut i64) -> u8;
    fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: Ref,
        value_callbacks: Ref,
    ) -> Ref;
    fn CFDictionaryGetValue(dict: Ref, key: Ref) -> Ref;
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> Ref;
}
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
    fn CGImageSourceCopyPropertiesAtIndex(src: Ref, idx: usize, options: Ref) -> Ref;
    fn CGImageSourceGetStatusAtIndex(src: Ref, idx: usize) -> i32;
    fn CGImageSourceGetCount(src: Ref) -> usize;
    fn CGImageSourceCreateThumbnailAtIndex(src: Ref, idx: usize, options: Ref) -> Ref;
    fn CGImageDestinationCreateWithData(out: Ref, uti: Ref, count: usize, options: Ref) -> Ref;
    fn CGImageDestinationAddImage(dest: Ref, img: Ref, options: Ref);
    fn CGImageDestinationFinalize(dest: Ref) -> u8;
    static kCGImagePropertyPixelWidth: Ref;
    static kCGImagePropertyPixelHeight: Ref;
    static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
    static kCGImageSourceCreateThumbnailWithTransform: Ref;
    static kCGImageSourceThumbnailMaxPixelSize: Ref;
    static kCGImageDestinationLossyCompressionQuality: Ref;
    static kCGImageDestinationBackgroundColor: Ref;
    static kCGImageDestinationEmbedThumbnail: Ref;
}

// Every value wrapped here is returned by a Create/Copy function with +1
// ownership. Get results and system constants are only borrowed.
struct Owned(Ref);
impl Owned {
    fn take(v: Ref) -> Result<Self, ImageError> {
        (!v.is_null()).then(|| Self(v)).ok_or(Decode)
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
unsafe fn options<const N: usize>(keys: [Ref; N], values: [Ref; N]) -> Result<Owned, ImageError> {
    Owned::take(unsafe {
        CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            N as isize,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        )
    })
}
unsafe fn dimension(meta: Ref, key: Ref) -> Result<i64, ImageError> {
    let mut n = 0;
    unsafe {
        let number = CFDictionaryGetValue(meta, key);
        if number.is_null()
            || CFGetTypeID(number) != CFNumberGetTypeID()
            || CFNumberGetValue(number, LONG_LONG, &mut n) == 0
        {
            return Err(Decode);
        }
    }
    Ok(n)
}
pub(in crate::adapter) fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    normalize(bytes, super::vision::MAX_JPEG).ok()
}

pub(super) fn normalize(bytes: &[u8], limit: usize) -> Result<Vec<u8>, ImageError> {
    encode(bytes, limit, &[(2048, 0.89), (1600, 0.80), (1200, 0.74)])
}

pub(super) fn smaller(bytes: &[u8]) -> Option<Vec<u8>> {
    encode(
        bytes,
        bytes.len() / 2,
        &[
            (1600, 0.8),
            (1200, 0.74),
            (1024, 0.72),
            (800, 0.69),
            (640, 0.67),
        ],
    )
    .ok()
}

fn encode(bytes: &[u8], limit: usize, scales: &[(i64, f64)]) -> Result<Vec<u8>, ImageError> {
    limits::format(bytes)?;
    encode_pixels(bytes, limit, scales)
}

// Only PDFKit-created pixels may enter here. Network and file bytes still
// go through the image type allowlist above.
pub(in crate::adapter) fn pdf_bitmap(bytes: &[u8]) -> Option<Vec<u8>> {
    encode_pixels(bytes, super::vision::MAX_JPEG, &[(1600, 0.82), (1200, 0.7)]).ok()
}
fn encode_pixels(bytes: &[u8], limit: usize, scales: &[(i64, f64)]) -> Result<Vec<u8>, ImageError> {
    // All Create/Copy returns are checked before use and held through the
    // operation. Source properties are read before any full pixel decode.
    unsafe {
        let input = Owned::take(CFDataCreate(null(), bytes.as_ptr(), bytes.len() as isize))?;
        let src = Owned::take(CGImageSourceCreateWithData(input.0, null()))?;
        limits::frames(CGImageSourceGetCount(src.0) as u64)?;
        let props = Owned::take(CGImageSourceCopyPropertiesAtIndex(src.0, 0, null()))?;
        let w = dimension(props.0, kCGImagePropertyPixelWidth)?;
        let h = dimension(props.0, kCGImagePropertyPixelHeight)?;
        limits::dimensions(w, h)?;
        let white = Owned::take(CGColorCreateSRGB(1., 1., 1., 1.))?;
        let kind = Owned::take(CFStringCreateWithCString(
            null(),
            c"public.jpeg".as_ptr(),
            0x08000100,
        ))?;
        for &(max, quality) in scales {
            let side = max.min(w.max(h));
            let bound = Owned::take(CFNumberCreate(null(), LONG_LONG, (&raw const side).cast()))?;
            let read = options(
                [
                    kCGImageSourceCreateThumbnailFromImageAlways,
                    kCGImageSourceCreateThumbnailWithTransform,
                    kCGImageSourceThumbnailMaxPixelSize,
                ],
                [kCFBooleanTrue, kCFBooleanTrue, bound.0],
            )?;
            let image = Owned::take(CGImageSourceCreateThumbnailAtIndex(src.0, 0, read.0))?;
            if CGImageSourceGetStatusAtIndex(src.0, 0) != 0 {
                return Err(Decode);
            }
            let buffer = Owned::take(CFDataCreateMutable(null(), 0))?;
            let dest = Owned::take(CGImageDestinationCreateWithData(
                buffer.0,
                kind.0,
                1,
                null(),
            ))?;
            let q = Owned::take(CFNumberCreate(null(), DOUBLE, (&raw const quality).cast()))?;
            let write = options(
                [
                    kCGImageDestinationLossyCompressionQuality,
                    kCGImageDestinationBackgroundColor,
                    kCGImageDestinationEmbedThumbnail,
                ],
                [q.0, white.0, kCFBooleanFalse],
            )?;
            CGImageDestinationAddImage(dest.0, image.0, write.0);
            if CGImageDestinationFinalize(dest.0) == 0 {
                return Err(Decode);
            }
            let size = usize::try_from(CFDataGetLength(buffer.0)).map_err(|_| Decode)?;
            if size == 0 {
                return Err(Decode);
            }
            if size <= limit {
                let ptr = CFDataGetBytePtr(buffer.0);
                if ptr.is_null() {
                    return Err(Decode);
                }
                return Ok(std::slice::from_raw_parts(ptr, size).to_vec());
            }
        }
    }
    Err(ImageError::EncodeSize)
}
