//! Reading and writing pictures with the Remade With Rust codecs: PNG with `rusty_png`, JPEG with
//! `rusty_jpeg`, GIF with `rusty_gif` and WebP with `rusty_webp`. Every crate that decodes a still
//! (footage, smart objects, 3D model textures, ScriptUI images, screenshots, PDF images) or writes
//! a PNG or JPEG comes through here.
//!
//! `image` stays as the pixel container (`DynamicImage`), for resizing, and for the formats no
//! house codec covers (TIFF, BMP, TGA, OpenEXR, HDR). Decoding returns what `image` 0.25's own
//! decoders returned (the same `DynamicImage` variant: 16-bit PNGs stay 16-bit, a WebP without
//! alpha is RGB, a JPEG is grey or RGB, a GIF is its first frame on the full canvas), honours the
//! same `image::Limits` and reads the same Exif orientation, so everything downstream is
//! unchanged. JPEG pixels differ from `image`'s (zune-jpeg) by a few levels: the two decoders round
//! the IDCT and the chroma upsampling differently. A JPEG rusty_jpeg 0.4.7 refused (damaged
//! entropy-coded data, a file cut short, a coding it didn't read) still goes to zune-jpeg (through
//! `image`), which conceals the damage and shows the picture as before: rusty_jpeg 0.4.14 recovers
//! damaged files itself, so the repairs it reports decide (see `jpeg_damage_kept`). The PDF reader's
//! DCT images, which went to zune-jpeg directly, use [`decode_jpeg_recovered`] for those files.
//!
//! Layer 0: depends on no other EffectCraft crate. Builds for `wasm32-unknown-unknown`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::io::{Cursor, Write};

use image::error::{DecodingError, ImageFormatHint, LimitError, LimitErrorKind};
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageBuffer, ImageError, ImageFormat, ImageResult, Limits, Luma, LumaA, Rgb, Rgba, RgbaImage};

/// What a picture's header says, without decoding its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Width and height as stored (before the orientation is applied).
    pub width: u32,
    pub height: u32,
    /// The Exif orientation (`NoTransforms` without one, or with a broken one).
    pub orientation: Orientation,
    /// Whether the decoded picture has an alpha channel (a PNG with `tRNS` does; a GIF always).
    pub has_alpha: bool,
}

fn decoding(fmt: ImageFormat, e: impl std::fmt::Display) -> ImageError {
    ImageError::Decoding(DecodingError::new(ImageFormatHint::Exact(fmt), e.to_string()))
}

fn too_big() -> ImageError {
    ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory))
}

/// rusty_png's errors as image's PNG decoder reported them.
fn png_err(e: rusty_png::DecodingError) -> ImageError {
    match e {
        rusty_png::DecodingError::IoError(io) => ImageError::IoError(io),
        rusty_png::DecodingError::LimitsExceeded => too_big(),
        e => decoding(ImageFormat::Png, e),
    }
}

/// rusty_gif's errors as image's GIF decoder reported them.
fn gif_err(e: rusty_gif::DecodingError) -> ImageError {
    match e {
        rusty_gif::DecodingError::Io(io) => ImageError::IoError(io),
        e => decoding(ImageFormat::Gif, e),
    }
}

/// rusty_webp's errors as image's WebP decoder reported them.
fn webp_err(e: rusty_webp::DecodingError) -> ImageError {
    match e {
        rusty_webp::DecodingError::IoError(io) => ImageError::IoError(io),
        e => decoding(ImageFormat::WebP, e),
    }
}

fn bad_size(fmt: ImageFormat) -> ImageError {
    decoding(fmt, "pixel buffer does not match the picture's size")
}

fn check_limits(limits: &Limits, width: u32, height: u32, bytes: u64) -> ImageResult<()> {
    limits.check_dimensions(width, height)?;
    if limits.max_alloc.is_some_and(|m| bytes > m) {
        return Err(too_big());
    }
    Ok(())
}

fn orientation_of(exif: Option<&[u8]>) -> Orientation {
    exif.and_then(Orientation::from_exif_chunk).unwrap_or(Orientation::NoTransforms)
}

/// The format to decode `data` as: `fmt` when the caller knows it (a Targa file has no signature
/// to guess from), else guessed from the bytes, as `image::ImageReader` did.
fn format_of(data: &[u8], fmt: Option<ImageFormat>) -> ImageResult<ImageFormat> {
    match fmt {
        Some(f) => Ok(f),
        None => image::guess_format(data),
    }
}

fn reader(data: &[u8], fmt: ImageFormat) -> image::ImageReader<Cursor<&[u8]>> {
    image::ImageReader::with_format(Cursor::new(data), fmt)
}

