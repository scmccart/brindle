//! Follows: https://ui.shadcn.com/docs/components/badge
//!
//! `Badge`: shadcn's Badge, outline variant, in one colour the owner gives
//! (its text and border), placed after a tab trigger's label
//! ([`TabTrigger::badge`](crate::TabTrigger::badge)) or a card header's
//! title ([`CardHeader::badge`](crate::CardHeader::badge)). An icon badge
//! ([`Badge::icon`]) is the icon alone in that colour, with no border, and
//! either kind can carry a tooltip. [`Badge::outline`] is the reference's
//! outline badge (Vega's `cn-badge cn-badge-variant-outline`: `h-5 px-2
//! py-0.5 rounded-4xl`, `text-xs font-medium`, `border-border
//! text-foreground`), [`Badge::destructive`] and [`Badge::secondary`] the
//! reference's variants of those names at its size, and a badge drawn on
//! its own (a table cell's) is an element.
//!
//! Beside a title it gives way in two steps: the title is cut first, down
//! to its first [`TITLE_KEEPS`] characters, and only then is a label badge
//! cut with an ellipsis (an icon badge keeps its size, so the title goes on
//! giving way). Its height fits the 28px header and the 30px face, so
//! neither grows. Unlike shadcn's, which never shrinks (`shrink-0`), a label
//! badge can be cut; the crate's README lists the difference.
//!
//! Accessibility: no role (shadcn's badge is a `span`); its text is its
//! owner's to state.

use gpui::{
    AnyElement, App, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Rems, RenderOnce,
    SharedString, Styled, TextRun, Window, div, font, prelude::FluentBuilder as _, px, rems,
};

use crate::components::tabs::one_line;
use crate::components::tooltip::{Tooltip, TooltipFor};
use crate::icon::{Icon, LEGIBLE_ICON_STROKE};
use crate::theme::{ActiveFont, ActiveTheme};

/// How many of a title's characters stay before a badge beside it is cut.
pub const TITLE_KEEPS: usize = 8;

/// How much faster a badge shrinks than the title beside it, once the title
/// is down to what it keeps: the badge is cut first, and the title takes up
/// the rest only when the badge has reached its border. (The title keeps a
/// shrink factor of 1, so on its own it takes all of the rest: a factor
/// under 1 would take only that share of it.)
const BADGE_SHRINK: f32 = 1000.;

/// The size an icon badge's icon is drawn at: shadcn's `size-4`, as the
/// strip's other icons, at their legible stroke.
const BADGE_ICON_SIZE: Rems = Rems(1.);

/// What a badge shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadgeContent {
    /// Text in an outlined, rounded box.
    Label(SharedString),
    /// An icon alone, no box.
    Icon(Icon),
}

/// Which of the reference's badges it is (`types R1`: one variant, so no
/// pair of flags can say two at once).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Variant {
    /// The compact badge beside a title, its text and border in the
    /// owner's colour (an icon badge's icon in it).
    Colored(Hsla),
    /// The reference's outline badge, in the tokens' colours.
    Outline,
    /// The reference's destructive variant, in the tokens' colours.
    Destructive,
    /// The reference's secondary variant, in the tokens' colours.
    Secondary,
}

/// A badge's content, variant and optional tooltip.
#[derive(Clone, Debug, PartialEq, IntoElement)]
pub struct Badge {
    content: BadgeContent,
    variant: Variant,
    tooltip: Option<SharedString>,
}

/// An outline-size label badge's text size (`text-xs`) and weight
/// (`font-medium`).
const LABEL_TEXT: TitleText = TitleText { size: Rems(0.75), weight: FontWeight::MEDIUM };

/// An outline-size label badge's sides (`px-2`), each.
const LABEL_SIDE: Rems = Rems(0.5);

impl Badge {
    /// A badge reading `label`, its text and border in `color`.
    pub fn new(label: impl Into<SharedString>, color: impl Into<Hsla>) -> Self {
        Self { content: BadgeContent::Label(label.into()), variant: Variant::Colored(color.into()), tooltip: None }
    }

    /// shadcn's outline badge reading `label`: its border in the tokens'
    /// `border`, its text in their `foreground`.
    pub fn outline(label: impl Into<SharedString>) -> Self {
        Self { content: BadgeContent::Label(label.into()), variant: Variant::Outline, tooltip: None }
    }

    /// shadcn's secondary badge reading `label` (Vega's
    /// `cn-badge-variant-secondary`: `bg-secondary text-secondary-foreground`,
    /// its border transparent), the outline badge's size: a muted state
    /// (OpenSpec change `agents-git-status`, the git row's `no git`).
    pub fn secondary(label: impl Into<SharedString>) -> Self {
        Self { content: BadgeContent::Label(label.into()), variant: Variant::Secondary, tooltip: None }
    }

