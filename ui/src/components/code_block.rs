//! Follows: https://ui.shadcn.com/docs/components/code-block
//!
//! `CodeBlock`: shadcn/ui's code block, a block of code in the owner's
//! monospace family under a header of its title and a copy button.
//!
//! The default variant: a rounded (`rounded-lg`) border in the input
//! colour, no fill in a light set and the input colour at 30% in a dark
//! one (`dark:bg-input/30`). The header (`CodeBlockHeader`) holds the
//! title (`CodeBlockTitle`, one line in the foreground, cut with an
//! ellipsis when it doesn't fit, never wrapped), after an optional muted
//! lead word (a diff's operation), and the actions (`CodeBlockActions`): a
//! ghost `icon-xs` copy button, which keeps its size. Under it the content
//! (`CodeBlockContent`), keeping its line breaks and spaces, long lines
//! wrapping. [`CodeBlockSize::Sm`] is the small size: `text-xs` and the
//! tighter padding. There is no highlighting (G12 of
//! `agents-ui-ai-elements`, deferred to `agents-code-highlighting`).
//!
//! The content is the owner's text ([`CodeBlock::new`]) or its lines
//! ([`CodeBlock::lines`]): each a [`CodeLine`] of a [`CodeLineVariant`],
//! `Default`, `Added` (on `muted`, a `+` before it) or `Removed` (on the
//! destructive tint, a `−` in the destructive colour), so colour is never
//! the only cue. Lines are a whole number of device pixels tall
//! ([`whole_pixel_line_height`]), so consecutive tinted lines meet. A line
//! may start a hunk after another: a border line above it.
//!
//! The copy button is drawn always (not on hover) and is pointer-only: it
//! takes no keyboard focus, and a press on it leaves focus where it was. It
//! gives the owner the code's text through `on_copy`; the component never
//! writes the clipboard. The owner gives the keyboard its own path (an
//! action that copies the last code block, say).
//!
//! A long text is drawn by the owner as several blocks, one per run of
//! lines: [`CodeBlock::joined`] says which edges continue another block, so
//! the frame reads as one (a block joined above has no header).
//!
//! Brindle addition (G8): `CodeBlock::show_all`, a footer holding a small ghost `Show all` button that asks the owner and takes no focus.
//! Brindle addition (G42): `CodeBlock::scroll_area`, a long code in a [`ScrollArea`] under its header, which then says how much there is.
//! Brindle addition (G11): `CodeLine::number`, a line's number given by the owner, in one column before its sign.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Window, div, prelude::FluentBuilder, px, rems,
};

use crate::components::response::Code;
use crate::components::scroll_area::{ScrollArea, ScrollAreaState};
use crate::components::tooltip::TooltipFor;
use crate::components::{Button, RING_WIDTH, one_line};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
use crate::primitives::selectable::SelectableText;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::{ActiveTheme, Tokens};

/// What the owner is given when the copy button is pressed: the code.
pub(crate) type OnCopy = Rc<dyn Fn(SharedString, &mut Window, &mut App) + 'static>;

type OnShowAll = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// The copy button's tooltip.
pub const COPY_CODE: &str = "Copy code";

/// The `Show all` button's label (G8).
pub const SHOW_ALL: &str = "Show all";

/// A code block's size (shadcn's `size`: `default`, `sm`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodeBlockSize {
    #[default]
    Default,
    Sm,
}

impl CodeBlockSize {
    /// The text's size, in rems: `text-sm`, `text-xs`.
    pub fn text(self) -> f32 {
        match self {
            Self::Default => 0.875,
            Self::Sm => 0.75,
        }
    }

    /// The side padding, in rems: `px-4`, `px-3`.
    fn inset(self) -> f32 {
        match self {
            Self::Default => 1.,
            Self::Sm => 0.75,
        }
    }
}

/// A code line's variant (shadcn's `CodeBlockLine variant`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodeLineVariant {
    #[default]
    Default,
    Added,
    Removed,
}

