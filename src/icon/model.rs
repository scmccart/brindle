//! The app icon's decisions (OpenSpec change `themed-app-icon`): which icon
//! a theme gives ([`AppIcon::for_theme`]), its SVG ([`svg`], the shipped
//! drawing with its five colours swapped), rasterizing it ([`png`],
//! [`ladder`]), the `.ico` container ([`ico`]), the sizes a window takes
//! ([`window_sizes`]), what the launcher refresh does over the facts the
//! seam gathers ([`launcher_plan`]), the latest-wins tracker renders go
//! through ([`Latest`]), and where `--install-desktop` puts the shortcut's
//! icon ([`shortcut_icon_dir`]).
//!
//! A whole pure module: it reads no file, clock or environment. The shell
//! (`super`) and the seam (`crate::desktop`) gather and apply.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use resvg::{tiny_skia, usvg};

use crate::theme::{Color, IconColors, Theme, builtin_theme};

/// The shipped drawing, which is also the template.
pub const SHIPPED_SVG: &str = include_str!("../../assets/brindle.svg");

/// The shipped `.ico` and toast PNG (`scripts/render-icons.sh` renders them
/// from [`SHIPPED_SVG`]), written as they are for [`AppIcon::Shipped`].
pub const SHIPPED_ICO: &[u8] = include_bytes!("../../assets/windows/brindle.ico");
pub const SHIPPED_PNG: &[u8] = include_bytes!("../../assets/windows/brindle-256.png");

/// The sizes the `.ico` holds, as `scripts/render-icons.sh` renders them.
pub const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// The size of the toast's PNG (`IconUri`).
pub const TOAST_SIZE: u32 = 256;

/// The shipped SVG's five stop colours, in [`IconColors`]' order: the
/// tile's top and bottom, then the coat's top, middle and bottom. A unit
/// test fails when the drawing's colours change without this table.
pub const SHIPPED_STOPS: [&str; 5] = ["#1e1915", "#0f0d0b", "#f2c27a", "#d0843b", "#9c5226"];

/// The icon a theme gives (decision 2): the shipped one, untouched, when
/// its colours are brindle-dark's, else the drawing in its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppIcon {
    Shipped,
    Themed(IconColors),
}

impl AppIcon {
    /// [`AppIcon::Shipped`] when `theme`'s icon colours are brindle-dark's
    /// (a renamed copy of it included), else [`AppIcon::Themed`].
    pub fn for_theme(theme: &Theme) -> AppIcon {
        let colors = theme.icon_colors();
        let shipped = builtin_theme("brindle-dark").map(|dark| dark.icon_colors());
        if shipped == Some(colors) { AppIcon::Shipped } else { AppIcon::Themed(colors) }
    }
}

/// The five colours in [`SHIPPED_STOPS`]' order.
fn stops(colors: &IconColors) -> [Color; 5] {
    [colors.tile[0], colors.tile[1], colors.coat[0], colors.coat[1], colors.coat[2]]
}

/// The icon's SVG: the shipped drawing, with the themed colours in place of
/// its five stop colours (decision 3).
pub fn svg(icon: &AppIcon) -> Cow<'static, str> {
    match icon {
        AppIcon::Shipped => Cow::Borrowed(SHIPPED_SVG),
        AppIcon::Themed(colors) => {
            let mut text = SHIPPED_SVG.to_string();
            for (old, new) in SHIPPED_STOPS.iter().zip(stops(colors)) {
                text = text.replace(&format!("stop-color=\"{old}\""), &format!("stop-color=\"{new}\""));
            }
            Cow::Owned(text)
        }
    }
}

/// Why an icon couldn't be rasterized. Closed, so the shell names each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    /// The SVG didn't parse.
    Svg(String),
    /// No pixmap of that size: 0, or too large.
    Size(u32),
    /// The PNG encoder failed.
    Png(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Svg(why) => write!(f, "the icon's SVG: {why}"),
            RenderError::Size(px) => write!(f, "no {px} px icon"),
            RenderError::Png(why) => write!(f, "encoding the icon's PNG: {why}"),
        }
    }
}

