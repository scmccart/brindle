//! The Thumbnail page.

use std::sync::Arc;

use brindle_ui::{Thumbnail, ThumbnailState};
use gpui::{ImageFormat, ImageSource};

use crate::check::*;
use crate::*;

/// The tile's picture is drawn: its centre is not the muted square that a
/// tile with no picture has, and the tiles that wait, load or failed are as
/// tall as the one that shows.
pub(crate) async fn thumbnail_draws_its_picture(c: &mut Checker) -> Check {
    let wide = c.reveal("thumb-wide").await?;
    let sizes: Vec<_> = ["thumb-waiting", "thumb-loading", "thumb-failed"]
        .into_iter()
        .map(|name| c.recorded(name).map(|bounds| bounds.size))
        .collect::<Result<_, _>>()?;
    ensure!(sizes.iter().all(|size| size.width == wide.size.width), "the tiles differ in width: {wide:?} {sizes:?}");
    ensure!(sizes.windows(2).all(|pair| pair[0] == pair[1]), "a waiting, a loading and a failed tile differ in size: {sizes:?}");
    // The pictures are decoded by gpui's image loader, which paints them
    // once they are ready: the centre of the wide tile's picture stops being
    // what a tile with no picture has there.
    let failed = c.recorded("thumb-failed")?;
    let none = c.pixel(point(failed.left() + px(12.), failed.top() + px(12.))).await?;
    let at = point(wide.left() + wide.size.width / 2., wide.top() + px(30.));
    let mut drawn = false;
    for _ in 0..600 {
        c.tick().await;
        drawn = !near(c.pixel(at).await?, none);
        if drawn {
            break;
        }
    }
    ensure!(drawn, "the wide tile's picture never replaced the muted square ({none:?})");
    Ok(())
}

/// A colour of `hue` degrees, `saturation` and `lightness` in percent, as
/// 8-bit RGB.
fn hsl(hue: u32, saturation: f32, lightness: f32) -> [u8; 3] {
    let rgba: gpui::Rgba = gpui::hsla(hue as f32 / 360., saturation / 100., lightness / 100., 1.).into();
    [(rgba.r * 255.).round() as u8, (rgba.g * 255.).round() as u8, (rgba.b * 255.).round() as u8]
}

/// `data` as a stored (uncompressed) zlib stream.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = data.chunks(65_535).collect();
    for (at, block) in blocks.iter().enumerate() {
        out.push(u8::from(at + 1 == blocks.len()));
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend(*block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend(((b << 16) | a).to_be_bytes());
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Sample art of `width` by `height`, in the colours of `hue`: a window with
/// a sidebar and a few bars, as the mockup of the change `agents-sent-files`
/// shows, as a PNG that gpui draws as any picture.
pub(crate) fn art(hue: u32, width: u32, height: u32) -> ImageSource {
    let (page, side, title) = (hsl(hue, 30., 24.), hsl(hue, 30., 16.), hsl(hue, 50., 75.));
    let mut raw = Vec::with_capacity(((width * 3 + 1) * height) as usize);
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            // On the mockup's 160 by 90 grid.
            let (u, v) = (x * 160 / width, y * 90 / height);
            let bar = (0..3u32).find(|n| (44 + n * 36..74 + n * 36).contains(&u) && (30..76 - n * (hue % 3) * 8).contains(&v));
            let colour = match bar {
                Some(n) => hsl(hue, 35., 38. + n as f32 * 7.),
                None if (44..104).contains(&u) && (12..20).contains(&v) => title,
                None if u < 34 => side,
                None => page,
            };
            raw.extend(colour);
        }
    }
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        png.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = kind.iter().chain(data).copied().collect();
        png.extend(&body);
        png.extend(crc32(&body).to_be_bytes());
    };
    let header: Vec<u8> = [width.to_be_bytes().as_slice(), height.to_be_bytes().as_slice(), &[8, 2, 0, 0, 0]].concat();
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &zlib(&raw));
    chunk(b"IEND", &[]);
    ImageSource::Image(Arc::new(gpui::Image::from_bytes(ImageFormat::Png, png)))
}

impl Gallery {
    pub(crate) fn thumbnail_section(&self, cx: &mut Context<Self>) -> Div {
        // Two thumbnails with a file between them in a conversation: the
        // tiles take their final size before the pictures arrive.
        let row = |tiles: Vec<(&'static str, Thumbnail)>| {
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap_2()
                .children(tiles.into_iter().map(|(name, tile)| recorded(tile, name, &self.records)))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Thumbnail", cx))
            .child(heading("Shown, a wide picture and a tall one", cx))
            .child(row(vec![
                ("thumb-wide", Thumbnail::new("thumb-wide-tile", "home-page.png", (1600, 900), ThumbnailState::Shown(art(210, 160, 90)))),
                (
                    "thumb-tall",
                    Thumbnail::new("thumb-tall-tile", "phone-screenshot-with-a-long-name.png", (450, 800), ThumbnailState::Shown(art(150, 90, 160))),
                ),
            ]))
            .child(heading("Waiting, loading, and one that can't be drawn: the same size", cx))
            .child(row(vec![
                ("thumb-waiting", Thumbnail::new("thumb-waiting-tile", "settings-page.png", (1600, 900), ThumbnailState::Waiting)),
                ("thumb-loading", Thumbnail::new("thumb-loading-tile", "settings-page.png", (1600, 900), ThumbnailState::Loading)),
                ("thumb-failed", Thumbnail::new("thumb-failed-tile", "settings-page.png", (1600, 900), ThumbnailState::Failed)),
            ]))
            .child(heading("A very wide picture", cx))
            .child(row(vec![("thumb-panorama", Thumbnail::new("thumb-panorama-tile", "panorama.png", (9000, 300), ThumbnailState::Loading))]))
    }
}
