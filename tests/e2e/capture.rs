//! Window captures: the X11 window a process owns, read with `GetImage`
//! (Brindle runs under Xwayland for this), and color checks on cell
//! regions of it.

use std::collections::HashMap;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use x11rb::connection::Connection;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, ImageFormat, MapState, Window};

use crate::brindle::Grid;
#[cfg(target_os = "linux")]
use crate::common::Backoff;
use crate::{Result, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// The form terminals use in OSC 10/11 replies.
    pub fn report(self) -> String {
        let c = |v: u8| format!("{v:02x}{v:02x}");
        format!("rgb:{}/{}/{}", c(self.0), c(self.1), c(self.2))
    }

    /// Within `tolerance` on every channel; text edges are blended.
    pub fn near(self, other: Rgb, tolerance: u8) -> bool {
        self.0.abs_diff(other.0) <= tolerance
            && self.1.abs_diff(other.1) <= tolerance
            && self.2.abs_diff(other.2) <= tolerance
    }
}

/// A rectangle in device pixels, end-exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGB, row by row.
    data: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> Rgb {
        let i = ((y * self.width + x) * 3) as usize;
        Rgb(self.data[i], self.data[i + 1], self.data[i + 2])
    }

    fn pixels(&self, r: PxRect) -> impl Iterator<Item = Rgb> + '_ {
        let (x1, y1) = (r.x1.min(self.width), r.y1.min(self.height));
        (r.y0..y1).flat_map(move |y| (r.x0..x1).map(move |x| self.pixel(x, y)))
    }

    /// How many pixels in `r` are close to `color`.
    pub fn count(&self, r: PxRect, color: Rgb) -> usize {
        self.count_near(r, color, 24)
    }

    /// How many pixels in `r` are within `tolerance` per channel of
    /// `color`, for colours closer together than [`Image::count`] tells
    /// apart (two token sets' surfaces).
    pub fn count_near(&self, r: PxRect, color: Rgb, tolerance: u8) -> usize {
        self.pixels(r).filter(|p| p.near(color, tolerance)).count()
    }

    /// The most common color in `r`, or `None` when `r` is empty or two
    /// colors tie for it: a tie has no answer, and picking one would follow
    /// the map's iteration order, which changes from run to run.
    pub fn dominant(&self, r: PxRect) -> Option<Rgb> {
        let mut counts: HashMap<Rgb, usize> = HashMap::new();
        for p in self.pixels(r) {
            *counts.entry(p).or_default() += 1;
        }
        let most = counts.values().copied().max()?;
        let mut leaders = counts.into_iter().filter(|&(_, n)| n == most).map(|(c, _)| c);
        let leader = leaders.next();
        if leaders.next().is_some() { None } else { leader }
    }

    /// The colors in `r`, most common first, for failure messages.
    pub fn summary(&self, r: PxRect) -> String {
        let mut counts: HashMap<Rgb, usize> = HashMap::new();
        for p in self.pixels(r) {
            *counts.entry(p).or_default() += 1;
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|a| std::cmp::Reverse(a.1));
        counts.iter().take(5).map(|(c, n)| format!("{} x{n}", c.hex())).collect::<Vec<_>>().join(", ")
    }

    /// Fails unless at least `min` pixels in `r` are close to `color`.
    pub fn expect(&self, what: &str, r: PxRect, color: Rgb, min: usize) -> Result {
        let n = self.count(r, color);
        ensure!(n >= min, "{what}: {n} pixels of {} in {r:?} (want {min}); found {}", color.hex(), self.summary(r));
        Ok(())
    }

    /// Fails if more than a few pixels in `r` are close to `color`.
    pub fn expect_none(&self, what: &str, r: PxRect, color: Rgb) -> Result {
        let n = self.count(r, color);
        ensure!(n <= 2, "{what}: {n} pixels of {} in {r:?}; found {}", color.hex(), self.summary(r));
        Ok(())
    }

    /// The colour of the text drawn in `r` over `background`: per channel,
    /// the value farthest from the background's. Subpixel antialiasing
    /// gives each channel its own coverage, so few pixels have the text's
    /// colour on all three at once, but each channel reaches it where a
    /// stroke covers its subpixel.
    pub fn ink(&self, r: PxRect, background: Rgb) -> Rgb {
        let far = |channel: fn(Rgb) -> u8| {
            let bg = channel(background);
            self.pixels(r).map(channel).max_by_key(|v| v.abs_diff(bg)).unwrap_or(bg)
        };
        Rgb(far(|c| c.0), far(|c| c.1), far(|c| c.2))
    }

    /// Fails unless the text in `r` over `background` ([`Image::ink`]) is
    /// drawn in `color`.
    pub fn expect_ink(&self, what: &str, r: PxRect, background: Rgb, color: Rgb) -> Result {
        let ink = self.ink(r, background);
        ensure!(ink.near(color, 24), "{what}: text in {} in {r:?}, want {}; found {}", ink.hex(), color.hex(), self.summary(r));
        Ok(())
    }

    /// Fails if any `tile`-sized block of `r` (a cell's size, in device
    /// pixels) is a third or more `color`: a filled background, such as
    /// a highlighted cell. Scattered pixels near `color`, such as the
    /// coloured edges of subpixel-antialiased text, never fill a block.
    pub fn expect_no_fill(&self, what: &str, r: PxRect, (width, height): (u32, u32), color: Rgb) -> Result {
        let (width, height) = (width.max(1), height.max(1));
        let mut y0 = r.y0;
        while y0 < r.y1 {
            let mut x0 = r.x0;
            while x0 < r.x1 {
                let tile = PxRect { x0, y0, x1: (x0 + width).min(r.x1), y1: (y0 + height).min(r.y1) };
                let area = ((tile.x1 - tile.x0) * (tile.y1 - tile.y0)) as usize;
                let n = self.count(tile, color);
                ensure!(n * 3 < area, "{what}: {n} of {area} pixels of {} in {tile:?}; found {}", color.hex(), self.summary(tile));
                x0 += width;
            }
            y0 += height;
        }
        Ok(())
    }

    pub fn save_ppm(&self, path: &Path) -> std::io::Result<()> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.data);
        std::fs::write(path, out)
    }

    /// A `width` × `height` image whose pixel at (x, y) is `paint(x, y)`,
    /// for the self-tests of the cases' measures.
    pub fn painted(width: u32, height: u32, paint: impl Fn(u32, u32) -> Rgb) -> Image {
        let mut data = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                let c = paint(x, y);
                data.extend_from_slice(&[c.0, c.1, c.2]);
            }
        }
        Image { width, height, data }
    }

    /// The whole image, as a rectangle.
    pub fn all(&self) -> PxRect {
        PxRect { x0: 0, y0: 0, x1: self.width, y1: self.height }
    }

    /// Where `self` and `other`, two captures of the same window, differ
    /// within `r`: the pixels more than `tolerance` apart on some channel.
    pub fn changes(&self, other: &Image, r: PxRect, tolerance: u8) -> Result<Changes> {
        ensure!((self.width, self.height) == (other.width, other.height), "the window changed size");
        let (x1, y1) = (r.x1.min(self.width), r.y1.min(self.height));
        let mut changes = Changes { count: 0, bbox: None, color: None };
        let mut colors: HashMap<Rgb, usize> = HashMap::new();
        for y in r.y0..y1 {
            for x in r.x0..x1 {
                let p = self.pixel(x, y);
                if p.near(other.pixel(x, y), tolerance) {
                    continue;
                }
                changes.count += 1;
                *colors.entry(p).or_default() += 1;
                changes.bbox = Some(match changes.bbox {
                    None => PxRect { x0: x, y0: y, x1: x + 1, y1: y + 1 },
                    Some(b) => PxRect { x0: b.x0.min(x), y0: b.y0.min(y), x1: b.x1.max(x + 1), y1: b.y1.max(y + 1) },
                });
            }
        }
        changes.color = colors.into_iter().max_by_key(|&(_, n)| n).map(|(c, _)| c);
        Ok(changes)
    }

    /// The runs of pixels within `tolerance` of `color` along row `y`, from
    /// column `x0` up to `x1`: each run's first column and the one after its
    /// last.
    pub fn runs_in_row(&self, y: u32, (x0, x1): (u32, u32), color: Rgb, tolerance: u8) -> Vec<(u32, u32)> {
        if y >= self.height {
            return Vec::new();
        }
        runs((x0..x1.min(self.width)).map(|x| (x, self.pixel(x, y).near(color, tolerance))))
    }

    /// As [`Image::runs_in_row`], down column `x` from row `y0` up to `y1`.
    pub fn runs_in_column(&self, x: u32, (y0, y1): (u32, u32), color: Rgb, tolerance: u8) -> Vec<(u32, u32)> {
        if x >= self.width {
            return Vec::new();
        }
        runs((y0..y1.min(self.height)).map(|y| (y, self.pixel(x, y).near(color, tolerance))))
    }
}

