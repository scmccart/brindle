//! Images decoded within limits (OpenSpec changes `agents-sent-files`, design
//! decision 9, and `agents-small-thumbnails`, decisions 5 and 9): bytes that
//! may be anyone's in, pixels out. Brindle draws with it, and a remote's
//! server makes small pictures with it in a program of its own, so that both
//! refuse the same images and give the same pixels. Pure as a crate (fcis
//! R4), and slow: a caller does it off its loop or its UI thread.
//!
//! The bytes were made to look like an image by a program that may mean
//! harm, so:
//!
//! - Only PNG, JPEG, GIF, and WebP are decoded, by what the bytes say, and
//!   only when that is what the caller was told they are.
//! - What decoding takes is worked out from the bytes and refused past
//!   [`MEMORY`] before a decoder is asked for a pixel: the output, and what
//!   each decoder is known to hold beside it. A header that says one size and
//!   data that says another are refused, not believed.
//! - Only the first frame of an animation is decoded.
//! - A decoder's panic is a picture that can't be drawn.
//!
//! No other crate names `image`; what they need of it is re-exported here.

// Types R2 and railway R3, R5: bytes from outside never panic it.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm, clippy::unwrap_used, clippy::expect_used))]

use std::io::Cursor;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::codecs::{gif::GifDecoder, jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder};
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError, ImageFormat, Limits};
pub use image::{Frame, RgbaImage};

/// The types of image that are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// What an image is said to be, by whoever read its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
}

/// The most pixels an image has that is drawn: 50 megapixels.
pub const MAX_PIXELS: u64 = 50_000_000;

/// The most memory a decoder is counted to take, its output included. The
/// count leaves out the decoders' small buffers and a GIF's own copy of its
/// frame, so the most that was ever measured is a quarter more: 319 MiB.
/// Scaling that down happens after the decoder's own is gone, and takes at most
/// 128 MiB more (4,096 pixels each way, of 8 bytes).
pub const MEMORY: u64 = 256 * 1024 * 1024;

/// What of [`MEMORY`] a PNG's extra data may take, which is only which way up
/// it is.
const EXTRAS: u64 = 4 * 1024 * 1024;

/// The most scans a JPEG has that is drawn. Each is a pass over the whole
/// picture, and may be 11 bytes long. A progressive photo has about 10, one
/// whose script was searched for or written by hand a few dozen at most, and
/// one that isn't progressive has one for each colour. The decoder has this
/// limit itself for progressive ones, and none for the others. The slowest
/// file that was made within it, 47 MB of whole scans of 45 megapixels, takes
/// 2.6 s.
const SCANS: usize = 100;

const TOO_MANY_SCANS: &str = "more scans than any encoder writes";

/// Why a picture can't be drawn. The person reads one thing for all of them;
/// the log has which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undrawable {
    /// It isn't what it was said to be.
    Another,
    /// Decoding it would take more than [`MEMORY`].
    TooLarge,
    /// Its bytes are cut short, or wrong.
    Damaged(String),
    /// Its decoder failed in a way it shouldn't.
    Panicked,
}

/// `width` by `height` with no edge over `edge`, its proportions kept: never
/// larger, and never without a pixel.
pub fn scaled(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= edge {
        return (width, height);
    }
    let fit = |side: u32| u32::try_from((u64::from(side) * u64::from(edge) + u64::from(longest) / 2) / u64::from(longest)).unwrap_or(edge).max(1);
    (fit(width), fit(height))
}

/// Decodes `bytes` as the image `header` says it is, and scales it so that no
/// edge is over `edge` pixels; one that is smaller stays as it is.
pub fn draw(bytes: &[u8], header: Header, edge: u32) -> Result<RgbaImage, Undrawable> {
    guarded(|| decode(bytes, header, edge)).map(DynamicImage::into_rgba8)
}

/// `image` as a PNG, which keeps every pixel: drawn again, it is `image`.
pub fn png(image: &RgbaImage) -> Result<Vec<u8>, Undrawable> {
    let mut bytes = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive);
    let (width, height) = image.dimensions();
    let opaque = image.pixels().all(|pixel| pixel.0[3] == u8::MAX);
    let written = match opaque {
        true => {
            let colours: Vec<u8> = image.pixels().flat_map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]).collect();
            encoder.write_image(&colours, width, height, ExtendedColorType::Rgb8)
        }
        false => encoder.write_image(image.as_raw(), width, height, ExtendedColorType::Rgba8),
    };
    written.map_err(failed)?;
    Ok(bytes)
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

/// The type that the first bytes say it is.
fn kind(bytes: &[u8]) -> Option<Kind> {
    let kinds = [(ImageFormat::Png, Kind::Png), (ImageFormat::Jpeg, Kind::Jpeg), (ImageFormat::Gif, Kind::Gif), (ImageFormat::WebP, Kind::Webp)];
    let said = image::guess_format(bytes).ok()?;
    kinds.into_iter().find(|(format, _)| *format == said).map(|(_, kind)| kind)
}

fn decode(bytes: &[u8], header: Header, edge: u32) -> Result<DynamicImage, Undrawable> {
    let Header { width, height, .. } = header;
    if kind(bytes) != Some(header.kind) {
        return Err(Undrawable::Another);
    }
    let input = Cursor::new(bytes);
    match header.kind {
        Kind::Png => {
            let held = png_held(width, height)?;
            let (needed, data) = png_needed(bytes).ok_or_else(|| Undrawable::Damaged("no image data after a whole header".into()))?;
            let mut limits = Limits::default();
            limits.max_alloc = Some(held);
            let input = Joined(std::io::Read::chain(&needed[..], &bytes[data..]));
            pixels(PngDecoder::with_limits(input, limits).map_err(failed)?, header, held, true, edge)
        }
        Kind::Jpeg => {
            let jpeg = Jpeg::read(bytes).ok_or_else(|| Undrawable::Damaged("no scan after a well-formed header".into()))?;
            let rest = &bytes[jpeg.scan..jpeg.end];
            if scans(rest) > SCANS {
                return Err(Undrawable::Damaged(TOO_MANY_SCANS.into()));
            }
            let input = Joined(std::io::Read::chain(&jpeg.header[..], rest));
            pixels(JpegDecoder::new(input).map_err(failed)?, header, jpeg.held, true, edge)
        }
        // Its one more buffer, the first frame's, is counted against what is
        // left when it is known.
        Kind::Gif => pixels(GifDecoder::new(input).map_err(failed)?, header, 0, false, edge),
        Kind::Webp => {
            let held = webp_held(bytes, width, height)?;
            // Its reader takes the length a chunk claims before it reads one,
            // so which way up it is, is asked only of one that is all there.
            pixels(WebPDecoder::new(input).map_err(failed)?, header, held.bytes, held.whole, edge)
        }
    }
}

