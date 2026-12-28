use super::*;

#[test]
fn image_limits_and_animation_checks_precede_pixel_decode() {
    assert!(limits::dimensions(8_000, 8_000).is_ok());
    assert!(limits::dimensions(32_768, 1).is_ok());
    for (w, h) in [
        (0, 1),
        (1, 0),
        (8_001, 8_000),
        (1, 32_769),
        (u32::MAX, u32::MAX),
    ] {
        assert!(limits::dimensions(w.into(), h.into()).is_err());
    }
    assert_eq!(static_png(b"\xff\xff\xff\xffIHDR"), Err(Decode));
    assert!(jpeg(b"%PDF-1.4").is_none());
    assert!(jpeg(b"BMnot-an-allowed-bitmap").is_none());
    assert_eq!(
        decoder_id(b"\x89PNG\r\n\x1a\n\0\0\0\x08acTL"),
        Err(ImageError::Frames)
    );
    assert_eq!(
        decoder_id(b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02"),
        Err(ImageError::Frames)
    );
    let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    let frame = b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0";
    gif.extend_from_slice(frame);
    gif.push(0x3b);
    assert!(jpeg(&gif).is_some());
    gif.pop();
    gif.extend_from_slice(frame);
    gif.push(0x3b);
    assert!(jpeg(&gif).is_none());
}

fn inspect(bytes: &[u8], width: u32, height: u32) -> Vec<u8> {
    assert!((32..=MAX_JPEG).contains(&bytes.len()));
    let stream = input(bytes).unwrap();
    let decoder =
        BitmapDecoder::CreateWithIdAsync(BitmapDecoder::JpegDecoderId().unwrap(), &stream)
            .unwrap()
            .join()
            .unwrap();
    assert_eq!(decoder.FrameCount().unwrap(), 1);
    assert_eq!(decoder.PixelWidth().unwrap(), width);
    assert_eq!(decoder.PixelHeight().unwrap(), height);
    decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &BitmapTransform::new().unwrap(),
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .unwrap()
        .join()
        .unwrap()
        .DetachPixelData()
        .unwrap()
        .to_vec()
}

#[test]
fn transparent_png_is_scaled_and_composited_on_white() {
    let _apartment = Apartment::enter().unwrap();
    let stream = Stream::new().unwrap();
    let png = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId().unwrap(), &stream)
        .unwrap()
        .join()
        .unwrap();
    png.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Straight,
        4096,
        32,
        96.,
        96.,
        &vec![0; 4096 * 32 * 4],
    )
    .unwrap();
    png.FlushAsync().unwrap().join().unwrap();
    let data = read(&stream, MAX_SOURCE as usize).unwrap();
    let output = jpeg(&data).unwrap();
    let pixels = inspect(&output, 2048, 16);
    assert!(
        pixels
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|v| *v >= 250))
    );
    assert_eq!(image(&data, 31, &[(32, 0.7)]), Err(ImageError::EncodeSize));
}

#[test]
fn exif_rotation_is_applied_to_pixels_and_not_copied() {
    let _apartment = Apartment::enter().unwrap();
    let mut pixels = vec![0; 64 * 32 * 4];
    for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        pixel[if i % 64 < 32 { 2 } else { 0 }] = 255;
        pixel[3] = 255;
    }
    let source = encode(64, 32, &pixels, 0.9).unwrap();
    let mut data = read(&source, MAX_JPEG).unwrap();
    // APP1 with a little-endian EXIF orientation tag, value 6 (90° clockwise).
    let app1 =
        b"\xff\xe1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    data.splice(2..2, app1.iter().copied());
    let output = jpeg(&data).unwrap();
    assert!(!output.windows(app1.len()).any(|w| w == app1));
    let pixels = inspect(&output, 32, 64);
    let red = (16 * 32 + 16) * 4;
    let blue = (48 * 32 + 16) * 4;
    assert!(pixels[red + 2] > 220 && pixels[red] < 30);
    assert!(pixels[blue] > 220 && pixels[blue + 2] < 30);
}

#[test]
fn rotated_pdf_renders_only_matching_in_range_pages() {
    let pdf = concat!(
        "%PDF-1.4\n",
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /Rotate 90 /MediaBox [0 0 400 100] ",
        "/Resources << >> /Contents 4 0 R >>\nendobj\n",
        "4 0 obj\n<< /Length 25 >>\nstream\n0 0 1 rg 0 0 400 100 re f\nendstream\nendobj\n",
        "xref\n0 5\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n",
        "0000000115 00000 n \n0000000230 00000 n \n",
        "trailer\n<< /Root 1 0 R /Size 5 >>\nstartxref\n305\n%%EOF\n",
    )
    .as_bytes();
    for count in [0, 2, 2049] {
        assert!(PdfRaster::open(pdf, count).is_none());
    }
    let doc = PdfRaster::open(pdf, 1).unwrap();
    assert!(doc.page(1).is_none());
    assert!(doc.page(usize::MAX).is_none());
    let output = doc.page(0).unwrap();
    let pixels = inspect(&output, 400, 1600);
    let center = (800 * 400 + 200) * 4;
    assert!(pixels[center] > 220 && pixels[center + 2] < 30);
}
