//! Follows: https://ui.shadcn.com/docs/components/trace
//!
//! `Trace`: shadcn/ui's trace, the line the Reasoning, Tool, Terminal and
//! Plan patterns draw an agent's step on.
//!
//! A [`TraceLine`] is an icon (or a [`Spinner`] while running), a title on
//! one line cut with an ellipsis, and an optional muted description, never
//! cut. Its [`TraceStatus`] is `Plain`, `Running` (the title shimmers at the
//! owner's position, [`TraceLine::shimmer`]), `Pending` (drawn at half
//! strength) or `Error` (icon, title and description in the destructive
//! colour). Status is never colour alone: a running line has its spinner or
//! shimmer, a pending one its dimming, and an error one its description
//! (`exit 1`) or the owner's icon.
//!
//! A line the owner gives an open state ([`TraceLine::open`]) is a
//! collapsible's trigger (`TraceCollapsibleTrigger`): it ends in a chevron
//! that turns over while open, and a primary press asks the owner to flip
//! it (`on_toggle`); the owner holds the state and draws the content, a
//! [`TraceContent`] below the line: indented, muted, after a border line at
//! its start. Actions (a dismiss button) sit beside the trigger, never
//! inside it ([`TraceLine::action`]), so their press flips nothing.
//!
//! Nothing takes focus: a conversation holds many lines, and the owner
//! gives the keyboard its own path (a toggle action), an approved gap (G9
//! of `agents-ui-ai-elements`).
//!
//! Brindle addition (G14): `TraceLine::struck`, a cancelled plan step's text struck through.
//! Brindle addition (G46): `TraceLine::also_described`,
//! words only assistive technology reads after the description (a subagent's
//! task, which the line shows beneath it).
//! Brindle addition (G50): `TraceLine::below`, words on a line of their own
//! below the title, from its left edge, that wrap and are never cut (the
//! rules that decided a tool call).
//!
//! Accessibility: a pressable line is a button ([`trace_trigger_semantics`]),
//! a collapsible's with its open state; a line that doesn't open, and the
//! content, add no node.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, StyledText, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Assistive, Role, Semantic as _, Semantics, expand_request};
use crate::components::shimmer::Shimmer;
use crate::components::spinner::Spinner;
use crate::components::{DISABLED_OPACITY, accepts_click};
use crate::primitives::hit_targets::HitTargetExt as _;
use crate::icon::{Icon, IconElement};
use crate::theme::{ActiveTheme, Tokens};

/// A trace line's status (shadcn's `status`: none, `running`, `pending`,
/// `error`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TraceStatus {
    /// No status: done, or a line that has none.
    #[default]
    Plain,
    Running,
    Pending,
    Error,
}

/// The colours a line at `status` draws its icon, title and description
/// in, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceColors {
    pub icon: Hsla,
    pub title: Hsla,
    pub description: Hsla,
    pub opacity: f32,
}

/// The colours of a line at `status`: muted icon and description and the
/// foreground title, all destructive for an error, at half strength while
/// pending.
pub fn trace_colors(status: TraceStatus, t: &Tokens) -> TraceColors {
    let plain =
        TraceColors { icon: t.muted_foreground, title: t.foreground, description: t.muted_foreground, opacity: 1. };
    match status {
        TraceStatus::Plain | TraceStatus::Running => plain,
        TraceStatus::Pending => TraceColors { opacity: DISABLED_OPACITY, ..plain },
        TraceStatus::Error => {
            TraceColors { icon: t.destructive, title: t.destructive, description: t.destructive, opacity: 1. }
        }
    }
}

/// What a line shows before its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceIcon {
    Icon(Icon),
    /// A spinner at the owner's step.
    Spinner(u32),
}

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// One trace line.
#[derive(IntoElement)]
pub struct TraceLine {
    id: Option<ElementId>,
    icon: TraceIcon,
    title: SharedString,
    description: Option<SharedString>,
    description_icon: Option<Icon>,
    also_described: Option<SharedString>,
    below: Option<SharedString>,
    status: TraceStatus,
    shimmer: Option<f32>,
    struck: bool,
    font: Option<SharedString>,
    open: Option<bool>,
    on_toggle: Option<OnToggle>,
    on_sheet: Option<OnOpen>,
    actions: Vec<AnyElement>,
    trigger_target: Option<SharedString>,
}

