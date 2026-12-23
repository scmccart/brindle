//! Design tokens, after shadcn/ui's CSS variables, and the active set.
//!
//! [`Tokens`] holds one set of colours and the corner radius. The app picks a
//! set, puts it in the [`UiTheme`] global, and components read it through
//! [`ActiveTheme::ui_theme`]. Light and dark are separate sets; a set's
//! [`Tokens::dark`] hint says which it is, for the few colours shadcn picks
//! with a `dark:` variant instead of a token.
//!
//! Hover and pressed states aren't tokens. Components fade a token instead, as
//! shadcn does (`bg-primary/90` is `primary.opacity(0.9)`).

use std::cell::Cell;

use gpui::{App, Global, Hsla, Rems, SharedString, hsla, rems, rgb};

/// One set of design tokens. Colours come in background/foreground pairs, as
/// in shadcn/ui, plus the border, input and ring colours and the radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub card_foreground: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub secondary: Hsla,
    pub secondary_foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub destructive: Hsla,
    /// Text on a destructive background. shadcn v4 dropped this token and
    /// writes `text-white`; it is kept so the colour comes from the set.
    pub destructive_foreground: Hsla,
    /// The card tinted towards `destructive`, behind a pending permission
    /// (a destructive [`Confirmation`](crate::Confirmation)). Not one of
    /// shadcn's variables: its destructive alert has no tinted background
    /// in v4. A token, not an alpha computed in the component, so a
    /// source's legibility checks see the colour drawn.
    /// A code block's removed line is drawn on it too (shadcn's
    /// `bg-destructive/10`, the same colour at low strength).
    pub destructive_tint: Hsla,
    pub border: Hsla,
    /// The border of form controls.
    pub input: Hsla,
    /// The focus ring.
    pub ring: Hsla,
    /// Link text on `card` and `background`. Not one of shadcn's
    /// variables: the neutral sets take their `primary`, and a source that
    /// derives `primary` from an accent may push it towards black or white
    /// to keep links legible on the card.
    pub link: Hsla,
    /// The sidebar's surface (shadcn's `--sidebar`), and the text on it.
    pub sidebar: Hsla,
    pub sidebar_foreground: Hsla,
    /// The sidebar's primary colour (`--sidebar-primary`) and the text on
    /// it.
    pub sidebar_primary: Hsla,
    pub sidebar_primary_foreground: Hsla,
    /// What an active or hovered sidebar button is drawn on
    /// (`--sidebar-accent`), and the text on it.
    pub sidebar_accent: Hsla,
    pub sidebar_accent_foreground: Hsla,
    /// The sidebar's border and separator lines.
    pub sidebar_border: Hsla,
    /// The focus ring of the sidebar's controls.
    pub sidebar_ring: Hsla,
    /// The seven code colours (OpenSpec change `agents-code-highlighting`):
    /// the text of a [`CodeToken`](crate::CodeToken) role in a highlighted
    /// code block. The neutral sets take the reference's `github-light` and
    /// `github-dark` colours ([`GITHUB_LIGHT_CODE`], [`GITHUB_DARK_CODE`]),
    /// pushed where short of 4.5:1 on a backdrop of
    /// [`Tokens::code_backgrounds`]; a set derived from a terminal theme
    /// takes them from its ANSI palette, kept as legible.
    pub code_comment: Hsla,
    pub code_keyword: Hsla,
    pub code_string: Hsla,
    pub code_constant: Hsla,
    pub code_entity: Hsla,
    pub code_variable: Hsla,
    pub code_tag: Hsla,
    /// The base corner radius (`--radius`); see [`Tokens::radius_md`] and
    /// its siblings for the steps components use.
    pub radius: Rems,
    /// Whether this is a dark set: a hint, not a colour. It is set by the
    /// token source, from the background's luminance for derived sets.
    /// The switch's thumb reads it (shadcn's `dark:` thumb colours, without
    /// which an unchecked thumb in `background` all but vanishes on a dark
    /// set's translucent track), and so do the button variants (shadcn's
    /// `dark:` button refinements; see [`crate::style::button_style`]).
    /// shadcn's other components' `dark:` refinements are left out.
    pub dark: bool,
}