/// The header of a picture: size, orientation and alpha (what `image`'s decoders reported).
pub fn header(data: &[u8], fmt: Option<ImageFormat>) -> ImageResult<Header> {
    let fmt = format_of(data, fmt)?;
    match fmt {
        ImageFormat::Png => {
            let reader = png_reader(data, &Limits::default())?;
            let info = reader.info();
            let (color, _) = reader.output_color_type();
            let has_alpha = matches!(color, rusty_png::ColorType::Rgba | rusty_png::ColorType::GrayscaleAlpha);
            Ok(Header { width: info.width, height: info.height, orientation: orientation_of(info.exif_metadata.as_deref()), has_alpha })
        }
        ImageFormat::Gif => {
            let dec = rusty_gif::DecodeOptions::new().read_info(Cursor::new(data)).map_err(gif_err)?;
            Ok(Header { width: u32::from(dec.width()), height: u32::from(dec.height()), orientation: Orientation::NoTransforms, has_alpha: true })
        }
        ImageFormat::WebP => {
            let mut dec = rusty_webp::WebPDecoder::new(Cursor::new(data)).map_err(webp_err)?;
            let (width, height) = dec.dimensions();
            let has_alpha = dec.has_alpha();
            let exif = dec.exif_metadata().map_err(webp_err)?;
            Ok(Header { width, height, orientation: orientation_of(exif.as_deref()), has_alpha })
        }
        ImageFormat::Jpeg => match jpeg_header(data) {
            Some(h) => h,
            None => image_header(data, fmt),
        },
        _ => image_header(data, fmt),
    }
}

fn image_header(data: &[u8], fmt: ImageFormat) -> ImageResult<Header> {
    use image::ImageDecoder;
    let mut dec = reader(data, fmt).into_decoder()?;
    let (width, height) = dec.dimensions();
    let orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
    Ok(Header { width, height, orientation, has_alpha: dec.color_type().has_alpha() })
}

/// Decodes a picture within `limits` (as `image::ImageReader::limits` applied them), as stored:
/// the Exif orientation is not applied (see [`decode_oriented`]).
pub fn decode(data: &[u8], fmt: Option<ImageFormat>, limits: &Limits) -> ImageResult<DynamicImage> {
    decode_with_orientation(data, fmt, limits).map(|(img, _)| img)
}

/// What `image::load_from_memory` did: the format guessed from the bytes, `image`'s default
/// limits, the orientation not applied.
pub fn load(data: &[u8]) -> ImageResult<DynamicImage> {
    decode(data, None, &Limits::default())
}

/// [`load`] of a picture known to be a PNG (`image::load_from_memory_with_format(.., Png)`).
pub fn load_png(data: &[u8]) -> ImageResult<DynamicImage> {
    decode(data, Some(ImageFormat::Png), &Limits::default())
}

/// Decodes a picture the way it is meant to be seen: its Exif orientation (a camera held
/// sideways, a mirrored scan) is applied to the pixels. `fmt`: as in [`header`].
pub fn decode_oriented(data: &[u8], fmt: Option<ImageFormat>) -> ImageResult<DynamicImage> {
    let (mut img, orientation) = decode_with_orientation(data, fmt, &Limits::default())?;
    img.apply_orientation(orientation);
    Ok(img)
}

fn decode_with_orientation(data: &[u8], fmt: Option<ImageFormat>, limits: &Limits) -> ImageResult<(DynamicImage, Orientation)> {
    let fmt = format_of(data, fmt)?;
    match fmt {
        ImageFormat::Png => decode_png(data, limits),
        ImageFormat::Gif => decode_gif(data, limits).map(|img| (img, Orientation::NoTransforms)),
        ImageFormat::WebP => decode_webp(data, limits),
        ImageFormat::Jpeg => match jpeg(data, limits, None, None, false) {
            Ok(j) => Ok((j.to_dynamic()?, j.orientation)),
            // What rusty_jpeg 0.4.7 refused (damaged data, cut short): zune-jpeg, as before.
            Err(e) if e.concealable => image_decode(data, fmt, limits),
            Err(e) => Err(e.error),
        },
        _ => image_decode(data, fmt, limits),
    }
}

fn image_decode(data: &[u8], fmt: ImageFormat, limits: &Limits) -> ImageResult<(DynamicImage, Orientation)> {
    use image::ImageDecoder;
    let mut r = reader(data, fmt);
    r.limits(limits.clone());
    let mut dec = r.into_decoder()?;
    let orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((DynamicImage::from_decoder(dec)?, orientation))
}

fn png_reader<'a>(data: &'a [u8], limits: &Limits) -> ImageResult<rusty_png::Reader<Cursor<&'a [u8]>>> {
    let max_bytes = usize::try_from(limits.max_alloc.unwrap_or(u64::MAX)).unwrap_or(usize::MAX);
    let mut dec = rusty_png::Decoder::new_with_limits(Cursor::new(data), rusty_png::Limits { bytes: max_bytes });
    // EXPAND: palette to RGB(A), low bit depths to 8 and tRNS to alpha; 16-bit samples are kept.
    dec.set_transformations(rusty_png::Transformations::EXPAND);
    dec.read_info().map_err(png_err)
}

