//! The house decoders against `image` 0.25's own (a dev-dependency with its PNG, GIF and WebP
//! features on), on pictures made here.

use std::io::Cursor;

use image::{AnimationDecoder, DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat, Limits, Rgba, RgbaImage};

use super::*;

fn gradient(w: u32, h: u32, alpha: bool) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, ((x ^ y) & 0xff) as u8, if alpha { ((x + y) % 256) as u8 } else { 255 }])
    })
}

fn image_png(img: &DynamicImage) -> Vec<u8> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
    out
}

#[test]
fn png_decodes_as_image_did_for_every_colour_type() {
    let base = DynamicImage::ImageRgba8(gradient(37, 19, true));
    for img in [
        DynamicImage::ImageLuma8(base.to_luma8()),
        DynamicImage::ImageLumaA8(base.to_luma_alpha8()),
        DynamicImage::ImageRgb8(base.to_rgb8()),
        base.clone(),
        DynamicImage::ImageLuma16(base.to_luma16()),
        DynamicImage::ImageRgb16(base.to_rgb16()),
        DynamicImage::ImageRgba16(base.to_rgba16()),
    ] {
        let png = image_png(&img);
        let ours = load(&png).unwrap();
        let theirs = image::load_from_memory(&png).unwrap();
        assert_eq!(ours.color(), theirs.color());
        assert_eq!(ours.as_bytes(), theirs.as_bytes());
        let h = header(&png, None).unwrap();
        assert_eq!((h.width, h.height, h.has_alpha), (37, 19, theirs.color().has_alpha()));
    }
}

#[test]
fn png_written_with_image_settings_decodes_to_the_same_pixels() {
    let img = gradient(64, 40, true);
    let ours = encode_png_rgba8(64, 40, img.as_raw()).unwrap();
    let mut theirs = Vec::new();
    image::codecs::png::PngEncoder::new(&mut theirs).write_image(img.as_raw(), 64, 40, ExtendedColorType::Rgba8).unwrap();
    assert_eq!(image::load_from_memory(&ours).unwrap().to_rgba8(), img);
    assert_eq!(image::load_from_memory(&theirs).unwrap().to_rgba8(), img);
    // 16-bit samples go out big-endian.
    let deep = DynamicImage::ImageRgb16(DynamicImage::ImageRgba8(img).to_rgb16());
    let png = encode_png(&deep).unwrap();
    assert_eq!(image::load_from_memory(&png).unwrap(), deep);
}

#[test]
fn a_png_over_the_memory_limit_is_refused() {
    let png = image_png(&DynamicImage::ImageRgba8(gradient(64, 64, false)));
    let mut limits = Limits::default();
    limits.max_alloc = Some(1000);
    assert!(decode(&png, None, &limits).is_err());
    assert!(decode(&png, None, &Limits::default()).is_ok());
}

fn gif_of(frames: &[(u16, u16, u16, u16, [u8; 4], rusty_gif::DisposalMethod)]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = rusty_gif::Encoder::new(&mut out, 8, 6, &[]).unwrap();
        for &(left, top, w, h, rgba, dispose) in frames {
            let mut px = rgba.repeat(usize::from(w) * usize::from(h));
            let mut f = rusty_gif::Frame::from_rgba_speed(w, h, &mut px, 10);
            (f.left, f.top, f.delay, f.dispose) = (left, top, 7, dispose);
            enc.write_frame(&f).unwrap();
        }
    }
    out
}

#[test]
fn gif_frames_composite_as_image_did() {
    use rusty_gif::DisposalMethod::{Background, Keep, Previous};
    let gif = gif_of(&[
        (0, 0, 8, 6, [10, 20, 30, 255], Keep),
        (2, 1, 3, 3, [200, 0, 0, 255], Background),
        (1, 2, 4, 2, [0, 0, 0, 0], Previous),
        (4, 0, 4, 4, [0, 200, 0, 255], Keep),
    ]);
    let theirs: Vec<_> = image::codecs::gif::GifDecoder::new(Cursor::new(&gif)).unwrap().into_frames().collect_frames().unwrap();
    let ours: Vec<_> = GifFrames::new(&gif).unwrap().collect::<ImageResult<Vec<_>>>().unwrap();
    assert_eq!(ours.len(), theirs.len());
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(&a.image, b.buffer());
        assert_eq!(a.delay_ms, b.delay().numer_denom_ms().0 / b.delay().numer_denom_ms().1);
    }
    // A still read of a GIF is its first frame on the canvas.
    assert_eq!(load(&gif).unwrap(), image::load_from_memory(&gif).unwrap());
    assert_eq!(gif_delays(&gif, 100), Some((8, 6, vec![7; 4])));
}

