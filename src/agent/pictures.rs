//! Pictures an agent sent, decoded (OpenSpec change `agents-sent-files`,
//! design decisions 7 and 9): bytes that may be anyone's in, the pixels a
//! thumbnail or the image view draws out.
//!
//! The bytes were made to look like a picture by a program that may mean
//! harm, and the decoders run inside Brindle, so:
//!
//! - It never runs on the UI thread. [`draw`] is slow, and only the
//!   background executor calls it. One picture is decoded at a time in the
//!   whole app, so the bounds below hold however many zones ask: a zone waits
//!   for the [`Turn`] in a task of its own, which holds no thread and leaves
//!   the line when its picture isn't wanted any more.
//! - Only PNG, JPEG, GIF, and WebP are decoded, by what the bytes say, and
//!   only when that is the type the server found.
//! - What decoding takes is worked out from the bytes and refused past
//!   [`MEMORY`] before a decoder is asked for a pixel: the output, and what
//!   each decoder is known to hold beside it. A header that says one size and
//!   data that says another are refused, not believed.
//! - Only the first frame of an animation is decoded.
//! - A decoder's panic is a picture that can't be drawn.
//!
//! This is the one module that names `image`.

use std::io::Cursor;
use std::sync::Arc;

use futures::lock::{Mutex, OwnedMutexGuard};
use gpui::{App, Global, RenderImage};
use image::codecs::{gif::GifDecoder, jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder};
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder, ImageError, Limits};

use crate::agent::model::pictures::scaled;
use crate::agent::transcript::{ImageType, MAX_PICTURE_PIXELS, Picture, image_size, image_type};

/// The most memory a decoder takes, its output included. Scaling that down
/// happens after the decoder's own is gone, and takes at most 128 MiB more (4,096
/// pixels each way, of 8 bytes).
pub const MEMORY: u64 = 256 * 1024 * 1024;

/// What of [`MEMORY`] a PNG's colour profile and other extra data may take.
const EXTRAS: u64 = 16 * 1024 * 1024;

/// Why a picture can't be drawn. The person reads one thing for all of them;
/// the log has which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undrawable {
    /// It isn't what the server found it to be.
    Another,
    /// Decoding it would take more than [`MEMORY`].
    TooLarge,
    /// Its bytes are cut short, or wrong.
    Damaged(String),
    /// Its decoder failed in a way it shouldn't.
    Panicked,
}

/// The app's one line for decoding a picture, whatever the number of zones:
/// what each may take is bounded, so what all of them take is too.
#[derive(Clone, Default)]
pub struct DecodeLine(Arc<Mutex<()>>);

impl Global for DecodeLine {}

/// The right to decode a picture, one at a time.
pub struct Turn(#[expect(dead_code, reason = "held, and let go when it is dropped")] OwnedMutexGuard<()>);

impl DecodeLine {
    pub fn of(cx: &mut App) -> Self {
        cx.default_global::<Self>().clone()
    }

    /// Waits for the turn. A wait that is dropped leaves the line.
    pub async fn turn(self) -> Turn {
        Turn(self.0.lock_owned().await)
    }
}

/// Decodes the bytes of `pieces`, one after another, as `picture`, and scales
/// it so that no edge is over `edge` pixels; one that is smaller stays as it
/// is. Slow: for the background executor alone. The turn goes on once it is
/// over.
pub fn draw(_turn: Turn, pieces: Vec<Vec<u8>>, picture: Picture, edge: u32) -> Result<Arc<RenderImage>, Undrawable> {
    let mut bytes = Vec::new();
    let length = pieces.iter().map(Vec::len).sum();
    bytes.try_reserve_exact(length).map_err(|_| Undrawable::TooLarge)?;
    // Each piece goes as it is copied.
    for piece in pieces {
        bytes.extend_from_slice(&piece);
    }
    let image = guarded(|| decode(&bytes, picture, edge))?;
    let mut pixels = image.into_rgba8();
    // GPUI draws BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

/// `decode`'s answer, or that it panicked. Nothing of a decoder is used after
/// it did.
fn guarded<T>(decode: impl FnOnce() -> Result<T, Undrawable>) -> Result<T, Undrawable> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(decode)).unwrap_or(Err(Undrawable::Panicked))
}