/// Where two captures differ ([`Image::changes`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Changes {
    /// How many pixels differ.
    pub count: usize,
    /// The rectangle round them, when any do.
    pub bbox: Option<PxRect>,
    /// The most common colour the differing pixels have in the first
    /// capture.
    pub color: Option<Rgb>,
}

/// The runs of `true` in a line of `(position, matches)`, as the first
/// position and the one after the last.
fn runs(line: impl Iterator<Item = (u32, bool)>) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut open: Option<u32> = None;
    let mut end = 0;
    for (at, matches) in line {
        end = at + 1;
        match (matches, open) {
            (true, None) => open = Some(at),
            (false, Some(start)) => {
                runs.push((start, at));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        runs.push((start, end));
    }
    runs
}

/// The cell grid of a terminal, in device pixels.
#[derive(Debug, Clone, Copy)]
pub struct Cells {
    x: f32,
    y: f32,
    cell_width: f32,
    line_height: f32,
    scale: f32,
}

impl Cells {
    /// From the dumped grid of the active terminal, counting cells from
    /// `left`,`top` cells to its left and above it (`0, 0` for its own).
    pub fn from_pane(grid: Grid, left: u16, top: u16) -> Cells {
        Cells {
            x: grid.x - grid.cell_width * left as f32,
            y: grid.y - grid.line_height * top as f32,
            cell_width: grid.cell_width,
            line_height: grid.line_height,
            scale: grid.scale,
        }
    }

    /// A cell's size in device pixels, rounded up.
    pub fn cell_px(&self) -> (u32, u32) {
        ((self.cell_width * self.scale).ceil() as u32, (self.line_height * self.scale).ceil() as u32)
    }

    /// `cols` x `rows` cells starting at `col`,`row`.
    pub fn rect(&self, col: u16, row: u16, cols: u16, rows: u16) -> PxRect {
        let px = |v: f32| (v * self.scale).round().max(0.0) as u32;
        PxRect {
            x0: px(self.x + self.cell_width * col as f32),
            y0: px(self.y + self.line_height * row as f32),
            x1: px(self.x + self.cell_width * (col + cols) as f32),
            y1: px(self.y + self.line_height * (row + rows) as f32),
        }
    }
}

/// Window captures are X11-only; cases that need them run on Linux.
#[cfg(not(target_os = "linux"))]
pub fn grab(_display: &str, _pid: u32, _slow: f64) -> Result<Image> {
    Err("window captures need X11".into())
}

/// Without X11 no window is ever seen: the receiver reports a closed channel.
#[cfg(not(target_os = "linux"))]
pub fn watch_window(_display: &str, _pid: u32, _slow: f64) -> std::sync::mpsc::Receiver<std::time::Instant> {
    std::sync::mpsc::channel().1
}

/// Polls every 100 ms, on a thread of its own, for the viewable X11 window
/// whose `_NET_WM_PID` is `pid`, and sends when it first appeared. Brindle
/// times its steps and its dump from its window opening, so captures count
/// from this moment, not from the spawn. It gives up after the window wait
/// (`WINDOW_WAIT_SECS` scaled by `slow`), and the channel then closes.
#[cfg(target_os = "linux")]
pub fn watch_window(display: &str, pid: u32, slow: f64) -> std::sync::mpsc::Receiver<Instant> {
    let (tx, rx) = std::sync::mpsc::channel();
    let display = display.to_string();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs_f64(WINDOW_WAIT_SECS * slow);
        let Ok((conn, screen)) = x11rb::connect(Some(&display)) else { return };
        let root = conn.setup().roots[screen].root;
        let Some(atom) = conn.intern_atom(false, b"_NET_WM_PID").ok().and_then(|c| c.reply().ok()).map(|r| r.atom)
        else {
            return;
        };
        let mut backoff = Backoff::default();
        while Instant::now() < deadline {
            if find_window(&conn, root, atom, pid).is_some() {
                tx.send(Instant::now()).ok();
                return;
            }
            backoff.wait();
        }
    });
    rx
}