#[test]
fn a_gif_frame_over_50_mb_reads_as_image_read_it() {
    // 3,600 x 3,600 RGBA is 51.8 MB: over rusty_gif's own frame cap, under image's 512 MiB limit.
    let (w, h) = (3600u16, 3600u16);
    let palette = [10u8, 20, 30, 200, 0, 0];
    let mut out = Vec::new();
    {
        let mut enc = rusty_gif::Encoder::new(&mut out, w, h, &palette).unwrap();
        let px: Vec<u8> = (0..usize::from(w) * usize::from(h)).map(|i| u8::from(i % 7 == 0)).collect();
        let mut first = rusty_gif::Frame::from_indexed_pixels(w, h, px, None);
        first.delay = 5;
        enc.write_frame(&first).unwrap();
        let mut second = rusty_gif::Frame::from_indexed_pixels(4, 4, vec![1u8; 16], None);
        (second.left, second.top, second.delay) = (100, 200, 5);
        enc.write_frame(&second).unwrap();
    }
    let still = load(&out).unwrap();
    assert!(still == image::load_from_memory(&out).unwrap(), "the still differs from image's");
    let theirs: Vec<_> = image::codecs::gif::GifDecoder::new(Cursor::new(&out)).unwrap().into_frames().collect_frames().unwrap();
    let ours: Vec<_> = GifFrames::new(&out).unwrap().collect::<ImageResult<Vec<_>>>().unwrap();
    assert_eq!(ours.len(), 2);
    assert_eq!(theirs.len(), 2);
    for (a, b) in ours.iter().zip(&theirs) {
        assert!(&a.image == b.buffer(), "a frame differs from image's");
    }
}

#[test]
fn webp_decodes_as_image_did() {
    for alpha in [false, true] {
        let img = gradient(31, 17, alpha);
        let mut webp = Vec::new();
        let (data, ct) = if alpha {
            (img.as_raw().clone(), ExtendedColorType::Rgba8)
        } else {
            (DynamicImage::ImageRgba8(img.clone()).to_rgb8().into_raw(), ExtendedColorType::Rgb8)
        };
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp).write_image(&data, 31, 17, ct).unwrap();
        let ours = load(&webp).unwrap();
        assert_eq!(ours, image::load_from_memory(&webp).unwrap());
        assert_eq!(header(&webp, None).unwrap().has_alpha, alpha);
        // A still WebP has no animation frames.
        assert_eq!(WebPFrames::new(&webp).unwrap().count(), 0);
    }
}

fn jpeg_of(img: &RgbaImage, quality: u8) -> Vec<u8> {
    let rgb = DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).unwrap();
    out
}

#[test]
fn jpeg_decodes_within_three_levels_of_image() {
    let jpeg = jpeg_of(&gradient(64, 40, false), 90);
    let ours = load(&jpeg).unwrap();
    let theirs = image::load_from_memory(&jpeg).unwrap();
    assert_eq!(ours.color(), theirs.color());
    assert_eq!((ours.width(), ours.height()), (64, 40));
    let worst = ours.as_bytes().iter().zip(theirs.as_bytes()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 3, "{worst}");
    let h = header(&jpeg, None).unwrap();
    assert_eq!((h.width, h.height, h.has_alpha), (64, 40, false));
}

#[test]
fn a_jpeg_missing_its_end_marker_still_opens() {
    let jpeg = jpeg_of(&gradient(32, 32, false), 80);
    let cut = &jpeg[..jpeg.len() - 2];
    // A file cut short goes to zune-jpeg (through image), as EffectCraft always showed it.
    assert_eq!(load(cut).unwrap(), image::load_from_memory(cut).unwrap());
}