fn failed(error: ImageError) -> Undrawable {
    match error {
        ImageError::Limits(_) => Undrawable::TooLarge,
        ImageError::Decoding(_) | ImageError::Encoding(_) | ImageError::Parameter(_) | ImageError::Unsupported(_) | ImageError::IoError(_) => {
            Undrawable::Damaged(error.to_string())
        }
    }
}

fn decode(bytes: &[u8], picture: Picture, edge: u32) -> Result<DynamicImage, Undrawable> {
    let (width, height) = (picture.width(), picture.height());
    if image_type(bytes) != Some(picture.kind()) || image_size(bytes) != Some((width, height)) {
        return Err(Undrawable::Another);
    }
    let input = Cursor::new(bytes);
    match picture.kind() {
        ImageType::Png => {
            // Two rows are held beside the output, of at most 8 bytes a pixel.
            let rows = u64::from(width) * 8 * 2;
            let mut limits = Limits::default();
            limits.max_alloc = Some(EXTRAS + rows);
            pixels(PngDecoder::with_limits(input, limits).map_err(failed)?, picture, EXTRAS + rows, true, edge)
        }
        ImageType::Jpeg => {
            let held = jpeg_held(bytes).ok_or_else(|| Undrawable::Damaged("no scan".into()))?;
            pixels(JpegDecoder::new(input).map_err(failed)?, picture, held, true, edge)
        }
        // Its one more buffer, the first frame's, is counted against what is
        // left when it is known.
        ImageType::Gif => pixels(GifDecoder::new(input).map_err(failed)?, picture, 0, false, edge),
        ImageType::Webp => {
            let held = webp_held(bytes, width, height)?;
            // Its reader takes the length a chunk claims before it reads one,
            // so which way up it is, is asked only of one that is all there.
            pixels(WebPDecoder::new(input).map_err(failed)?, picture, held.bytes, held.whole, edge)
        }
    }
}

/// The first frame of `decoder`, which holds `held` bytes beside its output,
/// scaled and the right way up.
fn pixels(mut decoder: impl ImageDecoder, picture: Picture, held: u64, turned: bool, edge: u32) -> Result<DynamicImage, Undrawable> {
    let (width, height) = decoder.dimensions();
    if (width, height) != (picture.width(), picture.height()) || u64::from(width) * u64::from(height) > MAX_PICTURE_PIXELS {
        return Err(Undrawable::Another);
    }
    let left = MEMORY.checked_sub(decoder.total_bytes().saturating_add(held)).ok_or(Undrawable::TooLarge)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(left);
    decoder.set_limits(limits).map_err(failed)?;
    let orientation = if turned { decoder.orientation().unwrap_or(Orientation::NoTransforms) } else { Orientation::NoTransforms };
    let mut image = DynamicImage::from_decoder(decoder).map_err(failed)?;
    let (small_width, small_height) = scaled(width, height, edge);
    if (small_width, small_height) != (width, height) {
        image = image.thumbnail_exact(small_width, small_height);
    }
    image.apply_orientation(orientation);
    Ok(image)
}

