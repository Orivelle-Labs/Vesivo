//! Keep the worker's WinRT objects and all encoded and decoded bytes in memory.
//! Only the PDF renderer may supply a stream without the image signature check.
use super::{MAX_SOURCE, vision::MAX_JPEG};
use ::windows::{
    Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions},
    Foundation::{PropertyType, PropertyValue},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapPropertySet, BitmapTransform, BitmapTypedValue, ColorManagementMode,
        ExifOrientationMode,
    },
    Storage::Streams::{
        Buffer, DataReader, DataWriter, InMemoryRandomAccessStream as Stream, InputStreamOptions,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{GUID, HSTRING, Result as WinResult},
};
use std::{marker::PhantomData, rc::Rc};
use zeroize::Zeroize;

#[cfg(test)]
#[path = "image_io_windows/tests.rs"]
mod tests;

// Thread-affine even though the decoder itself is agile. The service runs on
// blocking workers and the desktop can independently request a smaller image.
struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter() -> Option<Self> {
        // SAFETY: Each successful call, including S_FALSE, creates one guard.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        Some(Self(PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The guard cannot move between threads and outlives its objects.
        unsafe { RoUninitialize() }
    }
}

fn input(bytes: &[u8]) -> Option<Stream> {
    if !(1..=MAX_SOURCE).contains(&(bytes.len() as u64)) {
        return None;
    }
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(bytes).ok()?;
    let buffer = writer.DetachBuffer().ok()?;
    let stream = Stream::new().ok()?;
    let written = stream.WriteAsync(&buffer).ok()?.join().ok()?;
    if written as usize != bytes.len() {
        return None;
    }
    stream.Seek(0).ok()?;
    Some(stream)
}

fn read(stream: &Stream, limit: usize) -> Option<Vec<u8>> {
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    if size == 0 || size as usize > limit {
        return None;
    }
    stream.Seek(0).ok()?;
    let buffer = Buffer::Create(size).ok()?;
    let data = stream
        .ReadAsync(&buffer, size, InputStreamOptions::None)
        .ok()?
        .join()
        .ok()?;
    if data.Length().ok()? != size {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    DataReader::FromBuffer(&data)
        .ok()?
        .ReadBytes(&mut bytes)
        .ok()?;
    Some(bytes)
}

pub(in crate::adapter) fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    image(bytes, MAX_JPEG, &[(2048, 0.89), (1600, 0.80), (1200, 0.74)])
}

pub(super) fn smaller(bytes: &[u8]) -> Option<Vec<u8>> {
    image(
        bytes,
        (bytes.len() / 2).min(MAX_JPEG),
        &[
            (1600, 0.80),
            (1200, 0.74),
            (1024, 0.72),
            (800, 0.69),
            (640, 0.67),
        ],
    )
}

// Some Windows codecs expose only the first frame of an animated container.
// Reject APNG's animation control chunk before the first IDAT, even on these hosts.
fn static_png(mut chunks: &[u8]) -> bool {
    while let Some(header) = chunks.get(..8) {
        match &header[4..] {
            b"acTL" | b"IEND" => return false,
            b"IDAT" => return true,
            _ => (),
        }
        let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let Some(rest) = len.checked_add(12).and_then(|n| chunks.get(n..)) else {
            return false;
        };
        chunks = rest;
    }
    false
}

fn decoder_id(bytes: &[u8]) -> Option<GUID> {
    if bytes.starts_with(&[255, 216, 255]) {
        BitmapDecoder::JpegDecoderId()
    } else if let Some(chunks) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        if !static_png(chunks) {
            return None;
        }
        BitmapDecoder::PngDecoderId()
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        if bytes.get(12..16) == Some(b"VP8X") && bytes.get(20)? & 2 != 0 {
            return None;
        }
        BitmapDecoder::WebpDecoderId()
    } else if matches!(
        bytes.get(4..12),
        Some(b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypavif")
    ) {
        BitmapDecoder::HeifDecoderId()
    } else if matches!(bytes.get(..6), Some(b"GIF87a" | b"GIF89a")) {
        BitmapDecoder::GifDecoderId()
    } else {
        return None;
    }
    .ok()
}

fn image(bytes: &[u8], limit: usize, scales: &[(u32, f32)]) -> Option<Vec<u8>> {
    if bytes.len() as u64 > MAX_SOURCE {
        return None;
    }
    let _apartment = Apartment::enter()?;
    let id = decoder_id(bytes)?;
    let stream = input(bytes)?;
    transcode(&stream, id, limit, scales)
}

fn valid_size(width: u32, height: u32) -> bool {
    (1..=32768).contains(&width)
        && (1..=32768).contains(&height)
        && u64::from(width) * u64::from(height) <= 64_000_000
}