fn decode_png(data: &[u8], limits: &Limits) -> ImageResult<(DynamicImage, Orientation)> {
    use rusty_png::{BitDepth, ColorType};
    const PNG: ImageFormat = ImageFormat::Png;
    let mut reader = png_reader(data, limits)?;
    let (color, depth) = reader.output_color_type();
    let (width, height) = (reader.info().width, reader.info().height);
    let orientation = orientation_of(reader.info().exif_metadata.as_deref());
    check_limits(limits, width, height, reader.output_buffer_size() as u64)?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let out = reader.next_frame(&mut buf).map_err(png_err)?;
    buf.truncate(out.buffer_size());
    let image = match (color, depth) {
        (ColorType::Grayscale, BitDepth::Eight) => {
            DynamicImage::ImageLuma8(ImageBuffer::<Luma<u8>, _>::from_raw(width, height, buf).ok_or_else(|| bad_size(PNG))?)
        }
        (ColorType::GrayscaleAlpha, BitDepth::Eight) => {
            DynamicImage::ImageLumaA8(ImageBuffer::<LumaA<u8>, _>::from_raw(width, height, buf).ok_or_else(|| bad_size(PNG))?)
        }
        (ColorType::Rgb, BitDepth::Eight) => DynamicImage::ImageRgb8(ImageBuffer::<Rgb<u8>, _>::from_raw(width, height, buf).ok_or_else(|| bad_size(PNG))?),
        (ColorType::Rgba, BitDepth::Eight) => DynamicImage::ImageRgba8(ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, buf).ok_or_else(|| bad_size(PNG))?),
        (color, BitDepth::Sixteen) => {
            // PNG samples are big-endian; image keeps them as native u16.
            let samples: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).collect();
            match color {
                ColorType::Grayscale => DynamicImage::ImageLuma16(ImageBuffer::<Luma<u16>, _>::from_raw(width, height, samples).ok_or_else(|| bad_size(PNG))?),
                ColorType::GrayscaleAlpha => {
                    DynamicImage::ImageLumaA16(ImageBuffer::<LumaA<u16>, _>::from_raw(width, height, samples).ok_or_else(|| bad_size(PNG))?)
                }
                ColorType::Rgb => DynamicImage::ImageRgb16(ImageBuffer::<Rgb<u16>, _>::from_raw(width, height, samples).ok_or_else(|| bad_size(PNG))?),
                ColorType::Rgba => DynamicImage::ImageRgba16(ImageBuffer::<Rgba<u16>, _>::from_raw(width, height, samples).ok_or_else(|| bad_size(PNG))?),
                other => return Err(decoding(PNG, format!("unsupported colour type {other:?}"))),
            }
        }
        (other, depth) => return Err(decoding(PNG, format!("unsupported colour type {other:?} at {depth:?}"))),
    };
    Ok((image, orientation))
}

/// The first frame of a GIF on its full canvas as RGBA (what `image`'s GIF decoder returned):
/// the frame at its offset, transparent black around it, transparent pixels keeping their
/// palette colour with alpha 0.
fn decode_gif(data: &[u8], limits: &Limits) -> ImageResult<DynamicImage> {
    const GIF: ImageFormat = ImageFormat::Gif;
    let mut opts = rusty_gif::DecodeOptions::new();
    opts.set_color_output(rusty_gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(Cursor::new(data)).map_err(gif_err)?;
    let (width, height) = (u32::from(dec.width()), u32::from(dec.height()));
    check_limits(limits, width, height, u64::from(width) * u64::from(height) * 4)?;
    let (cw, ch) = (width as usize, height as usize);
    // The frame's header, then its pixels into a buffer of ours, as image's GifDecoder read them:
    // `read_next_frame` would decode into the decoder's own buffer (one more copy of the picture)
    // under rusty_gif's 50 MB frame cap, which image didn't apply.
    let frame = dec.next_frame_info().map_err(gif_err)?.ok_or_else(|| decoding(GIF, "GIF without a frame"))?;
    let (fl, ft, fw, fh) = (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width), usize::from(frame.height));
    // A frame that is the whole canvas is the picture: it decodes straight into it.
    if (fl, ft, fw, fh) == (0, 0, cw, ch) {
        let mut px = vec![0u8; cw * ch * 4];
        dec.read_into_buffer(&mut px).map_err(gif_err)?;
        return Ok(DynamicImage::ImageRgba8(RgbaImage::from_raw(width, height, px).ok_or_else(|| bad_size(GIF))?));
    }
    // Any other frame decodes into its own buffer, counted with the canvas against the limit.
    let frame_bytes = (fw * fh * 4) as u64;
    if limits.max_alloc.is_some_and(|m| frame_bytes + (cw * ch * 4) as u64 > m) {
        return Err(too_big());
    }
    let mut buffer = vec![0u8; fw * fh * 4];
    dec.read_into_buffer(&mut buffer).map_err(gif_err)?;
    let mut canvas = vec![0u8; cw * ch * 4];
    if fw > 0 {
        for (y, row) in buffer.chunks_exact(fw * 4).enumerate() {
            let cy = ft + y;
            if cy >= ch {
                break;
            }
            let n = fw.min(cw.saturating_sub(fl));
            let at = (cy * cw + fl) * 4;
            if let (Some(dst), Some(src)) = (canvas.get_mut(at..at + n * 4), row.get(..n * 4)) {
                dst.copy_from_slice(src);
            }
        }
    }
    Ok(DynamicImage::ImageRgba8(RgbaImage::from_raw(width, height, canvas).ok_or_else(|| bad_size(GIF))?))
}