/// What a JPEG's decoder holds beside its output: every coefficient of the
/// image, at two bytes each, when its colours or its detail come in more than
/// one scan. None when no scan follows its frame.
fn jpeg_held(bytes: &[u8]) -> Option<u64> {
    let be16 = |at: usize| Some(u64::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?])));
    let mut frame = None;
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        match marker {
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                let (height, width, colours) = (be16(at + 5)?, be16(at + 7)?, usize::from(*bytes.get(at + 9)?));
                let sampling: Option<Vec<(u64, u64)>> = (0..colours)
                    .map(|colour| bytes.get(at + 11 + 3 * colour).map(|both| (u64::from(both >> 4), u64::from(both & 15))))
                    .collect();
                let sampling = sampling?;
                let across = sampling.iter().map(|(across, _)| *across).max()?.max(1);
                let down = sampling.iter().map(|(_, down)| *down).max()?.max(1);
                let units = width.div_ceil(8 * across) * height.div_ceil(8 * down);
                let blocks: u64 = sampling.iter().map(|(across, down)| units * across * down).sum();
                frame = Some((blocks * 64 * 2, colours, !matches!(marker, 0xc0 | 0xc1)));
                at += 2 + be16(at + 2)? as usize;
            }
            // The first scan.
            0xda => {
                let (all, colours, progressive) = frame?;
                let in_scan = usize::from(*bytes.get(at + 4)?);
                return Some(if progressive || in_scan < colours { all } else { 0 });
            }
            0xff => at += 1,
            0x01 | 0xd0..=0xd7 => at += 2,
            _ => at += 2 + be16(at + 2)? as usize,
        }
    }
}

/// What the code tables of a lossless WebP take at most, for each byte of its
/// data (`image-webp` 0.2.5, `lossless/decoder`). It builds every table of a
/// picture before it draws a pixel, up to 65,536 groups of five, whatever the
/// picture's size, so nothing in the header bounds them but the length. For
/// each bit of data, a table takes at most:
///
/// - 93 bytes, when all its symbols have one length: 2,048 of 11 bits each are
///   said in 66 bits, and take 2 KiB for the first 10 bits and 4 for the rest.
/// - 43 bytes, when they don't: 2 KiB for the 51 bits that any such table
///   starts with, then at most 4 bytes for each of the 32 entries of 6
///   symbols, which 3 bits say.
/// - 21 bytes for the table's own place in its group, of the 4 bits that the
///   smallest is said in; with a larger one that is 2.
///
/// The first was measured: 672 KB of such data take 440 MB.
const TABLES: u64 = 96 * 8;

/// What a lossless WebP's decoder holds for `data` beside its pixels.
fn tables(data: &[u8]) -> u64 {
    data.len() as u64 * TABLES
}

/// What the transparency of a lossy WebP, `data`, takes as [`tables`]: it is
/// lossless data after a byte that says so, or the plain values.
fn alpha_tables(data: &[u8]) -> u64 {
    match data.first() {
        Some(says) if says & 3 == 1 => tables(data),
        Some(_) | None => 0,
    }
}

struct WebpHeld {
    bytes: u64,
    /// Whether each chunk ends inside the file.
    whole: bool,
}

