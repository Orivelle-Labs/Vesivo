use super::*;
use limits::ImageError::*;
use png::{BitDepth, ColorType, Compression, Decoder, Encoder};
use std::io::Cursor;

fn png(width: u32, height: u32, color: ColorType, depth: BitDepth, pixels: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut encoder = Encoder::new(&mut output, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    encoder.set_compression(Compression::Fastest);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    output
}

#[test]
fn message_image_reasons_are_specific_without_native_details() {
    let process = |bytes| normalized("messageImage", &json!({}), bytes, &|| false);
    let rejected = |subtype| json!({"ok":false, "kind":"unsupported","subtype":subtype});
    assert_eq!(process(b"BMunsupported"), rejected("image_format"));
    assert_eq!(process(&PNG[..18]), fail("unsupported"));
    assert_eq!(limits::frames(0), Err(Decode));
    assert_eq!(limits::dimensions(0, 42), Err(Decode));
    let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    let frame = b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0";
    gif.extend_from_slice(frame);
    gif.extend_from_slice(frame);
    gif.push(0x3b);
    assert_eq!(process(&gif), rejected("image_frames"));
    let wide = png(
        32_769,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        &vec![0; 32_769],
    );
    assert_eq!(process(&wide), rejected("image_dimensions"));
    assert_eq!(image_io::normalize(PNG, 31), Err(EncodeSize));
    assert_eq!(EncodeSize.subtype(), Some("image_encode_size"));
    assert_eq!(
        normalized("cloudMedia", &json!({}), &wide, &|| false),
        fail("unsupported")
    );
}

#[test]
fn only_large_static_message_pngs_can_use_the_bounded_row_path() {
    // The tiny, single-bit fixture crosses 64 MP without a large source file.
    let data = png(
        8_001,
        8_000,
        ColorType::Grayscale,
        BitDepth::One,
        &vec![0x55; 1001 * 8000],
    );
    assert!(data.len() < MAX_SOURCE as usize);
    let args = json!({"messageId":"om_large"});
    assert_eq!(
        image_io::normalize(&data, vision::MAX_JPEG),
        Err(Dimensions)
    );
    assert_eq!(
        normalized("cloudMedia", &args, &data, &|| false),
        fail("unsupported")
    );
    assert_eq!(
        normalized("messageImage", &args, &data, &|| true),
        fail("process")
    );
    let result = normalized("messageImage", &args, &data, &|| false);
    assert_eq!(result["data"]["messageId"], args["messageId"]);
    assert!(vision::jpeg(s(&result["data"]["jpeg"])));
    assert_eq!(limits::dimensions(8000, 8000), Ok(()));
    assert_eq!(
        limits::bounded_dimensions(16_000, 8_000, 128_000_000),
        Ok(())
    );
    assert_eq!(
        limits::bounded_dimensions(16_001, 8_000, 128_000_000),
        Err(Dimensions)
    );
    assert_eq!(
        limits::bounded_dimensions(32_769, 1, 128_000_000),
        Err(Dimensions)
    );
}

#[test]
fn row_preview_averages_alpha_on_white_and_rejects_incomplete_or_animated_pngs() {
    // Each 2x2 output footprint contains red, black and two transparent pixels.
    let mut pixels = [255, 0, 0, 255, 0, 0, 255, 0].repeat(2048);
    pixels.extend([0, 0, 0, 255, 0, 255, 0, 0].repeat(2048));
    let data = png(4096, 2, ColorType::Rgba, BitDepth::Eight, &pixels);
    let preview = large_png::preview(&data, &|| false).unwrap();
    let mut reader = Decoder::new(Cursor::new(&*preview)).read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (2048, 1));
    assert_eq!(
        reader.output_color_type(),
        (ColorType::Rgb, BitDepth::Eight)
    );
    let row = reader.next_row().unwrap().unwrap();
    assert!(row.data().chunks_exact(3).all(|rgb| rgb == [191, 128, 128]));
    assert_eq!(
        large_png::preview(&data[..data.len() - 8], &|| false),
        Err(Decode)
    );
    assert_eq!(limits::static_png(b"\0\0\0\x08acTL"), Err(Frames));
}

#[test]
fn row_preview_checks_png_limits_before_decoding_pixels() {
    // Empty IDAT is intentionally unusable. A header rejection must precede
    // reading any pixel data, even with extreme dimensions or animation.
    for (width, interlaced, animated, reason) in [
        (16_001, false, false, Dimensions),
        (8_001, true, false, Dimensions),
        (8_001, false, true, Frames),
        (16_000, false, false, Decode),
    ] {
        let mut data = Vec::new();
        let mut info = png::Info::with_size(width, 8_000);
        info.interlaced = interlaced;
        let mut encoder = Encoder::with_info(&mut data, info).unwrap();
        if animated {
            encoder.set_animated(2, 0).unwrap();
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_chunk(png::chunk::IDAT, &[]).unwrap();
        writer.finish().unwrap();
        assert_eq!(large_png::preview(&data, &|| false), Err(reason));
    }
}