    /// Whether it is the reference's secondary badge.
    pub fn is_secondary(&self) -> bool {
        self.variant == Variant::Secondary
    }

    /// shadcn's destructive badge reading `label` (Vega's
    /// `cn-badge-variant-destructive`: `bg-destructive/10`, the tokens'
    /// `destructive_tint`, and `text-destructive`, its border transparent),
    /// the outline badge's size (OpenSpec change
    /// `agents-air-background-work`, a subagent's breadcrumb item that
    /// waits).
    pub fn destructive(label: impl Into<SharedString>) -> Self {
        Self { content: BadgeContent::Label(label.into()), variant: Variant::Destructive, tooltip: None }
    }

    /// A badge that is `icon` alone, drawn in `color`.
    pub fn icon(icon: Icon, color: impl Into<Hsla>) -> Self {
        Self { content: BadgeContent::Icon(icon), variant: Variant::Colored(color.into()), tooltip: None }
    }

    /// Whether it is the reference's destructive badge.
    pub fn is_destructive(&self) -> bool {
        self.variant == Variant::Destructive
    }

    /// How wide an outline-size label badge reading `label` draws (the
    /// outline, destructive and secondary badges): its text at `text-xs`
    /// and medium weight in the chrome's font, its `px-2` sides and its
    /// border, so an owner fitting badges in a row (OpenSpec change
    /// `agents-git-status`, the git row) needn't know the badge's metrics.
    /// Measured with the text system: for `prepaint`, never `render`.
    pub fn label_width(label: impl Into<SharedString>, window: &mut Window, cx: &App) -> Pixels {
        let text = text_width(label.into(), LABEL_TEXT, window, cx);
        text + LABEL_SIDE.to_pixels(window.rem_size()) * 2. + px(2.)
    }

    /// A tooltip shown while the pointer rests on the badge.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn content(&self) -> &BadgeContent {
        &self.content
    }

    /// The owner's colour; `None` for a badge in the tokens' (outline,
    /// destructive, secondary).
    pub fn color(&self) -> Option<Hsla> {
        match self.variant {
            Variant::Colored(color) => Some(color),
            Variant::Outline | Variant::Destructive | Variant::Secondary => None,
        }
    }

    pub fn tooltip_text(&self) -> Option<&SharedString> {
        self.tooltip.as_ref()
    }

    /// The badge as a flex item: a label badge shrinks (its label cut with
    /// an ellipsis) after the title beside it has given way, and an icon
    /// badge keeps its size.
    pub(crate) fn element(self, cx: &App) -> AnyElement {
        let Self { content, variant, tooltip } = self;
        let t = cx.ui_theme();
        let (border, text, background) = match variant {
            Variant::Colored(color) => (color, color, None),
            Variant::Outline => (t.border, t.foreground, None),
            Variant::Destructive => (gpui::transparent_black(), t.destructive, Some(t.destructive_tint)),
            Variant::Secondary => (gpui::transparent_black(), t.secondary_foreground, Some(t.secondary)),
        };
        let element = match content {
            BadgeContent::Label(label) => {
                let mut element = div();
                element.style().flex_shrink = Some(BADGE_SHRINK);
                let element = element.flex().min_w_0().overflow_hidden().items_center();
                let element = match variant {
                    // The reference's outline badge: `h-5 px-2 py-0.5
                    // rounded-4xl` (a pill).
                    Variant::Outline | Variant::Destructive | Variant::Secondary => {
                        element.h(rems(1.25)).px(LABEL_SIDE).py(rems(0.125)).rounded_full()
                    }
                    // The compact badge beside a title, which keeps a 28px
                    // header and a 30px face from growing.
                    Variant::Colored(_) => element.px(rems(0.375)).py(px(1.)).rounded(t.radius_md()),
                };
                element
                    .when_some(background, |element, background| element.bg(background))
                    .border_1()
                    .border_color(border)
                    .text_color(text)
                    .text_size(LABEL_TEXT.size)
                    .line_height(rems(1.))
                    .font_weight(LABEL_TEXT.weight)
                    .child(div().flex_1().min_w_0().truncate().child(one_line(label)))
            }
            BadgeContent::Icon(icon) => div()
                .flex()
                .flex_none()
                .items_center()
                .child(icon.size(BADGE_ICON_SIZE).color(text).min_stroke(LEGIBLE_ICON_STROKE)),
        };
        // Drawn in the theme scope the badge is drawn in, if any.
        let scope = cx.scoped_theme();
        match tooltip {
            // The id is the badge's own, under its trigger's or header's.
            Some(text) => element
                .id("badge")
                .tooltip_with(move |_, _| Tooltip::new(text.clone()).in_scope(scope))
                .into_any_element(),
            None => element.into_any_element(),
        }
    }
}