/// A WebP (still, or an animation's first frame): RGBA with alpha, RGB without.
fn decode_webp(data: &[u8], limits: &Limits) -> ImageResult<(DynamicImage, Orientation)> {
    const WEBP: ImageFormat = ImageFormat::WebP;
    let mut dec = rusty_webp::WebPDecoder::new(Cursor::new(data)).map_err(webp_err)?;
    let (width, height) = dec.dimensions();
    let alpha = dec.has_alpha();
    let exif = dec.exif_metadata().map_err(webp_err)?;
    let len = dec.output_buffer_size().ok_or_else(too_big)?;
    check_limits(limits, width, height, len as u64)?;
    let mut buf = vec![0u8; len];
    dec.read_image(&mut buf).map_err(webp_err)?;
    let image = if alpha {
        DynamicImage::ImageRgba8(RgbaImage::from_raw(width, height, buf).ok_or_else(|| bad_size(WEBP))?)
    } else {
        DynamicImage::ImageRgb8(ImageBuffer::<Rgb<u8>, _>::from_raw(width, height, buf).ok_or_else(|| bad_size(WEBP))?)
    };
    Ok((image, orientation_of(exif.as_deref())))
}

/// The sample layout of a decoded JPEG.
pub use rusty_jpeg::decode::PixelFormat as JpegFormat;

/// A decoded JPEG: interleaved samples (L8, RGB24, CMYK32 as ink amounts with 0 = no ink, or L16
/// native-endian), its size and its Exif orientation.
pub struct Jpeg {
    pub width: u32,
    pub height: u32,
    pub format: rusty_jpeg::decode::PixelFormat,
    pub pixels: Vec<u8>,
    pub orientation: Orientation,
}

impl Jpeg {
    /// Components per pixel: 1 (grey), 3 (RGB) or 4 (CMYK).
    pub fn components(&self) -> usize {
        match self.format {
            rusty_jpeg::decode::PixelFormat::L8 | rusty_jpeg::decode::PixelFormat::L16 => 1,
            rusty_jpeg::decode::PixelFormat::RGB24 => 3,
            rusty_jpeg::decode::PixelFormat::CMYK32 => 4,
        }
    }

    /// As `image` 0.25 returned a JPEG: grey stays grey, colour (YCbCr, RGB, CMYK, YCCK) is RGB.
    /// CMYK is converted naively, without ICC.
    fn to_dynamic(&self) -> ImageResult<DynamicImage> {
        use rusty_jpeg::decode::PixelFormat;
        const JPEG: ImageFormat = ImageFormat::Jpeg;
        let (w, h) = (self.width, self.height);
        Ok(match self.format {
            PixelFormat::L8 => DynamicImage::ImageLuma8(ImageBuffer::<Luma<u8>, _>::from_raw(w, h, self.pixels.clone()).ok_or_else(|| bad_size(JPEG))?),
            PixelFormat::L16 => {
                let samples: Vec<u16> = self.pixels.as_chunks::<2>().0.iter().map(|&c| u16::from_ne_bytes(c)).collect();
                DynamicImage::ImageLuma16(ImageBuffer::<Luma<u16>, _>::from_raw(w, h, samples).ok_or_else(|| bad_size(JPEG))?)
            }
            PixelFormat::RGB24 => DynamicImage::ImageRgb8(ImageBuffer::<Rgb<u8>, _>::from_raw(w, h, self.pixels.clone()).ok_or_else(|| bad_size(JPEG))?),
            PixelFormat::CMYK32 => {
                let rgb = self
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|&[c, m, y, k]| {
                        let k = 255 - u32::from(k);
                        let f = |ink: u8| ((255 - u32::from(ink)) * k / 255) as u8;
                        [f(c), f(m), f(y)]
                    })
                    .collect();
                DynamicImage::ImageRgb8(ImageBuffer::<Rgb<u8>, _>::from_raw(w, h, rgb).ok_or_else(|| bad_size(JPEG))?)
            }
        })
    }
}