/// What a WebP's decoder holds beside its output, for an image of `width` by
/// `height`: by the kind of data its chunks hold. A chunk of data whose own
/// size is another than the image's or its frame's is refused: its decoder
/// takes memory by it. So a lossless one of more than about 340 KiB is over
/// [`MEMORY`], whatever it shows.
fn webp_held(bytes: &[u8], width: u32, height: u32) -> Result<WebpHeld, Undrawable> {
    let pixels = u64::from(width) * u64::from(height);
    let mut held = WebpHeld { bytes: 0, whole: true };
    // The decoder's tables go once a picture is read, and only one of the
    // chunks of a kind is read.
    let mut most_tables = 0;
    let mut alpha = false;
    let mut animated = false;
    let mut at = 12;
    while let Some(chunk) = Chunk::at(bytes, at) {
        held.whole &= chunk.whole;
        match chunk.kind {
            b"ANMF" => {
                animated = true;
                let le24 = |at: usize| Some(u32::from_le_bytes([*chunk.data.get(at)?, *chunk.data.get(at + 1)?, *chunk.data.get(at + 2)?, 0]));
                let size = le24(6).zip(le24(9)).map(|(width, height)| (width + 1, height + 1));
                let mut inner = 16;
                while let Some(part) = Chunk::at(chunk.data, inner) {
                    if part.kind == b"VP8 " && part.lossy_size() != size {
                        return Err(Undrawable::Another);
                    }
                    most_tables = most_tables.max(match part.kind {
                        b"VP8L" => tables(part.data),
                        b"ALPH" => alpha_tables(part.data),
                        _ => 0,
                    });
                    inner = part.next;
                }
            }
            b"VP8 " if chunk.lossy_size() != Some((width, height)) => return Err(Undrawable::Another),
            // Planes of 1.5 bytes a pixel, in blocks of 16.
            b"VP8 " => held.bytes = held.bytes.max(u64::from(width).next_multiple_of(16) * u64::from(height).next_multiple_of(16) * 3 / 2),
            // Its own picture, and a byte a pixel for the small pictures that
            // say how to turn it into the shown one.
            b"VP8L" => {
                held.bytes = held.bytes.max(pixels * 5);
                most_tables = most_tables.max(tables(chunk.data));
            }
            b"ALPH" => {
                alpha = true;
                most_tables = most_tables.max(alpha_tables(chunk.data));
            }
            _ => {}
        }
        at = chunk.next;
    }
    if alpha {
        // Its own picture, the small ones, and one byte a pixel of it.
        held.bytes += pixels * 6;
    }
    if animated {
        // The canvas, and the frame: its planes, its alpha, and its colours.
        held.bytes += pixels * 4 + pixels * 12;
    }
    held.bytes = held.bytes.saturating_add(most_tables);
    Ok(held)
}

/// A chunk of a WebP file.
struct Chunk<'a> {
    kind: &'a [u8],
    /// Its bytes, as far as they are there.
    data: &'a [u8],
    whole: bool,
    /// Where the next one starts.
    next: usize,
}

impl<'a> Chunk<'a> {
    fn at(bytes: &'a [u8], at: usize) -> Option<Self> {
        let header = bytes.get(at..at.checked_add(8)?)?;
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let rest = &bytes[at + 8..];
        let data = &rest[..size.min(rest.len())];
        Some(Self { kind: &header[..4], data, whole: size <= rest.len(), next: (at + 8).checked_add(size.checked_add(size % 2)?)? })
    }

    /// The size that lossy data says it has.
    fn lossy_size(&self) -> Option<(u32, u32)> {
        let le16 = |at: usize| Some(u32::from(u16::from_le_bytes([*self.data.get(at)?, *self.data.get(at + 1)?]) & 0x3fff));
        Some((le16(6)?, le16(8)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::model::pictures::{IMAGE_EDGE, THUMBNAIL_EDGE};
    use image::codecs::gif::GifEncoder;
    use image::{ImageFormat, Rgba, RgbaImage};

    const RED: Rgba<u8> = Rgba([200, 10, 20, 255]);
    const BLUE: Rgba<u8> = Rgba([10, 20, 200, 255]);

    /// [`super::draw`], each at its turn of a line of its own.
    fn draw(pieces: Vec<Vec<u8>>, picture: Picture, edge: u32) -> Result<Arc<RenderImage>, Undrawable> {
        super::draw(futures::executor::block_on(DecodeLine::default().turn()), pieces, picture, edge)
    }

    fn encoded(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, RED));
        // A JPEG has no alpha.
        let image = if format == ImageFormat::Jpeg { DynamicImage::ImageRgb8(image.into_rgb8()) } else { image };
        image.write_to(&mut Cursor::new(&mut bytes), format).unwrap();
        bytes
    }

    fn picture(bytes: &[u8]) -> Picture {
        let (width, height) = image_size(bytes).expect("a size");
        Picture::new(image_type(bytes).expect("a type"), width, height).expect("within the bounds")
    }

    /// The size drawn, and the first pixel, as RGBA.
    fn drawn(bytes: &[u8], picture: Picture, edge: u32) -> Result<((i32, i32), [u8; 4]), Undrawable> {
        // In pieces, as they come.
        let pieces = bytes.chunks(1000).map(<[u8]>::to_vec).collect();
        let image = draw(pieces, picture, edge)?;
        let size = image.size(0);
        let pixel = image.as_bytes(0).expect("one frame");
        assert_eq!(image.frame_count(), 1);
        Ok(((size.width.0, size.height.0), [pixel[2], pixel[1], pixel[0], pixel[3]]))
    }

    const FORMATS: [ImageFormat; 4] = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP];