#[test]
fn a_jpeg_with_damaged_data_falls_back_to_zune() {
    let mut jpeg = jpeg_of(&gradient(64, 64, false), 85);
    // Flip bits in the middle of the entropy-coded data.
    let at = jpeg.len() * 2 / 3;
    for b in &mut jpeg[at..at + 16] {
        *b ^= 0x5a;
    }
    let refused = matches!(decode_jpeg(&jpeg, None), Err(JpegError { concealable: true, .. }));
    match (load(&jpeg), image::load_from_memory(&jpeg)) {
        // What rusty_jpeg refuses decodes exactly as image (zune-jpeg) decodes it.
        (Ok(ours), Ok(theirs)) if refused => assert_eq!(ours, theirs),
        // Damage rusty_jpeg accepts decodes on its own, at the same size.
        (Ok(ours), Ok(theirs)) => assert_eq!((ours.width(), ours.height()), (theirs.width(), theirs.height())),
        (ours, theirs) => assert_eq!(ours.is_ok(), theirs.is_ok()),
    }
}

/// Offsets of the first SOS marker and of the first byte of its entropy-coded data.
fn first_scan(j: &[u8]) -> (usize, usize) {
    let sos = j.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    (sos, sos + 2 + usize::from(u16::from_be_bytes([j[sos + 2], j[sos + 3]])))
}

/// What rusty_jpeg 0.4.14 says about `data` on its own (it recovers damage by default).
fn rusty_warnings(data: &[u8]) -> Vec<rusty_jpeg::decode::Warning> {
    let mut dec = rusty_jpeg::decode::Decoder::new(data);
    dec.decode().expect("rusty_jpeg recovers it");
    dec.warnings().to_vec()
}

/// `jpeg` with its entropy-coded data all one bits for a stretch: no Huffman code is all ones.
fn with_bad_huffman_code(jpeg: &[u8]) -> Vec<u8> {
    let (_, data) = first_scan(jpeg);
    let mut bad = jpeg.to_vec();
    for i in (data + 8..data + 40).step_by(2) {
        bad[i] = 0xFF;
        bad[i + 1] = 0x00;
    }
    bad
}

/// rusty_jpeg 0.4.14 recovers a file cut short and a bad Huffman code itself; EffectCraft still
/// gives both to zune-jpeg (through image), as rusty_jpeg 0.4.7's refusal did, so they open exactly
/// as before.
#[test]
fn a_jpeg_rusty_jpeg_0_4_14_recovers_still_goes_to_zune_as_with_0_4_7() {
    use rusty_jpeg::decode::Warning;
    let jpeg = jpeg_of(&gradient(64, 64, false), 90);
    let no_eoi = &jpeg[..jpeg.len() - 2];
    assert!(rusty_warnings(no_eoi).contains(&Warning::Truncated));
    assert!(matches!(decode_jpeg(no_eoi, None), Err(JpegError { concealable: true, .. })));
    assert_eq!(load(no_eoi).unwrap(), image::load_from_memory(no_eoi).unwrap());
    let bad = with_bad_huffman_code(&jpeg);
    assert!(rusty_warnings(&bad).contains(&Warning::BadHuffmanCode));
    assert!(matches!(decode_jpeg(&bad, None), Err(JpegError { concealable: true, .. })));
    if let Ok(theirs) = image::load_from_memory(&bad) {
        assert_eq!(load(&bad).unwrap(), theirs);
    }
}

/// Stray bytes between two segments: rusty_jpeg 0.4.7 skipped them without a word, and 0.4.14
/// (which now reports them) still reads the file here, to the same picture as the intact one.
#[test]
fn a_jpeg_with_stray_bytes_stays_with_rusty_jpeg_as_with_0_4_7() {
    use rusty_jpeg::decode::Warning;
    let jpeg = jpeg_of(&gradient(64, 64, false), 90);
    let (sos, _) = first_scan(&jpeg);
    let stray = [&jpeg[..sos], &[0x5A; 16][..], &jpeg[sos..]].concat();
    assert!(rusty_warnings(&stray).contains(&Warning::ExtraneousBytes));
    let ours = decode_jpeg(&stray, None).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(ours.pixels, decode_jpeg(&jpeg, None).unwrap_or_else(|e| panic!("refused: {e}")).pixels);
    assert_eq!(load(&stray).unwrap(), load(&jpeg).unwrap());
}