/// Why a JPEG did not decode with rusty_jpeg.
#[derive(Debug)]
pub struct JpegError {
    pub error: ImageError,
    /// rusty_jpeg refused the file (damaged data, a file cut short, a coding it doesn't read), or
    /// recovered it from damage rusty_jpeg 0.4.7 refused (see `jpeg_damage_kept`). zune-jpeg,
    /// which `image` used before, still shows such files, so callers fall back per file
    /// (PhotoCraft's and FilmCraft's house rule): `image` here, [`decode_jpeg_recovered`] in the PDF
    /// reader. Only a picture over the limits is not.
    pub concealable: bool,
}

impl std::fmt::Display for JpegError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

/// Every refusal by rusty_jpeg goes to zune-jpeg, which shows a damaged or cut-short file the way
/// EffectCraft always showed it (FilmCraft's house glue, filmcraft-picture `decode_jpeg`).
fn concealable(_e: &rusty_jpeg::decode::Error) -> bool {
    true
}

/// The header of a JPEG rusty_jpeg reads here, once `read_info` has succeeded: the layouts
/// rusty_jpeg 0.4.7 decoded, plus arithmetic coding at 8 bits (which zune-jpeg doesn't read either,
/// so those files open only now). rusty_jpeg 0.4.14 also decodes 12-bit DCT, wide lossless colour
/// and two-component lossless, but hands their samples over two bytes each, unscaled, where
/// [`Jpeg`] holds 8-bit RGB and CMYK: they are refused here and go to zune-jpeg, as with 0.4.7.
/// Lossless grey over 8 bits stays `L16`, unscaled, as before.
fn jpeg_takes(dec: &rusty_jpeg::decode::Decoder<&[u8]>) -> Result<rusty_jpeg::decode::ImageInfo, rusty_jpeg::decode::Error> {
    use rusty_jpeg::decode::{CodingProcess, Error, UnsupportedFeature};
    let frame = dec.frame_header().ok_or_else(|| Error::Format("JPEG without a frame".into()))?;
    if frame.precision > 8 && (frame.coding_process != CodingProcess::Lossless || frame.components != 1) {
        return Err(Error::Unsupported(UnsupportedFeature::SamplePrecision(frame.precision)));
    }
    dec.info().ok_or(Error::Unsupported(UnsupportedFeature::ComponentCount(frame.components)))
}

/// rusty_jpeg 0.4.9 and later recover every damaged stream, as libjpeg-turbo does, and list what
/// they repaired in `warnings()`. EffectCraft keeps what 0.4.7 did with each file: a scan that ends
/// early and stray bytes between segments were read past without a word, so they stay with
/// rusty_jpeg; a file cut short (0.4.7: `UnexpectedEof`), a bad Huffman or arithmetic code, restart
/// markers out of step, a component with no scan and any warning added later are refused here, and
/// the caller gives the file to zune-jpeg, as it did with 0.4.7 (FilmCraft's rule).
fn jpeg_damage_kept(dec: &rusty_jpeg::decode::Decoder<&[u8]>) -> Result<(), rusty_jpeg::decode::Error> {
    use rusty_jpeg::decode::{Error, Warning};
    match dec.warnings().iter().find(|w| !matches!(w, Warning::SegmentEndedEarly | Warning::ExtraneousBytes)) {
        Some(w) => Err(Error::Format(format!("damaged JPEG: {w}"))),
        None => Ok(()),
    }
}

/// A JPEG's header with rusty_jpeg; `None` when only zune-jpeg can read it (see [`JpegError`]).
fn jpeg_header(data: &[u8]) -> Option<ImageResult<Header>> {
    let mut dec = rusty_jpeg::decode::Decoder::new(data);
    match dec.read_info().and_then(|()| jpeg_takes(&dec)) {
        Ok(info) => {
            let orientation = orientation_of(dec.exif_data());
            Some(Ok(Header { width: u32::from(info.width), height: u32::from(info.height), orientation, has_alpha: false }))
        }
        Err(e) if concealable(&e) => None,
        Err(e) => Some(Err(decoding(ImageFormat::Jpeg, e))),
    }
}

/// Decode a JPEG with rusty_jpeg, refusing it before decoding when a side is over `max_side` (no
/// other limit, as zune-jpeg read them for the PDF reader). A file rusty_jpeg 0.4.7 refused, a file
/// cut short among them, is an error that callers send on ([`JpegError::concealable`]).
pub fn decode_jpeg(data: &[u8], max_side: Option<u32>) -> Result<Jpeg, JpegError> {
    jpeg(data, &Limits::no_limits(), max_side, None, false)
}