/// The first frame of `decoder`, which holds `held` bytes beside its output,
/// scaled and the right way up.
fn pixels(mut decoder: impl ImageDecoder, header: Header, held: u64, turned: bool, edge: u32) -> Result<DynamicImage, Undrawable> {
    let (width, height) = decoder.dimensions();
    if (width, height) != (header.width, header.height) || u64::from(width) * u64::from(height) > MAX_PIXELS {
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

/// What a PNG's decoder holds beside its output, for one that is said to be
/// `width` by `height`: too large when that and the least that its output
/// takes, a byte a pixel, are. Asked before there is a decoder, since a
/// decoder is made with what it may hold.
fn png_held(width: u32, height: u32) -> Result<u64, Undrawable> {
    // Two rows, of at most 8 bytes a pixel.
    let held = EXTRAS + u64::from(width) * 8 * 2;
    match (u64::from(width) * u64::from(height)).saturating_add(held) <= MEMORY {
        true => Ok(held),
        false => Err(Undrawable::TooLarge),
    }
}

/// A PNG's header with only the chunks that its pixels depend on, or which
/// way up it is, and where in the file its first image data is: the rest from
/// there on is given as it is. None when there is none.
///
/// The decoder unpacks a colour profile as it comes, and keeps texts, though
/// neither changes a pixel here. A chunk whose name starts with a capital is
/// one a decoder must know, so it is told of each, and refuses the others.
fn png_needed(bytes: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut kept = bytes.get(..8)?.to_vec();
    let mut at = 8;
    loop {
        let [a, b, c, d, kind @ ..] = *bytes.get(at..)?.first_chunk::<8>()?;
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        if kind == *b"IDAT" {
            return Some((kept, at));
        }
        // Its length, its name, its data, and its checksum.
        let next = at.checked_add(length)?.checked_add(12)?;
        let chunk = bytes.get(at..next)?;
        // One copy of it is read, one kept, and one looked at.
        if kind[0].is_ascii_uppercase() || kind == *b"tRNS" || (kind == *b"eXIf" && length as u64 <= EXTRAS / 4) {
            kept.extend_from_slice(chunk);
        }
        at = next;
    }
}

/// A JPEG's header as its decoder is given it.
struct Jpeg {
    /// Its start and the segments the decoder needs, each whole.
    header: Vec<u8>,
    /// Where the first scan's marker is in the file: the rest from there on is
    /// given as it is, up to `end`.
    scan: usize,
    /// Where the picture ends: after the marker that says so, or with the
    /// file.
    end: usize,
    /// What the decoder holds beside its output: every coefficient of the
    /// image, at two bytes each, when its colours or its detail come in more
    /// than one scan.
    held: u64,
}

impl Jpeg {
    /// None when no scan follows its frame, and when its header isn't
    /// strictly well formed.
    ///
    /// The decoder (`zune-jpeg` 0.5.15) is lenient, and `held` is worth
    /// something only for the frame and the scan that it finds. It skips
    /// zeros after a marker's 0xff, takes a length after markers that have
    /// none, and reads a byte more than some application segments have. So it
    /// never sees the file's own header, but one of only the segments that it
    /// needs, without what is between them. What follows says of each kind
    /// that is kept why the decoder reads exactly what it is, or fails; a kind
    /// is added only once that was read in its source.
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut header = bytes.get(..2)?.to_vec();
        let mut frame = None;
        let mut at = 2;
        loop {
            if *bytes.get(at)? != 0xff {
                return None;
            }
            let marker = *bytes.get(at + 1)?;
            // One of any number of fill bytes.
            if marker == 0xff {
                at += 1;
                continue;
            }
            // Everything else that belongs before a scan has a length.
            if !matches!(marker, 0xc0..=0xc2 | 0xc4 | 0xda | 0xdb | 0xdd | 0xe0..=0xef | 0xfe) {
                return None;
            }
            let length = usize::from(u16::from_be_bytes([*bytes.get(at + 2)?, *bytes.get(at + 3)?]));
            let segment = bytes.get(at..at + 2 + length)?;
            let data = segment.get(4..)?;
            let is_kept = match marker {
                // The frame: another length than its colours have is an error.
                0xc0..=0xc2 if frame.is_none() => {
                    frame = Some((Self::coefficients(data)?, *data.get(5)?, marker == 0xc2));
                    true
                }
                0xc0..=0xc2 => return None,
                // The first scan, the same.
                0xda => {
                    let ((all, colours, progressive), in_scan) = (frame?, *data.first()?);
                    if data.len() != 4 + 2 * usize::from(in_scan) {
                        return None;
                    }
                    let held = if progressive || in_scan != colours { all } else { 0 };
                    return Some(Self { header, scan: at, end: Self::end(bytes, at), held });
                }
                // Tables: read to their length, and an error when the last one
                // ends elsewhere.
                0xc4 | 0xdb => true,
                // The restart interval: an error of any length but its own.
                0xdd => true,
                // A frame of a film, which may leave its tables out: the five
                // bytes are read, and then the rest of the length, from 7 on.
                0xe0 => data.starts_with(b"AVI1\0"),
                // Which way up it is: the six bytes, and the rest.
                0xe1 => data.len() > 6 && data.starts_with(b"Exif\0\0"),
                // What its colours are: twelve bytes, or an error when there
                // are fewer, and the rest.
                0xee => data.starts_with(b"Adobe"),
                // Other applications' data, and comments.
                _ => false,
            };
            if is_kept {
                header.extend_from_slice(segment);
            }
            at += segment.len();
        }
    }

    /// Where the picture ends whose first scan starts at `at`. The decoder is
    /// given nothing after it, so wherever this says it is, what is counted in
    /// the rest is all that it sees.
    fn end(bytes: &[u8], mut at: usize) -> usize {
        while let Some([first, marker]) = bytes.get(at..).and_then(|rest| rest.first_chunk::<2>()) {
            at += match (first, marker) {
                (0xff, 0xd9) => return at + 2,
                // A scan's own byte of that value, and what restarts it.
                (0xff, 0 | 0xd0..=0xd7) => 2,
                // Fill bytes, and a scan's others.
                (0xff, 0xff) | (0..=0xfe, _) => 1,
                (0xff, _) => match bytes.get(at + 2..at + 4) {
                    Some(length) => 2 + usize::from(u16::from_be_bytes([length[0], length[1]])),
                    None => return bytes.len(),
                },
            };
        }
        bytes.len()
    }

    /// The bytes of all coefficients of the frame that `data` describes.
    fn coefficients(data: &[u8]) -> Option<u64> {
        let be16 = |at: usize| Some(u64::from(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?])));
        let (height, width, colours) = (be16(1)?, be16(3)?, usize::from(*data.get(5)?));
        if data.len() != 6 + 3 * colours {
            return None;
        }
        let sampling: Vec<(u64, u64)> = data[6..].as_chunks::<3>().0.iter().map(|[_, both, _]| (u64::from(both >> 4), u64::from(both & 15))).collect();
        let across = sampling.iter().map(|(across, _)| *across).max()?.max(1);
        let down = sampling.iter().map(|(_, down)| *down).max()?.max(1);
        let units = width.div_ceil(8 * across) * height.div_ceil(8 * down);
        let blocks: u64 = sampling.iter().map(|(across, down)| units * across * down).sum();
        Some(blocks * 64 * 2)
    }
}