/// `svg` drawn on a `px`-square transparent pixmap. Default options load
/// no fonts, and the drawing has no text or external reference, so this
/// reads nothing.
fn pixmap(svg: &str, px: u32) -> Result<tiny_skia::Pixmap, RenderError> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| RenderError::Svg(e.to_string()))?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px).ok_or(RenderError::Size(px))?;
    let size = tree.size();
    let transform = tiny_skia::Transform::from_scale(px as f32 / size.width(), px as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}

/// `svg` rasterized at `px` square, as PNG bytes (decision 4).
pub fn png(svg: &str, px: u32) -> Result<Vec<u8>, RenderError> {
    pixmap(svg, px)?.encode_png().map_err(|e| RenderError::Png(e.to_string()))
}

/// `svg` at every size in [`SIZES`], as `(size, PNG)` pairs.
pub fn ladder(svg: &str) -> Result<Ladder, RenderError> {
    SIZES.iter().map(|&px| png(svg, px).map(|bytes| (px, bytes))).collect()
}

/// An `.ico` holding `images` (`(size, PNG)` pairs, square), laid out as
/// `scripts/render-icons.sh` writes it: the ICONDIR, one 16-byte entry per
/// image (a size of 256 written as 0), then the PNGs in the same order.
pub fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let header = 6 + 16 * images.len();
    let mut out = Vec::with_capacity(header + images.iter().map(|(_, png)| png.len()).sum::<usize>());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = header as u32;
    for (px, png) in images {
        let side = (*px & 0xff) as u8;
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}

/// The ladder sizes a window's small and big icons take, for the system's
/// small and big icon metrics at the window's DPI: the nearest size at or
/// above each, else 256 (decision 6).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn window_sizes(small_metric: u32, big_metric: u32) -> (u32, u32) {
    let pick = |metric: u32| SIZES.iter().copied().find(|&px| px >= metric).unwrap_or(256);
    (pick(small_metric), pick(big_metric))
}

/// What a window is given: the executable's icon back, or the themed
/// icon's rendered ladder (`(size, PNG)` pairs, [`SIZES`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowIcon {
    Shipped,
    Themed(std::sync::Arc<Ladder>),
}

impl WindowIcon {
    /// The PNG for a `px` icon from a themed ladder: the size itself, else
    /// the largest (`None` for the shipped icon, or an empty ladder).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn png(&self, px: u32) -> Option<&[u8]> {
        match self {
            WindowIcon::Shipped => None,
            WindowIcon::Themed(ladder) => ladder
                .iter()
                .find(|(size, _)| *size == px)
                .or_else(|| ladder.iter().max_by_key(|(size, _)| *size))
                .map(|(_, png)| png.as_slice()),
        }
    }
}

/// Where a shortcut's icon `location` points, given the generated `.ico`'s
/// path: both Windows paths as text, compared as the file system does,
/// without regard to case or to `/` against `\`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn shortcut_icon(location: &str, generated: &str) -> ShortcutIcon {
    let normal = |path: &str| path.replace('/', "\\").to_lowercase();
    if !location.is_empty() && normal(location) == normal(generated) {
        ShortcutIcon::Generated
    } else {
        ShortcutIcon::Elsewhere
    }
}

/// What a launcher refresh came to: its plan, and for a write what
/// applying it gave.
pub fn launcher_outcome(plan: &LauncherPlan, applied: Result<(), String>) -> LauncherIcons {
    match (plan, applied) {
        (LauncherPlan::Skip(skip), _) => LauncherIcons::Skipped(*skip),
        (LauncherPlan::Unchanged, _) => LauncherIcons::Unchanged,
        (LauncherPlan::Write { .. }, Ok(())) => LauncherIcons::Updated,
        (LauncherPlan::Write { .. }, Err(why)) => LauncherIcons::Failed(why),
    }
}

/// What a window's icon is, for the dump's `window=`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowIconState {
    /// The executable's (the class icon): the shipped icon on Windows.
    Exe,
    /// The themed icon was set.
    #[cfg_attr(not(windows), allow(dead_code))]
    Themed,
    /// The themed icon is being rendered.
    Pending,
    /// Brindle sets no window icon on this platform: windows take the
    /// desktop entry's.
    NotSet,
    /// Making or setting the themed icon failed; the class icon stays.
    Failed,
}

impl WindowIconState {
    pub fn name(self) -> &'static str {
        match self {
            WindowIconState::Exe => "exe",
            WindowIconState::Themed => "themed",
            WindowIconState::Pending => "pending",
            WindowIconState::NotSet => "none",
            WindowIconState::Failed => "failed",
        }
    }
}