impl CodeLineVariant {
    /// The sign drawn before the line: the minus sign (U+2212) for a
    /// removed line, as a reader sees it, not the patch's hyphen.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Default => " ",
            Self::Added => "+",
            Self::Removed => "\u{2212}",
        }
    }
}

/// One line of a code block, as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub variant: CodeLineVariant,
    /// Its number, the owner's (G11): a diff's new line, a removed line's
    /// old one.
    pub number: Option<u32>,
    pub text: SharedString,
    /// The first line of a hunk after another: a border line above it.
    pub hunk_start: bool,
}

/// A line's background: none, `muted`, or the destructive tint.
pub fn code_line_background(variant: CodeLineVariant, t: &Tokens) -> Option<gpui::Hsla> {
    match variant {
        CodeLineVariant::Default => None,
        CodeLineVariant::Added => Some(t.muted),
        CodeLineVariant::Removed => Some(t.destructive_tint),
    }
}

/// The line height a block's lines are drawn at: gpui's default, `φ` times
/// the text's size, rounded to a whole number of device pixels at `scale`
/// (OpenSpec change `agents-zone-review-fixes`, design decision 4). Taffy
/// rounds a node's place and its size apart, so lines of a fractional
/// height can meet a device pixel apart, showing the zone's background
/// between two tinted lines; lines of whole device pixels always meet.
pub fn whole_pixel_line_height(font_size: Pixels, scale: f32) -> Pixels {
    px((f32::from(font_size) * std::f32::consts::GOLDEN_RATIO * scale).round() / scale)
}

/// The text of a line number cell: the number, or nothing.
fn number(line: Option<u32>) -> SharedString {
    line.map_or_else(SharedString::default, |line| line.to_string().into())
}

/// What a block shows.
enum Content {
    Text(Code),
    Lines(Vec<CodeLine>),
}

/// A code block.
#[derive(IntoElement)]
pub struct CodeBlock {
    id: ElementId,
    content: Content,
    title: Option<SharedString>,
    lead: Option<SharedString>,
    size: CodeBlockSize,
    font: Option<SharedString>,
    on_copy: Option<OnCopy>,
    copy_tooltip: &'static str,
    show_all: Option<OnShowAll>,
    joined: (bool, bool),
    copy_target: Option<SharedString>,
    /// The code drawn as a selectable text, when its owner selects in it.
    code_text: Option<SelectableText>,
    /// Its content in a Scroll Area (G42).
    scroll: Option<Scrolled>,
}

/// A code's Scroll Area: its state, the most lines in view, and the title
/// while it scrolls.
struct Scrolled {
    state: ScrollAreaState,
    lines: usize,
    title: SharedString,
}

impl CodeBlock {
    /// A block of `code`, titled by its label. `id` is unique among its
    /// siblings.
    pub fn new(id: impl Into<ElementId>, code: Code) -> Self {
        let title = code.label().cloned();
        Self::of(id.into(), Content::Text(code), title)
    }

    /// A block of `lines`, untitled until [`CodeBlock::title`].
    pub fn lines(id: impl Into<ElementId>, lines: impl IntoIterator<Item = CodeLine>) -> Self {
        Self::of(id.into(), Content::Lines(lines.into_iter().collect()), None)
    }

    fn of(id: ElementId, content: Content, title: Option<SharedString>) -> Self {
        Self {
            id,
            content,
            title,
            lead: None,
            size: CodeBlockSize::Default,
            font: None,
            on_copy: None,
            copy_tooltip: COPY_CODE,
            show_all: None,
            joined: (false, false),
            copy_target: None,
            code_text: None,
            scroll: None,
        }
    }

    /// Draws a block of code ([`CodeBlock::new`]) longer than `lines` lines,
    /// as they wrap, in a [`ScrollArea`] of `state` that tall, titled
    /// `title` in place of its label while it scrolls, so its header says
    /// how much there is (G42). The copy button still copies all of it.
    pub fn scroll_area(mut self, state: &ScrollAreaState, lines: usize, title: impl Into<SharedString>) -> Self {
        self.scroll = Some(Scrolled { state: state.clone(), lines, title: title.into() });
        self
    }

