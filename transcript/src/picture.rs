//! What an image's header says of it (OpenSpec change `agents-sent-files`,
//! design decision 3): its width and height, and whether it is one that is
//! drawn. Nothing is decoded: a header is a few fields at known places, read
//! from bytes that may be anyone's.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use serde::{Deserialize, Serialize};

use crate::{ImageType, image_type};

/// The most pixels an image has that is drawn: 50 megapixels.
pub const MAX_PICTURE_PIXELS: u64 = 50_000_000;

/// How many first bytes of a file are enough for [`image_size`]. A JPEG's
/// dimensions come after its camera's data, whose segments are 64 KiB each
/// and in practice few.
pub const PICTURE_HEAD: usize = 1024 * 1024;

/// An image that can be drawn: its type, and dimensions of at least one
/// pixel and at most [`MAX_PICTURE_PIXELS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PictureForm")]
pub struct Picture {
    kind: ImageType,
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
struct PictureForm {
    kind: ImageType,
    width: u32,
    height: u32,
}

impl TryFrom<PictureForm> for Picture {
    type Error = &'static str;

    fn try_from(form: PictureForm) -> Result<Self, Self::Error> {
        Self::new(form.kind, form.width, form.height).ok_or("a picture's dimensions are out of bounds")
    }
}

impl Picture {
    /// `None` when it has no pixels, or too many.
    pub fn new(kind: ImageType, width: u32, height: u32) -> Option<Self> {
        let pixels = u64::from(width) * u64::from(height);
        (1..=MAX_PICTURE_PIXELS).contains(&pixels).then_some(Self { kind, width, height })
    }

