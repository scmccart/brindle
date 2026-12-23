//! Color themes. Every field is optional in config files; omitted colors fall
//! back to the `brindle-dark` palette.

use std::fmt;

use brindle_term_core::context::BadgeKind;
use brindle_term_core::progress::Progress;
use brindle_term_core::status::State;
use gpui::{Hsla, Rgba};
use serde::{Deserialize, Deserializer};

/// How opaque an indeterminate progress bar is: it is faint, and doesn't
/// move.
const INDETERMINATE_OPACITY: f32 = 0.4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn hex(v: u32) -> Self {
        Self { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().strip_prefix('#').unwrap_or(s.trim());
        match s.len() {
            6 => u32::from_str_radix(s, 16).ok().map(Self::hex),
            3 => {
                let v = u32::from_str_radix(s, 16).ok()?;
                let expand = |n: u32| ((n & 0xf) * 0x11) as u8;
                Some(Self { r: expand(v >> 8), g: expand(v >> 4), b: expand(v) })
            }
            _ => None,
        }
    }

    pub fn hsla(self) -> Hsla {
        self.rgba(1.0).into()
    }

    pub fn rgba(self, alpha: f32) -> Rgba {
        Rgba {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: alpha,
        }
    }

    /// Linear blend towards `other` by `t` in `[0, 1]`.
    pub fn mix(self, other: Color, t: f32) -> Color {
        let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color { r: lerp(self.r, other.r), g: lerp(self.g, other.g), b: lerp(self.b, other.b) }
    }

    /// WCAG relative luminance (linearised sRGB), for contrast ratios.
    pub fn relative_luminance(self) -> f32 {
        let lin = |v: u8| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// WCAG contrast ratio against `other`, in `[1, 21]`.
    pub fn contrast(self, other: Color) -> f32 {
        let (a, b) = (self.relative_luminance(), other.relative_luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Black or white, whichever reads better on `self`.
    pub fn on_color(self) -> Color {
        let (black, white) = (Color::hex(0x000000), Color::hex(0xffffff));
        if self.contrast(black) >= self.contrast(white) { black } else { white }
    }

    /// `self` as text on `bg`: unchanged when it reaches `min` contrast,
    /// else pushed towards black or white until it does.
    pub fn legible_on(self, bg: Color, min: f32) -> Color {
        if self.contrast(bg) >= min {
            return self;
        }
        let target = bg.on_color();
        (1..=20)
            .map(|i| self.mix(target, i as f32 / 20.0))
            .find(|c| c.contrast(bg) >= min)
            .unwrap_or(target)
    }

    pub fn luminance(self) -> f32 {
        (0.2126 * self.r as f32 + 0.7152 * self.g as f32 + 0.0722 * self.b as f32) / 255.0
    }
}

impl From<Color> for alacritty_terminal::vte::ansi::Rgb {
    fn from(c: Color) -> Self {
        Self { r: c.r, g: c.g, b: c.b }
    }
}

impl From<alacritty_terminal::vte::ansi::Rgb> for Color {
    fn from(c: alacritty_terminal::vte::ansi::Rgb) -> Self {
        Self { r: c.r, g: c.g, b: c.b }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("invalid color {s:?}")))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    pub foreground: Color,
    pub background: Color,
    pub cursor: Color,
    pub cursor_text: Option<Color>,
    pub selection_background: Color,
    pub selection_foreground: Option<Color>,
    /// The 16 ANSI colors: black, red, green, yellow, blue, magenta, cyan,
    /// white, then the bright variants in the same order.
    pub ansi: [Color; 16],
    /// Accent used for the active tab marker and focus rings.
    pub accent: Option<Color>,
    /// Find bar highlights; see [`Theme::search_match`] for the defaults.
    pub search_match_background: Option<Color>,
    pub search_match_foreground: Option<Color>,
    pub search_focused_match_background: Option<Color>,
    pub search_focused_match_foreground: Option<Color>,
}

impl Default for Theme {
    fn default() -> Self {
        builtin_theme("brindle-dark").unwrap()
    }
}

impl Theme {
    pub fn accent(&self) -> Color {
        self.accent.unwrap_or(self.ansi[4])
    }

    /// The color for an xterm palette index: the theme's 16 ANSI colors,
    /// then the standard 6x6x6 cube and gray ramp.
    pub fn indexed(&self, index: u8) -> Color {
        let i = index as usize;
        match i {
            0..=15 => self.ansi[i],
            16..=231 => {
                let i = i - 16;
                let step = |v: usize| if v == 0 { 0 } else { (v * 40 + 55) as u8 };
                Color { r: step(i / 36), g: step((i / 6) % 6), b: step(i % 6) }
            }
            _ => {
                let v = ((i - 232) * 10 + 8) as u8;
                Color { r: v, g: v, b: v }
            }
        }
    }

    /// Search match colors as (background, foreground). Without theme
    /// colors: yellow halfway towards the background, in the foreground.
    pub fn search_match(&self) -> (Color, Color) {
        (
            self.search_match_background.unwrap_or(self.ansi[3].mix(self.background, 0.5)),
            self.search_match_foreground.unwrap_or(self.foreground),
        )
    }

    /// The current search match's (background, foreground). Without theme
    /// colors: the background color on yellow.
    pub fn search_focused_match(&self) -> (Color, Color) {
        (
            self.search_focused_match_background.unwrap_or(self.ansi[3]),
            self.search_focused_match_foreground.unwrap_or(self.background),
        )
    }

    /// This theme with `cursor_text`, `accent` and the search colors filled
    /// in with the colors they fall back to, so they survive being written
    /// to a config (where an omitted key means brindle-dark's color, or one
    /// derived from the new theme's palette, instead).
    pub fn with_effective_colors(&self) -> Theme {
        let (match_bg, match_fg) = self.search_match();
        let (focused_bg, focused_fg) = self.search_focused_match();
        Theme {
            cursor_text: Some(self.cursor_text.unwrap_or(self.background)),
            accent: Some(self.accent()),
            search_match_background: Some(match_bg),
            search_match_foreground: Some(match_fg),
            search_focused_match_background: Some(focused_bg),
            search_focused_match_foreground: Some(focused_fg),
            ..self.clone()
        }
    }

    /// A program status dot's colour in window chrome (the strip and zone
    /// headers draw them from the chrome's theme, not a tab's): yellow for
    /// blocked, red for error, green for done, and `muted` (the
    /// muted-foreground token) for working.
    pub fn status_color(&self, state: State, muted: Hsla) -> Hsla {
        match state {
            State::Blocked => self.ansi[3].hsla(),
            State::Error => self.ansi[1].hsla(),
            State::Done => self.ansi[2].hsla(),
            State::Working | State::Idle => muted,
        }
    }

    /// A progress bar's length (the share of the width it fills from the
    /// left) and colour in window chrome, which draws it as the status dots
    /// are drawn: `muted` (the muted-foreground token) for normal, red for
    /// error, yellow for paused, and `muted` at 40% across the whole width
    /// for indeterminate.
    pub fn progress_bar(&self, progress: Progress, muted: Hsla) -> (f32, Hsla) {
        let color = match progress {
            Progress::Normal(_) => muted,
            Progress::Error(_) => self.ansi[1].hsla(),
            Progress::Paused(_) => self.ansi[3].hsla(),
            Progress::Indeterminate => muted.opacity(INDETERMINATE_OPACITY),
        };
        (progress.fraction(), color)
    }

    /// A context badge's colour on a face or header in this theme, both of
    /// which are drawn on its background: its yellow (ANSI 3) for the
    /// warning icon of an elevation or privilege change, else the muted
    /// text the theme's cards use. Either is pushed towards black or white
    /// until it reaches 3:1 on the background (WCAG's minimum for icons and
    /// for the muted text), so a light theme's pale yellow still shows.
    pub fn badge_color(&self, kind: BadgeKind) -> Hsla {
        match kind {
            BadgeKind::Privileged => self.ansi[3].legible_on(self.background, 3.0).hsla(),
            BadgeKind::Elsewhere => self.card_muted_foreground().hsla(),
        }
    }

    pub fn is_dark(&self) -> bool {
        self.background.luminance() < 0.5
    }

    /// The chrome's background (the `background` token): the terminal
    /// background mixed 35% towards black, or white for a light theme.
    fn chrome_background(&self) -> Color {
        let target = if self.is_dark() { Color::hex(0x000000) } else { Color::hex(0xffffff) };
        self.background.mix(target, 0.35)
    }

    /// The `border` (and `input`) token, and a zone card's border: the
    /// terminal's background mixed with 12% of its foreground, so a card's
    /// line reads like a chrome border in that theme.
    pub(crate) fn card_border(&self) -> Color {
        self.background.mix(self.foreground, 0.12)
    }

    /// The `muted_foreground` token, before its legibility adjustment.
    fn muted_foreground(&self) -> Color {
        self.foreground.mix(self.background, 0.45)
    }

    /// Muted text on the terminal's own background (an inactive zone
    /// header's title, its buttons): the muted mix, kept at 3:1 against
    /// the terminal background, as the `muted_foreground` token is against
    /// the chrome's.
    pub(crate) fn card_muted_foreground(&self) -> Color {
        self.muted_foreground().legible_on(self.background, 3.0)
    }

    /// A card drawn round this theme's terminal (a zone):
    /// on the terminal's background (the owner sets `surround`, the chrome
    /// background round the card, itself), with its foreground for an active title, the muted text for
    /// an inactive one and the buttons, and the `card_border` line.
    pub(crate) fn card_colors(&self) -> brindle_ui::CardColors {
        let background = self.background.hsla();
        brindle_ui::CardColors {
            surface: Some(background),
            text: Some(self.foreground.hsla()),
            muted: Some(self.card_muted_foreground().hsla()),
            border: Some(self.card_border().hsla()),
            surround: Some(background),
            // The active tokens' ring; an agent zone, drawn in a theme
            // scope, sets the window's.
            ring: None,
        }
    }

    /// The app icon's colours in this theme (OpenSpec change
    /// `themed-app-icon`, decision 1): the tile from the background to the
    /// chrome's (the `background` token), the coat from the accent mixed
    /// 45% towards white, the accent, and the accent mixed 35% towards
    /// black. Each coat colour is pushed towards black or white until it
    /// has 3:1 against both tile colours (WCAG's minimum for graphics), or
    /// as far as that goes.
    pub fn icon_colors(&self) -> IconColors {
        let tile = [self.background, self.chrome_background()];
        let accent = self.accent();
        let legible = |c: Color| legible_on_both(c, tile, 3.0);
        IconColors {
            tile,
            coat: [
                legible(accent.mix(Color::hex(0xffffff), 0.45)),
                legible(accent),
                legible(accent.mix(Color::hex(0x000000), 0.35)),
            ],
        }
    }

    /// The `brindle-ui` token set for this theme: chrome background and
    /// border, the theme's foreground and accent, and its red as destructive.
    /// Every text/background pair is kept legible (4.5:1, muted 3:1). The
    /// tokens are the window chrome's only colour source; the private
    /// helpers above are inputs to them (`card_border` and
    /// `card_muted_foreground` also colour the zone cards).
    pub fn ui_tokens(&self) -> brindle_ui::Tokens {
        self.tokens_over(self.chrome_background())
    }

    /// The token set an agent zone drawn in this theme uses: derived as
    /// [`Theme::ui_tokens`] is, but over the theme's own background, the
    /// one the zone's card shows, so its `card` and `muted` surfaces are
    /// faint steps up from what the zone shows rather than from the darker
    /// chrome (`agents-zone-theme-scope` decision 2).
    pub fn zone_tokens(&self) -> brindle_ui::Tokens {
        self.tokens_over(self.background)
    }

    /// The token derivation both sets share, over `bg`: `card` and
    /// `popover` are `bg` mixed 4% towards the foreground, `muted` and
    /// `secondary` 8%, `accent` 12%; the border is `card_border`; primary,
    /// ring and link come from the accent and destructive from the red.
    fn tokens_over(&self, bg: Color) -> brindle_ui::Tokens {
        let base = self.foreground.legible_on(bg, 4.5);
        let raised = bg.mix(base, 0.04);
        let surface = bg.mix(base, 0.08);
        // Text on the muted surface (a code block) must read too: a low
        // contrast theme's own background (solarized-dark's zone set) can
        // leave the foreground just short there. The surfaces are mixed
        // from the unpushed colour, so pushing it doesn't move them.
        let fg = base.legible_on(surface, 4.5);
        let accent = self.accent();
        // The red as a warning icon and border on the card (a pending
        // permission, `agents-zone-attention`): pushed only when it is
        // short of 3:1 there (gruvbox-dark's on the darker chrome).
        let destructive = self.ansi[1].legible_on(raised, 3.0);
        let border = self.card_border();
        let mut tokens = if self.is_dark() {
            brindle_ui::Tokens::neutral_dark()
        } else {
            brindle_ui::Tokens::neutral_light()
        };
        tokens.background = bg.hsla();
        tokens.foreground = fg.hsla();
        tokens.card = raised.hsla();
        tokens.card_foreground = fg.hsla();
        tokens.popover = raised.hsla();
        tokens.popover_foreground = fg.hsla();
        tokens.primary = accent.hsla();
        tokens.primary_foreground = accent.on_color().hsla();
        tokens.secondary = surface.hsla();
        tokens.secondary_foreground = fg.legible_on(surface, 4.5).hsla();
        tokens.muted = surface.hsla();
        // On the card too (an agent message's labels), pushed only when the
        // background's push leaves it short there.
        tokens.muted_foreground = self.muted_foreground().legible_on(bg, 3.0).legible_on(raised, 3.0).hsla();
        tokens.accent = bg.mix(fg, 0.12).hsla();
        tokens.accent_foreground = fg.legible_on(bg.mix(fg, 0.12), 4.5).hsla();
        tokens.destructive = destructive.hsla();
        tokens.destructive_foreground = destructive.on_color().hsla();
        tokens.destructive_tint = destructive_tint(raised, fg, destructive).hsla();
        tokens.border = border.hsla();
        tokens.input = border.hsla();
        tokens.ring = accent.hsla();
        // Legible on the card is legible on the background too, since the
        // card sits between the background and the foreground.
        tokens.link = accent.legible_on(raised, 4.5).hsla();
        // The sidebar takes the set's own colours (`ui-sidebar` decision 7):
        // the card, the primary, the accent, the border and the ring.
        tokens.sidebar = tokens.card;
        tokens.sidebar_foreground = tokens.card_foreground;
        tokens.sidebar_primary = tokens.primary;
        tokens.sidebar_primary_foreground = tokens.primary_foreground;
        tokens.sidebar_accent = tokens.accent;
        tokens.sidebar_accent_foreground = tokens.accent_foreground;
        tokens.sidebar_border = tokens.border;
        tokens.sidebar_ring = tokens.ring;
        tokens.dark = self.is_dark();
        with_code_colors(tokens, self.code_colors(), brindle_ui::CODE_CONTRAST)
    }

    /// The seven code colours this theme gives a highlighted code block, in
    /// `CodeToken::ALL`'s order, before they are made legible
    /// (`agents-code-highlighting`, gap H1, approved 2026-12-18): comment in
    /// the muted foreground, keyword in the red, string in the cyan, constant
    /// in the blue, entity in the magenta, variable in the yellow and tag in
    /// the green of the ANSI palette.
    fn code_colors(&self) -> [Color; 7] {
        [self.muted_foreground(), self.ansi[1], self.ansi[6], self.ansi[4], self.ansi[5], self.ansi[3], self.ansi[2]]
    }
}

impl Color {
    /// The colour of an opaque `Hsla`, as 8-bit channels.
    fn of_hsla(color: Hsla) -> Self {
        let c = color.to_rgb();
        let channel = |v: f32| (v * 255.0).round() as u8;
        Self { r: channel(c.r), g: channel(c.g), b: channel(c.b) }
    }
}

/// `tokens` with the code colours `colors` (in `CodeToken::ALL`'s order),
/// each kept at `min` contrast on every background a line of code can have
/// in that set (`Tokens::code_backgrounds`): unchanged when it reads, else
/// pushed towards black or white as far as it must.
fn with_code_colors(mut tokens: brindle_ui::Tokens, colors: [Color; 7], min: f32) -> brindle_ui::Tokens {
    let backgrounds = tokens.code_backgrounds().map(Color::of_hsla);
    let [comment, keyword, string, constant, entity, variable, tag] =
        colors.map(|color| legible_on_all(color, &backgrounds, min).hsla());
    tokens.code_comment = comment;
    tokens.code_keyword = keyword;
    tokens.code_string = string;
    tokens.code_constant = constant;
    tokens.code_entity = entity;
    tokens.code_variable = variable;
    tokens.code_tag = tag;
    tokens
}

/// The app icon's five colours ([`Theme::icon_colors`]): the tile's
/// gradient from top to bottom, and the coat's (its outline, eyes and nose).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconColors {
    pub tile: [Color; 2],
    pub coat: [Color; 3],
}

/// `color` as [`Color::legible_on`] makes it, against both of `bgs` at
/// once: unchanged when it has `min` on each, else pushed in steps of 5%
/// towards whichever of black and white reads better on both, until it
/// does, or to that end when no step does. Pushing against one and then
/// the other could undo the first push on a mid-grey pair.
fn legible_on_both(color: Color, bgs: [Color; 2], min: f32) -> Color {
    legible_on_all(color, &bgs, min)
}

/// [`legible_on_both`] against any number of backgrounds.
fn legible_on_all(color: Color, bgs: &[Color], min: f32) -> Color {
    let reads = |c: Color| bgs.iter().all(|bg| c.contrast(*bg) >= min);
    if reads(color) {
        return color;
    }
    let worst = |c: Color| bgs.iter().map(|bg| c.contrast(*bg)).fold(f32::INFINITY, f32::min);
    let (black, white) = (Color::hex(0x000000), Color::hex(0xffffff));
    let target = if worst(black) >= worst(white) { black } else { white };
    (1..=20).map(|i| color.mix(target, i as f32 / 20.0)).find(|c| reads(*c)).unwrap_or(target)
}

/// How far a destructive tint goes from the card towards the destructive
/// colour at most (OpenSpec change `agents-zone-attention`, decision 4).
pub const DESTRUCTIVE_TINT_MAX: f32 = 0.12;

/// The background of a pending permission: `card` mixed towards
/// `destructive` as far as keeps `text` at 4.5:1 and `destructive` itself
/// (the warning icon and border) at 3:1 on it, at most
/// [`DESTRUCTIVE_TINT_MAX`] of the way, in steps of 1%; the card itself
/// when no step does.
pub fn destructive_tint(card: Color, text: Color, destructive: Color) -> Color {
    legible_tint(card, text, destructive, DESTRUCTIVE_TINT_MAX, 3.0)
}

/// `base` mixed towards `colour` as far as keeps `text` at 4.5:1 and
/// `colour` itself at `colour_min` on it (1.0: no check), at most `max` of
/// the way, in steps of 1%; `base` itself when no step does.
pub fn legible_tint(base: Color, text: Color, colour: Color, max: f32, colour_min: f32) -> Color {
    let steps = (max * 100.0).round() as u32;
    (0..=steps)
        .rev()
        .map(|step| base.mix(colour, step as f32 / 100.0))
        .find(|tint| text.contrast(*tint) >= 4.5 && colour.contrast(*tint) >= colour_min)
        .unwrap_or(base)
}

const fn palette(colors: [u32; 16]) -> [Color; 16] {
    let mut out = [Color { r: 0, g: 0, b: 0 }; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = Color::hex(colors[i]);
        i += 1;
    }
    out
}

pub const BUILTIN_THEMES: &[&str] =
    &["brindle-dark", "brindle-light", "tokyo-night", "gruvbox-dark", "solarized-dark"];

pub fn builtin_theme(name: &str) -> Option<Theme> {
    let theme = match name {
        "brindle-dark" => Theme {
            foreground: Color::hex(0xd8d4cc),
            background: Color::hex(0x1b1a18),
            cursor: Color::hex(0xe6a756),
            cursor_text: Some(Color::hex(0x1b1a18)),
            selection_background: Color::hex(0x4a4238),
            selection_foreground: None,
            ansi: palette([
                0x2a2826, 0xe0675f, 0x9fbf6a, 0xe6b450, 0x6fa3d6, 0xc38ad0, 0x6cc3b8, 0xc9c4ba,
                0x5c5853, 0xf2847c, 0xb7d685, 0xf2c96e, 0x8cbbe8, 0xd6a5e0, 0x8ad6cc, 0xf2eee6,
            ]),
            accent: Some(Color::hex(0xe6a756)),
            search_match_background: None,
            search_match_foreground: None,
            search_focused_match_background: None,
            search_focused_match_foreground: None,
        },
        "brindle-light" => Theme {
            foreground: Color::hex(0x2e2b27),
            background: Color::hex(0xf7f3ec),
            cursor: Color::hex(0xb56a12),
            cursor_text: Some(Color::hex(0xf7f3ec)),
            selection_background: Color::hex(0xe3d6c2),
            selection_foreground: None,
            ansi: palette([
                0x2e2b27, 0xc0392b, 0x4f7f1f, 0x9a6b00, 0x2a62a8, 0x8e44ad, 0x16817a, 0xd8d2c8,
                0x6b665f, 0xd9534a, 0x5f9a2a, 0xb8860b, 0x3d7fd1, 0xa55dc2, 0x1fa39a, 0xffffff,
            ]),
            accent: Some(Color::hex(0xb56a12)),
            search_match_background: None,
            search_match_foreground: None,
            search_focused_match_background: None,
            search_focused_match_foreground: None,
        },
        "tokyo-night" => Theme {
            foreground: Color::hex(0xc0caf5),
            background: Color::hex(0x1a1b26),
            cursor: Color::hex(0xc0caf5),
            cursor_text: Some(Color::hex(0x1a1b26)),
            selection_background: Color::hex(0x33467c),
            selection_foreground: None,
            ansi: palette([
                0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
                0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
            ]),
            accent: Some(Color::hex(0x7aa2f7)),
            search_match_background: None,
            search_match_foreground: None,
            search_focused_match_background: None,
            search_focused_match_foreground: None,
        },
        "gruvbox-dark" => Theme {
            foreground: Color::hex(0xebdbb2),
            background: Color::hex(0x282828),
            cursor: Color::hex(0xebdbb2),
            cursor_text: Some(Color::hex(0x282828)),
            selection_background: Color::hex(0x504945),
            selection_foreground: None,
            ansi: palette([
                0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
                0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
            ]),
            accent: Some(Color::hex(0xfabd2f)),
            search_match_background: None,
            search_match_foreground: None,
            search_focused_match_background: None,
            search_focused_match_foreground: None,
        },
        "solarized-dark" => Theme {
            foreground: Color::hex(0x839496),
            background: Color::hex(0x002b36),
            cursor: Color::hex(0x93a1a1),
            cursor_text: Some(Color::hex(0x002b36)),
            selection_background: Color::hex(0x073642),
            selection_foreground: Some(Color::hex(0x93a1a1)),
            ansi: palette([
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            ]),
            accent: Some(Color::hex(0x268bd2)),
            search_match_background: None,
            search_match_foreground: None,
            search_focused_match_background: None,
            search_focused_match_foreground: None,
        },
        _ => return None,
    };
    Some(theme)
}

/// The built-in themes as CSS custom properties, for `--export-ui-tokens`:
/// each theme's [`Theme::ui_tokens`] under shadcn/ui's variable names, plus
/// its terminal colours (`--terminal-*`), so a web page can wear the chrome
/// Brindle draws. Each theme is a `[data-theme="NAME"]` block; `brindle-light`
/// is also `:root` and `brindle-dark` also `.dark`, shadcn's light and dark
/// selectors. Colours are `#rrggbb`, or `rgb(r g b / a)` when translucent.
/// `:root` comes first and `.dark` second: `.dark` usually sits on the root
/// element, where both match with equal specificity and the later wins.
pub fn ui_tokens_css(version: &str) -> String {
    let mut out = format!(
        "/* Brindle {version} UI tokens, written by `brindle --export-ui-tokens`.\n   \
         Generated from the built-in themes: don't edit by hand. */\n"
    );
    let first = ["brindle-light", "brindle-dark"];
    let rest = BUILTIN_THEMES.iter().copied().filter(|name| !first.contains(name));
    for name in first.into_iter().chain(rest) {
        let Some(theme) = builtin_theme(name) else { continue };
        let selector = match name {
            "brindle-light" => format!(":root,\n[data-theme=\"{name}\"]"),
            "brindle-dark" => format!(".dark,\n[data-theme=\"{name}\"]"),
            _ => format!("[data-theme=\"{name}\"]"),
        };
        out.push_str(&format!("\n{selector} {{\n"));
        for (var, value) in theme_css_vars(&theme) {
            out.push_str(&format!("  --{var}: {value};\n"));
        }
        let scheme = if theme.is_dark() { "dark" } else { "light" };
        out.push_str(&format!("  color-scheme: {scheme};\n}}\n"));
    }
    out
}

fn theme_css_vars(theme: &Theme) -> Vec<(String, String)> {
    let t = theme.ui_tokens();
    let mut vars: Vec<(String, String)> = [
        ("background", t.background),
        ("foreground", t.foreground),
        ("card", t.card),
        ("card-foreground", t.card_foreground),
        ("popover", t.popover),
        ("popover-foreground", t.popover_foreground),
        ("primary", t.primary),
        ("primary-foreground", t.primary_foreground),
        ("secondary", t.secondary),
        ("secondary-foreground", t.secondary_foreground),
        ("muted", t.muted),
        ("muted-foreground", t.muted_foreground),
        ("accent", t.accent),
        ("accent-foreground", t.accent_foreground),
        ("destructive", t.destructive),
        ("destructive-foreground", t.destructive_foreground),
        ("border", t.border),
        ("input", t.input),
        ("ring", t.ring),
        // Brindle's, not shadcn's: the colours of a highlighted code
        // block's seven roles (`agents-code-highlighting`).
        ("code-comment", t.code_comment),
        ("code-keyword", t.code_keyword),
        ("code-string", t.code_string),
        ("code-constant", t.code_constant),
        ("code-entity", t.code_entity),
        ("code-variable", t.code_variable),
        ("code-tag", t.code_tag),
    ]
    .into_iter()
    .map(|(var, color)| (var.to_string(), css_color(color)))
    .collect();
    vars.push(("radius".into(), format!("{}rem", t.radius.0)));
    let terminal = [
        ("background", theme.background),
        ("foreground", theme.foreground),
        ("cursor", theme.cursor),
        ("selection", theme.selection_background),
    ];
    for (var, color) in terminal {
        vars.push((format!("terminal-{var}"), css_color(color.hsla())));
    }
    for (i, color) in theme.ansi.iter().enumerate() {
        vars.push((format!("terminal-ansi-{i}"), css_color(color.hsla())));
    }
    vars
}

/// A colour as CSS: `#rrggbb` when opaque, else `rgb(r g b / a)`.
fn css_color(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (channel(rgba.r), channel(rgba.g), channel(rgba.b));
    if rgba.a >= 1.0 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("rgb({r} {g} {b} / {})", (rgba.a * 100.0).round() / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every built-in theme gets a block with every shadcn variable, the
    /// light and dark brindle themes also answer shadcn's own selectors, and
    /// the values are the tokens the chrome draws with.
    #[test]
    fn ui_tokens_css_covers_every_builtin_with_shadcn_names() {
        let css = ui_tokens_css("9.9.9");
        assert!(css.starts_with("/* Brindle 9.9.9 UI tokens"));
        for name in BUILTIN_THEMES {
            assert!(css.contains(&format!("[data-theme=\"{name}\"] {{")), "{name}");
        }
        let root = css.find(":root,\n[data-theme=\"brindle-light\"]").unwrap();
        let dark = css.find(".dark,\n[data-theme=\"brindle-dark\"]").unwrap();
        assert!(root < dark, ".dark must follow :root to win on the root element");
        let blocks = css.matches("color-scheme:").count();
        assert_eq!(blocks, BUILTIN_THEMES.len());
        for var in [
            "background", "primary-foreground", "muted-foreground", "ring", "radius", "code-comment", "code-keyword", "code-string",
            "code-constant", "code-entity", "code-variable", "code-tag",
        ] {
            assert_eq!(css.matches(&format!("  --{var}: ")).count(), blocks, "{var}");
        }
        let dark = builtin_theme("brindle-dark").unwrap();
        let primary = css_color(dark.ui_tokens().primary);
        assert_eq!(primary, "#e6a756");
        assert!(css.contains(&format!("  --primary: {primary};")));
        assert!(css.contains("  --terminal-ansi-15: #f2eee6;"));
    }

    #[test]
    fn css_colors_are_hex_when_opaque_and_rgb_when_translucent() {
        assert_eq!(css_color(Color::hex(0x1b1a18).hsla()), "#1b1a18");
        assert_eq!(css_color(gpui::hsla(0., 0., 1., 0.15)), "rgb(255 255 255 / 0.15)");
    }

    /// Status dots: the theme's yellow, red and green, and the muted colour
    /// given for working (and idle, which shows no dot).
    #[test]
    fn status_colors_come_from_the_ansi_palette() {
        let theme = builtin_theme("tokyo-night").unwrap();
        let muted = Color::hex(0x123456).hsla();
        assert_eq!(theme.status_color(State::Blocked, muted), theme.ansi[3].hsla());
        assert_eq!(theme.status_color(State::Error, muted), theme.ansi[1].hsla());
        assert_eq!(theme.status_color(State::Done, muted), theme.ansi[2].hsla());
        assert_eq!(theme.status_color(State::Working, muted), muted);
        assert_eq!(theme.status_color(State::Idle, muted), muted);
    }

    /// A privileged badge is the theme's yellow, unchanged where it already
    /// reads on the background, and the rest the cards' muted text.
    #[test]
    fn privileged_badges_are_yellow_and_the_rest_muted() {
        let dark = builtin_theme("tokyo-night").unwrap();
        assert_eq!(dark.badge_color(BadgeKind::Privileged), dark.ansi[3].hsla());
        for name in ["tokyo-night", "brindle-light"] {
            let theme = builtin_theme(name).unwrap();
            let yellow = theme.ansi[3].legible_on(theme.background, 3.0);
            assert_eq!(theme.badge_color(BadgeKind::Privileged), yellow.hsla(), "{name}");
            assert_eq!(theme.badge_color(BadgeKind::Elsewhere), theme.card_muted_foreground().hsla(), "{name}");
        }
    }

    /// The spec's badge colours read on the face and the zone header, which
    /// are both the theme's background: 3:1 for every built-in, for the
    /// warning icon and the muted label alike.
    #[test]
    fn badges_are_legible_for_every_builtin() {
        for name in BUILTIN_THEMES {
            let theme = builtin_theme(name).unwrap();
            let surface = color_of(theme.card_colors().surface.unwrap());
            assert_eq!(surface, theme.background, "{name}: the header is drawn on the background");
            for kind in [BadgeKind::Privileged, BadgeKind::Elsewhere] {
                let ratio = color_of(theme.badge_color(kind)).contrast(theme.background);
                assert!(ratio >= 3.0, "{name}: {kind:?} badge contrast {ratio:.2} < 3");
            }
        }
    }

    /// Progress bars: muted for normal, the theme's red for error and
    /// yellow for paused, each at its percent; a faint muted bar across the
    /// whole width for indeterminate.
    #[test]
    fn progress_bars_take_their_length_from_the_percent_and_colour_from_the_palette() {
        use brindle_term_core::progress::Percent;
        let theme = builtin_theme("tokyo-night").unwrap();
        let muted = Color::hex(0x123456).hsla();
        let pct = |n| Percent::clamped(n);
        assert_eq!(theme.progress_bar(Progress::Normal(pct(25)), muted), (0.25, muted));
        assert_eq!(theme.progress_bar(Progress::Error(Some(pct(10))), muted), (0.1, theme.ansi[1].hsla()));
        assert_eq!(theme.progress_bar(Progress::Paused(Some(pct(50))), muted), (0.5, theme.ansi[3].hsla()));
        let (length, faint) = theme.progress_bar(Progress::Indeterminate, muted);
        assert_eq!((length, faint), (1.0, muted.opacity(0.4)));
        assert!((faint.a - 0.4).abs() < 1e-6);
    }

    #[test]
    fn parse_colors() {
        assert_eq!(Color::parse("#ff8000"), Some(Color { r: 255, g: 128, b: 0 }));
        assert_eq!(Color::parse("0f0"), Some(Color { r: 0, g: 255, b: 0 }));
        assert_eq!(Color::parse("#12345"), None);
        assert_eq!(Color::parse("zzzzzz"), None);
    }

    /// A colour is written as `#rrggbb`, lowercase with leading zeros, and
    /// reads back as itself.
    #[test]
    fn display_round_trips_parse() {
        assert_eq!(Color::hex(0x0a0b0c).to_string(), "#0a0b0c");
        assert_eq!(Color { r: 255, g: 128, b: 0 }.to_string(), "#ff8000");
        for name in BUILTIN_THEMES {
            let theme = builtin_theme(name).unwrap();
            let colors = [theme.foreground, theme.background, theme.cursor, theme.selection_background];
            for color in colors.into_iter().chain(theme.ansi) {
                assert_eq!(Color::parse(&color.to_string()), Some(color), "{name}: {color}");
            }
        }
        for color in [Color::hex(0), Color::hex(0xffffff), Color::hex(0x010203)] {
            assert_eq!(Color::parse(&color.to_string()), Some(color));
        }
    }

    /// The xterm palette: the theme's own 16 colours, then the 6×6×6 cube
    /// (0, then 95 and up in steps of 40) and the gray ramp (8 and up in
    /// steps of 10), whatever the theme.
    #[test]
    fn indexed_colors_are_the_theme_then_the_cube_and_the_ramp() {
        for name in ["brindle-dark", "brindle-light"] {
            let theme = builtin_theme(name).unwrap();
            for index in 0..16u8 {
                assert_eq!(theme.indexed(index), theme.ansi[usize::from(index)], "{name}: {index}");
            }
            // The cube's corners: black, blue, red and white.
            assert_eq!(theme.indexed(16), Color::hex(0x000000), "{name}");
            assert_eq!(theme.indexed(21), Color::hex(0x0000ff), "{name}");
            assert_eq!(theme.indexed(196), Color::hex(0xff0000), "{name}");
            assert_eq!(theme.indexed(231), Color::hex(0xffffff), "{name}");
            // One step on every axis.
            assert_eq!(theme.indexed(59), Color::hex(0x5f5f5f), "{name}");
            // The ramp's ends.
            assert_eq!(theme.indexed(232), Color::hex(0x080808), "{name}");
            assert_eq!(theme.indexed(255), Color::hex(0xeeeeee), "{name}");
        }
    }

    /// `mix` is `self` at 0, `other` at 1, and rounds the channels between.
    #[test]
    fn mix_blends_linearly() {
        let (a, b) = (Color { r: 0, g: 100, b: 255 }, Color { r: 255, g: 0, b: 100 });
        assert_eq!(a.mix(b, 0.0), a);
        assert_eq!(a.mix(b, 1.0), b);
        // 127.5, 50 and 177.5, rounded half away from zero.
        assert_eq!(a.mix(b, 0.5), Color { r: 128, g: 50, b: 178 });
        assert_eq!(b.mix(a, 0.5), Color { r: 128, g: 50, b: 178 });
        assert_eq!(a.mix(a, 0.5), a);
    }

    /// Luminance is 0 for black and 1 for white, with green weighing most.
    #[test]
    fn luminance_runs_from_black_to_white() {
        let close = |value: f32, expected: f32| (value - expected).abs() < 1e-5;
        assert_eq!(Color::hex(0x000000).luminance(), 0.0);
        assert!(close(Color::hex(0xffffff).luminance(), 1.0));
        assert!(close(Color::hex(0x00ff00).luminance(), 0.7152));
        assert!(close(Color::hex(0xff0000).luminance(), 0.2126));
        assert!(close(Color::hex(0x0000ff).luminance(), 0.0722));
    }

    #[test]
    fn all_builtins_exist() {
        for name in BUILTIN_THEMES {
            assert!(builtin_theme(name).is_some(), "{name}");
        }
        assert!(builtin_theme("brindle-dark").unwrap().is_dark());
        assert!(!builtin_theme("brindle-light").unwrap().is_dark());
    }

    #[test]
    fn search_colors_derive_from_the_theme() {
        let dark = builtin_theme("brindle-dark").unwrap();
        assert_eq!(dark.search_focused_match(), (dark.ansi[3], dark.background));
        assert_eq!(dark.search_match(), (dark.ansi[3].mix(dark.background, 0.5), dark.foreground));
        // A partial custom theme derives from its own palette, not brindle-dark's.
        let custom: Theme = toml::from_str("background = \"#000000\"\nsearch_match_foreground = \"#ff0000\"").unwrap();
        assert_eq!(custom.search_focused_match().1, Color::hex(0));
        assert_eq!(custom.search_match(), (custom.ansi[3].mix(Color::hex(0), 0.5), Color::hex(0xff0000)));
        let effective = custom.with_effective_colors();
        assert_eq!(effective.search_match_foreground, Some(Color::hex(0xff0000)));
        assert_eq!(effective.search_focused_match_background, Some(custom.ansi[3]));
        assert_eq!(effective.search_match(), custom.search_match());
    }

    #[test]
    fn partial_theme_inherits_defaults() {
        let theme: Theme = toml::from_str("background = \"#000000\"").unwrap();
        assert_eq!(theme.background, Color::hex(0));
        assert_eq!(theme.foreground, builtin_theme("brindle-dark").unwrap().foreground);
    }

    fn color_of(h: Hsla) -> Color {
        let c = h.to_rgb();
        let b = |v: f32| (v * 255.0).round() as u8;
        Color { r: b(c.r), g: b(c.g), b: b(c.b) }
    }

    #[test]
    fn ui_tokens_follow_accent_red_and_darkness() {
        let theme = builtin_theme("tokyo-night").unwrap();
        let t = theme.ui_tokens();
        assert_eq!(color_of(t.primary), theme.accent());
        assert_eq!(color_of(t.ring), theme.accent());
        assert_eq!(color_of(t.destructive), theme.ansi[1]);
        assert_eq!(color_of(t.background), theme.chrome_background());
        assert!(t.dark);
        assert!(!builtin_theme("brindle-light").is_some_and(|l| l.ui_tokens().dark));
    }

    /// A zone card's border is the `border` token's mix of the terminal's
    /// own colours, visible against its background; its muted text is the
    /// muted mix, legible at 3:1 on that background, in every built-in
    /// theme.
    #[test]
    fn card_colours_derive_from_the_terminal_theme() {
        for name in BUILTIN_THEMES {
            let theme = builtin_theme(name).unwrap();
            let border = theme.card_border();
            assert_eq!(border, theme.background.mix(theme.foreground, 0.12), "{name}");
            assert_eq!(border.hsla(), theme.ui_tokens().border, "{name}");
            assert_ne!(border, theme.background, "{name}: the card border vanishes into the background");
            let muted = theme.card_muted_foreground();
            let ratio = muted.contrast(theme.background);
            assert!(ratio >= 3.0, "{name}: card muted foreground contrast {ratio:.2} < 3");
            assert_ne!(muted, theme.foreground, "{name}: the muted title is the foreground");
            // A mix that is already legible is kept as it is.
            let mix = theme.foreground.mix(theme.background, 0.45);
            if mix.contrast(theme.background) >= 3.0 {
                assert_eq!(muted, mix, "{name}");
            }
            // The card a zone is drawn in.
            let card = theme.card_colors();
            assert_eq!(card.surface, Some(theme.background.hsla()), "{name}");
            assert_eq!(card.surround, Some(theme.background.hsla()), "{name}");
            assert_eq!(card.text, Some(theme.foreground.hsla()), "{name}");
            assert_eq!(card.muted, Some(muted.hsla()), "{name}");
            assert_eq!(card.border, Some(border.hsla()), "{name}");
        }
    }

    /// Links take the accent, pushed only as far as legibility on the card
    /// needs: brindle-dark's accent already reads, brindle-light's is too
    /// light on its card and is darkened.
    #[test]
    fn the_link_is_the_accent_made_legible_on_the_card() {
        let dark = builtin_theme("brindle-dark").unwrap();
        assert_eq!(css_color(dark.ui_tokens().link), "#e6a756");

        let light = builtin_theme("brindle-light").unwrap();
        let t = light.ui_tokens();
        let (accent, link, card) = (Color::hex(0xb56a12), color_of(t.link), color_of(t.card));
        assert_eq!(light.accent(), accent);
        assert!(accent.contrast(card) < 4.5, "the case needs an accent too light on the card");
        assert!(link.contrast(card) >= 4.5, "link contrast {:.2} < 4.5", link.contrast(card));
        assert!(link.relative_luminance() < accent.relative_luminance(), "{link:?} is not darker than the accent");
        let mixes: Vec<Color> = (1..=20).map(|i| accent.mix(Color::hex(0x000000), i as f32 / 20.0)).collect();
        assert!(mixes.contains(&link), "{link:?} is not a mix of the accent towards black");
    }

    /// The window set keeps the values it had before its derivation was
    /// shared with the zone set (`brindle --export-ui-tokens` at e301fad).
    #[test]
    fn ui_tokens_keep_their_values() {
        let cases = [
            ("brindle-dark", ["#121110", "#1a1918", "#22211f", "#2a2827", "#83807b", "#32302e"]),
            ("brindle-light", ["#faf7f3", "#f2efeb", "#eae7e3", "#e2dfdb", "#888580", "#dfdbd4"]),
        ];
        for (name, [background, card, muted, accent, muted_foreground, border]) in cases {
            let t = builtin_theme(name).unwrap().ui_tokens();
            assert_eq!(css_color(t.background), background, "{name}");
            assert_eq!(css_color(t.card), card, "{name}");
            assert_eq!(css_color(t.popover), card, "{name}");
            assert_eq!(css_color(t.muted), muted, "{name}");
            assert_eq!(css_color(t.secondary), muted, "{name}");
            assert_eq!(css_color(t.accent), accent, "{name}");
            assert_eq!(css_color(t.muted_foreground), muted_foreground, "{name}");
            assert_eq!(css_color(t.border), border, "{name}");
        }
    }

    /// The zone set is the window set's derivation over the theme's own
    /// background: its surfaces are mixes of that background, and its
    /// accent-derived and red-derived colours match the window set's.
    #[test]
    fn zone_tokens_sit_on_the_themes_own_background() {
        for name in BUILTIN_THEMES {
            let theme = builtin_theme(name).unwrap();
            let (zone, window) = (theme.zone_tokens(), theme.ui_tokens());
            let fg = theme.foreground.legible_on(theme.background, 4.5);
            assert_eq!(zone.background, theme.background.hsla(), "{name}");
            assert_eq!(zone.card, theme.background.mix(fg, 0.04).hsla(), "{name}");
            assert_eq!(zone.popover, zone.card, "{name}");
            assert_eq!(zone.muted, theme.background.mix(fg, 0.08).hsla(), "{name}");
            assert_eq!(zone.secondary, zone.muted, "{name}");
            assert_eq!(zone.accent, theme.background.mix(fg, 0.12).hsla(), "{name}");
            assert_eq!(zone.border, theme.card_border().hsla(), "{name}");
            assert_eq!(zone.input, zone.border, "{name}");
            assert_eq!(color_of(zone.primary), theme.accent(), "{name}");
            assert_eq!(color_of(zone.ring), theme.accent(), "{name}");
            let card = theme.background.mix(fg, 0.04);
            assert_eq!(color_of(zone.destructive), theme.ansi[1].legible_on(card, 3.0), "{name}");
            assert_eq!(zone.dark, window.dark, "{name}");
            assert_ne!(zone.background, window.background, "{name}: the zone set is on the chrome background");
        }
    }

    /// The spec's scenarios: a background of `#282020` stays the zone
    /// set's background and is darkened for the window's, and an accent
    /// of `#7aa2f7` is the zone set's primary and ring.
    #[test]
    fn zone_tokens_follow_the_spec_scenarios() {
        let theme = Theme {
            background: Color::hex(0x282020),
            accent: Some(Color::hex(0x7aa2f7)),
            ..Theme::default()
        };
        let zone = theme.zone_tokens();
        assert_eq!(css_color(zone.background), "#282020");
        let darkened = Color::hex(0x282020).mix(Color::hex(0x000000), 0.35);
        assert_eq!(css_color(theme.ui_tokens().background), css_color(darkened.hsla()));
        assert_eq!(css_color(zone.primary), "#7aa2f7");
        assert_eq!(css_color(zone.ring), "#7aa2f7");
    }

    /// The `ui-theme-tokens` scenario "Sidebar on the card": the sidebar
    /// colours of a derived set are its own card, primary, accent, border
    /// and ring, in both the window and the zone set, so a previewed theme
    /// moves them with the rest.
    #[test]
    fn the_sidebar_tokens_derive_from_the_sets_own() {
        let theme = Theme { accent: Some(Color::hex(0x7aa2f7)), ..Theme::default() };
        for t in [theme.ui_tokens(), theme.zone_tokens()] {
            assert_eq!(t.sidebar, t.card);
            assert_eq!(t.sidebar_foreground, t.card_foreground);
            assert_eq!(t.sidebar_primary, t.primary);
            assert_eq!(t.sidebar_primary_foreground, t.primary_foreground);
            assert_eq!(t.sidebar_accent, t.accent);
            assert_eq!(t.sidebar_accent_foreground, t.accent_foreground);
            assert_eq!(t.sidebar_border, t.border);
            assert_eq!(t.sidebar_ring, t.ring);
            assert_eq!(css_color(t.sidebar_ring), "#7aa2f7");
            assert_eq!(css_color(t.sidebar_primary), "#7aa2f7");
        }
        // Another theme gives other colours: nothing is left from the neutral set.
        let other = builtin_theme("tokyo-night").unwrap().ui_tokens();
        assert_ne!(other.sidebar, brindle_ui::Tokens::neutral_dark().sidebar);
        assert_eq!(other.sidebar, other.card);
    }

    /// The tint goes the whole 12% when that stays legible, stops short
    /// when it wouldn't, and is the card when no step is.
    #[test]
    fn the_destructive_tint_stops_where_it_stays_legible() {
        let (white, black, red) = (Color::hex(0xffffff), Color::hex(0x0a0a0a), Color::hex(0xe7000b));
        assert_eq!(destructive_tint(white, black, red), white.mix(red, 0.12));
        // Mid-grey text on a mid-grey card is never legible: the card.
        let grey = Color::hex(0x777777);
        assert_eq!(destructive_tint(grey, Color::hex(0x888888), red), grey);
        // Text just legible on the card loses it a little way in.
        let card = Color::hex(0xffffff);
        let text = Color::hex(0x737373);
        let tint = destructive_tint(card, text, red);
        assert!(tint != card.mix(red, 0.12) && text.contrast(tint) >= 4.5, "{tint:?}");
        for name in BUILTIN_THEMES {
            let theme = builtin_theme(name).unwrap();
            for t in [theme.ui_tokens(), theme.zone_tokens()] {
                let (card, tint) = (color_of(t.card), color_of(t.destructive_tint));
                let red = color_of(t.destructive);
                let step = (0..=12).find(|step| card.mix(red, *step as f32 / 100.0) == tint);
                assert!(step.is_some(), "{name}: {tint:?} isn't the card towards the red");
            }
        }
    }

    #[test]
    fn the_e2e_theme_gives_the_code_colours_the_e2e_harness_expects() {
        // `tests/e2e/brindle.rs`'s `theme::CODE_KEYWORD` and `CODE_STRING`:
        // the `e2e` theme's red and cyan, pushed to the contrast code needs
        // on the zone's code fill (the keyword's red lighter, the cyan as it is).
        let mut ansi = Theme::default().ansi;
        for (at, value) in [(1, 0xe04040), (6, 0x40d0d0)] {
            ansi[at] = Color::hex(value);
        }
        let t = Theme { foreground: Color::hex(0xc0c0c0), background: Color::hex(0x101418), ansi, ..Theme::default() };
        let zone = t.zone_tokens();
        let rgb = |color| {
            let c = Color::of_hsla(color);
            (c.r, c.g, c.b)
        };
        assert_eq!(rgb(zone.code_keyword), (0xe6, 0x66, 0x66));
        assert_eq!(rgb(zone.code_string), (0x40, 0xd0, 0xd0));
    }

    #[test]
    fn ui_tokens_are_legible_for_every_builtin() {
        for (name, set, t) in BUILTIN_THEMES.iter().flat_map(|name| {
            let theme = builtin_theme(name).unwrap();
            [(*name, "window", theme.ui_tokens()), (*name, "zone", theme.zone_tokens())]
        }) {
            let pairs = [
                ("foreground", t.foreground, t.background, 4.5),
                ("muted_foreground", t.muted_foreground, t.background, 3.0),
                ("primary_foreground", t.primary_foreground, t.primary, 4.5),
                ("destructive_foreground", t.destructive_foreground, t.destructive, 4.5),
                ("popover_foreground", t.popover_foreground, t.popover, 4.5),
                ("secondary_foreground", t.secondary_foreground, t.secondary, 4.5),
                ("accent_foreground", t.accent_foreground, t.accent, 4.5),
                // An agent message's links, code and labels (agents-markdown).
                ("link on card", t.link, t.card, 4.5),
                ("link on background", t.link, t.background, 4.5),
                ("foreground on muted", t.foreground, t.muted, 4.5),
                ("muted_foreground on card", t.muted_foreground, t.card, 3.0),
                // A pending permission's title, icon and border
                // (agents-zone-attention).
                ("card_foreground on destructive_tint", t.card_foreground, t.destructive_tint, 4.5),
                ("destructive on destructive_tint", t.destructive, t.destructive_tint, 3.0),
                // The bar of its long input (agents-permission-input-scroll),
                // which `border` is all but invisible as: 1.03.
                ("muted_foreground on destructive_tint", t.muted_foreground, t.destructive_tint, 2.5),
                // A code block's added and removed lines (agents-ui-ai-elements).
                ("foreground on destructive_tint", t.foreground, t.destructive_tint, 4.5),
                // The sidebar (ui-sidebar, spec "Legible sidebar pairs").
                ("sidebar_foreground on sidebar", t.sidebar_foreground, t.sidebar, 4.5),
                ("sidebar_accent_foreground on sidebar_accent", t.sidebar_accent_foreground, t.sidebar_accent, 4.5),
                ("sidebar_primary_foreground on sidebar_primary", t.sidebar_primary_foreground, t.sidebar_primary, 4.5),
            ];
            for (label, fg, bg, min) in pairs {
                let ratio = color_of(fg).contrast(color_of(bg));
                assert!(ratio >= min, "{name} ({set} set): {label} contrast {ratio:.2} < {min}");
            }
            // The ui-theme-tokens scenario "Every built-in theme": each of
            // the seven code colours reads on every background a code line
            // can have (the block's own over the card, the background and a
            // permission's tint, an added line's `muted`, a removed line's
            // tint).
            for (role, colour) in ["comment", "keyword", "string", "constant", "entity", "variable", "tag"]
                .into_iter()
                .zip(t.code_colors())
            {
                for (n, backdrop) in t.code_backgrounds().into_iter().enumerate() {
                    let ratio = color_of(colour).contrast(color_of(backdrop));
                    assert!(ratio >= 4.5, "{name} ({set} set): code {role} on backdrop {n} contrast {ratio:.2} < 4.5");
                }
            }
        }
    }

    /// The ui-theme-tokens scenario "Keywords from the theme's red": the
    /// keyword colour is `gruvbox-dark`'s red, pushed only as far as
    /// legibility needs, in the window's set and the zone's; the other roles
    /// are the palette's cyan, blue, magenta, yellow and green, and the
    /// comment its muted foreground.
    #[test]
    fn code_colours_come_from_the_palette_pushed_only_as_far_as_they_must() {
        let theme = builtin_theme("gruvbox-dark").unwrap();
        for (set, t) in [("window", theme.ui_tokens()), ("zone", theme.zone_tokens())] {
            let backdrops = t.code_backgrounds().map(color_of);
            let red = theme.ansi[1];
            let keyword = color_of(t.code_keyword);
            assert_eq!(keyword, legible_on_all(red, &backdrops, 4.5), "{set}");
            // gruvbox's red is short on a dark set, so it is pushed, towards white, by whole steps.
            assert_ne!(keyword, red, "{set}: the red already read");
            let steps: Vec<Color> = (0..=20).map(|step| red.mix(Color::hex(0xffffff), step as f32 / 20.0)).collect();
            let at = steps.iter().position(|step| *step == keyword).expect("a step towards white");
            let before = backdrops.iter().map(|backdrop| steps[at - 1].contrast(*backdrop)).fold(f32::INFINITY, f32::min);
            assert!(before < 4.5, "{set}: the step before it read already ({before:.2})");
            // The rest are the palette's own wherever that reads.
            let palette = [theme.muted_foreground(), red, theme.ansi[6], theme.ansi[4], theme.ansi[5], theme.ansi[3], theme.ansi[2]];
            for (n, (drawn, own)) in t.code_colors().into_iter().zip(palette).enumerate() {
                assert_eq!(color_of(drawn), legible_on_all(own, &backdrops, 4.5), "{set}: role {n}");
            }
        }
    }

    /// A theme whose palette already reads keeps its colours exactly.
    #[test]
    fn a_palette_that_reads_is_not_pushed() {
        let light = Theme {
            ansi: {
                let mut ansi = builtin_theme("brindle-light").unwrap().ansi;
                ansi[1] = Color::hex(0x7a0000);
                ansi
            },
            ..builtin_theme("brindle-light").unwrap()
        };
        let t = light.zone_tokens();
        assert_eq!(color_of(t.code_keyword), Color::hex(0x7a0000));
    }

    /// The app icon (`themed-app-icon`): every built-in's coat has 3:1
    /// against both tile colours, and no two built-ins share colours.
    #[test]
    fn icon_colors_are_legible_and_distinct_for_every_builtin() {
        let mut seen = Vec::new();
        for name in BUILTIN_THEMES {
            let colors = builtin_theme(name).unwrap().icon_colors();
            for coat in colors.coat {
                for tile in colors.tile {
                    let ratio = coat.contrast(tile);
                    assert!(ratio >= 3.0, "{name}: coat {coat} on tile {tile} is {ratio:.2}");
                }
            }
            assert!(!seen.contains(&colors), "{name} gives another built-in's icon colours");
            seen.push(colors);
        }
    }

    #[test]
    fn icon_colors_come_from_the_background_and_the_accent() {
        let colors = builtin_theme("tokyo-night").unwrap().icon_colors();
        assert_eq!(colors.tile[0], Color::hex(0x1a1b26));
        assert_eq!(colors.coat[1], Color::hex(0x7aa2f7));
        let dark = builtin_theme("brindle-dark").unwrap().icon_colors();
        assert_eq!(dark.tile, [Color::hex(0x1b1a18), Color::hex(0x121110)]);
        assert_eq!(dark.coat[1], Color::hex(0xe6a756));
        // A light theme's tile is light, its coat darker.
        let light = builtin_theme("brindle-light").unwrap().icon_colors();
        assert!(light.tile.iter().all(|tile| tile.luminance() > 0.5), "{light:?}");
    }

    /// A mid-grey background can't give 3:1 to every colour: the push ends
    /// at black or white, and nothing panics.
    #[test]
    fn a_mid_grey_icon_ends_at_black_or_white() {
        let theme = Theme {
            background: Color::hex(0x777777),
            accent: Some(Color::hex(0x7a7a7a)),
            ..builtin_theme("brindle-dark").unwrap()
        };
        let colors = theme.icon_colors();
        for coat in colors.coat {
            let reached = colors.tile.iter().all(|tile| coat.contrast(*tile) >= 3.0);
            let extreme = coat == Color::hex(0x000000) || coat == Color::hex(0xffffff);
            assert!(reached || extreme, "{coat} neither legible nor at an end: {colors:?}");
        }
    }
}