impl TraceLine {
    pub fn new(icon: TraceIcon, title: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            icon,
            title: title.into(),
            description: None,
            description_icon: None,
            also_described: None,
            below: None,
            status: TraceStatus::Plain,
            shimmer: None,
            struck: false,
            font: None,
            open: None,
            on_toggle: None,
            on_sheet: None,
            actions: Vec::new(),
            trigger_target: None,
        }
    }

    /// The line's id, unique among its siblings: a line that opens needs
    /// one to take presses.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The muted words after the title (`+12 −3`, `3 of 7 done`), kept whole.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// An icon after the title, as its description (a high-priority plan
    /// step's `arrow-up`).
    pub fn description_icon(mut self, icon: Icon) -> Self {
        self.description_icon = Some(icon);
        self
    }

    /// Words that assistive technology reads after the description, shown
    /// nowhere on the line (the owner draws them elsewhere).
    pub fn also_described(mut self, words: impl Into<SharedString>) -> Self {
        self.also_described = Some(words.into());
        self
    }

    /// Words on a line of their own below the title, whatever the width,
    /// from the title's left edge (G50): in the description's colour, over as
    /// many lines as they need, and never cut. The icon, the description, and
    /// the chevron stay on the title's line. A press on them is one on the
    /// line.
    pub fn below(mut self, words: impl Into<SharedString>) -> Self {
        self.below = Some(words.into());
        self
    }

    pub fn status(mut self, status: TraceStatus) -> Self {
        self.status = status;
        self
    }

    /// A running line's band position, in characters (the owner's clock):
    /// without one a running line's title is still.
    pub fn shimmer(mut self, position: f32) -> Self {
        self.shimmer = Some(position);
        self
    }

    /// The title struck through: a cancelled plan step (G14).
    pub fn struck(mut self, struck: bool) -> Self {
        self.struck = struck;
        self
    }

    /// The family the title is drawn in (a path's code family).
    pub fn font(mut self, family: impl Into<SharedString>) -> Self {
        self.font = Some(family.into());
        self
    }

    /// Whether the owner's content is open: `None`, the line doesn't open.
    pub fn open(mut self, open: Option<bool>) -> Self {
        self.open = open;
        self
    }

    /// Called on a primary press on a line that opens, with the state
    /// asked for: `true` to open.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }

    /// The line opens a sheet the owner draws (the Tool pattern's "Output
    /// in a Sheet", OpenSpec change `agents-ui-reference-gaps`): it ends in a
    /// `chevron-right`, and a primary press calls `on_open`. It takes the
    /// place of an open state.
    pub fn opens_sheet(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_sheet = Some(Rc::new(on_open));
        self
    }

    /// An action beside the line, outside the part a press flips.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Records the part a press acts on (the icon, title, description and
    /// chevron, not the row's empty end or its actions) as a hit target
    /// under `name` (`primitives::hit_targets`, test instrumentation:
    /// nothing drawn changes). Without it, nothing is.
    pub fn hit_target(self, name: impl Into<SharedString>) -> Self {
        self.maybe_hit_target(Some(name.into()))
    }

    /// The same, for an owner passing its own optional name on.
    pub(crate) fn maybe_hit_target(mut self, name: Option<SharedString>) -> Self {
        self.trigger_target = name;
        self
    }
}

/// A pressable line's node: a button named by its title, its description
/// the muted words after it, and, for a collapsible's trigger, whether it
/// is open. A line that doesn't open is text, no node.
pub fn trace_trigger_semantics(title: &SharedString, description: Option<&SharedString>, open: Option<bool>) -> Semantics {
    let s = Semantics::new(Role::Button).name(crate::one_line(title.clone())).maybe_description(description.cloned());
    match open {
        Some(open) => s.expanded(open),
        None => s,
    }
}