    pub fn kind(&self) -> ImageType {
        self.kind
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// An image's width and height in pixels, from its first bytes: a PNG's
/// `IHDR`, a GIF's screen, a WebP's `VP8 `, `VP8L` or `VP8X` chunk, a JPEG's
/// first frame. None when the header doesn't say.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let le16 = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let le24 = |at: usize| Some(u32::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?, *bytes.get(at + 2)?, 0]));
    let byte = |at: usize| bytes.get(at).map(|b| *b as u32);
    let found = match image_type(bytes)? {
        ImageType::Png => {
            let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
            (bytes.get(12..16)? == b"IHDR").then_some(())?;
            (word(16)?, word(20)?)
        }
        ImageType::Gif => (le16(6)?, le16(8)?),
        ImageType::Webp => match bytes.get(12..16)? {
            b"VP8 " => (le16(26)? & 0x3fff, le16(28)? & 0x3fff),
            b"VP8L" => {
                // After the chunk's size and its signature byte, 0x2f.
                let (b1, b2, b3, b4) = (byte(21)?, byte(22)?, byte(23)?, byte(24)?);
                (1 + (b1 | ((b2 & 0x3f) << 8)), 1 + ((b2 >> 6) | (b3 << 2) | ((b4 & 0x0f) << 10)))
            }
            b"VP8X" => (1 + le24(24)?, 1 + le24(27)?),
            _ => return None,
        },
        ImageType::Jpeg => {
            let mut at = 2;
            loop {
                if byte(at)? != 0xff {
                    return None;
                }
                let marker = byte(at + 1)?;
                match marker {
                    // A start of frame, but not a table or arithmetic
                    // coding's conditioning.
                    0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => break (be16(at + 7)?, be16(at + 5)?),
                    // Fill bytes and markers without a length.
                    0xff => at += 1,
                    0x01 | 0xd0..=0xd7 => at += 2,
                    _ => at += 2 + be16(at + 2)? as usize,
                }
            }
        }
    };
    (found.0 > 0 && found.1 > 0).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuzz::XorShift;

    /// The first bytes of images of 300 by 20 pixels, as Pillow writes them.
    fn written() -> Vec<(ImageType, Vec<u8>)> {
        let jpeg = |frame: u8| {
            let mut bytes = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0".to_vec();
            for table in 0..2 {
                bytes.extend_from_slice(&[0xff, 0xdb, 0, 0x43, table]);
                bytes.extend_from_slice(&[0x10; 64]);
            }
            bytes.extend_from_slice(&[0xff, frame]);
            bytes.extend_from_slice(b"\0\x11\x08\0\x14\x01\x2c\x03\x01\x22\0\x02\x11\x01\x03\x11\x01");
            bytes
        };
        vec![
            (ImageType::Png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x2c\0\0\0\x14\x08\x02\0\0\0\xb8\x41\x97\x56".to_vec()),
            (ImageType::Gif, b"GIF87a\x2c\x01\x14\0\x81\0\0".to_vec()),
            (ImageType::Webp, b"RIFF\x72\0\0\0WEBPVP8 \x66\0\0\0\x70\x05\0\x9d\x01\x2a\x2c\x01\x14\0".to_vec()),
            (ImageType::Webp, b"RIFF\x24\0\0\0WEBPVP8L\x17\0\0\0\x2f\x2b\xc1\x04\0".to_vec()),
            (ImageType::Webp, b"RIFF\x74\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\x2b\x01\0\x13\0\0".to_vec()),
            // A baseline and a progressive one.
            (ImageType::Jpeg, jpeg(0xc0)),
            (ImageType::Jpeg, jpeg(0xc2)),
        ]
    }

    #[test]
    fn a_real_header_gives_its_size_and_one_cut_short_none() {
        for (kind, bytes) in written() {
            assert_eq!(image_type(&bytes), Some(kind));
            assert_eq!(image_size(&bytes), Some((300, 20)), "{kind}");
            // Up to the byte the last dimension ends with.
            let ends = (0..=bytes.len()).find(|&len| image_size(&bytes[..len]).is_some()).unwrap();
            assert!(ends > 9, "{kind}: {ends}");
            assert!((0..ends).all(|len| image_size(&bytes[..len]).is_none()), "{kind}");
            assert!((ends..=bytes.len()).all(|len| image_size(&bytes[..len]) == Some((300, 20))), "{kind}");
        }
    }

    /// Each type's header gives its size before it is decoded; a size of
    /// zero gives none.
    #[test]
    fn an_images_size_comes_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((640, 480)));
        assert_eq!(image_size(&png[..20]), None, "cut short");
        let gif = b"GIF89a\x20\x03\x58\x02".to_vec();
        assert_eq!(image_size(&gif), Some((800, 600)));
        let riff = |chunk: &[u8], data: &[u8]| {
            let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
            bytes.extend_from_slice(chunk);
            bytes.extend_from_slice(&[0; 4]);
            bytes.extend_from_slice(data);
            bytes
        };
        // Lossy: a frame tag, the start code, then 14-bit sizes.
        assert_eq!(image_size(&riff(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x80\x02\xe0\x01")), Some((640, 480)));
        // Lossless: 0x2f, then width-1 and height-1 in 14 bits each:
        // 639 = 0x27f, 479 = 0x1df.
        let (w, h) = (639u32, 479u32);
        let bits = w | (h << 14);
        let lossless = [0x2f, bits as u8, (bits >> 8) as u8, (bits >> 16) as u8, (bits >> 24) as u8];
        assert_eq!(image_size(&riff(b"VP8L", &lossless)), Some((640, 480)));
        assert_eq!(image_size(&riff(b"VP8X", b"\0\0\0\0\x7f\x02\0\xdf\x01\0")), Some((640, 480)));
        assert_eq!(image_size(&riff(b"ALPH", b"\0\0\0\0\0\0")), None);
        // A JPEG: an APP0 segment skipped, then the frame (SOF0).
        let mut jpeg = b"\xff\xd8\xff\xe0\0\x04ab".to_vec();
        jpeg.extend_from_slice(b"\xff\xc0\0\x11\x08\x01\xe0\x02\x80");
        assert_eq!(image_size(&jpeg), Some((640, 480)));
        let mut tables = b"\xff\xd8\xff\xc4\0\x02".to_vec();
        tables.extend_from_slice(b"\xff\xc2\0\x11\x08\0\x10\0\x20");
        assert_eq!(image_size(&tables), Some((32, 16)), "a table isn't a frame");
        assert_eq!(image_size(b"\xff\xd8\xff\xe0\0\x10"), None, "no frame");
        assert_eq!(image_size(&png[..8]), None);
        let mut zero = png.clone();
        zero[16..20].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(image_size(&zero), None, "nothing to draw");
    }

    /// Bytes that are anyone's: a type's signature and then noise, headers
    /// with bytes changed, and JPEG segments that lead in circles or past
    /// the end. None panics, and each is read once at most.
    #[test]
    fn arbitrary_bytes_never_panic() {
        let mut rng = XorShift::new(0x91c7);
        let written = written();
        for round in 0..20_000 {
            let mut bytes = written[round % written.len()].1.clone();
            for _ in 0..1 + rng.below(8) {
                let at = rng.below(bytes.len());
                bytes[at] = rng.next() as u8;
            }
            bytes.truncate(rng.below(bytes.len() + 1));
            bytes.extend((0..rng.below(64)).map(|_| [0xff, 0, rng.next() as u8][rng.below(3)]));
            if let Some((width, height)) = image_size(&bytes) {
                assert!(width > 0 && height > 0);
            }
        }
        // Fill bytes to the end, and segments of no length.
        let mut fill = b"\xff\xd8".to_vec();
        fill.resize(PICTURE_HEAD, 0xff);
        assert_eq!(image_size(&fill), None);
        let empty: Vec<u8> = b"\xff\xd8".iter().copied().chain([0xff, 0xe1, 0, 0].into_iter().cycle().take(PICTURE_HEAD)).collect();
        assert_eq!(image_size(&empty), None);
    }

    #[test]
    fn a_picture_has_pixels_and_not_too_many() {
        let png = |width, height| Picture::new(ImageType::Png, width, height);
        let picture = png(300, 20).unwrap();
        assert_eq!((picture.kind(), picture.width(), picture.height()), (ImageType::Png, 300, 20));
        assert!(png(1, 1).is_some() && png(10_000, 5_000).is_some());
        for (width, height) in [(0, 20), (300, 0), (10_000, 5_001), (60_000, 60_000), (u32::MAX, u32::MAX)] {
            assert_eq!(png(width, height), None, "{width} by {height}");
            let text = format!(r#"{{"kind":"png","width":{width},"height":{height}}}"#);
            assert!(serde_json::from_str::<Picture>(&text).is_err(), "nor read");
        }
        let text = serde_json::to_string(&picture).unwrap();
        assert_eq!(text, r#"{"kind":"png","width":300,"height":20}"#);
        assert_eq!(serde_json::from_str::<Picture>(&text).unwrap(), picture);
    }
}
