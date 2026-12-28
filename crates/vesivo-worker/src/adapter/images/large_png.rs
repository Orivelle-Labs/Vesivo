//! Large static message PNGs only. Read one source row at a time, combining
//! every pixel by area so that thin strokes survive a non-integer reduction.
//! The native encoder receives only a bounded, metadata-free RGB preview.
use super::{
    MAX_SOURCE,
    limits::{self, ImageError, ImageError::*},
};
use png::{BitDepth, ColorType, Compression, DecodeOptions, Decoder, Encoder, Transformations};
use std::io::{Cursor, Write};
use zeroize::Zeroizing;

const MAX_PIXELS: i64 = 128_000_000;
const LONG_SIDE: u32 = 2048;

pub(super) fn preview(
    data: &[u8],
    cancelled: &dyn Fn() -> bool,
) -> Result<Zeroizing<Vec<u8>>, ImageError> {
    if data.len() as u64 > MAX_SOURCE {
        return Err(Dimensions);
    }
    limits::static_png(data.get(8..).ok_or(Decode)?)?;
    let mut options = DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = Decoder::new_with_options(Cursor::new(data), options);
    decoder.set_limits(png::Limits {
        bytes: 4 * 1024 * 1024,
    });
    decoder.set_transformations(Transformations::normalize_to_color8());
    let info = decoder.read_header_info().map_err(|_| Decode)?;
    let (w, h) = (info.width, info.height);
    limits::bounded_dimensions(w.into(), h.into(), MAX_PIXELS)?;
    if info.interlaced {
        return Err(Dimensions);
    }
    let mut reader = decoder.read_info().map_err(|_| Decode)?;
    if reader.info().animation_control.is_some() || reader.info().frame_control.is_some() {
        return Err(Frames);
    }
    let (color, depth) = reader.output_color_type();
    if depth != BitDepth::Eight || color == ColorType::Indexed {
        return Err(Decode);
    }
    let channels = color.samples();
    let side = w.max(h);
    let scale = |n: u32| ((n * side.min(LONG_SIDE) + side / 2) / side).max(1);
    let (width, height) = (scale(w), scale(h));
    let mut output = Zeroizing::new(Vec::new());
    let mut encoder = Encoder::new(&mut *output, width, height);
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(Compression::NoCompression);
    let mut writer = encoder.write_header().map_err(|_| Decode)?;
    let mut stream = writer.stream_writer().map_err(|_| Decode)?;
    let mut row = Zeroizing::new(vec![[0u32; 3]; width as usize]);
    let mut sum = Zeroizing::new(vec![[0u64; 3]; width as usize]);
    let mut pixels = Zeroizing::new(vec![0u8; 3 * width as usize]);
    let area = u64::from(w) * u64::from(h);
    let mut needed = h;
    for y in 0..h {
        if y % 16 == 0 && cancelled() {
            return Err(Cancelled);
        }
        let line = reader.next_row().map_err(|_| Decode)?.ok_or(Decode)?;
        if line.data().len() != w as usize * channels {
            return Err(Decode);
        }
        horizontal(line.data(), channels, w, &mut row)?;
        // One source row spans 'height' units, one output row spans 'h'.
        // Each output channel totals at most 255 * w * h, hence u64.
        let mut available = height;
        while available != 0 {
            let weight = available.min(needed);
            for (total, pixel) in sum.iter_mut().zip(row.iter()) {
                total[0] += u64::from(pixel[0]) * u64::from(weight);
                total[1] += u64::from(pixel[1]) * u64::from(weight);
                total[2] += u64::from(pixel[2]) * u64::from(weight);
            }
            available -= weight;
            needed -= weight;
            if needed == 0 {
                for (out, total) in pixels.iter_mut().zip(sum.as_flattened()) {
                    *out = ((total + area / 2) / area) as u8;
                }
                stream.write_all(&pixels).map_err(|_| Decode)?;
                sum.fill([0; 3]);
                needed = h;
            }
        }
    }
    if reader.next_row().map_err(|_| Decode)?.is_some() {
        return Err(Decode);
    }
    reader.finish().map_err(|_| Decode)?;
    stream.finish().map_err(|_| Decode)?;
    writer.finish().map_err(|_| Decode)?;
    Ok(output)
}

fn horizontal(
    bytes: &[u8],
    channels: usize,
    source_width: u32,
    row: &mut [[u32; 3]],
) -> Result<(), ImageError> {
    let width = row.len() as u32;
    let mut source = bytes.chunks_exact(channels);
    let mut available = 0;
    let mut pixel = [0; 3];
    for out in row {
        *out = [0; 3];
        let mut needed = source_width;
        while needed != 0 {
            if available == 0 {
                pixel = match source.next().ok_or(Decode)? {
                    [v] => [u32::from(*v); 3],
                    [v, a] => [on_white(*v, *a); 3],
                    [r, g, b] | [r, g, b, 255] => [u32::from(*r), u32::from(*g), u32::from(*b)],
                    [r, g, b, a] => [on_white(*r, *a), on_white(*g, *a), on_white(*b, *a)],
                    _ => return Err(Decode),
                };
                available = width;
            }
            let weight = available.min(needed);
            out[0] += pixel[0] * weight;
            out[1] += pixel[1] * weight;
            out[2] += pixel[2] * weight;
            available -= weight;
            needed -= weight;
        }
    }
    Ok(())
}

// Composite before averaging so transparent pixels do not tint the preview.
fn on_white(value: u8, alpha: u8) -> u32 {
    let a = u32::from(alpha);
    (u32::from(value) * a + 127) / 255 + (255 - a)
}