/// The most scans that a decoder can find in `rest`, a JPEG from its first
/// one on: every place that has their marker, whatever it is part of. In a
/// scan's own data 0xff is followed by a zero or a restart.
fn scans(rest: &[u8]) -> usize {
    rest.windows(2).filter(|pair| *pair == [0xff, 0xda]).count()
}

/// A header and what follows it in another place, read as one file. The JPEG
/// and PNG decoders read it to its end and never go back.
struct Joined<'a>(std::io::Chain<&'a [u8], &'a [u8]>);

impl std::io::Read for Joined<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(into)
    }
}

impl std::io::BufRead for Joined<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.0.fill_buf()
    }

    fn consume(&mut self, bytes: usize) {
        self.0.consume(bytes);
    }
}

impl std::io::Seek for Joined<'_> {
    fn seek(&mut self, _to: std::io::SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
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
///
/// The decoder (`image-webp` 0.2.5) is lenient about where image data is and
/// what it is called, so any layout but the ordinary ones is refused: whole
/// image data beside no animation's frames in a file that says it is still,
/// and in one that says it moves only whole frames ([`frame_tables`]).
fn webp_held(bytes: &[u8], width: u32, height: u32) -> Result<WebpHeld, Undrawable> {
    let pixels = u64::from(width) * u64::from(height);
    let mut held = WebpHeld { bytes: 0, whole: true };
    // The decoder's tables go once a picture is read, and only one of the
    // chunks of a kind is read.
    let mut most_tables = 0;
    let mut alpha = false;
    let mut at = 12;
    // The first chunk's flags say whether it moves. They are read whatever
    // length that chunk says it has.
    let animated = match Chunk::at(bytes, at) {
        Some(first) if first.kind == b"VP8X" && first.data.len() == 10 => first.data[0] & 2 != 0,
        Some(first) if first.kind == b"VP8X" => return Err(Undrawable::Another),
        Some(_) | None => false,
    };
    while let Some(chunk) = Chunk::at(bytes, at) {
        held.whole &= chunk.whole;
        match chunk.kind {
            b"VP8 " | b"VP8L" | b"ALPH" if animated || !chunk.whole => return Err(Undrawable::Another),
            b"ANMF" if !animated || !chunk.whole => return Err(Undrawable::Another),
            b"ANMF" => most_tables = most_tables.max(frame_tables(chunk.data, width, height).ok_or(Undrawable::Another)?),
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

/// What the code tables of an animation's `frame` take at most. None when it
/// isn't laid out as every encoder does: inside the canvas of `width` by
/// `height`, with one image of the frame's own size in it, lossless, or lossy
/// with or without its transparency right before it, and every part whole.
fn frame_tables(frame: &[u8], width: u32, height: u32) -> Option<u64> {
    let le24 = |at: usize| Some(u32::from_le_bytes([*frame.get(at)?, *frame.get(at + 1)?, *frame.get(at + 2)?, 0]));
    let (left, top) = (le24(0)? * 2, le24(3)? * 2);
    let size = (le24(6)? + 1, le24(9)? + 1);
    if left + size.0 > width || top + size.1 > height {
        return None;
    }
    let part = |at: usize| Chunk::at(frame, at).filter(|part| part.whole);
    let is_lossy = |part: &Chunk<'_>| part.kind == b"VP8 " && part.lossy_size() == Some(size);
    let first = part(16)?;
    let (tables, mut at) = match first.kind {
        b"VP8L" => (tables(first.data), first.next),
        b"VP8 " if is_lossy(&first) => (0, first.next),
        b"ALPH" => {
            let image = part(first.next).filter(is_lossy)?;
            (alpha_tables(first.data), image.next)
        }
        _ => return None,
    };
    // What may follow, for a reader that knows it, is no image.
    while Chunk::at(frame, at).is_some() {
        let other = part(at).filter(|part| !matches!(part.kind, b"VP8 " | b"VP8L" | b"ALPH" | b"ANMF"))?;
        at = other.next;
    }
    Some(tables)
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
    use image::codecs::gif::GifEncoder;
    use image::{ImageBuffer, Rgba};

    /// Brindle's edges, of a thumbnail and of the image view.
    const THUMBNAIL_EDGE: u32 = 264;
    const IMAGE_EDGE: u32 = 4096;

    const RED: Rgba<u8> = Rgba([200, 10, 20, 255]);
    const BLUE: Rgba<u8> = Rgba([10, 20, 200, 255]);

    fn encoded(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, RED));
        // A JPEG has no alpha.
        let image = if format == ImageFormat::Jpeg { DynamicImage::ImageRgb8(image.into_rgb8()) } else { image };
        image.write_to(&mut Cursor::new(&mut bytes), format).unwrap();
        bytes
    }

    /// What `bytes` say they are, of `width` by `height`.
    fn said(bytes: &[u8], width: u32, height: u32) -> Header {
        Header { kind: kind(bytes).expect("a type"), width, height }
    }

    /// The size drawn, and the first pixel.
    fn drawn(bytes: &[u8], header: Header, edge: u32) -> Result<((u32, u32), [u8; 4]), Undrawable> {
        draw(bytes, header, edge).map(|image| (image.dimensions(), image.get_pixel(0, 0).0))
    }

    const FORMATS: [ImageFormat; 4] = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP];

    #[test]
    fn each_type_is_drawn_and_scaled_to_the_edge() {
        for format in FORMATS {
            let bytes = encoded(format, 600, 300);
            let ((width, height), pixel) = drawn(&bytes, said(&bytes, 600, 300), THUMBNAIL_EDGE).unwrap();
            assert_eq!((width, height), (264, 132), "{format:?}");
            assert!(pixel.iter().zip(RED.0).all(|(is, was)| is.abs_diff(was) < 12), "{format:?}: {pixel:?}");
            // Whole, it keeps its own size: never enlarged.
            assert_eq!(drawn(&bytes, said(&bytes, 600, 300), IMAGE_EDGE).unwrap().0, (600, 300), "{format:?}");
        }
        let line = encoded(ImageFormat::Png, 5000, 1);
        assert_eq!(drawn(&line, said(&line, 5000, 1), THUMBNAIL_EDGE).unwrap().0, (264, 1));
        assert_eq!(drawn(&line, said(&line, 5000, 1), IMAGE_EDGE).unwrap().0, (4096, 1), "what a graphics card takes");
    }

    #[test]
    fn a_picture_keeps_its_proportions_and_is_never_enlarged() {
        assert_eq!(scaled(600, 300, 264), (264, 132));
        assert_eq!(scaled(300, 600, 264), (132, 264));
        assert_eq!(scaled(100, 264, 264), (100, 264));
        assert_eq!(scaled(1, 1, 264), (1, 1));
        assert_eq!(scaled(50_000_000, 1, 264), (264, 1));
        assert_eq!(scaled(u32::MAX, u32::MAX, 4096), (4096, 4096));
    }

    /// `bytes` drawn small, sent as a PNG, and drawn again as Brindle does:
    /// the pixels it would have drawn from the image itself.
    fn drawn_twice(bytes: &[u8], width: u32, height: u32, what: &str) -> RgbaImage {
        let small = draw(bytes, said(bytes, width, height), THUMBNAIL_EDGE).unwrap();
        let sent = png(&small).unwrap();
        let (width, height) = small.dimensions();
        assert!(width <= THUMBNAIL_EDGE && height <= THUMBNAIL_EDGE, "{what}");
        let again = draw(&sent, said(&sent, width, height), THUMBNAIL_EDGE).unwrap();
        assert!(again == small, "{what}: another picture");
        small
    }

    /// `width` by `height` of colours that differ from pixel to pixel, `seen`
    /// saying how opaque each is.
    fn colours(width: u32, height: u32, seen: impl Fn(u32, u32) -> u8) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| Rgba([(x * 7 + y) as u8, (y * 5) as u8, (x / 3 + y) as u8, seen(x, y)]))
    }

    fn written(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        image.into().write_to(&mut Cursor::new(&mut bytes), format).unwrap();
        bytes
    }

    #[test]
    fn a_small_picture_drawn_again_is_the_image_drawn_small() {
        for (width, height) in [(700, 401), (100, 60)] {
            let opaque = colours(width, height, |_, _| 255);
            let clear = colours(width, height, |x, y| (x + y) as u8);
            for format in FORMATS {
                let bytes = match format == ImageFormat::Jpeg {
                    true => written(DynamicImage::from(opaque.clone()).into_rgb8(), format),
                    false => written(opaque.clone(), format),
                };
                let small = drawn_twice(&bytes, width, height, &format!("{format:?}"));
                assert_eq!(small.dimensions(), scaled(width, height, THUMBNAIL_EDGE));
            }
            for format in [ImageFormat::Png, ImageFormat::WebP] {
                let small = drawn_twice(&written(clear.clone(), format), width, height, "transparent");
                assert!(small.pixels().any(|pixel| pixel.0[3] < 200), "its transparency is kept");
            }
            let deep: ImageBuffer<Rgba<u16>, Vec<u16>> =
                ImageBuffer::from_fn(width, height, |x, y| Rgba([(x * 91) as u16, (y * 163) as u16, (x * y) as u16, 60_000]));
            drawn_twice(&written(deep, ImageFormat::Png), width, height, "16 bits a channel");
            let grey = DynamicImage::from(clear.clone()).into_luma_alpha8();
            drawn_twice(&written(grey, ImageFormat::Png), width, height, "grey");
            let turned = on_its_side(&written(DynamicImage::from(opaque).into_rgb8(), ImageFormat::Jpeg));
            let small = drawn_twice(&turned, width, height, "turned");
            let (across, down) = scaled(width, height, THUMBNAIL_EDGE);
            assert_eq!(small.dimensions(), (down, across));
        }
        let moving = animated(&[RED, BLUE], 400, 300);
        let small = drawn_twice(&moving, 400, 300, "animated");
        assert!(small.pixels().all(|pixel| pixel.0[0] > 150 && pixel.0[2] < 60), "its first frame");
    }

    fn animated(frames: &[Rgba<u8>], width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        for colour in frames {
            encoder.encode_frame(Frame::new(RgbaImage::from_pixel(width, height, *colour))).unwrap();
        }
        drop(encoder);
        bytes
    }

    /// The spec's first frame of an animated one.
    #[test]
    fn an_animation_shows_its_first_frame() {
        let bytes = animated(&[RED, BLUE, BLUE], 20, 10);
        let ((width, height), pixel) = drawn(&bytes, said(&bytes, 20, 10), THUMBNAIL_EDGE).unwrap();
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
            let header = said(&whole, 40, 30);
            for cut in 0..whole.len().min(300) {
                draw(&whole[..cut], header, THUMBNAIL_EDGE).ok();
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
                draw(&bytes, header, THUMBNAIL_EDGE).ok();
            }
        }
        let png = encoded(ImageFormat::Png, 40, 30);
        let cut = draw(&png[..png.len() / 2], said(&png, 40, 30), THUMBNAIL_EDGE);
        assert!(matches!(cut, Err(Undrawable::Damaged(_))), "{cut:?}");
        assert!(matches!(draw(&[], said(&png, 40, 30), THUMBNAIL_EDGE), Err(Undrawable::Another)));
    }

    #[test]
    fn a_decoders_panic_is_a_picture_that_cant_be_drawn() {
        assert_eq!(guarded::<()>(|| panic!("a decoder's bug")), Err(Undrawable::Panicked));
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }

    /// What was said of it is checked against the bytes, whoever is wrong.
    #[test]
    fn a_picture_that_is_another_than_was_said_is_refused() {
        let png = encoded(ImageFormat::Png, 40, 30);
        let png_of = |width, height| Header { kind: Kind::Png, width, height };
        for said in [Header { kind: Kind::Jpeg, ..png_of(40, 30) }, png_of(30, 40), png_of(1, 1), png_of(0, 0)] {
            assert_eq!(drawn(&png, said, THUMBNAIL_EDGE), Err(Undrawable::Another), "{said:?}");
        }
        assert_eq!(drawn(&png, png_of(u32::MAX, u32::MAX), THUMBNAIL_EDGE), Err(Undrawable::TooLarge), "before it is compared");
        for other in [&b"#!/bin/sh\n"[..], b"<svg xmlns='http://www.w3.org/2000/svg'/>", b"BM\0\0\0\0", b"II\x2a\0\x08\0\0\0", b"qoif", b"P6 1 1 255 aaa"] {
            assert_eq!(drawn(other, png_of(40, 30), THUMBNAIL_EDGE), Err(Undrawable::Another));
        }
    }

    /// A PNG's header of `width` by `height`, 16 bits a channel with alpha,
    /// and little after it.
    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let header = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[16, 6, 0, 0, 0]].concat();
        [b"\x89PNG\r\n\x1a\n".to_vec(), png_chunk(b"IHDR", &header), png_chunk(b"IDAT", &[])].concat()
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let checked = [&kind[..], data].concat();
        let crc = checked.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 })
        });
        [&(data.len() as u32).to_be_bytes()[..], &checked, &(!crc).to_be_bytes()].concat()
    }

    /// Headers that claim a lot are refused for it, before any pixel's memory
    /// is taken: each of these would be 400 MB or more, and is refused as too
    /// large and not as cut short.
    #[test]
    fn a_header_that_claims_too_much_is_refused_before_decoding() {
        for (width, height) in [(50_000_000, 1), (1, 50_000_000), (7_000, 7_000)] {
            let bytes = png_header(width, height);
            assert_eq!(drawn(&bytes, said(&bytes, width, height), THUMBNAIL_EDGE), Err(Undrawable::TooLarge), "{width} by {height}");
        }
        let bytes = png_header(60_000, 60_000);
        assert!(drawn(&bytes, said(&bytes, 60_000, 60_000), THUMBNAIL_EDGE).is_err(), "more than anyone may say");
    }

    fn jpeg_held(bytes: &[u8]) -> Option<u64> {
        Jpeg::read(bytes).map(|jpeg| jpeg.held)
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
        assert_eq!(drawn(&bytes, said(&bytes, 7000, 7000), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        let real = encoded(ImageFormat::Jpeg, 64, 64);
        assert_eq!(jpeg_held(&real), Some(0));
    }

    /// A JPEG of 64 by 8 pixels in three colours: `scans` of the first
    /// `in_scan` of them, each with `between` after it. A block is a bit for
    /// its shade and, but in a progressive one, a bit for no detail.
    fn in_scans(frame: u8, in_scan: u8, scans: usize, between: &[u8]) -> Vec<u8> {
        let segment = |marker: u8, data: &[u8]| [&[0xff, marker][..], &(data.len() as u16 + 2).to_be_bytes(), data].concat();
        let codes = |table: u8| segment(0xc4, &[&[table, 1][..], &[0; 16]].concat());
        let quantities = segment(0xdb, &[&[0][..], &[1; 64]].concat());
        let size = segment(frame, &[8, 0, 8, 0, 64, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
        let mut bytes = [&[0xff, 0xd8][..], &quantities, &codes(0), &codes(0x10), &size].concat();
        for _ in 0..scans {
            let colours: Vec<u8> = (1..=in_scan).flat_map(|colour| [colour, 0]).collect();
            let (last, bits) = if frame == 0xc2 { (0, 1) } else { (63, 2) };
            bytes.extend(segment(0xda, &[&[in_scan][..], &colours, &[0, last, 0]].concat()));
            bytes.extend(vec![0; usize::from(in_scan) * bits]);
            bytes.extend_from_slice(between);
        }
        bytes.extend_from_slice(&[0xff, 0xd9]);
        bytes
    }

    /// Each scan costs a pass over the picture and may be 11 bytes long, so a
    /// megabyte of them took 11 s, and nothing in the decoder ends it unless
    /// the file is progressive.
    #[test]
    fn a_jpeg_of_more_scans_than_any_encoder_writes_is_refused() {
        let comment = &[0xff, 0xfe, 0, 2][..];
        // One that a search for the end would take for it.
        let end = &[0xff, 0xfe, 0, 4, 0xff, 0xd9][..];
        for (what, frame, in_scan, between) in [
            ("a colour at a time", 0xc0, 1, &b""[..]),
            ("a colour at a time, after comments", 0xc0, 1, comment),
            ("every colour in the first scan", 0xc0, 3, comment),
            ("a comment that holds an end", 0xc0, 3, end),
            ("progressive", 0xc2, 3, b""),
        ] {
            let most = in_scans(frame, in_scan, SCANS, between);
            assert_eq!(drawn(&most, said(&most, 64, 8), THUMBNAIL_EDGE).map(|drawn| drawn.0), Ok((64, 8)), "{what}");
            let more = in_scans(frame, in_scan, SCANS + 1, between);
            let refused = drawn(&more, said(&more, 64, 8), THUMBNAIL_EDGE);
            assert_eq!(refused, Err(Undrawable::Damaged(TOO_MANY_SCANS.into())), "{what}");
        }
    }

    /// What follows a photo's end, a film as some phones write or a second
    /// picture, isn't the photo's: neither counted nor given to the decoder.
    #[test]
    fn what_follows_a_jpegs_end_is_left_out() {
        let photo = written(DynamicImage::from(colours(40, 30, |_, _| 255)).into_rgb8(), ImageFormat::Jpeg);
        let plain = draw(&photo, said(&photo, 40, 30), THUMBNAIL_EDGE).unwrap();
        let film = [&photo[..], &[0xff, 0xda].repeat(SCANS * 2)].concat();
        assert_eq!(Jpeg::read(&film).map(|jpeg| jpeg.end), Some(photo.len()));
        assert!(draw(&film, said(&film, 40, 30), THUMBNAIL_EDGE).as_ref() == Ok(&plain));
        // Cut short, it goes on to the end of the file.
        let cut = &photo[..photo.len() - 9];
        assert_eq!(Jpeg::read(cut).map(|jpeg| jpeg.end), Some(cut.len()));
    }

    /// A profile or a text may unpack to a thousand times its size, and no
    /// pixel depends on it: the decoder is never given one.
    #[test]
    fn a_pngs_extra_data_is_never_unpacked() {
        let picture = colours(40, 30, |x, _| x as u8);
        let plain = written(picture.clone(), ImageFormat::Png);
        let text = [&b"key\0"[..], &vec![b'a'; EXTRAS as usize]].concat();
        let up = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x01\0\0\0\0\0\0";
        // The size's chunk is the first, of 13 bytes.
        let with = |chunks: &[(&[u8; 4], &[u8])]| {
            let chunks: Vec<u8> = chunks.iter().flat_map(|(kind, data)| png_chunk(kind, data)).collect();
            [&plain[..33], &chunks, &plain[33..]].concat()
        };
        let extras: [(&[u8; 4], &[u8]); 7] =
            [(b"iCCP", b"p\0\0"), (b"tEXt", &text), (b"zTXt", b"k\0\0"), (b"iTXt", b"k\0\0\0\0\0"), (b"gAMA", &[0; 4]), (b"acTL", &[1; 8]), (b"raNd", &text)];
        let bytes = with(&extras);
        assert_eq!(png_needed(&bytes), png_needed(&plain).map(|(kept, data)| (kept, data + bytes.len() - plain.len())));
        assert!(draw(&bytes, said(&bytes, 40, 30), THUMBNAIL_EDGE) == Ok(picture));
        // What pixels do depend on, and which way up it is.
        let needed = with(&[(b"tRNS", &[0; 6]), (b"eXIf", up)]);
        assert_eq!(png_needed(&needed).map(|(kept, _)| kept.len()), Some(33 + 12 + 6 + 12 + up.len()));
        let too_long = with(&[(b"eXIf", &text)]);
        assert_eq!(png_needed(&too_long).map(|(kept, _)| kept.len()), Some(33));
        // A chunk no decoder knows but must, and none of the picture's data.
        assert!(matches!(drawn(&with(&[(b"CgBI", &[0; 4])]), said(&plain, 40, 30), THUMBNAIL_EDGE), Err(Undrawable::Damaged(_))));
        assert_eq!(png_needed(&plain[..40]), None);
    }

    /// Two rows of a picture this wide are 800 MB, which was also what its
    /// extra data might take before its size was looked at.
    #[test]
    fn a_pngs_size_is_known_before_it_has_a_decoder() {
        assert_eq!(png_held(50_000_000, 1), Err(Undrawable::TooLarge));
        assert_eq!(png_held(7_000, 7_000), Ok(EXTRAS + 7_000 * 16));
    }

    /// Where the count and the decoder could walk a header differently, it is
    /// refused. The decoder skips zeros after a marker's first byte, so it
    /// finds the frame in scans that a walk by lengths steps over; and it
    /// takes a length after markers that have none.
    #[test]
    fn a_jpeg_that_could_be_read_in_two_ways_is_refused() {
        let decoy = jpeg_header(0xc0, 800, 0x11, 3);
        let real = &jpeg_header(0xc2, 800, 0x11, 3)[2..];
        assert_eq!(jpeg_held(&decoy), Some(0));
        let with = |before: &[u8]| [&decoy[..2], before, &decoy[2..]].concat();
        // Its marker and first length byte, 0xc200, read as a length lead to
        // the decoy.
        let hidden = |marker: &[u8]| {
            let mut bytes = [&decoy[..2], marker].concat();
            let walked = bytes.len() - 3 + 2 + 0xc200;
            bytes.extend_from_slice(&real[2..]);
            bytes.resize(walked, 0);
            bytes.extend_from_slice(&decoy[2..]);
            bytes
        };
        for (what, bytes) in [
            ("a zero before the frame's marker", hidden(&[0xff, 0, 0xc2])),
            ("fill bytes and a zero", hidden(&[0xff, 0xff, 0xff, 0, 0, 0xc2])),
            ("a restart marker", with(&[0xff, 0xd0, 0, 4, 0, 0])),
            ("a marker without a length", with(&[0xff, 0x01, 0, 4, 0, 0])),
            ("another start", with(&[0xff, 0xd8, 0, 4, 0, 0])),
            ("the end", with(&[0xff, 0xd9])),
            ("a reserved marker", with(&[0xff, 0x02, 0, 4, 0, 0])),
            ("arithmetic coding", with(&[0xff, 0xcc, 0, 4, 0, 0])),
            ("a length of 1", with(&[0xff, 0xfe, 0, 1])),
            ("a length of 0", with(&[0xff, 0xe0, 0, 0])),
            ("a second frame", [&decoy[..2], &real[..19], &decoy[2..]].concat()),
            ("a frame that isn't as long as its colours", {
                let mut bytes = decoy.clone();
                bytes[5] = 20;
                bytes
            }),
            ("a scan that isn't as long as its colours", {
                let mut bytes = decoy.clone();
                bytes[24] = 20;
                bytes
            }),
        ] {
            assert_eq!(jpeg_held(&bytes), None, "{what}");
            let drawn = drawn(&bytes, said(&bytes, 800, 800), THUMBNAIL_EDGE);
            assert!(matches!(drawn, Err(Undrawable::Damaged(_))), "{what}: {drawn:?}");
        }
        // What cameras and editors do write: fill bytes, application data,
        // and a comment.
        assert_eq!(jpeg_held(&with(&[0xff, 0xff, 0xff, 0xe1, 0, 4, 0, 0, 0xff, 0xfe, 0, 2, 0xff, 0xed, 0, 3, 7])), Some(0));
    }

    /// The decoder reads an application segment of some lengths a byte
    /// further than it is, and then finds markers in what follows. Nothing in
    /// a segment that is only walked over reaches it: whatever such segments
    /// hold and however long they are, a photo is drawn as it is without.
    #[test]
    fn what_a_jpegs_other_segments_hold_never_reaches_the_decoder() {
        let photo = written(DynamicImage::from(colours(40, 30, |_, _| 255)).into_rgb8(), ImageFormat::Jpeg);
        let header = said(&photo, 40, 30);
        let plain = draw(&photo, header, THUMBNAIL_EDGE).unwrap();
        // A frame and its scan that take 294 MB, inside a comment.
        let hidden = &jpeg_header(0xc2, 7000, 0x11, 3)[2..];
        let comment = [&[0xff, 0xfe][..], &(hidden.len() as u16 + 2).to_be_bytes(), hidden].concat();
        for marker in (0xe0..=0xef).chain([0xfe]) {
            for length in 2..=40u16 {
                for start in [&b""[..], b"AVI1\0", b"JFIF\0", b"Exif\0\0", b"ICC_PROFILE\0\x01\x01", b"MPF\0", b"Photoshop 3.0\0"] {
                    let mut data = start.to_vec();
                    data.resize(usize::from(length) - 2, 0xff);
                    let segment = [&[0xff, marker][..], &length.to_be_bytes(), &data].concat();
                    let bytes = [&photo[..2], &segment, &comment, &photo[2..]].concat();
                    let drawn = draw(&bytes, header, THUMBNAIL_EDGE);
                    assert!(drawn.as_ref() == Ok(&plain), "{marker:#x} of {length}, {start:?}: {:?}", drawn.err());
                }
            }
        }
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
        assert_eq!(drawn(&still, said(&still, 10, 10), THUMBNAIL_EDGE), Err(Undrawable::Another));
        let mut frame = vec![0, 0, 0, 0, 0, 0, 9, 0, 0, 9, 0, 0, 0, 0, 0, 0];
        frame.extend_from_slice(b"VP8 ");
        let data = lossy(16383);
        frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
        frame.extend_from_slice(&data);
        let moving = riff(&[(b"VP8X", &canvas(10, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &frame)]);
        assert_eq!(drawn(&moving, said(&moving, 10, 10), THUMBNAIL_EDGE), Err(Undrawable::Another));
    }

    /// An animation's frame of 10 by 10 pixels that holds `parts`, each with
    /// the length it claims.
    fn frame_of(parts: &[(&[u8; 4], &[u8], u32)]) -> Vec<u8> {
        let mut frame = vec![0, 0, 0, 0, 0, 0, 9, 0, 0, 9, 0, 0, 0, 0, 0, 0];
        for (kind, data, claims) in parts {
            frame.extend_from_slice(*kind);
            frame.extend_from_slice(&claims.to_le_bytes());
            frame.extend_from_slice(data);
            frame.extend(std::iter::repeat_n(0, data.len() % 2));
        }
        frame
    }

    /// Where the count and the decoder could read a file differently, it is
    /// refused: the decoder takes what comes after a frame's transparency for
    /// lossy data whatever its name is, the frame of an image that says it
    /// has none, and a part as long as it claims.
    #[test]
    fn a_webp_that_could_be_read_in_two_ways_is_refused() {
        let (small, huge) = (lossy(10), lossy(16383));
        let part = |kind: &'static [u8; 4], data: &'static [u8]| (kind, data, data.len() as u32);
        let of = |kind: &'static [u8; 4], data: &'_ [u8]| -> Vec<u8> { frame_of(&[(kind, data, data.len() as u32)]) };
        let (small, huge): (&'static [u8], &'static [u8]) = (small.leak(), huge.leak());
        let moving = |flags: u8, frame: &[u8]| riff(&[(b"VP8X", &canvas(10, flags)), (b"ANIM", &[0; 6]), (b"ANMF", frame)]);
        let plain = part(b"ALPH", &[0; 101]);
        let refused = [
            ("a huge part under another name", moving(2, &frame_of(&[plain, part(b"junk", huge)]))),
            ("a small one under another name", moving(2, &frame_of(&[plain, part(b"junk", small)]))),
            ("a huge part after the transparency", moving(2, &frame_of(&[plain, part(b"VP8 ", huge)]))),
            ("transparency alone", moving(2, &frame_of(&[plain]))),
            ("lossless data after transparency", moving(2, &frame_of(&[plain, part(b"VP8L", &[0x2f, 0, 0, 0, 0])]))),
            ("another part first", moving(2, &frame_of(&[part(b"junk", &[0; 4]), part(b"VP8 ", small)]))),
            ("two images", moving(2, &frame_of(&[part(b"VP8 ", small), part(b"VP8 ", small)]))),
            ("a part longer than its frame", moving(2, &frame_of(&[(b"VP8L", &[0x2f, 9, 0x40, 2, 0], 600_000)]))),
            ("a frame of an image that says it has none", moving(0, &of(b"VP8 ", small))),
            ("a first chunk of another length", riff(&[(b"VP8X", &canvas(10, 0)[..4]), (b"VP8 ", small)])),
            ("a frame larger than the canvas", {
                let mut frame = of(b"VP8 ", huge);
                frame[6..12].copy_from_slice(&[0xfe, 0x3f, 0, 0xfe, 0x3f, 0]);
                moving(2, &frame)
            }),
            ("a frame beside an image", riff(&[(b"VP8X", &canvas(10, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &of(b"VP8 ", small)), (b"VP8 ", small)])),
            ("an image that is cut short", {
                let mut bytes = riff(&[(b"VP8X", &canvas(10, 0)), (b"VP8L", &[0x2f, 9, 0x40, 2, 0])]);
                let claims = bytes.len() - 6 - 4;
                bytes[claims..claims + 4].copy_from_slice(&600_000u32.to_le_bytes());
                bytes
            }),
        ];
        for (what, bytes) in refused {
            let drawn = drawn(&bytes, said(&bytes, 10, 10), THUMBNAIL_EDGE);
            assert_eq!(drawn, Err(Undrawable::Another), "{what}");
        }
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
        assert!(drawn(&claims, said(&claims, 16, 16), THUMBNAIL_EDGE).is_ok(), "the picture itself is whole");
        let frame = frame_of(&[(b"VP8L", &[0x2f], 1)]);
        let large = riff(&[(b"VP8X", &canvas(7000, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &frame)]);
        assert_eq!(drawn(&large, said(&large, 7000, 7000), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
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
        assert_eq!(drawn(&still, said(&still, 16, 16), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        // The transparency of a lossy picture is lossless data of its own.
        let mut alpha = vec![1];
        alpha.extend_from_slice(&full);
        let transparent = riff(&[(b"VP8X", &canvas(16, 16)), (b"ALPH", &alpha), (b"VP8 ", &lossy(16))]);
        assert_eq!(drawn(&transparent, said(&transparent, 16, 16), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        let mut frame = vec![0, 0, 0, 0, 0, 0, 15, 0, 0, 15, 0, 0, 0, 0, 0, 0];
        frame.extend_from_slice(&riff(&[(b"VP8L", &full)])[12..]);
        let moving = riff(&[(b"VP8X", &canvas(16, 2)), (b"ANIM", &[0; 6]), (b"ANMF", &frame)]);
        assert_eq!(drawn(&moving, said(&moving, 16, 16), THUMBNAIL_EDGE), Err(Undrawable::TooLarge));
        // Its name says nothing: transparency as it is, is not lossless.
        alpha[0] = 0;
        assert!(webp_held(&riff(&[(b"ALPH", &alpha)]), 16, 16).is_ok_and(|held| held.bytes < 10_000));

        let fits = riff(&[(b"VP8L", &full_of_tables(20_000))]);
        assert_eq!(drawn(&fits, said(&fits, 16, 16), THUMBNAIL_EDGE).map(|drawn| drawn.0), Ok((16, 16)));
    }

    /// A GIF's first frame may say it is larger than the screen: it is
    /// counted against what is left, before it is taken.
    #[test]
    fn a_gifs_frame_is_bounded_whatever_it_says() {
        let mut bytes = b"GIF89a\x0a\0\x0a\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        bytes.extend_from_slice(b"\x2c\0\0\0\0\xff\xff\xff\xff\0\x02\x02\x4c\x01\0\x3b");
        let result = drawn(&bytes, said(&bytes, 10, 10), THUMBNAIL_EDGE);
        assert!(matches!(result, Err(Undrawable::TooLarge | Undrawable::Damaged(_))), "{result:?}");
    }

    /// A photo that its camera marked as lying on its side is stood up, as
    /// the user's own attachments are.
    #[test]
    fn a_photo_on_its_side_is_stood_up() {
        let bytes = on_its_side(&encoded(ImageFormat::Jpeg, 60, 30));
        assert_eq!(drawn(&bytes, said(&bytes, 60, 30), THUMBNAIL_EDGE).unwrap().0, (30, 60));
    }

    /// The JPEG `plain`, marked as a camera on its side does.
    fn on_its_side(plain: &[u8]) -> Vec<u8> {
        let exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut bytes = plain[..2].to_vec();
        bytes.extend_from_slice(&[0xff, 0xe1]);
        bytes.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
        bytes.extend_from_slice(exif);
        bytes.extend_from_slice(&plain[2..]);
        bytes
    }
}