/// How long `grab` waits for the window to be viewable, before `slow`
/// (`BRINDLE_E2E_SLOW`) scales it. A cold first launch on a loaded runner
/// (lavapipe, an empty font cache) can take most of it; on a passing run the
/// wait ends as soon as the window is up.
pub const WINDOW_WAIT_SECS: f64 = 10.0;

/// Captures the viewable X11 window whose `_NET_WM_PID` is `pid`, waiting
/// for it up to `WINDOW_WAIT_SECS` scaled by `slow`.
#[cfg(target_os = "linux")]
pub fn grab(display: &str, pid: u32, slow: f64) -> Result<Image> {
    let (conn, screen) = x11rb::connect(Some(display)).map_err(|e| format!("X display {display}: {e}"))?;
    let root = conn.setup().roots[screen].root;
    let atom = conn
        .intern_atom(false, b"_NET_WM_PID")
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .atom;
    let deadline = Instant::now() + Duration::from_secs_f64(WINDOW_WAIT_SECS * slow);
    let mut backoff = Backoff::default();
    let window = loop {
        if let Some(w) = find_window(&conn, root, atom, pid) {
            break w;
        }
        ensure!(Instant::now() < deadline, "no viewable window for pid {pid} on {display}");
        backoff.wait();
    };
    let geometry = conn.get_geometry(window).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    // A window that hasn't presented a frame yet reads back as all zeros,
    // which no theme paints; a loaded machine (lavapipe on CI) can get there.
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut backoff = Backoff::default();
    let image = loop {
        let image = conn
            .get_image(ImageFormat::Z_PIXMAP, window, 0, 0, geometry.width, geometry.height, !0)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| format!("GetImage: {e}"))?;
        if image.data.as_chunks::<4>().0.iter().any(|px| px[..3] != [0, 0, 0]) || Instant::now() >= deadline {
            break image;
        }
        backoff.wait();
    };
    ensure!(image.depth >= 24, "unexpected window depth {}", image.depth);
    let mut data = Vec::with_capacity(geometry.width as usize * geometry.height as usize * 3);
    for px in image.data.as_chunks::<4>().0 {
        data.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    Ok(Image { width: geometry.width.into(), height: geometry.height.into(), data })
}