/// A colour from a `0xRRGGBB` constant.
fn hex(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

/// The reference's `github-light` code colours as `0xRRGGBB`, in
/// [`CodeToken::ALL`](crate::CodeToken::ALL)'s order: comment, keyword,
/// string, constant, entity, variable, tag. The neutral light set pushes
/// the ones short of [`CODE_CONTRAST`] on a code line's background.
pub const GITHUB_LIGHT_CODE: [u32; 7] = [0x6a737d, 0xd73a49, 0x032f62, 0x005cc5, 0x6f42c1, 0xe36209, 0x22863a];

/// The reference's `github-dark` code colours, in the same order.
pub const GITHUB_DARK_CODE: [u32; 7] = [0x6a737d, 0xf97583, 0x9ecbff, 0x79b8ff, 0xb392f0, 0xffab70, 0x85e89d];

/// The contrast a code colour has on every code line background (WCAG's
/// minimum for normal text).
pub const CODE_CONTRAST: f32 = 4.5;

/// `top` drawn over the opaque `under`, as the renderer blends it.
fn composite(top: Hsla, under: Hsla) -> Hsla {
    let (t, u, alpha) = (top.to_rgb(), under.to_rgb(), top.a);
    let mix = |t: f32, u: f32| t * alpha + u * (1. - alpha);
    gpui::Rgba { r: mix(t.r, u.r), g: mix(t.g, u.g), b: mix(t.b, u.b), a: 1. }.into()
}

/// WCAG relative luminance of an opaque colour.
fn luminance(color: Hsla) -> f32 {
    let c = color.to_rgb();
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio of two opaque colours, in `[1, 21]`.
pub fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color` as text on every one of `backgrounds` (opaque): unchanged when it
/// has `min` contrast on each, else mixed in steps of 5% towards whichever
/// of black and white reads better on all of them, until it does, or to that
/// end when no step does. Pushing against one background and then another
/// could undo the first push on a mid-grey pair, so all are kept in view.
pub fn push_legible(color: Hsla, backgrounds: &[Hsla], min: f32) -> Hsla {
    let worst = |c: Hsla| backgrounds.iter().map(|bg| contrast_ratio(c, *bg)).fold(f32::INFINITY, f32::min);
    if worst(color) >= min {
        return color;
    }
    let (black, white) = (hex(0x000000), hex(0xffffff));
    let target = if worst(black) >= worst(white) { black } else { white };
    let (c, t) = (color.to_rgb(), target.to_rgb());
    (1..=20)
        .map(|step| {
            let f = step as f32 / 20.;
            gpui::Rgba { r: c.r + (t.r - c.r) * f, g: c.g + (t.g - c.g) * f, b: c.b + (t.b - c.b) * f, a: 1. }.into()
        })
        .find(|pushed: &Hsla| worst(*pushed) >= min)
        .unwrap_or(target)
}

/// shadcn's radius steps are `--radius` ± a few pixels. They are taken in
/// rems at the 16px root size (4px = 0.25rem), so they scale with the window's
/// text size like everything else.
const RADIUS_STEP: f32 = 0.25;

impl Tokens {
    /// shadcn/ui's neutral theme, light (`:root`).
    ///
    /// The colours are shadcn's oklch values converted to sRGB once; the
    /// comment on each line is the source value.
    pub fn neutral_light() -> Self {
        Self {
            background: hex(0xffffff),             // oklch(1 0 0)
            foreground: hex(0x0a0a0a),             // oklch(0.145 0 0)
            card: hex(0xffffff),                   // oklch(1 0 0)
            card_foreground: hex(0x0a0a0a),        // oklch(0.145 0 0)
            popover: hex(0xffffff),                // oklch(1 0 0)
            popover_foreground: hex(0x0a0a0a),     // oklch(0.145 0 0)
            primary: hex(0x171717),                // oklch(0.205 0 0)
            primary_foreground: hex(0xfafafa),     // oklch(0.985 0 0)
            secondary: hex(0xf5f5f5),              // oklch(0.97 0 0)
            secondary_foreground: hex(0x171717),   // oklch(0.205 0 0)
            muted: hex(0xf5f5f5),                  // oklch(0.97 0 0)
            muted_foreground: hex(0x737373),       // oklch(0.556 0 0)
            accent: hex(0xf5f5f5),                 // oklch(0.97 0 0)
            accent_foreground: hex(0x171717),      // oklch(0.205 0 0)
            destructive: hex(0xe7000b),            // oklch(0.577 0.245 27.325), clamped to sRGB
            destructive_foreground: hex(0xffffff), // text-white
            destructive_tint: hex(0xfce0e2),       // card 12% towards destructive
            border: hex(0xe5e5e5),                 // oklch(0.922 0 0)
            input: hex(0xe5e5e5),                  // oklch(0.922 0 0)
            ring: hex(0xa1a1a1),                   // oklch(0.708 0 0)
            link: hex(0x171717),                   // primary
            sidebar: hex(0xfafafa),                // oklch(0.985 0 0)
            sidebar_foreground: hex(0x0a0a0a),     // oklch(0.145 0 0)
            sidebar_primary: hex(0x171717),        // oklch(0.205 0 0)
            sidebar_primary_foreground: hex(0xfafafa), // oklch(0.985 0 0)
            sidebar_accent: hex(0xf5f5f5),         // oklch(0.97 0 0)
            sidebar_accent_foreground: hex(0x171717), // oklch(0.205 0 0)
            sidebar_border: hex(0xe5e5e5),         // oklch(0.922 0 0)
            sidebar_ring: hex(0xa1a1a1),           // oklch(0.708 0 0)
            code_comment: hex(GITHUB_LIGHT_CODE[0]),
            code_keyword: hex(GITHUB_LIGHT_CODE[1]),
            code_string: hex(GITHUB_LIGHT_CODE[2]),
            code_constant: hex(GITHUB_LIGHT_CODE[3]),
            code_entity: hex(GITHUB_LIGHT_CODE[4]),
            code_variable: hex(GITHUB_LIGHT_CODE[5]),
            code_tag: hex(GITHUB_LIGHT_CODE[6]),
            radius: rems(0.625),
            dark: false,
        }
        .with_legible_code_colors()
    }

    /// shadcn/ui's neutral theme, dark (`.dark`). Its border and input are
    /// white at low opacity, as in shadcn.
    pub fn neutral_dark() -> Self {
        Self {
            background: hex(0x0a0a0a),             // oklch(0.145 0 0)
            foreground: hex(0xfafafa),             // oklch(0.985 0 0)
            card: hex(0x171717),                   // oklch(0.205 0 0)
            card_foreground: hex(0xfafafa),        // oklch(0.985 0 0)
            popover: hex(0x171717),                // oklch(0.205 0 0)
            popover_foreground: hex(0xfafafa),     // oklch(0.985 0 0)
            primary: hex(0xe5e5e5),                // oklch(0.922 0 0)
            primary_foreground: hex(0x171717),     // oklch(0.205 0 0)
            secondary: hex(0x262626),              // oklch(0.269 0 0)
            secondary_foreground: hex(0xfafafa),   // oklch(0.985 0 0)
            muted: hex(0x262626),                  // oklch(0.269 0 0)
            muted_foreground: hex(0xa1a1a1),       // oklch(0.708 0 0)
            accent: hex(0x262626),                 // oklch(0.269 0 0)
            accent_foreground: hex(0xfafafa),      // oklch(0.985 0 0)
            destructive: hex(0xff6467),            // oklch(0.704 0.191 22.216), clamped to sRGB
            destructive_foreground: hex(0xffffff), // text-white
            destructive_tint: hex(0x332021),       // card 12% towards destructive
            border: hsla(0., 0., 1., 0.10),        // oklch(1 0 0 / 10%)
            input: hsla(0., 0., 1., 0.15),         // oklch(1 0 0 / 15%)
            ring: hex(0x737373),                   // oklch(0.556 0 0)
            link: hex(0xe5e5e5),                   // primary
            sidebar: hex(0x171717),                // oklch(0.205 0 0)
            sidebar_foreground: hex(0xfafafa),     // oklch(0.985 0 0)
            sidebar_primary: hex(0x1447e6),        // oklch(0.488 0.243 264.376), clamped to sRGB
            sidebar_primary_foreground: hex(0xfafafa), // oklch(0.985 0 0)
            sidebar_accent: hex(0x262626),         // oklch(0.269 0 0)
            sidebar_accent_foreground: hex(0xfafafa), // oklch(0.985 0 0)
            sidebar_border: hsla(0., 0., 1., 0.10), // oklch(1 0 0 / 10%)
            // oklch(0.556 0 0): registry/themes.ts's value, which `shadcn init`
            // writes. The docs page's Theming snippet says oklch(0.439 0 0).
            sidebar_ring: hex(0x737373),
            code_comment: hex(GITHUB_DARK_CODE[0]),
            code_keyword: hex(GITHUB_DARK_CODE[1]),
            code_string: hex(GITHUB_DARK_CODE[2]),
            code_constant: hex(GITHUB_DARK_CODE[3]),
            code_entity: hex(GITHUB_DARK_CODE[4]),
            code_variable: hex(GITHUB_DARK_CODE[5]),
            code_tag: hex(GITHUB_DARK_CODE[6]),
            radius: rems(0.625),
            dark: true,
        }
        .with_legible_code_colors()
    }

    /// The seven code colours in [`CodeToken::ALL`](crate::CodeToken::ALL)'s
    /// order.
    pub fn code_colors(&self) -> [Hsla; 7] {
        [
            self.code_comment,
            self.code_keyword,
            self.code_string,
            self.code_constant,
            self.code_entity,
            self.code_variable,
            self.code_tag,
        ]
    }

    /// The backgrounds a line of code can have in this set, each as drawn
    /// (opaque): the code block's own over the card, the window's background
    /// and a pending permission's destructive tint (a code block has no fill
    /// in a light set and `input` at 30% in a dark one, over whatever it
    /// sits on), an added line's `muted`, and a removed line's
    /// `destructive_tint`. A code colour is legible when it has 4.5:1 on
    /// each.
    pub fn code_backgrounds(&self) -> [Hsla; 5] {
        let block = |under: Hsla| if self.dark { composite(self.input.opacity(0.3), under) } else { under };
        [block(self.card), block(self.background), block(self.destructive_tint), self.muted, self.destructive_tint]
    }

    /// This set with each code colour pushed towards black or white until it
    /// has 4.5:1 on every one of [`Tokens::code_backgrounds`] (unchanged when
    /// it already does), as [`push_legible`] does.
    pub fn with_legible_code_colors(mut self) -> Self {
        let backgrounds = self.code_backgrounds();
        let push = |color: Hsla| push_legible(color, &backgrounds, CODE_CONTRAST);
        self.code_comment = push(self.code_comment);
        self.code_keyword = push(self.code_keyword);
        self.code_string = push(self.code_string);
        self.code_constant = push(self.code_constant);
        self.code_entity = push(self.code_entity);
        self.code_variable = push(self.code_variable);
        self.code_tag = push(self.code_tag);
        self
    }

    /// `rounded-sm`: radius − 4px.
    pub fn radius_sm(&self) -> Rems {
        rems((self.radius.0 - RADIUS_STEP).max(0.))
    }

    /// `rounded-md`: radius − 2px.
    pub fn radius_md(&self) -> Rems {
        rems((self.radius.0 - RADIUS_STEP / 2.).max(0.))
    }

    /// `rounded-lg`: the radius itself.
    pub fn radius_lg(&self) -> Rems {
        self.radius
    }

    /// `rounded-xl`: radius + 4px.
    pub fn radius_xl(&self) -> Rems {
        rems(self.radius.0 + RADIUS_STEP)
    }
}

/// The window's token set, a GPUI global, and the set of the innermost
/// [`ThemeScope`](crate::ThemeScope) being drawn. The app sets the window's
/// set before any component renders (reading it unset panics, as with any
/// GPUI global).
///
/// The scope's set is a `Cell` so that a scope can swap it through an
/// immutable borrow of the global: `set_global` and `global_mut` both
/// notify the global's observers, and a scope swaps the set around every
/// phase of every frame. Only [`ThemeScope`](crate::ThemeScope) writes it.
#[derive(Debug)]
pub struct UiTheme {
    /// The window's set.
    pub tokens: Tokens,
    scope: Cell<Option<Tokens>>,
}

impl Global for UiTheme {}

impl UiTheme {
    /// Makes `tokens` the window's set and redraws every window, which is all
    /// a switch takes: components read the set on each render.
    pub fn set(tokens: Tokens, cx: &mut App) {
        cx.set_global(UiTheme { tokens, scope: Cell::new(None) });
        cx.refresh_windows();
    }

    /// Makes `tokens` the innermost scope's set (`None`: no scope) and
    /// returns the one it replaces, for the scope to restore after its
    /// child's phase.
    pub(crate) fn replace_scope(&self, tokens: Option<Tokens>) -> Option<Tokens> {
        self.scope.replace(tokens)
    }

    /// The innermost scope's set while one is being drawn.
    pub(crate) fn scope(&self) -> Option<Tokens> {
        self.scope.get()
    }
}

/// Access to the active token set: `cx.ui_theme().primary`.
pub trait ActiveTheme {
    /// The active set: the innermost theme scope's while one is being
    /// drawn, else the window's. By value, since the scope's set lives in
    /// a `Cell`.
    fn ui_theme(&self) -> Tokens;

    /// The window's set, ignoring any scope: for what an owner inside a
    /// scope keeps in the window's colours (a zone's focus ring).
    fn window_theme(&self) -> Tokens;

    /// The innermost scope's set while one is being drawn, else `None`:
    /// what a component stores for a tooltip it builds, which is drawn
    /// after the scope has ended.
    fn scoped_theme(&self) -> Option<Tokens>;
}

impl ActiveTheme for App {
    fn ui_theme(&self) -> Tokens {
        let theme = self.global::<UiTheme>();
        theme.scope().unwrap_or(theme.tokens)
    }

    fn window_theme(&self) -> Tokens {
        self.global::<UiTheme>().tokens
    }

    fn scoped_theme(&self) -> Option<Tokens> {
        self.global::<UiTheme>().scope()
    }
}

/// GPUI's name for the platform's UI font, its default text family.
pub const SYSTEM_UI_FONT: &str = ".SystemUIFont";

/// The family the chrome draws in, a GPUI global beside [`UiTheme`]. The app
/// sets it with the tokens; the crate's roots that GPUI draws apart from the
/// app's window tree (tooltips, the dragged tab) apply it, since they don't
/// inherit the family the app sets on its root. Unset, it reads as the
/// platform's UI font, GPUI's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFont {
    pub family: SharedString,
}

impl Global for UiFont {}

impl UiFont {
    /// Makes `family` the chrome's and redraws every window.
    pub fn set(family: impl Into<SharedString>, cx: &mut App) {
        cx.set_global(UiFont { family: family.into() });
        cx.refresh_windows();
    }
}

/// Access to the chrome's family: `div().font_family(cx.ui_font())`.
pub trait ActiveFont {
    fn ui_font(&self) -> SharedString;
}

impl ActiveFont for App {
    fn ui_font(&self) -> SharedString {
        match self.try_global::<UiFont>() {
            Some(font) => font.family.clone(),
            None => SYSTEM_UI_FONT.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// sRGB bytes of a colour, ignoring alpha.
    fn bytes(color: Hsla) -> [u8; 3] {
        let c = color.to_rgb();
        [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8)
    }

    /// oklch → sRGB bytes (Björn Ottosson's OKLab matrices), clamped into the
    /// gamut the way the hex constants were.
    fn oklch(l: f64, c: f64, h: f64) -> [u8; 3] {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
        let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
        let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
        let (l, m, s) = (l_.powi(3), m_.powi(3), s_.powi(3));
        let linear = [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ];
        linear.map(|x| {
            let x = x.clamp(0., 1.);
            let v = if x <= 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (v * 255.).round() as u8
        })
    }

    #[test]
    fn neutral_sets_match_shadcn() {
        let light = Tokens::neutral_light();
        let dark = Tokens::neutral_dark();
        // (name, token, the hex written in the set, shadcn's oklch value)
        let cases = [
            ("light background", light.background, [0xff, 0xff, 0xff], (1.0, 0., 0.)),
            ("light primary", light.primary, [0x17, 0x17, 0x17], (0.205, 0., 0.)),
            ("light border", light.border, [0xe5, 0xe5, 0xe5], (0.922, 0., 0.)),
            ("light ring", light.ring, [0xa1, 0xa1, 0xa1], (0.708, 0., 0.)),
            ("dark background", dark.background, [0x0a, 0x0a, 0x0a], (0.145, 0., 0.)),
            ("dark primary", dark.primary, [0xe5, 0xe5, 0xe5], (0.922, 0., 0.)),
            ("dark border", dark.border, [0xff, 0xff, 0xff], (1.0, 0., 0.)),
            ("dark ring", dark.ring, [0x73, 0x73, 0x73], (0.556, 0., 0.)),
        ];
        for (name, token, expected, (l, c, h)) in cases {
            assert_eq!(bytes(token), expected, "{name}");
            assert_eq!(oklch(l, c, h), expected, "{name} vs shadcn");
        }
        assert_eq!(light.radius, rems(0.625));
        assert_eq!(dark.radius, rems(0.625));
    }

    /// The ui-components scenario "Neutral sidebar colours": the sidebar
    /// tokens are `registry/themes.ts`'s neutral values, as written.
    #[test]
    fn the_neutral_sidebar_tokens_match_shadcn() {
        let light = Tokens::neutral_light();
        let dark = Tokens::neutral_dark();
        // (name, token, the hex written in the set, shadcn's oklch value)
        let cases = [
            ("light sidebar", light.sidebar, [0xfa, 0xfa, 0xfa], (0.985, 0., 0.)),
            ("light sidebar foreground", light.sidebar_foreground, [0x0a, 0x0a, 0x0a], (0.145, 0., 0.)),
            ("light sidebar primary", light.sidebar_primary, [0x17, 0x17, 0x17], (0.205, 0., 0.)),
            ("light sidebar primary foreground", light.sidebar_primary_foreground, [0xfa, 0xfa, 0xfa], (0.985, 0., 0.)),
            ("light sidebar accent", light.sidebar_accent, [0xf5, 0xf5, 0xf5], (0.97, 0., 0.)),
            ("light sidebar accent foreground", light.sidebar_accent_foreground, [0x17, 0x17, 0x17], (0.205, 0., 0.)),
            ("light sidebar border", light.sidebar_border, [0xe5, 0xe5, 0xe5], (0.922, 0., 0.)),
            ("light sidebar ring", light.sidebar_ring, [0xa1, 0xa1, 0xa1], (0.708, 0., 0.)),
            ("dark sidebar", dark.sidebar, [0x17, 0x17, 0x17], (0.205, 0., 0.)),
            ("dark sidebar foreground", dark.sidebar_foreground, [0xfa, 0xfa, 0xfa], (0.985, 0., 0.)),
            ("dark sidebar primary", dark.sidebar_primary, [0x14, 0x47, 0xe6], (0.488, 0.243, 264.376)),
            ("dark sidebar primary foreground", dark.sidebar_primary_foreground, [0xfa, 0xfa, 0xfa], (0.985, 0., 0.)),
            ("dark sidebar accent", dark.sidebar_accent, [0x26, 0x26, 0x26], (0.269, 0., 0.)),
            ("dark sidebar accent foreground", dark.sidebar_accent_foreground, [0xfa, 0xfa, 0xfa], (0.985, 0., 0.)),
            ("dark sidebar border", dark.sidebar_border, [0xff, 0xff, 0xff], (1.0, 0., 0.)),
            ("dark sidebar ring", dark.sidebar_ring, [0x73, 0x73, 0x73], (0.556, 0., 0.)),
        ];
        for (name, token, expected, (l, c, h)) in cases {
            assert_eq!(bytes(token), expected, "{name}");
            assert_eq!(oklch(l, c, h), expected, "{name} vs shadcn");
        }
        // A shade off the white background in light; the dark set's border
        // is white at 10% as the main border is.
        assert_ne!(light.sidebar, light.background);
        assert_eq!(dark.sidebar_border, hsla(0., 0., 1., 0.10));
        assert_eq!(light.sidebar_border.a, 1.0);
    }

    #[test]
    fn destructive_is_shadcn_red_clamped() {
        let light = Tokens::neutral_light();
        let dark = Tokens::neutral_dark();
        assert_eq!(bytes(light.destructive), oklch(0.577, 0.245, 27.325));
        assert_eq!(bytes(dark.destructive), oklch(0.704, 0.191, 22.216));
    }

    #[test]
    fn dark_border_and_input_are_translucent_white() {
        let dark = Tokens::neutral_dark();
        assert_eq!(dark.border, hsla(0., 0., 1., 0.10));
        assert_eq!(dark.border.a, 0.10);
        assert_eq!(dark.input, hsla(0., 0., 1., 0.15));
        // Opaque in the light set.
        assert_eq!(Tokens::neutral_light().border.a, 1.0);
    }

    /// The `dark` hint follows the background: the dark set's is near black,
    /// the light set's white.
    #[test]
    fn the_dark_hint_matches_the_background() {
        let light = Tokens::neutral_light();
        let dark = Tokens::neutral_dark();
        assert!(!light.dark);
        assert!(dark.dark);
        assert!(light.background.l > 0.5 && dark.background.l < 0.5);
    }

    /// WCAG contrast of two colours' sRGB bytes.
    fn contrast(a: Hsla, b: Hsla) -> f64 {
        let luminance = |c: [u8; 3]| {
            let lin = |v: u8| {
                let c = f64::from(v) / 255.;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
        };
        let (a, b) = (luminance(bytes(a)), luminance(bytes(b)));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The neutral sets' tint is their card 12% of the way to their
    /// destructive colour, with the card's text at 4.5:1 on it and the
    /// destructive colour (the warning icon, the border) at 3:1.
    #[test]
    fn the_destructive_tint_is_the_card_twelve_percent_towards_destructive() {
        for (name, set) in [("light", Tokens::neutral_light()), ("dark", Tokens::neutral_dark())] {
            let (card, red) = (bytes(set.card), bytes(set.destructive));
            let mixed: Vec<u8> = (0..3)
                .map(|i| (f64::from(card[i]) + (f64::from(red[i]) - f64::from(card[i])) * 0.12).round() as u8)
                .collect();
            assert_eq!(bytes(set.destructive_tint).to_vec(), mixed, "{name}");
            let text = contrast(set.card_foreground, set.destructive_tint);
            assert!(text >= 4.5, "{name}: card_foreground on the tint {text:.2}");
            let icon = contrast(set.destructive, set.destructive_tint);
            assert!(icon >= 3.0, "{name}: destructive on the tint {icon:.2}");
        }
    }

    /// A code block's added and removed lines: the foreground at 4.5:1 on
    /// `muted` and on the destructive tint.
    #[test]
    fn the_neutral_code_line_backgrounds_are_legible() {
        for (name, set) in [("light", Tokens::neutral_light()), ("dark", Tokens::neutral_dark())] {
            for (what, tint) in [("added", set.muted), ("removed", set.destructive_tint)] {
                let text = contrast(set.foreground, tint);
                assert!(text >= 4.5, "{name}: foreground on a {what} line {text:.2}");
            }
        }
    }

    /// The ui-components scenarios "The dark colours" and "Legible on every
    /// line background": the reference's github-light and github-dark colours
    /// as written, and in each neutral set the colour drawn is the reference's
    /// where that reads at 4.5:1 on every backdrop, else a push of it towards
    /// black or white that does.
    #[test]
    fn the_neutral_code_colours_are_the_references_where_they_read() {
        let light = [0x6a737d, 0xd73a49, 0x032f62, 0x005cc5, 0x6f42c1, 0xe36209, 0x22863a];
        let dark = [0x6a737d, 0xf97583, 0x9ecbff, 0x79b8ff, 0xb392f0, 0xffab70, 0x85e89d];
        assert_eq!((GITHUB_LIGHT_CODE, GITHUB_DARK_CODE), (light, dark));
        let mut pushed = 0;
        for (name, set, reference) in [("light", Tokens::neutral_light(), light), ("dark", Tokens::neutral_dark(), dark)] {
            let backdrops = set.code_backgrounds();
            for (role, (drawn, wanted)) in set.code_colors().into_iter().zip(reference).enumerate() {
                let wanted = hex(wanted);
                for backdrop in backdrops {
                    let ratio = contrast_ratio(drawn, backdrop);
                    assert!(ratio >= CODE_CONTRAST, "{name} role {role}: {ratio:.2} on {backdrop:?}");
                }
                let reads = backdrops.iter().all(|backdrop| contrast_ratio(wanted, *backdrop) >= CODE_CONTRAST);
                if reads {
                    assert_eq!(drawn, wanted, "{name} role {role} reads as written, so it isn't pushed");
                } else {
                    pushed += 1;
                    assert_ne!(drawn, wanted, "{name} role {role} is short, so it is pushed");
                    // Pushed towards black or white keeps its hue's channels in order.
                    let (d, w) = (drawn.to_rgb(), wanted.to_rgb());
                    let toward_white = d.r >= w.r && d.g >= w.g && d.b >= w.b;
                    let toward_black = d.r <= w.r && d.g <= w.g && d.b <= w.b;
                    assert!(toward_white || toward_black, "{name} role {role}: {drawn:?} from {wanted:?}");
                }
            }
        }
        assert!(pushed > 0, "the github colours are short somewhere (the dark comment, the light keyword)");
    }

    /// Where a code line can sit: a light set's block has no fill, a dark
    /// one's is `input` at 30% over what is under it; added and removed
    /// lines are `muted` and the destructive tint.
    #[test]
    fn the_code_backgrounds_are_what_a_line_sits_on() {
        let light = Tokens::neutral_light();
        assert_eq!(light.code_backgrounds(), [light.card, light.background, light.destructive_tint, light.muted, light.destructive_tint]);
        let dark = Tokens::neutral_dark();
        let [on_card, on_background, on_tint, muted, tint] = dark.code_backgrounds();
        assert_eq!((muted, tint), (dark.muted, dark.destructive_tint));
        assert_eq!(on_card, composite(dark.input.opacity(0.3), dark.card));
        for block in [on_card, on_background, on_tint] {
            assert_eq!(block.a, 1., "drawn opaque");
        }
        // A lighter step than what is under it: white at 4.5%.
        assert!(luminance(on_card) > luminance(dark.card));
        assert!(luminance(on_background) > luminance(dark.background));
    }

    /// The push goes only as far as it must, from either side.
    #[test]
    fn a_push_stops_at_the_first_step_that_reads() {
        let white = hex(0xffffff);
        let grey = hex(0x808080);
        assert_eq!(push_legible(hex(0x000000), &[white], 4.5), hex(0x000000), "reads already");
        let darker = push_legible(grey, &[white], 4.5);
        assert!(contrast_ratio(darker, white) >= 4.5 && darker.to_rgb().r < grey.to_rgb().r);
        let dim = hex(0x404040);
        let lighter = push_legible(dim, &[hex(0x000000)], 4.5);
        assert!(contrast_ratio(lighter, hex(0x000000)) >= 4.5 && lighter.to_rgb().r > dim.to_rgb().r);
        // Between two backgrounds it can't read on both ways: it goes to the end.
        let both = [hex(0x404040), hex(0xc0c0c0)];
        let end = push_legible(grey, &both, 7.);
        assert!(end == hex(0x000000) || end == hex(0xffffff), "{end:?}");
    }

    #[test]
    fn the_neutral_sets_link_in_their_primary() {
        for set in [Tokens::neutral_light(), Tokens::neutral_dark()] {
            assert_eq!(set.link, set.primary);
        }
    }

    #[test]
    fn radius_steps() {
        let t = Tokens::neutral_light();
        assert_eq!(t.radius_sm(), rems(0.375));
        assert_eq!(t.radius_md(), rems(0.5));
        assert_eq!(t.radius_lg(), rems(0.625));
        assert_eq!(t.radius_xl(), rems(0.875));
        let square = Tokens { radius: rems(0.), ..t };
        assert_eq!(square.radius_sm(), rems(0.));
    }
}