/// What assistive technology reads as a line's description: the words after
/// the title, then those `below` it, then the `also` words, joined by `. `.
pub fn spoken_description(
    shown: Option<&SharedString>,
    below: Option<&SharedString>,
    also: Option<&SharedString>,
) -> Option<SharedString> {
    let words: Vec<&str> = [shown, below, also].into_iter().flatten().map(SharedString::as_ref).collect();
    (!words.is_empty()).then(|| words.join(". ").into())
}

impl RenderOnce for TraceLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let colors = trace_colors(self.status, &t);
        let name = self.title.clone();
        let described = spoken_description(self.description.as_ref(), self.below.as_ref(), self.also_described.as_ref());
        let icon = match self.icon {
            TraceIcon::Icon(icon) => IconElement::new(icon).size(rems(1.)).color(colors.icon).into_any_element(),
            TraceIcon::Spinner(step) => Spinner::new().step(step).size(rems(1.)).color(colors.icon).into_any_element(),
        };
        let title = match (self.status, self.shimmer) {
            (TraceStatus::Running, Some(position)) => div()
                .flex_initial()
                .min_w_0()
                .child(Shimmer::new(crate::one_line(self.title)).position(position))
                .into_any_element(),
            _ if self.struck => div()
                .flex_initial()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .line_through()
                .text_color(colors.title)
                .child(StyledText::new(crate::one_line(self.title)))
                .into_any_element(),
            _ => div()
                .flex_initial()
                .min_w_0()
                .truncate()
                .text_color(colors.title)
                .child(crate::one_line(self.title))
                .into_any_element(),
        };
        let title = div()
            .debug_selector(|| "trace-title".into())
            .flex_initial()
            .min_w_0()
            .flex()
            .when_some(self.font, |d, family| d.font_family(family))
            .child(title);
        let description = self.description.map(|description| {
            div()
                .debug_selector(|| "trace-description".into())
                .flex_none()
                .whitespace_nowrap()
                .text_color(colors.description)
                .child(description)
        });
        let description_icon = self.description_icon.map(|icon| {
            div()
                .debug_selector(|| "trace-description-icon".into())
                .flex_none()
                .child(IconElement::new(icon).size(rems(0.875)).color(colors.description))
        });
        // A sheet's line ends in `chevron-right`, a collapsible's in a
        // chevron that turns over while open.
        let open = self.open.filter(|_| self.on_sheet.is_none());
        let chevron = match (&self.on_sheet, open) {
            (Some(_), _) => Some(
                div()
                    .debug_selector(|| "trace-sheet-chevron".into())
                    .flex_none()
                    .child(IconElement::new(Icon::ChevronRight).size(rems(1.)).color(colors.icon)),
            ),
            (None, Some(open)) => Some(div().debug_selector(|| "trace-chevron".into()).flex_none().child(
                IconElement::new(Icon::ChevronDown).size(rems(1.)).color(colors.icon).turn(if open { 0.5 } else { 0. }),
            )),
            (None, None) => None,
        };
        let foreground = t.foreground;
        // flex w-fit max-w-full items-center gap-2 py-1 text-sm: the
        // description and chevron right after the title (OpenSpec change
        // `agents-tool-steps`, decision 6).
        let line = div()
            .debug_selector(|| "trace-line".into())
            .flex()
            .flex_initial()
            .min_w_0()
            .py_1()
            .text_size(rems(0.875))
            .opacity(colors.opacity);
        let first = |d: gpui::Div| {
            d.items_center()
                .gap_2()
                .child(div().flex_none().child(icon))
                .child(title)
                .children(description)
                .children(description_icon)
                .children(chevron)
        };
        let trigger = match self.below {
            None => first(line),
            // The title's line, and the words under it (G50), inset by the
            // icon (1rem) and the gap after it (gap-2).
            Some(words) => line.flex_col().child(first(div().flex().w_full().min_w_0())).child(
                div()
                    .debug_selector(|| "trace-below".into())
                    .w_full()
                    .min_w_0()
                    .pl(rems(1.5))
                    .whitespace_normal()
                    .text_color(colors.description)
                    .child(words),
            ),
        };
        let id = self.id.clone();
        let trigger = match (self.on_sheet, open, self.on_toggle) {
            (Some(on_open), _, _) => trigger
                .id(id.unwrap_or_else(|| "trace-line".into()))
                .semantics(&trace_trigger_semantics(&name, described.as_ref(), None))
                .cursor_pointer()
                .hover(move |s| s.text_color(foreground))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |event, window, cx| {
                    if accepts_click(event) {
                        on_open(window, cx);
                    }
                })
                .into_any_element(),
            (None, Some(open), Some(on_toggle)) => trigger
                .id(id.unwrap_or_else(|| "trace-line".into()))
                .semantics(&trace_trigger_semantics(&name, described.as_ref(), Some(open)))
                // Expand and collapse ask the owner as a press does.
                .map(|mut d| {
                    for action in [Assistive::Expand, Assistive::Collapse] {
                        let on_toggle = on_toggle.clone();
                        d = d.on_assistive(action, move |window, cx| {
                            if let Some(open) = expand_request(open, action) {
                                on_toggle(open, window, cx);
                            }
                        });
                    }
                    d
                })
                .cursor_pointer()
                .hover(move |s| s.text_color(foreground))
                // A press flips the line and moves no focus: the owner's
                // keyboard stays where it was.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |event, window, cx| {
                    if accepts_click(event) {
                        on_toggle(!open, window, cx);
                    }
                })
                .into_any_element(),
            (None, _, _) => trigger.into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .child(trigger.maybe_hit_target(self.trigger_target))
            .children(self.actions.into_iter().map(|action| div().flex_none().child(action)))
    }
}