/// Asks the window of `pid` to close, as a window manager's close button
/// does: a `WM_DELETE_WINDOW` client message (a protocol message to that
/// window, not input).
///
/// It returns only once the server has processed the request. The server
/// drops whatever it hasn't read from a client that hung up (a hang-up is an
/// error to its poll loop, and it closes the client before reading), so a
/// send, flush and disconnect could lose the message. A window manager keeps
/// its connection open, so its close button never races like this.
#[cfg(target_os = "linux")]
pub fn request_close(display: &str, pid: u32) -> Result {
    use x11rb::protocol::xproto::{ClientMessageEvent, EventMask};
    let (conn, screen) = x11rb::connect(Some(display)).map_err(|e| format!("X display {display}: {e}"))?;
    let root = conn.setup().roots[screen].root;
    let atom = |name: &[u8]| -> Result<Atom> {
        Ok(conn.intern_atom(false, name).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom)
    };
    let (pid_atom, protocols, delete) = (atom(b"_NET_WM_PID")?, atom(b"WM_PROTOCOLS")?, atom(b"WM_DELETE_WINDOW")?);
    let window = find_window(&conn, root, pid_atom, pid).ok_or_else(|| format!("no viewable window for pid {pid}"))?;
    let event = ClientMessageEvent::new(32, window, protocols, [delete, x11rb::CURRENT_TIME, 0, 0, 0]);
    // `check` adds a round trip and waits for it; requests are handled in
    // order, so the client message has been delivered when it returns.
    conn.send_event(false, window, EventMask::NO_EVENT, event)
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| format!("WM_DELETE_WINDOW to {window:#x}: {e}"))?;
    Ok(())
}