/// [`decode_jpeg`] for a file it refused as damaged: rusty_jpeg's own recovery (libjpeg-turbo's:
/// what was lost is grey, or what earlier scans had), with every repair accepted. The PDF reader's
/// DCT images use it where they went to zune-jpeg directly before, which concealed such damage too.
/// The layouts are [`decode_jpeg`]'s (zune-jpeg reads none of the wider ones either). A picture with
/// a side over `max_side` or more than `max_pixels` pixels is refused before decoding, as the PDF
/// reader bounded zune-jpeg.
pub fn decode_jpeg_recovered(data: &[u8], max_side: Option<u32>, max_pixels: Option<u64>) -> Result<Jpeg, JpegError> {
    jpeg(data, &Limits::no_limits(), max_side, max_pixels, true)
}

/// `recover`: accept every repair rusty_jpeg made (see [`decode_jpeg_recovered`]); otherwise only
/// the ones rusty_jpeg 0.4.7 made too ([`jpeg_damage_kept`]).
fn jpeg(data: &[u8], limits: &Limits, max_side: Option<u32>, max_pixels: Option<u64>, recover: bool) -> Result<Jpeg, JpegError> {
    use rusty_jpeg::decode::{Decoder, Error, PixelFormat};
    let fail = |e: Error| JpegError { concealable: concealable(&e), error: decoding(ImageFormat::Jpeg, e) };
    let run = |bytes: &[u8]| -> Result<Jpeg, JpegError> {
        // Not strict: damage is decoded, then judged by `jpeg_damage_kept` (strict mode would also
        // refuse the stray bytes and early scan ends 0.4.7 read).
        let mut dec = Decoder::new(bytes);
        dec.read_info().map_err(fail)?;
        let info = jpeg_takes(&dec).map_err(fail)?;
        let bpp = match info.pixel_format {
            PixelFormat::L8 => 1,
            PixelFormat::L16 => 2,
            PixelFormat::RGB24 => 3,
            PixelFormat::CMYK32 => 4,
        };
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        if max_side.is_some_and(|m| w > m || h > m) || max_pixels.is_some_and(|m| u64::from(w) * u64::from(h) > m) {
            let error = decoding(ImageFormat::Jpeg, format!("a {w}×{h} JPEG is over the size limit"));
            return Err(JpegError { error, concealable: false });
        }
        check_limits(limits, w, h, u64::from(w) * u64::from(h) * bpp).map_err(|error| JpegError { error, concealable: false })?;
        if let Some(max) = limits.max_alloc {
            dec.set_max_decoding_buffer_size(usize::try_from(max).unwrap_or(usize::MAX));
        }
        let pixels = dec.decode().map_err(fail)?;
        if !recover {
            jpeg_damage_kept(&dec).map_err(fail)?;
        }
        let Some(info) = dec.info() else {
            return Err(JpegError { error: decoding(ImageFormat::Jpeg, "JPEG without a frame"), concealable: false });
        };
        let orientation = orientation_of(dec.exif_data());
        Ok(Jpeg { width: u32::from(info.width), height: u32::from(info.height), format: info.pixel_format, pixels, orientation })
    };
    // A file cut short is refused like any other (0.4.7: `UnexpectedEof`; 0.4.14 recovers it and
    // reports `Truncated`): zune-jpeg shows it as before.
    run(data)
}

/// 8-bit RGB as a baseline JPEG at `quality` (1-100), chroma at full resolution (4:4:4), as
/// `image` 0.25's encoder wrote it.
pub fn encode_jpeg_rgb8(width: u32, height: u32, rgb: &[u8], quality: u8) -> Result<Vec<u8>, String> {
    let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err(format!("a {width}×{height} picture is too large for JPEG"));
    };
    if rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
        return Err("pixel buffer does not match the picture's size".into());
    }
    let mut out = Vec::new();
    let mut enc = rusty_jpeg::encode::Encoder::new(&mut out, quality.clamp(1, 100));
    enc.set_sampling_factor(rusty_jpeg::encode::SamplingFactor::R_4_4_4);
    enc.encode(rgb, w, h, rusty_jpeg::encode::ColorType::Rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

/// One frame of an animation: full-canvas straight RGBA and how long it shows, in milliseconds.
pub struct Frame {
    pub image: RgbaImage,
    pub delay_ms: u32,
}

/// The frames of an animated GIF, composited onto its canvas one at a time as `image` 0.25's
/// `GifDecoder::into_frames` did: each frame is full-canvas RGBA, its transparent pixels show the
/// canvas under it, the disposal method applies after the frame is shown, and the GIF's background
/// colour is ignored (transparent black). Frames are decoded only as they are asked for.
pub struct GifFrames<'a> {
    dec: rusty_gif::Decoder<Cursor<&'a [u8]>>,
    width: u32,
    height: u32,
    /// The canvas without the frames that were disposed of.
    canvas: Vec<u8>,
    /// Allocation left after the canvas, under `image::Limits::default()`.
    budget: u64,
    end: bool,
}