/// Why the launcher refresh did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// Another Brindle holds this state directory's lock.
    NotInstance,
    /// An elevated Brindle leaves the user's launchers alone.
    Elevated,
    /// No desktop entry or shortcut of Brindle's is installed.
    NotInstalled,
}

impl Skip {
    pub fn name(self) -> &'static str {
        match self {
            Skip::NotInstance => "not-instance",
            Skip::Elevated => "elevated",
            Skip::NotInstalled => "not-installed",
        }
    }
}

/// What the config theme's launcher refresh came to, for the dump's
/// `launcher=`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherIcons {
    Pending,
    Updated,
    Unchanged,
    Skipped(Skip),
    /// Why, with the path or step that failed (logged, not shown).
    Failed(String),
}

impl LauncherIcons {
    pub fn describe(&self) -> String {
        match self {
            LauncherIcons::Pending => "pending".into(),
            LauncherIcons::Updated => "updated".into(),
            LauncherIcons::Unchanged => "unchanged".into(),
            LauncherIcons::Skipped(skip) => format!("skipped:{}", skip.name()),
            LauncherIcons::Failed(_) => "failed".into(),
        }
    }
}

/// Where the Start Menu shortcut's icon points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum ShortcutIcon {
    /// At the generated `brindle.ico`.
    Generated,
    /// At the executable, or anything else: an older install.
    Elsewhere,
}

/// What of Brindle's is installed where the refresh looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    Nothing,
    /// Linux: `applications/brindle.desktop` in the user's data directory.
    Entry,
    /// Windows: a Start Menu `Brindle.lnk` carrying Brindle's identity.
    #[cfg_attr(not(windows), allow(dead_code))]
    Shortcut(ShortcutIcon),
}

/// The facts the seam gathers for [`launcher_plan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LauncherFacts {
    /// This Brindle holds its state directory's lock.
    pub instance: bool,
    pub elevated: bool,
    /// `BRINDLE_TEST_DESKTOP_DIR` stands in for the user's folders, so the
    /// toasts' registration is left alone.
    pub stand_in: bool,
    pub installed: Installed,
    /// The files on disk already hold the icon's bytes.
    pub current: bool,
}

/// A file the launcher refresh writes; the seam knows where each goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherFile {
    /// Linux: the hicolor scalable `brindle.svg`.
    Svg,
    /// Windows: `<state>\icons\brindle.ico`.
    Ico,
    /// Windows: `<state>\icons\brindle-256.png`, the toasts' icon.
    Png,
}

/// What the launcher refresh does (decision 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherPlan {
    Skip(Skip),
    Unchanged,
    Write {
        files: Vec<LauncherFile>,
        /// Point the shortcut's icon at the generated `.ico`.
        retarget: bool,
        /// Make the PNG the toasts' icon (`IconUri`).
        toast: bool,
    },
}