/// A 12-bit DCT frame: rusty_jpeg 0.4.14 reads it (two bytes a sample), 0.4.7 refused it.
/// EffectCraft keeps 0.4.7's route (zune-jpeg, and the header through image), so no 16-bit samples
/// land in an 8-bit RGB picture.
#[test]
fn a_12_bit_jpeg_goes_to_zune_as_with_0_4_7() {
    let mut jpeg = jpeg_of(&gradient(16, 16, false), 90);
    // SOF0's precision byte to 12 and the marker to SOF1 (extended sequential, where 12 bits is legal).
    let sof = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    jpeg[sof + 1] = 0xC1;
    jpeg[sof + 4] = 12;
    let mut dec = rusty_jpeg::decode::Decoder::new(&jpeg[..]);
    if dec.read_info().is_ok() {
        assert_eq!(dec.frame_header().unwrap().precision, 12);
    }
    assert!(matches!(decode_jpeg(&jpeg, None), Err(JpegError { concealable: true, .. })));
    assert!(matches!(decode_jpeg_recovered(&jpeg, None, None), Err(JpegError { concealable: true, .. })));
    assert!(jpeg_header(&jpeg).is_none());
    match (load(&jpeg), image::load_from_memory(&jpeg)) {
        (Ok(ours), Ok(theirs)) => assert_eq!(ours, theirs),
        (ours, theirs) => assert!(ours.is_err() && theirs.is_err(), "ours {:?}, image {:?}", ours.is_ok(), theirs.is_ok()),
    }
}

/// The PDF reader's path for what [`decode_jpeg`] refuses as damaged: rusty_jpeg's own recovery,
/// at the picture's full size, where zune-jpeg concealed the damage before. An intact file reads
/// the same both ways.
#[test]
fn a_damaged_jpeg_is_recovered_by_rusty_jpeg_for_the_pdf_reader() {
    let jpeg = jpeg_of(&gradient(64, 48, false), 90);
    for damaged in [jpeg[..jpeg.len() - 2].to_vec(), jpeg[..jpeg.len() * 3 / 4].to_vec(), with_bad_huffman_code(&jpeg)] {
        assert!(decode_jpeg(&damaged, None).is_err());
        let j = decode_jpeg_recovered(&damaged, None, None).unwrap_or_else(|e| panic!("refused: {e}"));
        assert_eq!((j.width, j.height, j.components(), j.pixels.len()), (64, 48, 3, 64 * 48 * 3));
    }
    let a = decode_jpeg(&jpeg, None).unwrap_or_else(|e| panic!("refused: {e}"));
    let b = decode_jpeg_recovered(&jpeg, None, None).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(a.pixels, b.pixels);
    // The size limits hold on this path too.
    assert!(matches!(decode_jpeg_recovered(&jpeg, Some(32), None), Err(JpegError { concealable: false, .. })));
    assert!(matches!(decode_jpeg_recovered(&jpeg, None, Some(64 * 48 - 1)), Err(JpegError { concealable: false, .. })));
    assert!(decode_jpeg_recovered(&jpeg, Some(64), Some(64 * 48)).is_ok());
}

#[test]
fn jpeg_encode_round_trips() {
    let img = DynamicImage::ImageRgba8(gradient(48, 32, false)).to_rgb8();
    let jpeg = encode_jpeg_rgb8(48, 32, img.as_raw(), 95).unwrap();
    let back = image::load_from_memory(&jpeg).unwrap().to_rgb8();
    let worst = back.as_raw().iter().zip(img.as_raw()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst < 40, "{worst}");
    assert!(encode_jpeg_rgb8(48, 32, &img.as_raw()[1..], 95).is_err());
}