impl<'a> GifFrames<'a> {
    /// Open the GIF in `data`; `Err` if its header doesn't read.
    pub fn new(data: &'a [u8]) -> ImageResult<Self> {
        let mut opts = rusty_gif::DecodeOptions::new();
        opts.set_color_output(rusty_gif::ColorOutput::RGBA);
        let dec = opts.read_info(Cursor::new(data)).map_err(gif_err)?;
        let (width, height) = (u32::from(dec.width()), u32::from(dec.height()));
        Ok(GifFrames { dec, width, height, canvas: Vec::new(), budget: 0, end: false })
    }

    /// The canvas size.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

impl Iterator for GifFrames<'_> {
    type Item = ImageResult<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.end {
            return None;
        }
        let canvas_bytes = u64::from(self.width) * u64::from(self.height) * 4;
        if self.canvas.is_empty() && canvas_bytes > 0 {
            // The canvas counts against image's default 512 MiB allocation limit for good.
            let Some(budget) = Limits::default().max_alloc.unwrap_or(u64::MAX).checked_sub(canvas_bytes) else {
                self.end = true;
                return Some(Err(too_big()));
            };
            self.budget = budget;
            self.canvas = vec![0; canvas_bytes as usize];
        }
        // A file cut short ends the frames; any other error is reported for this frame.
        let failed = |end: &mut bool, e: rusty_gif::DecodingError| {
            if matches!(&e, rusty_gif::DecodingError::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof) {
                *end = true;
            }
            Some(Err(gif_err(e)))
        };
        // The frame's header, checked against the budget before its pixels are decoded into a
        // buffer of ours, as image's GifDecoder did (`read_next_frame` would decode into the
        // decoder's own buffer under rusty_gif's 50 MB frame cap, which image didn't apply).
        let frame = match self.dec.next_frame_info() {
            Ok(Some(f)) => f,
            Ok(None) => return None,
            Err(e) => return failed(&mut self.end, e),
        };
        let (cw, ch) = (self.width as usize, self.height as usize);
        let (fl, ft, fw, fh) = (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width), usize::from(frame.height));
        let delay_ms = u32::from(frame.delay) * 10;
        let dispose = frame.dispose;
        let frame_bytes = (fw * fh * 4) as u64;
        let full = (fl, ft, fw, fh) == (0, 0, cw, ch);
        if frame_bytes > self.budget || (!full && frame_bytes + canvas_bytes > self.budget) {
            return Some(Err(too_big()));
        }
        let mut pixels = vec![0u8; fw * fh * 4];
        if let Err(e) = self.dec.read_into_buffer(&mut pixels) {
            return failed(&mut self.end, e);
        }
        let mut out = self.canvas.clone();
        for y in 0..fh {
            let cy = ft + y;
            if cy >= ch {
                break;
            }
            for x in 0..fw {
                let cx = fl + x;
                if cx >= cw {
                    break;
                }
                let s = (y * fw + x) * 4;
                let d = (cy * cw + cx) * 4;
                let (Some(src), Some(prev)) = (pixels.get(s..s + 4), self.canvas.get(d..d + 4)) else { continue };
                let mut px = [src[0], src[1], src[2], src[3]];
                if px[3] == 0 {
                    px.copy_from_slice(prev);
                }
                if let Some(o) = out.get_mut(d..d + 4) {
                    o.copy_from_slice(&px);
                }
                let keep = match dispose {
                    rusty_gif::DisposalMethod::Any | rusty_gif::DisposalMethod::Keep => Some(px),
                    rusty_gif::DisposalMethod::Background => Some([0, 0, 0, 0]),
                    rusty_gif::DisposalMethod::Previous => None,
                };
                if let (Some(k), Some(c)) = (keep, self.canvas.get_mut(d..d + 4)) {
                    c.copy_from_slice(&k);
                }
            }
        }
        let image = RgbaImage::from_raw(self.width, self.height, out)?;
        Some(Ok(Frame { image, delay_ms }))
    }
}

/// The frame delays of a GIF in hundredths of a second, read from the frame headers without
/// decoding the pixels, with its canvas size; at most `max` frames. A damaged tail ends the list.
pub fn gif_delays(data: &[u8], max: usize) -> Option<(u32, u32, Vec<u16>)> {
    let mut dec = rusty_gif::DecodeOptions::new().read_info(Cursor::new(data)).ok()?;
    let (width, height) = (u32::from(dec.width()), u32::from(dec.height()));
    let mut delays = Vec::new();
    while delays.len() < max {
        match dec.next_frame_info() {
            Ok(Some(f)) => delays.push(f.delay),
            _ => break,
        }
    }
    Some((width, height, delays))
}