/// The icon's bytes for each file a launcher refresh writes.
pub type LauncherBytes = Vec<(LauncherFile, Cow<'static, [u8]>)>;

/// A rendered icon at each of [`SIZES`]: `(size, PNG)` pairs.
pub type Ladder = Vec<(u32, Vec<u8>)>;

/// The files an install of `installed`'s kind holds.
pub fn launcher_kinds(installed: Installed) -> Vec<LauncherFile> {
    match installed {
        Installed::Nothing => Vec::new(),
        Installed::Entry => vec![LauncherFile::Svg],
        Installed::Shortcut(_) => vec![LauncherFile::Ico, LauncherFile::Png],
    }
}

/// What the refresh does over `facts`: only the instance, unelevated, and
/// only where Brindle's entry or shortcut is installed; nothing when the
/// files already hold the icon and the shortcut already points at them.
pub fn launcher_plan(facts: &LauncherFacts) -> LauncherPlan {
    if !facts.instance {
        return LauncherPlan::Skip(Skip::NotInstance);
    }
    if facts.elevated {
        return LauncherPlan::Skip(Skip::Elevated);
    }
    let retarget = match facts.installed {
        Installed::Nothing => return LauncherPlan::Skip(Skip::NotInstalled),
        Installed::Entry | Installed::Shortcut(ShortcutIcon::Generated) => false,
        Installed::Shortcut(ShortcutIcon::Elsewhere) => true,
    };
    if facts.current && !retarget {
        return LauncherPlan::Unchanged;
    }
    let toast = matches!(facts.installed, Installed::Shortcut(_)) && !facts.stand_in;
    let files = if facts.current { Vec::new() } else { launcher_kinds(facts.installed) };
    LauncherPlan::Write { files, retarget, toast }
}

/// The bytes of each of `kinds` for `icon`: the shipped files as they are
/// for [`AppIcon::Shipped`], else rendered (only the Windows files need
/// rasterizing).
pub fn launcher_bytes(icon: &AppIcon, kinds: &[LauncherFile]) -> Result<LauncherBytes, RenderError> {
    kinds
        .iter()
        .map(|&kind| {
            let bytes: Cow<'static, [u8]> = match (icon, kind) {
                (AppIcon::Shipped, LauncherFile::Svg) => Cow::Borrowed(SHIPPED_SVG.as_bytes()),
                (AppIcon::Shipped, LauncherFile::Ico) => Cow::Borrowed(SHIPPED_ICO),
                (AppIcon::Shipped, LauncherFile::Png) => Cow::Borrowed(SHIPPED_PNG),
                (AppIcon::Themed(_), LauncherFile::Svg) => Cow::Owned(svg(icon).into_owned().into_bytes()),
                (AppIcon::Themed(_), LauncherFile::Ico) => Cow::Owned(ico(&ladder(&svg(icon))?)),
                (AppIcon::Themed(_), LauncherFile::Png) => Cow::Owned(png(&svg(icon), TOAST_SIZE)?),
            };
            Ok((kind, bytes))
        })
        .collect()
}

/// Hands out generations and keeps the latest, so a render that returns
/// after a newer one was asked for is dropped (decision 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latest {
    issued: u64,
}