    #[test]
    fn each_type_is_drawn_and_scaled_to_the_edge() {
        for format in FORMATS {
            let bytes = encoded(format, 600, 300);
            let ((width, height), pixel) = drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE).unwrap();
            assert_eq!((width, height), (264, 132), "{format:?}");
            assert!(pixel.iter().zip(RED.0).all(|(is, was)| is.abs_diff(was) < 12), "{format:?}: {pixel:?}");
            // Whole, it keeps its own size: never enlarged.
            assert_eq!(drawn(&bytes, picture(&bytes), IMAGE_EDGE).unwrap().0, (600, 300), "{format:?}");
        }
        let line = encoded(ImageFormat::Png, 5000, 1);
        assert_eq!(drawn(&line, picture(&line), THUMBNAIL_EDGE).unwrap().0, (264, 1));
        assert_eq!(drawn(&line, picture(&line), IMAGE_EDGE).unwrap().0, (4096, 1), "what a graphics card takes");
    }

    /// The spec's first frame of an animated one.
    #[test]
    fn an_animation_shows_its_first_frame() {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        for colour in [RED, BLUE, BLUE] {
            encoder.encode_frame(Frame::new(RgbaImage::from_pixel(20, 10, colour))).unwrap();
        }
        drop(encoder);
        let ((width, height), pixel) = drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE).unwrap();
        assert_eq!((width, height), (20, 10));
        assert!(pixel[0] > 150 && pixel[2] < 60, "red: {pixel:?}");
    }

    /// The spec's "Damaged bytes": wherever a picture is cut, and whatever
    /// byte of it is another, it is drawn or it isn't, and nothing else
    /// happens.
    #[test]
    fn damaged_bytes_never_do_more_than_fail() {
        for format in FORMATS {
            let whole = encoded(format, 40, 30);
            let picture = picture(&whole);
            for cut in 0..whole.len().min(300) {
                draw(vec![whole[..cut].to_vec()], picture, THUMBNAIL_EDGE).ok();
            }
            let mut seed = 0x9e37_79b9_7f4a_7c15u64;
            for _ in 0..3000 {
                let mut bytes = whole.clone();
                for _ in 0..3 {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let at = (seed >> 8) as usize % bytes.len();
                    bytes[at] = seed as u8;
                }
                draw(vec![bytes], picture, THUMBNAIL_EDGE).ok();
            }
        }
        let png = encoded(ImageFormat::Png, 40, 30);
        let cut = draw(vec![png[..png.len() / 2].to_vec()], picture(&png), THUMBNAIL_EDGE);
        assert!(matches!(cut, Err(Undrawable::Damaged(_))), "{cut:?}");
        assert!(matches!(draw(Vec::new(), picture(&png), THUMBNAIL_EDGE), Err(Undrawable::Another)));
    }

    #[test]
    fn a_decoders_panic_is_a_picture_that_cant_be_drawn() {
        assert_eq!(guarded::<()>(|| panic!("a decoder's bug")), Err(Undrawable::Panicked));
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }

    /// What the server said of it is checked against the bytes, whoever is
    /// wrong.
    #[test]
    fn a_picture_that_is_another_than_the_server_said_is_refused() {
        let png = encoded(ImageFormat::Png, 40, 30);
        for said in [Picture::new(ImageType::Jpeg, 40, 30), Picture::new(ImageType::Png, 30, 40), Picture::new(ImageType::Png, 1, 1)] {
            assert_eq!(drawn(&png, said.unwrap(), THUMBNAIL_EDGE), Err(Undrawable::Another));
        }
        let script = b"#!/bin/sh\n".to_vec();
        assert_eq!(drawn(&script, Picture::new(ImageType::Png, 40, 30).unwrap(), THUMBNAIL_EDGE), Err(Undrawable::Another));
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec();
        assert_eq!(drawn(&svg, Picture::new(ImageType::Png, 40, 30).unwrap(), THUMBNAIL_EDGE), Err(Undrawable::Another));
    }

    /// A PNG's header of `width` by `height`, 16 bits a channel with alpha,
    /// and little after it.
    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut chunk = b"IHDR".to_vec();
        chunk.extend_from_slice(&width.to_be_bytes());
        chunk.extend_from_slice(&height.to_be_bytes());
        chunk.extend_from_slice(&[16, 6, 0, 0, 0]);
        let crc = chunk.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 })
        });
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0d".to_vec();
        bytes.extend_from_slice(&chunk);
        bytes.extend_from_slice(&(!crc).to_be_bytes());
        bytes.extend_from_slice(b"\0\0\0\0IDAT\x35\xaf\x06\x1e");
        bytes
    }

    /// Headers that claim a lot are refused for it, before any pixel's memory
    /// is taken: each of these would be 400 MB or more, and is refused as too
    /// large and not as cut short.
    #[test]
    fn a_header_that_claims_too_much_is_refused_before_decoding() {
        for (width, height) in [(50_000_000, 1), (1, 50_000_000), (7_000, 7_000)] {
            let bytes = png_header(width, height);
            assert_eq!(drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE), Err(Undrawable::TooLarge), "{width} by {height}");
        }
        assert_eq!(Picture::new(ImageType::Png, 60_000, 60_000), None, "the server's own bound, checked where it is read");
    }

    fn jpeg_header(frame: u8, side: u16, sampling: u8, in_scan: u8) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8, 0xff, frame, 0, 17, 8];
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&[3, 1, sampling, 0, 2, 0x11, 0, 3, 0x11, 0]);
        bytes.extend_from_slice(&[0xff, 0xda, 0, 6 + 2 * in_scan, in_scan]);
        bytes.extend((1..=in_scan).flat_map(|colour| [colour, 0]));
        bytes.extend_from_slice(&[0, 63, 0]);
        bytes
    }

    /// A JPEG in several scans holds all of its coefficients at once, which
    /// no limit of the decoder's own counts.
    #[test]
    fn a_jpeg_in_scans_is_counted_whole() {
        assert_eq!(jpeg_held(&jpeg_header(0xc0, 800, 0x11, 3)), Some(0), "one scan: a row at a time");
        assert_eq!(jpeg_held(&jpeg_header(0xc0, 800, 0x11, 1)), Some(800 * 800 * 3 * 2));
        assert_eq!(jpeg_held(&jpeg_header(0xc2, 800, 0x11, 3)), Some(800 * 800 * 3 * 2));
        assert_eq!(jpeg_held(&jpeg_header(0xc2, 800, 0x22, 3)), Some(800 * 800 * 3), "a quarter of the colour");
        assert_eq!(jpeg_held(&jpeg_header(0xc2, 800, 0x22, 3)[..12]), None);
        let bytes = jpeg_header(0xc2, 7000, 0x11, 3);
        assert_eq!(drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        let real = encoded(ImageFormat::Jpeg, 64, 64);
        assert_eq!(jpeg_held(&real), Some(0));
    }

    fn riff(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        for (kind, data) in chunks {
            bytes.extend_from_slice(*kind);
            bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            bytes.extend_from_slice(data);
            bytes.extend(std::iter::repeat_n(0, data.len() % 2));
        }
        let length = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&length.to_le_bytes());
        bytes
    }

    fn canvas(side: u32, flags: u8) -> [u8; 10] {
        let [a, b, c, _] = (side - 1).to_le_bytes();
        [flags, 0, 0, 0, a, b, c, a, b, c]
    }

    /// Lossy data that says it is `side` by `side`.
    fn lossy(side: u16) -> Vec<u8> {
        let mut data = b"\x10\0\0\x9d\x01\x2a".to_vec();
        data.extend_from_slice(&side.to_le_bytes());
        data.extend_from_slice(&side.to_le_bytes());
        data.extend_from_slice(&[0; 16]);
        data
    }

    /// A small canvas over data that says it is enormous, for which the
    /// decoder would take 400 MB: still, and in an animation's frame.
    #[test]
    fn a_webp_whose_data_is_larger_than_its_canvas_is_refused() {
        let still = riff(&[(b"VP8X", &canvas(10, 0)), (b"VP8 ", &lossy(16383))]);
        assert_eq!(drawn(&still, picture(&still), THUMBNAIL_EDGE), Err(Undrawable::Another));
        let mut frame = vec![0, 0, 0, 0, 0, 0, 9, 0, 0, 9, 0, 0, 0, 0, 0, 0];
        frame.extend_from_slice(b"VP8 ");
        let data = lossy(16383);
        frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
        frame.extend_from_slice(&data);
        let moving = riff(&[(b"VP8X", &canvas(10, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &frame)]);
        assert_eq!(drawn(&moving, picture(&moving), THUMBNAIL_EDGE), Err(Undrawable::Another));
    }

    /// What each kind of WebP holds is counted, and one whose chunk claims
    /// more than the file has isn't asked for its extra data.
    #[test]
    fn a_webp_is_counted_by_its_kind() {
        let held = |bytes: &[u8], side: u32| webp_held(bytes, side, side).map(|held| (held.bytes, held.whole));
        let megapixel = 1024 * 1024;
        assert_eq!(held(&riff(&[(b"VP8 ", &lossy(1024))]), 1024), Ok((megapixel * 3 / 2, true)));
        assert_eq!(held(&riff(&[(b"VP8L", &[0x2f])]), 1024), Ok((megapixel * 5 + TABLES, true)));
        let alpha = riff(&[(b"VP8X", &canvas(1024, 16)), (b"ALPH", &[1]), (b"VP8 ", &lossy(1024))]);
        assert_eq!(held(&alpha, 1024), Ok((megapixel * 15 / 2 + TABLES, true)));
        let mut claims = encoded(ImageFormat::WebP, 16, 16);
        claims.extend_from_slice(b"EXIF\xff\xff\xff\xff");
        assert!(matches!(held(&claims, 16), Ok((_, false))));
        assert!(drawn(&claims, picture(&claims), THUMBNAIL_EDGE).is_ok(), "the picture itself is whole");
        let large = riff(&[(b"VP8X", &canvas(7000, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &[0; 32])]);
        assert_eq!(drawn(&large, picture(&large), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
    }

    /// Bits as lossless WebP data has them, the lowest first.
    #[derive(Default)]
    struct Bits {
        bytes: Vec<u8>,
        used: usize,
    }

    impl Bits {
        fn put(&mut self, value: u64, count: usize) {
            for bit in 0..count {
                if self.used.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                if let Some(last) = self.bytes.last_mut() {
                    *last |= (((value >> bit) & 1) as u8) << (self.used % 8);
                }
                self.used += 1;
            }
        }

        /// A code of one symbol, which takes no table.
        fn single(&mut self, symbol: u64) {
            self.put(0b101, 3);
            self.put(symbol, 8);
        }

        /// The code that takes the most for its bits: 2,048 symbols of 11
        /// bits each, said in 66 bits.
        fn flat(&mut self) {
            self.put(0, 1);
            self.put(11, 4);
            self.put(0, 3 * 14);
            self.put(1, 3);
            self.put(1, 1);
            self.put(5, 3);
            self.put(2046, 12);
        }
    }

    /// Lossless data of 16 by 16 pixels whose `groups` of code tables take
    /// as much as they can.
    fn full_of_tables(groups: u32) -> Vec<u8> {
        let mut bits = Bits::default();
        bits.put(0x2f, 8);
        bits.put(15, 14);
        bits.put(15, 14);
        bits.put(0, 4);
        // No transform; a cache of 2,048 colours; a picture of which group
        // each 4 by 4 pixels take, all of it the last one.
        bits.put(0, 1);
        bits.put(1 | (11 << 1), 5);
        bits.put(1, 1);
        bits.put(0, 3);
        bits.put(0, 1);
        bits.single(u64::from(groups - 1) & 0xff);
        bits.single(u64::from(groups - 1) >> 8);
        for _ in 0..3 {
            bits.put(1, 4);
        }
        for _ in 0..groups {
            bits.flat();
            for _ in 0..4 {
                bits.put(1, 4);
            }
        }
        for _ in 0..256 {
            bits.put(0, 11);
        }
        bits.bytes
    }

    /// Lossless data that is small and takes a lot: at 672 KB these tables
    /// were measured to take 440 MB. It is refused before a decoder sees it,
    /// wherever in the file it is, and one whose tables fit is drawn.
    #[test]
    fn a_lossless_webp_is_counted_with_the_code_tables_it_may_hold() {
        let full = full_of_tables(65_536);
        assert!(full.len() < 700_000);
        let still = riff(&[(b"VP8L", &full)]);
        assert_eq!(drawn(&still, picture(&still), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        // The transparency of a lossy picture is lossless data of its own.
        let mut alpha = vec![1];
        alpha.extend_from_slice(&full);
        let transparent = riff(&[(b"VP8X", &canvas(16, 16)), (b"ALPH", &alpha), (b"VP8 ", &lossy(16))]);
        assert_eq!(drawn(&transparent, picture(&transparent), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        let mut frame = vec![0, 0, 0, 0, 0, 0, 15, 0, 0, 15, 0, 0, 0, 0, 0, 0];
        frame.extend_from_slice(&riff(&[(b"VP8L", &full)])[12..]);
        let moving = riff(&[(b"VP8X", &canvas(16, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &frame)]);
        assert_eq!(drawn(&moving, picture(&moving), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        // Its name says nothing: transparency as it is, is not lossless.
        alpha[0] = 0;
        assert!(webp_held(&riff(&[(b"ALPH", &alpha)]), 16, 16).is_ok_and(|held| held.bytes < 10_000));

        let fits = riff(&[(b"VP8L", &full_of_tables(20_000))]);
        assert_eq!(drawn(&fits, picture(&fits), THUMBNAIL_EDGE).map(|drawn| drawn.0), Ok((16, 16)));
    }

    /// A GIF's first frame may say it is larger than the screen: it is
    /// counted against what is left, before it is taken.
    #[test]
    fn a_gifs_frame_is_bounded_whatever_it_says() {
        let mut bytes = b"GIF89a\x0a\0\x0a\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        bytes.extend_from_slice(b"\x2c\0\0\0\0\xff\xff\xff\xff\0\x02\x02\x4c\x01\0\x3b");
        let result = drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE);
        assert!(matches!(result, Err(Undrawable::TooLarge | Undrawable::Damaged(_))), "{result:?}");
    }

    /// A photo that its camera marked as lying on its side is stood up, as
    /// the user's own attachments are.
    #[test]
    fn a_photo_on_its_side_is_stood_up() {
        let plain = encoded(ImageFormat::Jpeg, 60, 30);
        let exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut bytes = plain[..2].to_vec();
        bytes.extend_from_slice(&[0xff, 0xe1]);
        bytes.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
        bytes.extend_from_slice(exif);
        bytes.extend_from_slice(&plain[2..]);
        assert_eq!(drawn(&bytes, picture(&bytes), THUMBNAIL_EDGE).unwrap().0, (30, 60));
    }
}