fn transcode(stream: &Stream, id: GUID, limit: usize, scales: &[(u32, f32)]) -> Option<Vec<u8>> {
    let decoder = BitmapDecoder::CreateWithIdAsync(id, stream)
        .ok()?
        .join()
        .ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if decoder.FrameCount().ok()? != 1 || !valid_size(w, h) {
        return None;
    }
    let oriented = (
        decoder.OrientedPixelWidth().ok()?,
        decoder.OrientedPixelHeight().ok()?,
    );
    if oriented != (w, h) && oriented != (h, w) {
        return None;
    }
    for &(bound, quality) in scales {
        // Scaling precedes EXIF orientation. The encoder consumes the rotated shape.
        let side = w.max(h);
        let scale = |n: u32| ((n * side.min(bound) + side / 2) / side).max(1);
        let (width, height) = (scale(w), scale(h));
        let transform = BitmapTransform::new().ok()?;
        transform.SetScaledWidth(width).ok()?;
        transform.SetScaledHeight(height).ok()?;
        transform
            .SetInterpolationMode(BitmapInterpolationMode::Fant)
            .ok()?;
        let mut pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )
            .ok()?
            .join()
            .ok()?
            .DetachPixelData()
            .ok()?;
        if pixels.len() != width as usize * height as usize * 4 {
            return None;
        }
        for pixel in pixels.chunks_exact_mut(4) {
            let white = 255 - pixel[3];
            for channel in &mut pixel[..3] {
                *channel = channel.saturating_add(white);
            }
            pixel[3] = 255;
        }
        let (width, height) = if oriented == (w, h) {
            (width, height)
        } else {
            (height, width)
        };
        let output = encode(width, height, &pixels, quality);
        pixels[..].zeroize();
        let output = output.ok()?;
        if output.Size().ok()? <= limit as u64 {
            let bytes = read(&output, limit)?;
            return (bytes.len() >= 32
                && bytes.starts_with(&[255, 216, 255])
                && bytes.ends_with(&[255, 217]))
            .then_some(bytes);
        }
    }
    None
}

fn encode(width: u32, height: u32, pixels: &[u8], quality: f32) -> WinResult<Stream> {
    let output = Stream::new()?;
    let options = BitmapPropertySet::new()?;
    let value =
        BitmapTypedValue::Create(&PropertyValue::CreateSingle(quality)?, PropertyType::Single)?;
    options.Insert(&HSTRING::from("ImageQuality"), &value)?;
    // A new encoder receives only pixels, never source properties or thumbnails.
    let encoder = BitmapEncoder::CreateWithEncodingOptionsAsync(
        BitmapEncoder::JpegEncoderId()?,
        &output,
        &options,
    )?
    .join()?;
    encoder.SetIsThumbnailGenerated(false)?;
    encoder.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Ignore,
        width,
        height,
        96.0,
        96.0,
        pixels,
    )?;
    encoder.FlushAsync()?.join()?;
    Ok(output)
}

// The caller checks copying permissions and selects pages without text.
// Field drop order keeps the input and the apartment alive for lazy page reads.
pub(in crate::adapter) struct PdfRaster {
    doc: PdfDocument,
    _input: Stream,
    _apartment: Apartment,
}

impl PdfRaster {
    pub(in crate::adapter) fn open(bytes: &[u8], count: usize) -> Option<Self> {
        if !bytes.starts_with(b"%PDF-") || !(1..=2048).contains(&count) {
            return None;
        }
        let apartment = Apartment::enter()?;
        let input = input(bytes)?;
        let doc = PdfDocument::LoadFromStreamAsync(&input).ok()?.join().ok()?;
        if doc.IsPasswordProtected().ok()? || doc.PageCount().ok()? as usize != count {
            return None;
        }
        Some(Self {
            doc,
            _input: input,
            _apartment: apartment,
        })
    }

    pub(in crate::adapter) fn page(&self, index: usize) -> Option<Vec<u8>> {
        let index = u32::try_from(index).ok()?;
        if index >= self.doc.PageCount().ok()? {
            return None;
        }
        let page = self.doc.GetPage(index).ok()?;
        let output = render(&page);
        page.Close().ok()?;
        let output = output?;
        let id = BitmapDecoder::PngDecoderId().ok()?;
        transcode(&output, id, MAX_JPEG, &[(1600, 0.82), (1200, 0.70)])
    }
}

fn render(page: &PdfPage) -> Option<Stream> {
    // Size already accounts for CropBox, MediaBox and page rotation.
    let size = page.Size().ok()?;
    let (w, h) = (size.Width, size.Height);
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scale = |v: f32| (v / w.max(h) * 1600.0).round().max(1.0) as u32;
    let options = PdfPageRenderOptions::new().ok()?;
    options.SetDestinationWidth(scale(w)).ok()?;
    options.SetDestinationHeight(scale(h)).ok()?;
    options
        .SetBitmapEncoderId(BitmapEncoder::PngEncoderId().ok()?)
        .ok()?;
    options.SetIsIgnoringHighContrast(true).ok()?;
    let output = Stream::new().ok()?;
    page.RenderWithOptionsToStreamAsync(&output, &options)
        .ok()?
        .join()
        .ok()?;
    if !(1..=MAX_SOURCE).contains(&output.Size().ok()?) {
        return None;
    }
    output.Seek(0).ok()?;
    Some(output)
}
