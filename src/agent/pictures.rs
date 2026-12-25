//! Pictures an agent sent, as GPUI draws them (OpenSpec change
//! `agents-sent-files`, design decisions 7 and 9): a copy's pieces in, an
//! image out. `brindle-pictures` decodes and scales within its limits; what
//! is here is what of it needs GPUI, and the line:
//!
//! It never runs on the UI thread. [`draw`] is slow, and only the background
//! executor calls it. One picture is decoded at a time in the whole app, so
//! the crate's bounds hold however many zones ask: a zone waits for the
//! [`Turn`] in a task of its own, which holds no thread and leaves the line
//! when its picture isn't wanted any more.

use std::sync::Arc;

use brindle_pictures::{Frame, Header, Kind, MAX_PIXELS};
pub use brindle_pictures::Undrawable;
use futures::lock::{Mutex, OwnedMutexGuard};
use gpui::{App, Global, RenderImage};

use crate::agent::transcript::{ImageType, MAX_PICTURE_PIXELS, Picture};

const _: () = assert!(MAX_PIXELS == MAX_PICTURE_PIXELS);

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
    let mut pixels = brindle_pictures::draw(&bytes, header(picture), edge)?;
    // GPUI draws BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

/// What the server said `picture` is, as the crate takes it.
fn header(picture: Picture) -> Header {
    let kind = match picture.kind() {
        ImageType::Png => Kind::Png,
        ImageType::Jpeg => Kind::Jpeg,
        ImageType::Gif => Kind::Gif,
        ImageType::Webp => Kind::Webp,
    };
    Header { kind, width: picture.width(), height: picture.height() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_pictures::RgbaImage;

    /// In pieces, as they come: one frame, its colours in GPUI's order.
    #[test]
    fn a_pictures_pieces_are_drawn_as_gpui_takes_them() {
        let mut image = RgbaImage::new(600, 300);
        image.pixels_mut().for_each(|pixel| pixel.0 = [200, 10, 20, 255]);
        let bytes = brindle_pictures::png(&image).unwrap();
        let drawn = |picture: Option<Picture>, edge| {
            let turn = futures::executor::block_on(DecodeLine::default().turn());
            draw(turn, bytes.chunks(100).map(<[u8]>::to_vec).collect(), picture.unwrap(), edge)
        };
        let small = drawn(Picture::new(ImageType::Png, 600, 300), 264).unwrap();
        assert_eq!((small.frame_count(), small.size(0).width.0, small.size(0).height.0), (1, 264, 132));
        assert_eq!(small.as_bytes(0).unwrap()[..4], [20, 10, 200, 255]);
        for said in [Picture::new(ImageType::Webp, 600, 300), Picture::new(ImageType::Png, 300, 600)] {
            assert!(matches!(drawn(said, 264), Err(Undrawable::Another)));
        }
    }
}