/// A line's open content: indented under the line, muted, after a border
/// line at its start (`TraceCollapsibleContent`).
#[derive(IntoElement, Default)]
pub struct TraceContent {
    children: Vec<AnyElement>,
}

impl TraceContent {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for TraceContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TraceContent {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        // ml-2 border-l pl-4 text-sm text-muted-foreground.
        div()
            .debug_selector(|| "trace-content".into())
            .ml_2()
            .pl_4()
            .border_l_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .text_size(rems(0.875))
            .text_color(t.muted_foreground)
            .children(self.children)
    }
}

/// One muted line of small text in a trace's content (a plan's path, a
/// count of what was left out), optionally in a code family.
#[derive(IntoElement)]
pub struct TraceText {
    text: SharedString,
    font: Option<SharedString>,
}

impl TraceText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), font: None }
    }

    pub fn font(mut self, family: impl Into<SharedString>) -> Self {
        self.font = Some(family.into());
        self
    }
}

impl RenderOnce for TraceText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "trace-text".into())
            .text_size(rems(0.75))
            .text_color(t.muted_foreground)
            .whitespace_normal()
            .when_some(self.font, |d, family| d.font_family(family))
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, Modifiers, Pixels, Render, px};

    use super::*;
    use crate::test_support;

    /// A collapsible's trigger is a button named by its one-line title,
    /// reading open or closed; a sheet's line is a button that doesn't
    /// expand.
    #[test]
    fn a_pressable_line_is_a_named_button() {
        let s = trace_trigger_semantics(&"Ran\ncargo test".into(), Some(&"exit 1".into()), Some(false));
        assert_eq!((s.role, s.name.as_deref()), (Role::Button, Some("Ran cargo test")));
        assert_eq!((s.description.as_deref(), s.state.expanded), (Some("exit 1"), Some(false)));
        assert_eq!(trace_trigger_semantics(&"Read".into(), None, None).state.expanded, None);
    }

    #[test]
    fn the_spoken_description_adds_words_no_one_sees() {
        let (shown, also): (SharedString, SharedString) = ("failed".into(), "Count them".into());
        assert_eq!(spoken_description(Some(&shown), None, Some(&also)).as_deref(), Some("failed. Count them"));
        assert_eq!(spoken_description(None, None, Some(&also)).as_deref(), Some("Count them"));
        assert_eq!(spoken_description(Some(&shown), None, None).as_deref(), Some("failed"));
        assert_eq!(spoken_description(None, None, None), None);
        let below: SharedString = "Allowed by rule \"tests\"".into();
        assert_eq!(
            spoken_description(Some(&shown), Some(&below), Some(&also)).as_deref(),
            Some("failed. Allowed by rule \"tests\". Count them")
        );
    }

    #[test]
    fn status_colours() {
        let t = Tokens::neutral_light();
        let plain = trace_colors(TraceStatus::Plain, &t);
        assert_eq!(
            (plain.icon, plain.title, plain.description, plain.opacity),
            (t.muted_foreground, t.foreground, t.muted_foreground, 1.)
        );
        assert_eq!(trace_colors(TraceStatus::Running, &t), plain);
        assert_eq!(trace_colors(TraceStatus::Pending, &t).opacity, DISABLED_OPACITY);
        let error = trace_colors(TraceStatus::Error, &t);
        assert_eq!((error.icon, error.title, error.description), (t.destructive, t.destructive, t.destructive));
    }

    struct Host(Pixels, &'static str);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(self.0).child(
                TraceLine::new(TraceIcon::Icon(Icon::Terminal), self.1)
                    .description("exit 1")
                    .status(TraceStatus::Running)
                    .shimmer(2.)
                    .open(Some(false)),
            )
        }
    }

    fn measure(width: f32, title: &'static str) -> (gpui::Bounds<Pixels>, gpui::Bounds<Pixels>) {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| Host(px(width), title));
        cx.run_until_parked();
        (cx.debug_bounds("trace-title").expect("drawn"), cx.debug_bounds("trace-description").expect("drawn"))
    }

    /// The spec's "Running": the title (shimmering) is cut to the room
    /// left, and the description stays whole.
    #[test]
    fn a_long_title_is_cut_and_the_description_kept() {
        let long = "cargo test --workspace --locked -- --include-ignored and then some more words";
        let (wide_title, wide_description) = measure(1000., long);
        let (title, description) = measure(220., long);
        assert_eq!(description.size, wide_description.size, "the description stays whole");
        assert!(title.size.width < wide_title.size.width);
        assert!(title.right() <= description.left());
    }

    /// OpenSpec change `agents-tool-steps` 2.1: a short title's trailing
    /// parts sit right after it (`gap-2`), not at the row's far end.
    #[test]
    fn the_description_follows_a_short_title() {
        let (title, description) = measure(1000., "Read main.rs");
        assert!(title.size.width < px(200.), "the title is as wide as its text: {:?}", title.size);
        assert_eq!(description.left() - title.right(), px(8.), "gap-2 at a 16 px rem");
    }

    /// The spec's "A title of several lines": one line high.
    #[test]
    fn a_multi_line_title_is_one_line_high() {
        let (one, _) = measure(800., "cargo test");
        let (many, _) = measure(800., "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven");
        assert_eq!(many.size.height, one.size.height);
    }

    /// OpenSpec change `ui-truncate-labels` 2.3: a running line's shimmered
    /// title too long for its row is one line high and stays inside it,
    /// before the description.
    #[test]
    fn a_running_lines_long_shimmered_title_is_one_line_high_in_its_row() {
        let (one, _) = measure(800., "cargo test");
        let long = "cargo test --workspace --locked -- --include-ignored and then some more words";
        let (title, description) = measure(220., long);
        assert_eq!(title.size.height, one.size.height, "{title:?}");
        assert!(title.left() >= px(0.) && title.right() <= description.left(), "{title:?} before {description:?}");
        assert!(description.right() <= px(220.), "{description:?}");
    }

    /// A line with `below` words, in a place of this width.
    struct Ruled(Pixels, Option<&'static str>, &'static str);

    impl Render for Ruled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let line = TraceLine::new(TraceIcon::Icon(Icon::Terminal), self.2).id("line").description("exit 0").opens_sheet(|_, _| {});
            let line = match self.1 {
                Some(words) => line.below(words),
                None => line,
            };
            div().w(self.0).child(line)
        }
    }

    /// Where a [`Ruled`] line's parts are: the line, its icon's line (the
    /// chevron), its title, its description, and the words below.
    fn ruled(width: f32, below: Option<&'static str>, title: &'static str) -> [Option<gpui::Bounds<Pixels>>; 5] {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| Ruled(px(width), below, title));
        cx.run_until_parked();
        ["trace-line", "trace-sheet-chevron", "trace-title", "trace-description", "trace-below"].map(|part| cx.debug_bounds(part))
    }

    /// G50: words below the title stand there from its left edge in a wide
    /// place too, wrap in a narrow one without leaving it, and move nothing
    /// on the title's line.
    #[test]
    fn words_below_the_title_wrap_and_leave_its_line_as_it_is() {
        const WORDS: &str = "Allowed by rules \"cargo test, in the workspace and its crates\", \"git reads\", and 3 (global)";
        let long = "cargo test --workspace --locked -- --include-ignored && git status --short";
        for (width, title) in [(1200., "cargo test"), (1200., long), (300., "cargo test"), (300., long)] {
            let [Some(plain), Some(plain_chevron), Some(plain_title), Some(plain_exit), None] = ruled(width, None, title) else {
                panic!("a line with no words below");
            };
            let [Some(line), Some(chevron), Some(name), Some(exit), Some(below)] = ruled(width, Some(WORDS), title) else {
                panic!("a line with words below");
            };
            assert_eq!((chevron, name, exit), (plain_chevron, plain_title, plain_exit), "{width}, {title}");
            assert!(below.top() >= name.bottom(), "{width}: {below:?} below {name:?}");
            assert!(line.right() <= px(width) && below.right() <= px(width), "{width}: {line:?}, {below:?}");
            // Its padding is the icon and the gap, which the title stands after.
            assert_eq!(below.left() + px(24.), name.left(), "{width}");
            assert!(line.size.height > plain.size.height);
            let lines = (below.size.height / name.size.height).round();
            assert_eq!(lines > 1., width < 1000., "{width}: {lines} lines");
        }
    }

    struct Toggled {
        open: Option<bool>,
        asked: Rc<Cell<Option<bool>>>,
        dismissed: Rc<Cell<bool>>,
    }

    impl Render for Toggled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (asked, dismissed) = (self.asked.clone(), self.dismissed.clone());
            div().w(px(300.)).child(
                TraceLine::new(TraceIcon::Icon(Icon::Route), "Plan: Run the tests")
                    .id("line")
                    .open(self.open)
                    .on_toggle(move |open, _, _| asked.set(Some(open)))
                    .action(
                        div()
                            .id("dismiss")
                            .debug_selector(|| "dismiss".into())
                            .size(px(12.))
                            .on_click(move |_, _, _| dismissed.set(true)),
                    ),
            )
        }
    }

    /// The spec's "Asked to open" and "Dismiss doesn't open": a press on
    /// the line asks for the other state; one on an action beside it
    /// doesn't; a line with no open state has no chevron.
    #[test]
    fn a_press_asks_the_owner_and_actions_flip_nothing() {
        let run = |open: Option<bool>, target: &'static str| {
            let mut app = test_support::app();
            let (asked, dismissed) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(false)));
            let (a, d) = (asked.clone(), dismissed.clone());
            let (_, cx) = app.add_window_view(move |_, _| Toggled { open, asked: a, dismissed: d });
            cx.run_until_parked();
            let chevron = cx.debug_bounds("trace-chevron").is_some();
            let at = cx.debug_bounds(target).expect("drawn");
            cx.simulate_click(at.center(), Modifiers::none());
            cx.run_until_parked();
            (asked.get(), dismissed.get(), chevron)
        };
        assert_eq!(run(Some(false), "trace-title"), (Some(true), false, true));
        assert_eq!(run(Some(true), "trace-title"), (Some(false), false, true));
        assert_eq!(run(Some(false), "dismiss"), (None, true, true));
        assert_eq!(run(None, "trace-title"), (None, false, false));
    }
}