impl Latest {
    /// A new generation, newer than every one before.
    pub fn next(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    /// Whether `generation` is the last handed out.
    pub fn is_current(&self, generation: u64) -> bool {
        generation == self.issued
    }
}

/// The folder in a state directory that holds the generated icons.
pub const ICONS_DIR: &str = "icons";
#[cfg_attr(not(windows), allow(dead_code))]
pub const ICO_NAME: &str = "brindle.ico";
#[cfg_attr(not(windows), allow(dead_code))]
pub const PNG_NAME: &str = "brindle-256.png";

/// Where `--install-desktop` writes the shortcut's icon on Windows
/// (decision 9): `icons` in the state directory of an unelevated run.
/// `Err` is the warning's reason when the shortcut keeps the executable's
/// icon: an elevated run, an unknown elevation, or no state directory.
pub fn shortcut_icon_dir(elevated: Result<bool, String>, state_dir: Option<&Path>) -> Result<PathBuf, String> {
    match elevated {
        Ok(true) => Err("elevated, the shortcut keeps the executable's icon".into()),
        Err(why) => Err(format!("can't tell whether this runs elevated ({why}), so the shortcut keeps the executable's icon")),
        Ok(false) => match state_dir {
            Some(dir) => Ok(dir.join(ICONS_DIR)),
            None => Err("no state directory, so the shortcut keeps the executable's icon".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::BUILTIN_THEMES;

    fn themed(name: &str) -> AppIcon {
        AppIcon::for_theme(&builtin_theme(name).unwrap())
    }

    #[test]
    fn brindle_dark_and_a_copy_of_it_are_shipped() {
        assert_eq!(themed("brindle-dark"), AppIcon::Shipped);
        // A copy under another name: the derived colours decide, not the name.
        let copy = builtin_theme("brindle-dark").unwrap();
        assert_eq!(AppIcon::for_theme(&copy.clone()), AppIcon::Shipped);
        let other_ansi = Theme { ansi: builtin_theme("tokyo-night").unwrap().ansi, ..copy };
        assert_eq!(AppIcon::for_theme(&other_ansi), AppIcon::Shipped, "the palette's other colours don't count");
        for name in BUILTIN_THEMES.iter().filter(|name| **name != "brindle-dark") {
            assert!(matches!(themed(name), AppIcon::Themed(_)), "{name}");
        }
    }

    #[test]
    fn each_shipped_stop_appears_once_in_the_drawing() {
        for stop in SHIPPED_STOPS {
            let count = SHIPPED_SVG.matches(&format!("stop-color=\"{stop}\"")).count();
            assert_eq!(count, 1, "{stop} appears {count} times in assets/brindle.svg");
        }
        assert_eq!(SHIPPED_SVG.matches("stop-color=").count(), SHIPPED_STOPS.len(), "a stop colour the table doesn't name");
    }

    #[test]
    fn a_themed_svg_holds_the_new_colours_and_none_of_the_old() {
        let AppIcon::Themed(colors) = themed("tokyo-night") else { panic!("tokyo-night is themed") };
        let text = svg(&AppIcon::Themed(colors));
        for new in stops(&colors) {
            assert!(text.contains(&format!("stop-color=\"{new}\"")), "{new} missing");
        }
        for old in SHIPPED_STOPS {
            assert!(!text.contains(old), "{old} still there");
        }
        assert_eq!(svg(&AppIcon::Shipped), SHIPPED_SVG);
    }

    /// The first pixel row wholly inside the tile, at the centre, against
    /// the gradient's colour there.
    fn tile_top(colors: &IconColors, px: u32, pixmap: &tiny_skia::Pixmap) -> (Color, Color) {
        let row = (32 * px).div_ceil(512);
        let pixel = pixmap.pixel(px / 2, row).unwrap();
        assert_eq!(pixel.alpha(), 255, "{px} px: row {row} isn't opaque");
        let got = Color { r: pixel.red(), g: pixel.green(), b: pixel.blue() };
        // The row's centre, in the drawing's units, along the tile's gradient.
        let y = (row as f32 + 0.5) * 512.0 / px as f32;
        let expected = colors.tile[0].mix(colors.tile[1], (y - 32.0) / 448.0);
        (got, expected)
    }

    #[test]
    fn the_icons_render_at_every_ladder_size() {
        let shipped = IconColors {
            tile: [Color::hex(0x1e1915), Color::hex(0x0f0d0b)],
            coat: [Color::hex(0xf2c27a), Color::hex(0xd0843b), Color::hex(0x9c5226)],
        };
        let AppIcon::Themed(tokyo) = themed("tokyo-night") else { panic!("tokyo-night is themed") };
        let AppIcon::Themed(light) = themed("brindle-light") else { panic!("brindle-light is themed") };
        for (icon, colors) in [(AppIcon::Shipped, shipped), (AppIcon::Themed(tokyo), tokyo), (AppIcon::Themed(light), light)] {
            let text = svg(&icon);
            for px in SIZES {
                let (got, expected) = tile_top(&colors, px, &pixmap(&text, px).unwrap());
                let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
                assert!(
                    near(got.r, expected.r) && near(got.g, expected.g) && near(got.b, expected.b),
                    "{px} px: the tile's top is {got}, not {expected}"
                );
                let bytes = png(&text, px).unwrap();
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{px} px isn't a PNG");
            }
        }
    }

    #[test]
    fn a_size_of_zero_is_refused() {
        assert_eq!(png(SHIPPED_SVG, 0), Err(RenderError::Size(0)));
        assert!(matches!(png("<svg", 16), Err(RenderError::Svg(_))));
    }

    /// `(width byte, height byte, bytes, offset)` for each entry of `ico`.
    fn entries(ico: &[u8]) -> Vec<(u8, u8, u32, u32)> {
        let u16_at = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap());
        assert_eq!((u16_at(0), u16_at(2)), (0, 1), "not an icon directory");
        (0..u16_at(4) as usize)
            .map(|i| {
                let at = 6 + 16 * i;
                assert_eq!((u16_at(at + 4), u16_at(at + 6)), (1, 32), "entry {i}'s planes and depth");
                (ico[at], ico[at + 1], u32_at(at + 8), u32_at(at + 12))
            })
            .collect()
    }

    #[test]
    fn an_ico_parses_back() {
        let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|&px| (px, vec![px as u8; px as usize])).collect();
        let bytes = ico(&images);
        let parsed = entries(&bytes);
        assert_eq!(parsed.len(), SIZES.len());
        let mut offset = 6 + 16 * SIZES.len() as u32;
        for ((px, data), (w, h, len, at)) in images.iter().zip(&parsed) {
            let side = if *px == 256 { 0 } else { *px as u8 };
            assert_eq!((*w, *h), (side, side), "{px} px");
            assert_eq!(*len as usize, data.len());
            assert_eq!(*at, offset, "{px} px's offset");
            assert_eq!(&bytes[*at as usize..(*at + *len) as usize], &data[..]);
            offset += len;
        }
        assert_eq!(bytes.len() as u32, offset);
    }

    /// A themed `.ico` has the shipped one's shape: the same sizes, in the
    /// same order, each a PNG.
    #[test]
    fn a_themed_ico_is_shaped_as_the_shipped_one() {
        let shipped = entries(SHIPPED_ICO);
        let themed_ico = launcher_bytes(&themed("tokyo-night"), &[LauncherFile::Ico]).unwrap().remove(0).1;
        let generated = entries(&themed_ico);
        let sides = |e: &[(u8, u8, u32, u32)]| e.iter().map(|(w, h, _, _)| (*w, *h)).collect::<Vec<_>>();
        assert_eq!(sides(&generated), sides(&shipped));
        for (_, _, len, at) in generated {
            assert!(themed_ico[at as usize..(at + len) as usize].starts_with(b"\x89PNG"));
        }
        let ico = ico(&ladder(SHIPPED_SVG).unwrap());
        assert_eq!(sides(&entries(&ico)), sides(&shipped));
    }

    #[test]
    fn the_shipped_icon_writes_the_shipped_files() {
        let all = [LauncherFile::Svg, LauncherFile::Ico, LauncherFile::Png];
        let files = launcher_bytes(&AppIcon::Shipped, &all).unwrap();
        assert_eq!(files[0].1.as_ref(), SHIPPED_SVG.as_bytes());
        assert_eq!(files[1].1.as_ref(), SHIPPED_ICO);
        assert_eq!(files[2].1.as_ref(), SHIPPED_PNG);
        let themed_files = launcher_bytes(&themed("tokyo-night"), &all).unwrap();
        assert!(themed_files.iter().zip(&files).all(|(a, b)| a.1 != b.1));
        assert!(themed_files[2].1.starts_with(b"\x89PNG"));
    }

    fn facts(installed: Installed) -> LauncherFacts {
        LauncherFacts { instance: true, elevated: false, stand_in: false, installed, current: false }
    }

    #[test]
    fn the_launcher_plan_for_every_fact() {
        let shortcut = Installed::Shortcut(ShortcutIcon::Generated);
        let old_shortcut = Installed::Shortcut(ShortcutIcon::Elsewhere);
        let write = |files: Vec<LauncherFile>, retarget, toast| LauncherPlan::Write { files, retarget, toast };
        let windows = vec![LauncherFile::Ico, LauncherFile::Png];
        for installed in [Installed::Nothing, Installed::Entry, shortcut, old_shortcut] {
            assert_eq!(
                launcher_plan(&LauncherFacts { instance: false, ..facts(installed) }),
                LauncherPlan::Skip(Skip::NotInstance),
                "{installed:?}"
            );
            assert_eq!(launcher_plan(&LauncherFacts { elevated: true, ..facts(installed) }), LauncherPlan::Skip(Skip::Elevated));
        }
        assert_eq!(launcher_plan(&facts(Installed::Nothing)), LauncherPlan::Skip(Skip::NotInstalled));
        assert_eq!(launcher_plan(&facts(Installed::Entry)), write(vec![LauncherFile::Svg], false, false));
        assert_eq!(launcher_plan(&facts(shortcut)), write(windows.clone(), false, true));
        assert_eq!(launcher_plan(&facts(old_shortcut)), write(windows.clone(), true, true));
        // The stand-in leaves the toasts alone.
        assert_eq!(launcher_plan(&LauncherFacts { stand_in: true, ..facts(shortcut) }), write(windows, false, false));
        // Current files: nothing, unless the shortcut still points elsewhere.
        assert_eq!(launcher_plan(&LauncherFacts { current: true, ..facts(Installed::Entry) }), LauncherPlan::Unchanged);
        assert_eq!(launcher_plan(&LauncherFacts { current: true, ..facts(shortcut) }), LauncherPlan::Unchanged);
        assert_eq!(launcher_plan(&LauncherFacts { current: true, ..facts(old_shortcut) }), write(Vec::new(), true, true));
    }

    #[test]
    fn a_shortcut_pointing_at_the_generated_icon_is_told_apart() {
        let generated = r"C:\Users\me\AppData\Local\brindle\icons\brindle.ico";
        assert_eq!(shortcut_icon(generated, generated), ShortcutIcon::Generated);
        assert_eq!(shortcut_icon(r"c:/users/ME/appdata/local/brindle/icons/BRINDLE.ICO", generated), ShortcutIcon::Generated);
        assert_eq!(shortcut_icon(r"C:\Tools\brindle.exe", generated), ShortcutIcon::Elsewhere);
        assert_eq!(shortcut_icon("", generated), ShortcutIcon::Elsewhere);
    }

    #[test]
    fn a_refresh_comes_to_its_plan_and_what_applying_gave() {
        let write = LauncherPlan::Write { files: vec![LauncherFile::Svg], retarget: false, toast: false };
        assert_eq!(launcher_outcome(&write, Ok(())), LauncherIcons::Updated);
        assert_eq!(launcher_outcome(&write, Err("disk".into())), LauncherIcons::Failed("disk".into()));
        assert_eq!(launcher_outcome(&LauncherPlan::Unchanged, Ok(())), LauncherIcons::Unchanged);
        assert_eq!(
            launcher_outcome(&LauncherPlan::Skip(Skip::Elevated), Ok(())),
            LauncherIcons::Skipped(Skip::Elevated)
        );
    }

    #[test]
    fn a_window_takes_its_size_from_the_ladder_or_the_largest() {
        let ladder = WindowIcon::Themed(std::sync::Arc::new(vec![(16, vec![16]), (32, vec![32]), (256, vec![1])]));
        assert_eq!(ladder.png(32), Some(&[32u8][..]));
        assert_eq!(ladder.png(40), Some(&[1u8][..]), "a size the ladder lacks takes the largest");
        assert_eq!(WindowIcon::Shipped.png(32), None);
    }

    #[test]
    fn a_stale_generation_is_dropped() {
        let mut latest = Latest::default();
        let first = latest.next();
        assert!(latest.is_current(first));
        let second = latest.next();
        assert!(!latest.is_current(first), "the older render is stale");
        assert!(latest.is_current(second));
    }

    /// The small and big icon metrics at 96, 120, 144, 192 and 240 dpi.
    #[test]
    fn a_window_takes_the_nearest_size_at_or_above_its_metrics() {
        assert_eq!(window_sizes(16, 32), (16, 32));
        assert_eq!(window_sizes(20, 40), (20, 40));
        assert_eq!(window_sizes(24, 48), (24, 48));
        assert_eq!(window_sizes(32, 64), (32, 64));
        assert_eq!(window_sizes(40, 80), (40, 256));
        assert_eq!(window_sizes(18, 36), (20, 40));
        assert_eq!(window_sizes(300, 300), (256, 256));
    }

    #[test]
    fn the_shortcut_icon_goes_in_an_unelevated_state_directory() {
        let state = Path::new("/state/brindle");
        assert_eq!(shortcut_icon_dir(Ok(false), Some(state)), Ok(state.join("icons")));
        assert!(shortcut_icon_dir(Ok(true), Some(state)).unwrap_err().contains("elevated"));
        assert!(shortcut_icon_dir(Err("no token".into()), Some(state)).unwrap_err().contains("no token"));
        assert!(shortcut_icon_dir(Ok(false), None).is_err());
    }

    #[test]
    fn the_dump_names_each_state() {
        let names: Vec<&str> = [
            WindowIconState::Exe,
            WindowIconState::Themed,
            WindowIconState::Pending,
            WindowIconState::NotSet,
            WindowIconState::Failed,
        ]
        .into_iter()
        .map(WindowIconState::name)
        .collect();
        assert_eq!(names, ["exe", "themed", "pending", "none", "failed"]);
        let launchers: Vec<String> = [
            LauncherIcons::Updated,
            LauncherIcons::Unchanged,
            LauncherIcons::Pending,
            LauncherIcons::Skipped(Skip::NotInstalled),
            LauncherIcons::Skipped(Skip::Elevated),
            LauncherIcons::Skipped(Skip::NotInstance),
            LauncherIcons::Failed("x".into()),
        ]
        .iter()
        .map(LauncherIcons::describe)
        .collect();
        assert_eq!(
            launchers,
            ["updated", "unchanged", "pending", "skipped:not-installed", "skipped:elevated", "skipped:not-instance", "failed"]
        );
    }
}