/// A badge drawn on its own, at its own width.
impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div().flex().flex_none().max_w_full().child(self.element(cx))
    }
}

/// What of `title` stays before a badge beside it is cut: all of it when it
/// has at most `keep` characters, else its first `keep` and an ellipsis
/// (which the cut title shows in their place).
pub fn kept_title(title: &str, keep: usize) -> SharedString {
    if title.chars().count() <= keep {
        return SharedString::from(title.to_owned());
    }
    let mut kept: String = title.chars().take(keep).collect();
    kept.push('…');
    kept.into()
}

/// The text style a title is drawn in, for measuring what of it stays.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TitleText {
    pub size: Rems,
    pub weight: FontWeight,
}

/// A one-line title, cut with an ellipsis at the room it is given
/// (`min_w_0().truncate()` over [`one_line`]), followed by `badge`, if any,
/// for a flex row. Without a badge the title fills the room left; with
/// one, the title starts at the width of what it keeps
/// ([`kept_title`], measured in `text`), grows into the room left up to its
/// whole width, so the badge sits right after it, and shrinks past what it
/// keeps only after the badge has. Whatever follows them in the row should
/// take the room left over with an auto margin, since the title no longer
/// fills it.
pub(crate) fn title_and_badge(
    title: SharedString,
    badge: Option<Badge>,
    text: TitleText,
    window: &mut Window,
    cx: &App,
) -> (Div, Option<AnyElement>) {
    let label = div().flex_1().min_w_0().truncate();
    let Some(badge) = badge else {
        return (label.child(one_line(title)), None);
    };
    let kept = text_width(kept_title(&title, TITLE_KEEPS), text, window, cx);
    // A pixel over, so rounding never cuts a title that fits.
    let whole = text_width(title.clone(), text, window, cx) + px(1.);
    let label = label.flex_basis(kept.min(whole)).max_w(whole).child(one_line(title));
    (label, Some(badge.element(cx)))
}

/// How wide `text` is in the chrome's font at `style`.
fn text_width(text: SharedString, style: TitleText, window: &mut Window, cx: &App) -> Pixels {
    let size = style.size.to_pixels(window.rem_size());
    let run = TextRun {
        len: text.len(),
        font: gpui::Font { weight: style.weight, ..font(cx.ui_font()) },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text, size, &[run], None).width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_keeps_its_first_eight_characters() {
        assert_eq!(kept_title("bash", TITLE_KEEPS).as_ref(), "bash");
        assert_eq!(kept_title("12345678", TITLE_KEEPS).as_ref(), "12345678");
        assert_eq!(kept_title("123456789", TITLE_KEEPS).as_ref(), "12345678…");
        assert_eq!(kept_title("ééééééééé", TITLE_KEEPS).as_ref(), "éééééééé…");
        assert_eq!(kept_title("", TITLE_KEEPS).as_ref(), "");
    }

    #[test]
    fn a_badge_keeps_its_content_colour_and_tooltip() {
        let badge = Badge::new("web", gpui::red());
        assert_eq!(badge.content(), &BadgeContent::Label("web".into()));
        assert_eq!(badge.color(), Some(gpui::red()));
        assert_eq!(badge.tooltip_text(), None);
        let warning = Badge::icon(Icon::TriangleAlert, gpui::yellow()).tooltip("Running as root");
        assert_eq!(warning.content(), &BadgeContent::Icon(Icon::TriangleAlert));
        assert_eq!(warning.color(), Some(gpui::yellow()));
        // The outline badge takes the tokens' colours.
        let outline = Badge::outline("No current profile");
        assert_eq!((outline.content(), outline.color()), (&BadgeContent::Label("No current profile".into()), None));
        assert_eq!(warning.tooltip_text().map(|text| text.as_ref()), Some("Running as root"));
        // The destructive badge takes the tokens' too.
        let waiting = Badge::destructive("waiting");
        assert_eq!((waiting.content(), waiting.color()), (&BadgeContent::Label("waiting".into()), None));
        assert!(waiting.is_destructive() && !outline.is_destructive());
        // So does the secondary badge.
        let muted = Badge::secondary("no git");
        assert_eq!((muted.content(), muted.color()), (&BadgeContent::Label("no git".into()), None));
        assert!(muted.is_secondary() && !muted.is_destructive() && !outline.is_secondary());
        assert!(!waiting.is_secondary() && !badge.is_secondary() && !badge.is_destructive());
    }
}