/// The frames of an animated WebP as `image` 0.25's `WebPDecoder::into_frames` gave them: each one
/// composited onto the full canvas by `rusty_webp`, as RGBA, with its delay in milliseconds. A still
/// WebP has none.
pub struct WebPFrames<'a> {
    dec: rusty_webp::WebPDecoder<Cursor<&'a [u8]>>,
    current: u32,
}

impl<'a> WebPFrames<'a> {
    /// Open the WebP in `data`; `Err` if its header doesn't read.
    pub fn new(data: &'a [u8]) -> ImageResult<Self> {
        let dec = rusty_webp::WebPDecoder::new(Cursor::new(data)).map_err(webp_err)?;
        Ok(WebPFrames { dec, current: 0 })
    }
}

impl Iterator for WebPFrames<'_> {
    type Item = ImageResult<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.current == self.dec.num_frames() {
            return None;
        }
        self.current += 1;
        let (width, height) = self.dec.dimensions();
        let channels = if self.dec.has_alpha() { 4 } else { 3 };
        let len = u64::from(width) * u64::from(height) * channels;
        let Ok(len) = usize::try_from(len) else { return Some(Err(too_big())) };
        let mut buf = vec![0u8; len];
        let delay_ms = match self.dec.read_frame(&mut buf) {
            Ok(d) => d,
            Err(rusty_webp::DecodingError::NoMoreFrames) => return None,
            Err(e) => return Some(Err(webp_err(e))),
        };
        let rgba = if channels == 4 { buf } else { buf.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect() };
        let image = RgbaImage::from_raw(width, height, rgba)?;
        Some(Ok(Frame { image, delay_ms }))
    }
}

/// Writes `pixels` (laid out as `image` lays out `color`: 16-bit samples native-endian) as a PNG
/// with the settings `image` 0.25 used by default (fast deflate, adaptive filter). 8- and 16-bit
/// grey, grey+alpha, RGB and RGBA, as `image`'s PNG encoder accepted.
pub fn write_png<W: Write>(w: W, width: u32, height: u32, color: ExtendedColorType, pixels: &[u8]) -> Result<(), String> {
    use rusty_png::{BitDepth, ColorType};
    let (ct, depth) = match color {
        ExtendedColorType::L8 => (ColorType::Grayscale, BitDepth::Eight),
        ExtendedColorType::La8 => (ColorType::GrayscaleAlpha, BitDepth::Eight),
        ExtendedColorType::Rgb8 => (ColorType::Rgb, BitDepth::Eight),
        ExtendedColorType::Rgba8 => (ColorType::Rgba, BitDepth::Eight),
        ExtendedColorType::L16 => (ColorType::Grayscale, BitDepth::Sixteen),
        ExtendedColorType::La16 => (ColorType::GrayscaleAlpha, BitDepth::Sixteen),
        ExtendedColorType::Rgb16 => (ColorType::Rgb, BitDepth::Sixteen),
        ExtendedColorType::Rgba16 => (ColorType::Rgba, BitDepth::Sixteen),
        other => return Err(format!("a {other:?} picture can't be written as PNG")),
    };
    let expected = u64::from(width) * u64::from(height) * u64::from(color.bits_per_pixel()) / 8;
    if pixels.len() as u64 != expected {
        return Err("pixel buffer does not match the picture's size".into());
    }
    let mut enc = rusty_png::Encoder::new(w, width, height);
    enc.set_color(ct);
    enc.set_depth(depth);
    enc.set_compression(rusty_png::Compression::Fast);
    enc.set_adaptive_filter(rusty_png::AdaptiveFilterType::Adaptive);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    if depth == BitDepth::Sixteen {
        // PNG samples are big-endian.
        let be: Vec<u8> = pixels.as_chunks::<2>().0.iter().flat_map(|&c| u16::from_ne_bytes(c).to_be_bytes()).collect();
        writer.write_image_data(&be).map_err(|e| e.to_string())?;
    } else {
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())
}

/// Straight 8-bit RGBA as PNG bytes.
pub fn encode_png_rgba8(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    write_png(&mut out, width, height, ExtendedColorType::Rgba8, pixels)?;
    Ok(out)
}

/// `img` as PNG bytes (what `DynamicImage::write_to(.., ImageFormat::Png)` produced).
pub fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    write_png(&mut out, img.width(), img.height(), img.color().into(), img.as_bytes())?;
    Ok(out)
}

#[cfg(test)]
mod tests;