    /// Draws a block of code ([`CodeBlock::new`]) as `text`, a
    /// [`SelectableText`] of its shown code, so its owner can select in it:
    /// the code alone is text, never the header, a line number or a sign
    /// (Code Block's `select-none`). A block of lines ignores it.
    pub fn code_text(mut self, text: SelectableText) -> Self {
        self.code_text = Some(text);
        self
    }

    /// The name the copy button is recorded under as a hit target
    /// (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes). Without it, the button isn't recorded.
    pub fn hit_target(mut self, name: impl Into<SharedString>) -> Self {
        self.copy_target = Some(name.into());
        self
    }

    /// The same, for a response passing its owner's name on.
    pub(crate) fn hit_target_shared(mut self, name: Option<SharedString>) -> Self {
        self.copy_target = name;
        self
    }

    /// The header's title.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// A muted word before the title (a diff's `Modified`).
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Self {
        self.lead = Some(lead.into());
        self
    }

    pub fn size(mut self, size: CodeBlockSize) -> Self {
        self.size = size;
        self
    }

    /// Whether the block continues another above it and below it, as a
    /// long output drawn a run of lines at a time: a block joined above has
    /// no header, and a joined edge no rounding, border or padding, so the
    /// blocks read as one frame.
    pub fn joined(mut self, above: bool, below: bool) -> Self {
        self.joined = (above, below);
        self
    }

    /// The family the code is drawn in: the owner's monospace one. Without
    /// it, the family around the block.
    pub fn font(mut self, family: impl Into<SharedString>) -> Self {
        self.font = Some(family.into());
        self
    }

    /// Called with the code's text on a press on the copy button.
    pub fn on_copy(mut self, on_copy: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(on_copy));
        self
    }

    /// The same, for a response passing its owner's handler on.
    pub(crate) fn on_copy_shared(mut self, on_copy: Option<OnCopy>) -> Self {
        self.on_copy = on_copy;
        self
    }

    /// The copy button's tooltip ([`COPY_CODE`] by default).
    pub fn copy_tooltip(mut self, tooltip: &'static str) -> Self {
        self.copy_tooltip = tooltip;
        self
    }

    /// A footer with a `Show all` button, which calls this on a primary
    /// press and takes no focus (G8).
    pub fn show_all(mut self, on_show_all: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.show_all = Some(Rc::new(on_show_all));
        self
    }
}

/// A pointer-only control: a press on it, or around it, moves no focus.
pub(crate) fn pointer_only(selector: &'static str, child: impl IntoElement) -> gpui::Div {
    div()
        .debug_selector(move || selector.into())
        .flex_none()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(child)
}