/// Asks the window of `pid` to close, as its close button does: a
/// `WM_CLOSE` message to that window, not input.
#[cfg(windows)]
pub fn request_close(_display: &str, pid: u32) -> Result {
    let window = crate::winproc::window_of(pid).ok_or_else(|| format!("no visible window for pid {pid}"))?;
    crate::winproc::post_close(window)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn request_close(_display: &str, _pid: u32) -> Result {
    Err("closing a window by WM_DELETE_WINDOW needs X11".into())
}

#[cfg(target_os = "linux")]
fn find_window(conn: &impl Connection, window: Window, atom: Atom, pid: u32) -> Option<Window> {
    let owned = conn
        .get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()
        .and_then(|r| r.value32().and_then(|mut v| v.next()))
        == Some(pid);
    if owned {
        let attrs = conn.get_window_attributes(window).ok()?.reply().ok()?;
        if attrs.map_state == MapState::VIEWABLE {
            return Some(window);
        }
    }
    let tree = conn.query_tree(window).ok()?.reply().ok()?;
    tree.children.iter().find_map(|&child| find_window(conn, child, atom, pid))
}

pub fn self_test() -> Result {
    let grid = Grid { x: 6.0 + 8.5 * 51.0, y: 51.0 + 18.0, cell_width: 8.5, line_height: 18.0, scale: 2.0 };
    let cells = Cells::from_pane(grid, 51, 1);
    ensure!(cells.rect(0, 0, 1, 1) == PxRect { x0: 12, y0: 102, x1: 29, y1: 138 }, "{:?}", cells.rect(0, 0, 1, 1));
    ensure!(cells.rect(51, 1, 2, 1) == PxRect { x0: 879, y0: 138, x1: 913, y1: 174 }, "{:?}", cells.rect(51, 1, 2, 1));
    ensure!(Rgb(0x10, 0x20, 0x30).report() == "rgb:1010/2020/3030", "report");
    ensure!(Rgb(100, 100, 100).near(Rgb(120, 90, 100), 24) && !Rgb(0, 0, 0).near(Rgb(30, 0, 0), 24), "near");
    ensure!(cells.cell_px() == (17, 36), "cell size {:?}", cells.cell_px());
    self_test_text()
}

/// Text checks that hold under subpixel antialiasing: the ink colour of
/// text whose pixels each reach the text's colour on one channel only, and
/// a filled cell told from text edges in a colour near it.
fn self_test_text() -> Result {
    const BG: Rgb = Rgb(0x10, 0x14, 0x18);
    const TEXT: Rgb = Rgb(0xa0, 0xa0, 0xa0);
    const FILL: Rgb = Rgb(0x20, 0x50, 0x90);
    let image = |paint: &dyn Fn(u32, u32) -> Option<Rgb>| {
        let mut data = Vec::new();
        for y in 0..20 {
            for x in 0..40 {
                let c = paint(x, y).unwrap_or(BG);
                data.extend_from_slice(&[c.0, c.1, c.2]);
            }
        }
        Image { width: 40, height: 20, data }
    };
    // A subpixel stroke: red full on one column, green on the next, blue
    // on the third, as the edges of a 1px stem come out.
    let stroke = image(&|x, _| match x {
        5 => Some(Rgb(0xa0, 0x40, 0x20)),
        6 => Some(Rgb(0x30, 0xa0, 0x40)),
        7 => Some(Rgb(0x20, 0x50, 0x9c)),
        _ => None,
    });
    let whole = PxRect { x0: 0, y0: 0, x1: 40, y1: 20 };
    ensure!(stroke.count(whole, TEXT) == 0, "no pixel is the text's colour on all channels");
    ensure!(stroke.ink(whole, BG) == Rgb(0xa0, 0xa0, 0x9c), "ink {}", stroke.ink(whole, BG).hex());
    stroke.expect_ink("the stroke", whole, BG, TEXT)?;
    ensure!(stroke.expect_ink("the stroke", whole, BG, Rgb(0xc0, 0xc0, 0xc0)).is_err(), "a brighter text passed");
    ensure!(stroke.ink(PxRect { x0: 20, y0: 0, x1: 40, y1: 20 }, BG) == BG, "an empty area's ink is the background");
    // The blue edge is near the fill colour, but fills no cell.
    ensure!(stroke.count(whole, FILL) == 20, "the edge counts as near the fill");
    stroke.expect_no_fill("text edges", whole, (8, 10), FILL)?;
    // A filled cell, even straddling two tiles, fails.
    let filled = image(&|x, y| ((20..28).contains(&x) && y < 10).then_some(FILL));
    ensure!(filled.expect_no_fill("a filled cell", whole, (8, 10), FILL).is_err(), "a filled cell across two tiles passed");
    ensure!(
        filled.expect_no_fill("a filled cell", PxRect { x0: 4, ..whole }, (8, 10), FILL).is_err(),
        "a filled cell on one tile passed"
    );
    Ok(())
}

/// Runs along a row or a column, and the changes between two captures.
pub fn self_test_scan() -> Result {
    const BG: Rgb = Rgb(0x28, 0x20, 0x20);
    const LINE: Rgb = Rgb(0x36, 0x2f, 0x2f);
    const RING: Rgb = Rgb(0x94, 0x54, 0x10);
    let image = |paint: &dyn Fn(u32, u32) -> Option<Rgb>| {
        let mut data = Vec::new();
        for y in 0..20 {
            for x in 0..30 {
                let c = paint(x, y).unwrap_or(BG);
                data.extend_from_slice(&[c.0, c.1, c.2]);
            }
        }
        Image { width: 30, height: 20, data }
    };
    // Two 1px card borders with a 6px gap between them, at columns 5 and 12.
    let cards = image(&|x, _| [5, 12].contains(&x).then_some(LINE));
    let got = cards.runs_in_row(3, (0, 30), LINE, 2);
    ensure!(got == [(5, 6), (12, 13)], "border runs: {got:?}");
    ensure!(cards.runs_in_row(3, (6, 12), BG, 2) == [(6, 12)], "gap run");
    ensure!(cards.runs_in_row(3, (0, 99), BG, 2) == [(0, 5), (6, 12), (13, 30)], "background runs, to the edge");
    ensure!(cards.runs_in_column(5, (0, 20), LINE, 2) == [(0, 20)], "a border down a column");
    ensure!(cards.runs_in_row(25, (0, 30), LINE, 2).is_empty(), "a row past the bottom");
    // A tight tolerance tells the border from a near colour.
    ensure!(cards.runs_in_row(3, (0, 30), Rgb(0x25, 0x29, 0x2c), 2).is_empty(), "near colour matched");
    // A count as tight: the border's two columns, and no background
    // pixel counted as the near window surface.
    let whole = PxRect { x0: 0, y0: 0, x1: 30, y1: 20 };
    ensure!(cards.count_near(whole, LINE, 3) == 40, "border pixels: {}", cards.count_near(whole, LINE, 3));
    ensure!(cards.count_near(whole, Rgb(0x11, 0x14, 0x17), 3) == 0, "a near colour counted");
    ensure!(cards.count(whole, Rgb(0x11, 0x14, 0x17)) > 0, "the loose count takes it");

    // A ring 1px wide round columns 3..=8, rows 2..=6, added to `cards`.
    let ringed = image(&|x, y| {
        let band = ((3..=8).contains(&x) && [2, 6].contains(&y)) || ((2..=6).contains(&y) && [3, 8].contains(&x));
        if band { Some(RING) } else { [5, 12].contains(&x).then_some(LINE) }
    });
    let all = ringed.all();
    let got = ringed.changes(&cards, all, 16)?;
    ensure!(got.bbox == Some(PxRect { x0: 3, y0: 2, x1: 9, y1: 7 }), "ring box: {got:?}");
    ensure!(got.count == 2 * 6 + 2 * 3, "ring pixels: {got:?}");
    ensure!(got.color == Some(RING), "ring colour: {got:?}");
    let none = cards.changes(&cards, all, 16)?;
    ensure!(none == Changes { count: 0, bbox: None, color: None }, "no change: {none:?}");
    let outside = ringed.changes(&cards, PxRect { x0: 10, y0: 0, x1: 30, y1: 20 }, 16)?;
    ensure!(outside.count == 0, "a change outside the region: {outside:?}");

    // A face's 1px top border over its fill: two rows from the edge tie,
    // which has no dominant colour (it used to follow the map's order), and
    // a third row of fill decides it.
    let face = image(&|_, y| (y == 9).then_some(LINE));
    let band = |rows: u32| PxRect { x0: 4, y0: 9, x1: 26, y1: 9 + rows };
    for _ in 0..20 {
        ensure!(face.dominant(band(2)).is_none(), "a tie gave {:?}", face.dominant(band(2)));
    }
    ensure!(face.dominant(band(3)) == Some(BG), "two rows of fill in three: {:?}", face.dominant(band(3)));
    ensure!(face.dominant(PxRect { x0: 4, y0: 9, x1: 4, y1: 12 }).is_none(), "an empty rectangle");
    Ok(())
}