impl RenderOnce for CodeBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let size = self.size;
        let inset = rems(size.inset());
        let (above, below) = self.joined;
        let radius = t.radius_lg();
        // The text copied, built only on a press.
        let copy_text: Rc<dyn Fn() -> SharedString> = match &self.content {
            Content::Text(code) => {
                let code = code.clone();
                Rc::new(move || code.copy_text().into())
            }
            Content::Lines(lines) => {
                let lines = lines.clone();
                Rc::new(move || {
                    let mut text = String::new();
                    for line in &lines {
                        text.push_str(&line.text);
                        text.push('\n');
                    }
                    text.into()
                })
            }
        };
        let scrolls = self.scroll.as_ref().is_some_and(|scroll| scroll.state.scrolls());
        let title = match &self.scroll {
            Some(scroll) if scrolls => Some(scroll.title.clone()),
            Some(_) | None => self.title,
        };
        let copy = Button::icon_only("copy", Icon::Copy, self.copy_tooltip)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconXs)
            .tooltip_for(self.copy_tooltip, None)
            .when_some(self.on_copy, |button, on_copy| {
                button.on_click(move |_, window, cx| on_copy(copy_text(), window, cx))
            });
        let header = (!above).then(|| {
            // gap-2 px-4 pt-4 (px-3 pt-3 at sm); the title font-medium in
            // the foreground, the actions -my-1 -me-1.5.
            div()
                .flex()
                .items_center()
                .gap_2()
                .pl(inset)
                .pr(inset - rems(0.375))
                .pt(inset - rems(0.25))
                .text_size(rems(size.text()))
                .when_some(self.lead, |d, lead| {
                    d.child(
                        div().debug_selector(|| "code-block-lead".into()).flex_none().text_color(t.muted_foreground).child(lead),
                    )
                })
                // One line filling the row beside the button, so the button
                // sits at the header's end; cut with an ellipsis when the
                // label doesn't fit.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(one_line(title.unwrap_or_default()))
                        .debug_selector(|| "code-block-label".into())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.foreground),
                )
                .child(pointer_only("code-block-copy", copy.maybe_hit_target(self.copy_target)))
        });
        let footer = self.show_all.map(|on_show_all| {
            let button = Button::new("show-all", SHOW_ALL)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .on_click(move |_, window, cx| on_show_all(window, cx));
            div()
                .flex()
                .items_center()
                .px(inset - rems(0.5))
                .pb(inset - rems(0.5))
                .child(pointer_only("code-block-show-all", button))
        });
        let has_footer = footer.is_some();
        // px-4 py-4 leading-relaxed, pt-2 under a header, pb-2 over a
        // footer (px-3 py-3, pt-1.5 under a header, at sm).
        let top = if above { rems(0.) } else { rems(0.5) };
        let bottom = if below { rems(0.) } else if has_footer { rems(0.5) } else { inset };
        let content = match self.content {
            Content::Text(code) => div()
                .debug_selector(|| "code-block-code".into())
                .px(inset)
                .pt(top)
                .pb(bottom)
                .text_size(rems(size.text()))
                .text_color(t.foreground)
                .when_some(self.font, |d, family| d.font_family(family))
                .map(|d| match self.code_text {
                    Some(text) => d.child(text),
                    None => d.child(code.shown().clone()),
                })
                .map(|code| match self.scroll {
                    // As tall as `lines` lines with their padding, so a
                    // longer code always shows part of its next line.
                    Some(Scrolled { state, lines, title }) => {
                        let rem = window.rem_size();
                        let mut style = window.text_style();
                        style.font_size = rems(size.text()).into();
                        let height = style.line_height_in_pixels(rem) * lines as f32 + top.to_pixels(rem) + bottom.to_pixels(rem);
                        let area = ScrollArea::new("scroll", &state, title).max_height(height).child(code);
                        // Room for the area's ring inside the block, or what
                        // is drawn after the block covers its last edge.
                        div().when(scrolls, |d| d.py(RING_WIDTH)).child(area).into_any_element()
                    }
                    None => code.into_any_element(),
                }),
            Content::Lines(lines) => {
                let line_height = whole_pixel_line_height(window.rem_size() * size.text(), window.scale_factor());
                let numbered = lines.iter().any(|line| line.number.is_some());
                let rows: Vec<AnyElement> = lines
                    .into_iter()
                    .enumerate()
                    .map(|(n, line)| {
                        let sign = match line.variant {
                            CodeLineVariant::Removed => t.destructive,
                            CodeLineVariant::Default | CodeLineVariant::Added => t.muted_foreground,
                        };
                        div()
                            .debug_selector(move || format!("code-line-{n}"))
                            .flex()
                            .w_full()
                            .min_w_0()
                            .px(inset)
                            .when_some(code_line_background(line.variant, &t), |d, bg| d.bg(bg))
                            .when(line.hunk_start, |d| d.border_t_1().border_color(t.border))
                            .when(numbered, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .min_w(rems(1.5))
                                        .mr_3()
                                        .text_right()
                                        .text_color(t.muted_foreground)
                                        .child(number(line.number)),
                                )
                            })
                            .child(div().flex_none().w(rems(1.)).text_color(sign).child(line.variant.mark()))
                            .child(div().flex_1().min_w_0().text_color(t.foreground).whitespace_normal().child(line.text))
                            .into_any_element()
                    })
                    .collect();
                div()
                    .debug_selector(|| "code-block-code".into())
                    .flex()
                    .flex_col()
                    .w_full()
                    .pt(top)
                    .pb(bottom)
                    .text_size(rems(size.text()))
                    .line_height(line_height)
                    .when_some(self.font, |d, family| d.font_family(family))
                    .children(rows)
                    .into_any_element()
            }
        };
        div()
            .id(self.id)
            .debug_selector(|| "code-block".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .border_l_1()
            .border_r_1()
            .border_color(t.input)
            .when(t.dark, |d| d.bg(t.input.opacity(0.3)))
            .when(!above, |d| d.border_t_1().rounded_t(radius))
            .when(!below, |d| d.border_b_1().rounded_b(radius))
            // A Scroll Area clips itself, and its focus ring is round it.
            .when(!scrolls, |d| d.overflow_hidden())
            .children(header)
            .child(content)
            .children(footer)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{Bounds, Context, FocusHandle, Modifiers, Pixels, Render, px};

    use super::*;
    use crate::primitives::ThemeScope;
    use crate::test_support;

    #[test]
    fn code_shows_its_text_without_the_last_line_break_and_copies_it_whole() {
        for (text, shown) in [("fn main() {}\n", "fn main() {}"), ("a\n\n", "a\n"), ("unclosed", "unclosed"), ("", "")] {
            let code = Code::new(Some("rust".into()), text.to_string());
            assert_eq!(code.shown().as_ref(), shown, "{text:?}");
            assert_eq!(code.copy_text(), text, "{text:?}");
            assert_eq!(code.label().map(|label| label.as_ref()), Some("rust"));
        }
        assert_eq!(Code::new(None, "x\n".into()).label(), None);
    }

    /// The spec's "Code block lines": a sign as well as a colour, an added
    /// line on `muted` and a removed one on the destructive tint.
    #[test]
    fn signs_and_backgrounds_mark_each_line() {
        let t = Tokens::neutral_dark();
        let marks = [CodeLineVariant::Default, CodeLineVariant::Added, CodeLineVariant::Removed].map(CodeLineVariant::mark);
        assert_eq!(marks, [" ", "+", "\u{2212}"]);
        assert_eq!(code_line_background(CodeLineVariant::Default, &t), None);
        assert_eq!(code_line_background(CodeLineVariant::Added, &t), Some(t.muted));
        assert_eq!(code_line_background(CodeLineVariant::Removed, &t), Some(t.destructive_tint));
        assert_eq!(number(Some(10)).as_ref(), "10");
        assert_eq!(number(None).as_ref(), "");
        assert_eq!((CodeBlockSize::Default.text(), CodeBlockSize::Sm.text()), (0.875, 0.75));
    }

    #[test]
    fn a_whole_pixel_line_height_rounds_to_device_pixels() {
        // 14 px × φ is 22.65 px: 45 device pixels at 2, 28 at 1.25.
        assert_eq!(whole_pixel_line_height(px(14.), 2.), px(22.5));
        assert_eq!(whole_pixel_line_height(px(14.), 1.25), px(28. / 1.25));
        assert_eq!(whole_pixel_line_height(px(14.), 1.), px(23.));
    }

    struct Joined;

    impl Render for Joined {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let code = |text: &str| Code::new(Some("cargo test".into()), text.to_string());
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "first".into()).child(CodeBlock::new("a", code("1\n2\n")).joined(false, true)))
                .child(div().debug_selector(|| "second".into()).child(CodeBlock::new("b", code("3\n4\n")).joined(true, false)))
        }
    }

    /// A block joined above has no header: the second run of a long output
    /// is its lines alone, right under the first's.
    #[test]
    fn a_block_joined_above_has_no_header() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Joined);
        cx.run_until_parked();
        let (first, second) = (cx.debug_bounds("first").expect("drawn"), cx.debug_bounds("second").expect("drawn"));
        assert_eq!(first.bottom(), second.top());
        // The same two lines, less the header's height.
        let label = cx.debug_bounds("code-block-label").expect("the first block's header");
        assert!(label.bottom() <= second.top());
        assert!(second.size.height + label.size.height <= first.size.height, "{first:?} {second:?}");
    }

    /// A block of code selected whole and a numbered block of lines,
    /// recorded in one frame.
    struct Selected {
        frame: crate::primitives::selectable::SelectionFrame<usize>,
    }

    impl Render for Selected {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frame.clear();
            let code = Code::new(Some("sh".into()), "cargo test\ncargo run\n".into());
            let text = SelectableText::new("code", 0, code.shown().clone()).selected(Some(0..code.shown().len())).frame(&self.frame, 0);
            let line = |number: u32, text: &'static str| CodeLine {
                variant: CodeLineVariant::Added,
                number: Some(number),
                text: text.into(),
                hunk_start: false,
            };
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "text-block".into()).child(CodeBlock::new("text", code).code_text(text)))
                .child(CodeBlock::lines("lines", [line(9, "added"), line(10, "more")]))
        }
    }

    /// The spec's "Line numbers aren't text": the code alone is text, so a
    /// whole selection covers its rows and nothing of its header, and a
    /// numbered block of lines draws no text and no selection at all.
    #[test]
    fn a_selected_block_covers_its_code_alone() {
        crate::primitives::selectable::passes::take();
        let mut app = test_support::app();
        let frame = crate::primitives::selectable::SelectionFrame::new();
        let held = frame.clone();
        let (_, cx) = app.add_window_view(move |_, _| Selected { frame: held });
        cx.run_until_parked();
        let selections = crate::primitives::selectable::passes::take().iter().filter(|pass| **pass == "selection").count();
        assert_eq!(selections, 2, "a quad per code line, none for the numbered block");
        let texts = frame.texts();
        assert_eq!(texts.iter().map(|(key, _)| *key).collect::<Vec<_>>(), [0], "only the code is text");
        // The header's one line sits above the code.
        let block = cx.debug_bounds("text-block").expect("drawn");
        let line = cx.update(|window, _| window.line_height());
        assert!(texts[0].1.top() >= block.top() + line, "the header isn't text: {texts:?} {block:?}");
    }

    struct Host {
        root: FocusHandle,
        elsewhere: FocusHandle,
        copied: Rc<RefCell<Vec<SharedString>>>,
        shown: Rc<Cell<u32>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (copied, shown) = (self.copied.clone(), self.shown.clone());
            // The root tracks focus, as an app's view does: a press nothing
            // prevents would focus it.
            div()
                .track_focus(&self.root)
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().track_focus(&self.elsewhere).h(px(20.)))
                .child(
                    CodeBlock::new("code", Code::new(Some("rust".into()), "fn main() {}\n".into()))
                        .font("Mono")
                        .on_copy(move |text, _, _| copied.borrow_mut().push(text))
                        .show_all(move |_, _| shown.set(shown.get() + 1)),
                )
        }
    }

    /// The spec's "Copy button" and "Code block show all": a press on copy
    /// reports the block's text, the last line break included, a press on
    /// `Show all` asks the owner, and focus stays where it was.
    #[test]
    fn a_press_on_copy_or_show_all_asks_and_keeps_focus() {
        let mut app = test_support::app();
        let copied = Rc::new(RefCell::new(Vec::new()));
        let shown = Rc::new(Cell::new(0));
        let (held, asked) = (copied.clone(), shown.clone());
        let (host, cx) = app.add_window_view(move |_, cx| Host {
            root: cx.focus_handle(),
            elsewhere: cx.focus_handle(),
            copied: held,
            shown: asked,
        });
        let elsewhere = cx.update(|_, cx| host.read(cx).elsewhere.clone());
        cx.update(|window, cx| window.focus(&elsewhere, cx));
        cx.run_until_parked();
        let button = cx.debug_bounds("code-block-copy").expect("drawn");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(copied.borrow().as_slice(), &[SharedString::from("fn main() {}\n")]);
        assert!(cx.update(|window, _| elsewhere.is_focused(window)), "the press moved focus");
        let show = cx.debug_bounds("code-block-show-all").expect("drawn");
        cx.simulate_click(show.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(shown.get(), 1);
        assert!(cx.update(|window, _| elsewhere.is_focused(window)), "the press moved focus");
        // The code sits under the header and over the footer, in the frame.
        let code = cx.debug_bounds("code-block-code").expect("drawn");
        assert!(code.top() >= button.bottom() && code.bottom() <= show.top(), "{code:?} {button:?} {show:?}");
    }

    /// A block whose copy button is named, or not.
    struct Named(Option<&'static str>);

    impl Render for Named {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            let block = CodeBlock::new("code", Code::new(Some("rust".into()), "fn main() {}\n".into()));
            div().w(px(400.)).child(match self.0 {
                Some(name) => block.hit_target(name),
                None => block,
            })
        }
    }

    /// The copy button is recorded under the owner's name, at the bounds
    /// it was painted at, and not at all without one.
    #[test]
    fn the_copy_button_is_recorded_under_the_owners_name() {
        use crate::primitives::hit_targets::{enable_hit_targets, hit_targets};
        let draw = |name| {
            let mut app = test_support::app();
            app.update(enable_hit_targets);
            let (_, cx) = app.add_window_view(move |_, _| Named(name));
            cx.run_until_parked();
            (cx.update(|window, cx| hit_targets(window, cx)), cx.debug_bounds("code-block-copy").expect("drawn"))
        };
        let (records, button) = draw(Some("copy-code:1.0.0"));
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!((records[0].name.as_ref(), records[0].bounds), ("copy-code:1.0.0", button));
        let (records, unnamed) = draw(None);
        assert!(records.is_empty(), "{records:?}");
        assert_eq!(unnamed, button, "naming moved the button");
    }

    fn lines() -> Vec<CodeLine> {
        let line = |variant, number, text: &str, hunk_start| CodeLine { variant, number, text: text.to_string().into(), hunk_start };
        vec![
            line(CodeLineVariant::Default, Some(12), "fn main() {", false),
            line(CodeLineVariant::Removed, Some(11), "    old();", false),
            line(CodeLineVariant::Added, Some(13), "    new();", false),
            line(CodeLineVariant::Added, Some(40), "more();", true),
        ]
    }

    /// The captured diff's 13 lines in a 1500 px column under a spacer
    /// `offset` tall (OpenSpec change `agents-zone-review-fixes`).
    struct Offset(f32);

    impl Render for Offset {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let long = "word ".repeat(400);
            let rows = (0..13).map(|n| CodeLine {
                variant: CodeLineVariant::Added,
                number: Some(n + 1),
                text: if n % 6 == 3 { long.clone().into() } else { format!("line {n}").into() },
                hunk_start: false,
            });
            div()
                .w(px(1500.))
                .child(div().h(px(self.0)))
                .child(CodeBlock::lines("diff", rows).size(CodeBlockSize::Sm).title("C:/Temp/cyc-notes.md"))
        }
    }

    /// The spec's "Wrapped lines meet": at any offset, each line's bottom is
    /// the next one's top, so no background shows between two lines.
    #[test]
    fn wrapped_lines_meet_at_any_offset() {
        let selectors: Vec<&'static str> = (0..13).map(|n| &*Box::leak(format!("code-line-{n}").into_boxed_str())).collect();
        for offset in [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.3] {
            let mut app = test_support::app();
            let (_, cx) = app.add_window_view(move |_, _| Offset(offset));
            cx.run_until_parked();
            let lines: Vec<_> = selectors.iter().map(|name| cx.debug_bounds(name).expect("drawn")).collect();
            assert!(lines.iter().any(|line| line.size.height > lines[0].size.height), "a line wraps");
            for (n, pair) in lines.windows(2).enumerate() {
                assert_eq!(pair[0].bottom(), pair[1].top(), "offset {offset}: lines {} and {}", n + 1, n + 2);
            }
        }
    }

    struct Scoped {
        seen: Rc<Cell<Option<gpui::Hsla>>>,
    }

    impl Render for Scoped {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let seen = self.seen.clone();
            let scoped = Tokens { destructive_tint: gpui::red(), ..Tokens::neutral_dark() };
            let probe = gpui::canvas(|_, _, _| {}, move |_, _, _, cx| seen.set(Some(cx.ui_theme().destructive_tint)));
            div().w(px(400.)).child(ThemeScope::new(
                scoped,
                div().child(CodeBlock::lines("diff", lines())).child(probe.h(px(1.)).w_full()),
            ))
        }
    }

    /// The lines take their colours from the active set, so inside a theme
    /// scope (an agent zone's) they are the scope's.
    #[test]
    fn the_colours_come_from_a_theme_scopes_set() {
        let mut app = test_support::app();
        let seen = Rc::new(Cell::new(None));
        let shared = seen.clone();
        let (_, cx) = app.add_window_view(move |_, _| Scoped { seen: shared });
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-line-0").is_some());
        assert_eq!(seen.get(), Some(gpui::red()), "the scope's set is the active one beside the block");
    }

    /// A code block labelled `label` in an agent's message, in a 600px
    /// column, as an agent zone draws one, and a line of the label's size
    /// to measure one line by.
    struct InMessage {
        label: &'static str,
    }

    impl Render for InMessage {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let code = Code::new(Some(self.label.into()), "x".into());
            let response =
                crate::components::Response::new("r", [std::sync::Arc::new(crate::components::RichBlock::Code(code))])
                    .code_font("Mono");
            div()
                .w(px(600.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "one-line".into()).text_size(rems(0.875)).child("x"))
                .child(div().px_3().w_full().child(
                    crate::components::Message::new("m", crate::components::MessageFrom::Assistant).child(response),
                ))
        }
    }

    fn label_in_message(label: &'static str) -> (Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>) {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(move |_, _| InMessage { label });
        cx.run_until_parked();
        let mut bounds = |selector: &'static str| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} drawn"));
        (bounds("one-line"), bounds("code-block-label"), bounds("code-block-copy"), bounds("code-block"))
    }

    /// The spec's "A short label inside a message": `rust` is one line, at
    /// least as wide as its text (0.6em a character in gpui's test text
    /// system).
    #[test]
    fn a_short_label_is_one_line_in_a_message() {
        let (line, label, copy, frame) = label_in_message("rust");
        assert_eq!(label.size.height, line.size.height, "{label:?}");
        assert!(label.size.width >= px(4. * 0.6 * 14. - 0.5), "{label:?}");
        assert!(copy.left() >= label.right() && copy.right() <= frame.right(), "{copy:?} beside {label:?} in {frame:?}");
    }

    /// The spec's "A label too long for its row": one line, cut, and the
    /// copy button whole (IconXs, 1.5rem) inside the block.
    #[test]
    fn a_label_too_long_is_one_line_and_the_copy_button_stays_whole() {
        let long = "a-language-label-that-is-much-longer-than-the-row-it-sits-in-so-it-has-to-give-way-to-the-button";
        let (line, label, copy, frame) = label_in_message(long);
        assert_eq!(label.size.height, line.size.height, "{label:?}");
        assert_eq!(copy.size.width, px(24.), "{copy:?}");
        assert!(copy.left() >= label.right() && copy.right() <= frame.right(), "{copy:?} beside {label:?} in {frame:?}");
    }
}
