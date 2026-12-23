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
//! tighter padding.
//!
//! Syntax highlighting is the reference's (its Syntax Highlighting section:
//! a hook gives the owner coloured spans, which it puts in the block): the
//! block tokenizes nothing, and the owner gives it a [`CodeHighlight`], spans
//! over the text each of one of seven [`CodeToken`] roles, whose colours
//! come from the active token set, so a theme scope recolours them. The
//! highlight changes only colours: text, copy text, size and line height stay
//! the same, and spans that don't fit the text are ignored.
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

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, Font, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, StyledText, TextRun, Window, div, prelude::FluentBuilder, px, rems,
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

/// The role of a highlighted span: the reference's `github-light` and
/// `github-dark` themes' colour groups, which are the only things a span
/// says. Anything the themes colour otherwise is drawn in the foreground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeToken {
    Comment,
    Keyword,
    String,
    Constant,
    Entity,
    Variable,
    Tag,
}

impl CodeToken {
    /// Every role, in the order [`Tokens::code_colors`] gives their colours.
    pub const ALL: [CodeToken; 7] = [
        Self::Comment,
        Self::Keyword,
        Self::String,
        Self::Constant,
        Self::Entity,
        Self::Variable,
        Self::Tag,
    ];

    /// The role's colour in `t`.
    pub fn color(self, t: &Tokens) -> Hsla {
        match self {
            Self::Comment => t.code_comment,
            Self::Keyword => t.code_keyword,
            Self::String => t.code_string,
            Self::Constant => t.code_constant,
            Self::Entity => t.code_entity,
            Self::Variable => t.code_variable,
            Self::Tag => t.code_tag,
        }
    }
}

/// One span of a highlight: a range of bytes and its role.
pub type CodeSpan = (Range<usize>, CodeToken);

/// A text's highlight, from its owner: spans of [`CodeToken`] roles over the
/// text, checked by [`CodeHighlight::new`] so a component slices the text by
/// them without a check that could panic. The spans lie inside the text on
/// char boundaries, in order and apart, none empty; they may cover only a
/// prefix of the text (a block cut at a bound, or still streaming), and the
/// rest is drawn plain. It holds the text it was made for, and a block draws
/// it only over that same text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHighlight {
    text: SharedString,
    spans: Arc<[CodeSpan]>,
}

impl CodeHighlight {
    /// `spans` over `text`, or `None` when one is empty, ends past the text,
    /// splits a character, overlaps or precedes the one before it.
    pub fn new(text: impl Into<SharedString>, spans: impl IntoIterator<Item = CodeSpan>) -> Option<Self> {
        let text = text.into();
        let spans: Arc<[CodeSpan]> = spans.into_iter().collect();
        let mut end = 0;
        for (range, _) in spans.iter() {
            let fits = range.start >= end
                && range.start < range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end);
            if !fits {
                return None;
            }
            end = range.end;
        }
        Some(Self { text, spans })
    }

    /// The text the spans are over.
    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// The spans, in order.
    pub fn spans(&self) -> &[CodeSpan] {
        &self.spans
    }

    /// The highlight of `text[range]` alone: the spans inside it, clipped to
    /// it and moved to its start. `None` when `range` is outside the text or
    /// splits a character. It walks every span: for each line of a long text
    /// split the spans once instead (`split_lines` in the app's
    /// `agent::highlight::sides`), not one `slice` a line, which is lines
    /// times spans.
    pub fn slice(&self, range: Range<usize>) -> Option<Self> {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return None;
        }
        let spans = self.spans.iter().filter_map(|(span, token)| {
            let (start, end) = (span.start.max(range.start), span.end.min(range.end));
            (start < end).then(|| (start - range.start..end - range.start, *token))
        });
        Self::new(self.text.get(range.clone())?.to_string(), spans)
    }
}

/// The runs that draw a text of `len` bytes in `font`: each span's bytes in
/// its role's colour from `t`, the rest, before, between and after the
/// spans, in `foreground`. They cover the text exactly, as
/// `StyledText::with_runs` needs. The spans must be those of a
/// [`CodeHighlight`] over a text of `len` bytes; one that goes past it is
/// cut, so no run ever overshoots.
pub fn code_runs(len: usize, spans: &[CodeSpan], font: &Font, foreground: Hsla, t: &Tokens) -> Vec<TextRun> {
    let run = |len: usize, color: Hsla| TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = Vec::with_capacity(spans.len() * 2 + 1);
    let mut at = 0;
    for (range, token) in spans {
        let (start, end) = (range.start.min(len), range.end.min(len));
        if start < at || start >= end {
            continue;
        }
        if start > at {
            runs.push(run(start - at, foreground));
        }
        runs.push(run(end - start, token.color(t)));
        at = end;
    }
    if at < len {
        runs.push(run(len - at, foreground));
    }
    runs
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
    /// Its highlight, over its own text, if its owner gives one. The sign,
    /// number and background are drawn as they are without it.
    pub highlight: Option<CodeHighlight>,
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
    /// The code's highlight, drawn when it is over the text shown.
    highlight: Option<CodeHighlight>,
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
            highlight: None,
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

    /// Colours the block's code ([`CodeBlock::new`]) by `highlight`, drawn
    /// as runs of the one text it already has (its `StyledText`, or the
    /// `SelectableText` of [`CodeBlock::code_text`]): the text, its copy
    /// text, its selection and its size are as they are without it. A
    /// highlight over another text than the one shown is ignored, and a block
    /// of lines ignores it (a [`CodeLine`] has its own).
    pub fn highlight(mut self, highlight: CodeHighlight) -> Self {
        self.highlight = Some(highlight);
        self
    }

    /// The same, for a response passing its owner's highlight on.
    pub(crate) fn highlight_shared(mut self, highlight: Option<CodeHighlight>) -> Self {
        self.highlight = highlight;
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

/// The runs each block or line drew its text in, on this thread, in the
/// order drawn: `(bytes, colour)` per run, `None` for plain text (tests
/// only).
#[cfg(test)]
pub(crate) mod drawn {
    use std::cell::RefCell;

    use gpui::{Hsla, TextRun};

    /// One draw's runs: each run's length and colour, or none for an element
    /// drawn with no runs.
    pub(crate) type Drawn = Vec<Option<Vec<(usize, Hsla)>>>;

    thread_local! {
        static DRAWN: RefCell<Drawn> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(runs: Option<&[TextRun]>) {
        let runs = runs.map(|runs| runs.iter().map(|run| (run.len, run.color)).collect());
        DRAWN.with(|drawn| drawn.borrow_mut().push(runs));
    }

    pub(crate) fn take() -> Vec<Option<Vec<(usize, Hsla)>>> {
        DRAWN.with(|drawn| std::mem::take(&mut *drawn.borrow_mut()))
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
        // The font the code's runs carry: the one around the block, in the
        // owner's family, as the block's text is drawn in.
        let font = {
            let mut font = window.text_style().font();
            if let Some(family) = &self.font {
                font.family = family.clone();
            }
            font
        };
        let content = match self.content {
            Content::Text(code) => {
                // The highlight's runs, when it is over the text drawn.
                let shown = self.code_text.as_ref().map_or_else(|| code.shown().clone(), |text| text.text().clone());
                let runs = self
                    .highlight
                    .filter(|highlight| *highlight.text() == shown)
                    .map(|highlight| code_runs(shown.len(), highlight.spans(), &font, t.foreground, &t));
                #[cfg(test)]
                drawn::note(runs.as_deref());
                div()
                    .debug_selector(|| "code-block-code".into())
                    .px(inset)
                    .pt(top)
                    .pb(bottom)
                    .text_size(rems(size.text()))
                    .text_color(t.foreground)
                    .when_some(self.font, |d, family| d.font_family(family))
                    .map(|d| match (self.code_text, runs) {
                        (Some(text), Some(runs)) => d.child(text.runs(runs)),
                        (Some(text), None) => d.child(text),
                        (None, Some(runs)) => d.child(StyledText::new(shown).with_runs(runs)),
                        (None, None) => d.child(shown),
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
                            // Room for the area's ring inside the block, or
                            // what is drawn after the block covers its last
                            // edge.
                            div().when(scrolls, |d| d.py(RING_WIDTH)).child(area).into_any_element()
                        }
                        None => code.into_any_element(),
                    })
            }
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
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(t.foreground)
                                    .whitespace_normal()
                                    .map(|d| match line.highlight.filter(|highlight| *highlight.text() == line.text) {
                                        Some(highlight) => {
                                            let runs = code_runs(line.text.len(), highlight.spans(), &font, t.foreground, &t);
                                            #[cfg(test)]
                                            drawn::note(Some(&runs));
                                            d.child(StyledText::new(line.text).with_runs(runs))
                                        }
                                        None => d.child(line.text),
                                    }),
                            )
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
                highlight: None,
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
        let line = |variant, number, text: &str, hunk_start| CodeLine { variant, number, text: text.to_string().into(), hunk_start, highlight: None };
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
                highlight: None,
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

    // ---- highlighting -------------------------------------------------------------

    fn span(range: Range<usize>, token: CodeToken) -> CodeSpan {
        (range, token)
    }

    /// The spec's "Highlights change only colours": spans outside the text,
    /// empty, overlapping, out of order or splitting a character make no
    /// highlight, and prefixes, touching spans and no spans make one.
    #[test]
    fn a_highlight_checks_its_spans() {
        let ok = |text: &str, spans: Vec<CodeSpan>| CodeHighlight::new(text.to_string(), spans).is_some();
        let (kw, st) = (CodeToken::Keyword, CodeToken::String);
        assert!(ok("let s = 1;", vec![span(0..3, kw), span(8..9, st)]));
        assert!(ok("let s = 1;", vec![span(0..3, kw), span(3..4, st)]), "touching spans are apart");
        assert!(ok("let s = 1;", vec![]), "no spans is plain text");
        assert!(ok("a\nb\nc", vec![span(0..1, kw)]), "a prefix only");
        assert!(ok("", vec![]));
        assert!(!ok("let", vec![span(0..4, kw)]), "past the end");
        assert!(!ok("let", vec![span(2..2, kw)]), "empty");
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = span(2..1, kw);
        assert!(!ok("let", vec![backwards]), "backwards");
        assert!(!ok("let s", vec![span(0..3, kw), span(2..4, st)]), "overlapping");
        assert!(!ok("let s", vec![span(3..4, st), span(0..3, kw)]), "out of order");
        // `é` is two bytes: a span may not end between them.
        assert!(ok("é=1", vec![span(0..2, kw)]));
        assert!(!ok("é=1", vec![span(0..1, kw)]), "splits a character");
        assert!(!ok("é=1", vec![span(1..3, kw)]), "starts inside a character");
    }

    /// A slice is the highlight of that part of the text alone.
    #[test]
    fn a_slice_keeps_the_spans_inside_it_moved_to_its_start() {
        let (kw, st, cm) = (CodeToken::Keyword, CodeToken::String, CodeToken::Comment);
        let whole = CodeHighlight::new("let a;\nlet b; // x", [span(0..3, kw), span(7..10, kw), span(15..18, cm)]).expect("valid");
        let second = whole.slice(7..18).expect("a line");
        assert_eq!(second.text().as_ref(), "let b; // x");
        assert_eq!(second.spans(), &[span(0..3, kw), span(8..11, cm)]);
        // A span cut by the range is clipped to it.
        let cut = whole.slice(1..8).expect("a middle");
        assert_eq!(cut.spans(), &[span(0..2, kw), span(6..7, kw)]);
        assert_eq!(whole.slice(0..0).expect("empty").spans(), &[]);
        assert_eq!(whole.slice(0..19), None, "past the end");
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = 5..4;
        assert_eq!(whole.slice(backwards), None, "backwards");
        let accented = CodeHighlight::new("é=1", [span(0..2, st)]).expect("valid");
        assert_eq!(accented.slice(1..3), None, "splits a character");
        assert_eq!(accented.slice(0..2).expect("whole").spans(), &[span(0..2, st)]);
        assert_eq!(whole.slice(0..whole.text().len()).as_ref(), Some(&whole), "the whole text is the same highlight");
    }

    fn font() -> Font {
        Font {
            family: "Mono".into(),
            features: Default::default(),
            fallbacks: None,
            weight: gpui::FontWeight::NORMAL,
            style: gpui::FontStyle::Normal,
        }
    }

    /// The runs cover the text exactly, in the role colours between the
    /// foreground's, and carry the font given.
    #[test]
    fn the_runs_cover_the_text_exactly() {
        let t = Tokens::neutral_dark();
        let spans = [span(4..7, CodeToken::Keyword), span(7..8, CodeToken::String), span(10..12, CodeToken::Tag)];
        let runs = code_runs(14, &spans, &font(), t.foreground, &t);
        let seen: Vec<(usize, Hsla)> = runs.iter().map(|run| (run.len, run.color)).collect();
        assert_eq!(
            seen,
            [
                (4, t.foreground),
                (3, t.code_keyword),
                (1, t.code_string),
                (2, t.foreground),
                (2, t.code_tag),
                (2, t.foreground)
            ]
        );
        assert!(runs.iter().all(|run| run.font == font() && run.background_color.is_none()));
        // No spans: one run in the foreground. No text: no run.
        assert_eq!(code_runs(5, &[], &font(), t.foreground, &t).iter().map(|run| run.len).collect::<Vec<_>>(), [5]);
        assert!(code_runs(0, &[], &font(), t.foreground, &t).is_empty());
        // A prefix only: the rest is the foreground.
        let prefix = code_runs(10, &[span(0..3, CodeToken::Keyword)], &font(), t.foreground, &t);
        assert_eq!(prefix.iter().map(|run| (run.len, run.color)).collect::<Vec<_>>(), [(3, t.code_keyword), (7, t.foreground)]);
        // Whatever the spans are, the runs sum to the text's length and never overshoot it.
        for spans in [vec![span(0..40, CodeToken::Tag)], vec![span(3..9, CodeToken::Tag), span(5..6, CodeToken::Comment)]] {
            let runs = code_runs(12, &spans, &font(), t.foreground, &t);
            assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), 12, "{spans:?}");
        }
    }

    /// A block of `text`, highlighted by `spans` when given, in an optional
    /// theme scope, at a fixed width.
    struct Colored {
        code: &'static str,
        spans: Option<Vec<CodeSpan>>,
        scope: Option<Tokens>,
        selectable: Option<crate::primitives::selectable::SelectionFrame<usize>>,
    }

    impl Render for Colored {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let code = Code::new(Some("rust".into()), self.code.to_string());
            let mut block = CodeBlock::new("code", code.clone()).font("Mono");
            if let Some(frame) = &self.selectable {
                frame.clear();
                let text = SelectableText::new("code", 0, code.shown().clone())
                    .selected(Some(0..code.shown().len().min(5)))
                    .frame(frame, 0);
                block = block.code_text(text);
            }
            if let Some(highlight) = self.spans.as_ref().and_then(|spans| CodeHighlight::new(code.shown().clone(), spans.clone())) {
                block = block.highlight(highlight);
            }
            let block = div().debug_selector(|| "block".into()).child(block);
            div().w(px(400.)).child(match self.scope {
                Some(tokens) => ThemeScope::new(tokens, block).into_any_element(),
                None => block.into_any_element(),
            })
        }
    }

    fn draw(colored: Colored) -> (drawn::Drawn, Bounds<Pixels>) {
        let mut app = test_support::app();
        drawn::take();
        let (_, cx) = app.add_window_view(move |_, _| colored);
        cx.run_until_parked();
        (drawn::take(), cx.debug_bounds("block").expect("drawn"))
    }

    fn keyword_and_string() -> Vec<CodeSpan> {
        vec![span(0..3, CodeToken::Keyword), span(8..11, CodeToken::String)]
    }

    /// The spec's "A keyword and a string": `let` in the keyword colour,
    /// `"x"` in the string colour, the rest in the foreground.
    #[test]
    fn a_keyword_and_a_string_are_drawn_in_their_colours() {
        let t = Tokens::neutral_light();
        let colored = Colored { code: "let s = \"x\";\n", spans: Some(keyword_and_string()), scope: None, selectable: None };
        let (drawn, _) = draw(colored);
        let runs = drawn.last().cloned().flatten().expect("highlighted");
        assert_eq!(runs, [(3, t.code_keyword), (5, t.foreground), (3, t.code_string), (1, t.foreground)]);
    }

    /// The spec's "Spans over the start only": the other lines are the
    /// foreground.
    #[test]
    fn spans_over_the_start_leave_the_other_lines_plain() {
        let t = Tokens::neutral_light();
        let colored = Colored { code: "let a;\nlet b;\nlet c;\n", spans: Some(vec![span(0..3, CodeToken::Keyword)]), scope: None, selectable: None };
        let runs = draw(colored).0.last().cloned().flatten().expect("highlighted");
        assert_eq!(runs, [(3, t.code_keyword), (17, t.foreground)]);
    }

    /// The spec's "Recoloured by a theme scope": the colours are the
    /// scope's, with the same spans.
    #[test]
    fn a_theme_scope_recolours_the_spans() {
        let dark = Tokens::neutral_dark();
        let colored = Colored { code: "let s = \"x\";\n", spans: Some(keyword_and_string()), scope: Some(dark), selectable: None };
        let runs = draw(colored).0.last().cloned().flatten().expect("highlighted");
        assert_eq!(runs, [(3, dark.code_keyword), (5, dark.foreground), (3, dark.code_string), (1, dark.foreground)]);
        assert_ne!(dark.code_keyword, Tokens::neutral_light().code_keyword);
    }

    /// The spec's "Bad spans": spans that don't fit make no highlight (the
    /// owner's `CodeHighlight::new` is `None`), and one over another text
    /// than the block's is ignored: the block is plain, and no larger or
    /// smaller than the unhighlighted one.
    #[test]
    fn spans_that_do_not_fit_leave_the_block_plain() {
        let (plain, plain_bounds) = draw(Colored { code: "let a;\n", spans: None, scope: None, selectable: None });
        assert_eq!(plain, [None]);
        let (bad, bad_bounds) =
            draw(Colored { code: "let a;\n", spans: Some(vec![span(0..99, CodeToken::Keyword)]), scope: None, selectable: None });
        assert_eq!(bad, [None], "the spans end past the text");
        assert_eq!(bad_bounds, plain_bounds);
        // A highlight made for other text.
        let mut app = test_support::app();
        drawn::take();
        let other = CodeHighlight::new("let b;", [span(0..3, CodeToken::Keyword)]).expect("valid");
        let (_, cx) = app.add_window_view(move |_, _| MismatchedHost(other.clone()));
        cx.run_until_parked();
        assert_eq!(drawn::take(), [None], "ignored: it is over another text");
    }

    struct MismatchedHost(CodeHighlight);

    impl Render for MismatchedHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(CodeBlock::new("code", Code::new(None, "let a;\n".into())).highlight(self.0.clone()))
        }
    }

    /// The spec's "Highlights change only colours": the block is the same
    /// size highlighted or not, wrapped or not, and the owner is given the
    /// same text on a press on the copy button.
    #[test]
    fn a_highlight_changes_neither_the_size_nor_the_copy_text() {
        let long = "let word = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\";\n";
        let (_, plain) = draw(Colored { code: long, spans: None, scope: None, selectable: None });
        let spans = vec![span(0..3, CodeToken::Keyword), span(11..long.len() - 3, CodeToken::String)];
        let (runs, highlighted) = draw(Colored { code: long, spans: Some(spans), scope: None, selectable: None });
        assert!(runs.last().cloned().flatten().is_some());
        assert_eq!(plain, highlighted, "the same size and place");
        assert!(plain.size.height > px(60.), "the line wraps: {plain:?}");
    }

    /// Through a selectable text, as a response draws code: the text, its
    /// selected range and its bounds are recorded as they are plain.
    #[test]
    fn a_highlighted_selectable_block_records_what_the_plain_one_does() {
        use crate::primitives::selectable::{SelectionFrame, passes};
        let recorded = |spans: Option<Vec<CodeSpan>>| {
            passes::take();
            let frame = SelectionFrame::new();
            let (runs, bounds) = draw(Colored { code: "let s = \"x\";\n", spans, scope: None, selectable: Some(frame.clone()) });
            let passes = passes::take();
            (runs, bounds, frame.texts(), frame.len_of(&0), passes.iter().filter(|pass| **pass == "selection").count())
        };
        let (plain_runs, plain_bounds, plain_texts, plain_len, plain_quads) = recorded(None);
        let (runs, bounds, texts, len, quads) = recorded(Some(keyword_and_string()));
        assert_eq!(plain_runs, [None]);
        assert!(runs.last().cloned().flatten().is_some(), "highlighted through the selectable text");
        assert_eq!((bounds, texts, len, quads), (plain_bounds, plain_texts, plain_len, plain_quads));
        assert_eq!(quads, 1, "the selection is drawn under the glyphs");
    }

    /// A press on the copy button gives the owner the text, highlighted or
    /// not.
    struct CopyHost {
        copied: Rc<RefCell<Vec<SharedString>>>,
        highlight: bool,
    }

    impl Render for CopyHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let copied = self.copied.clone();
            let code = Code::new(Some("rust".into()), "let a;\nlet b;\n".into());
            let mut block = CodeBlock::new("code", code.clone()).on_copy(move |text, _, _| copied.borrow_mut().push(text));
            if self.highlight {
                block = block.highlight(CodeHighlight::new(code.shown().clone(), [span(0..3, CodeToken::Keyword)]).expect("valid"));
            }
            div().w(px(400.)).child(block)
        }
    }

    #[test]
    fn copying_a_highlighted_block_gives_the_same_text() {
        let copy = |highlight: bool| {
            let mut app = test_support::app();
            let copied = Rc::new(RefCell::new(Vec::new()));
            let held = copied.clone();
            let (_, cx) = app.add_window_view(move |_, _| CopyHost { copied: held, highlight });
            cx.run_until_parked();
            let button = cx.debug_bounds("code-block-copy").expect("drawn");
            cx.simulate_click(button.center(), Modifiers::none());
            cx.run_until_parked();
            copied.borrow().clone()
        };
        assert_eq!(copy(true), [SharedString::from("let a;\nlet b;\n")]);
        assert_eq!(copy(false), copy(true));
    }

    /// A block of 100 lines in a Scroll Area of 8, highlighted or not.
    struct Scrolling {
        state: ScrollAreaState,
        copied: Rc<RefCell<Vec<SharedString>>>,
        highlight: bool,
    }

    impl Render for Scrolling {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let copied = self.copied.clone();
            let code = Code::new(Some("rust".into()), "let a;\n".repeat(100));
            let spans = (0..100).map(|n| span(7 * n..7 * n + 3, CodeToken::Keyword));
            let highlight = self.highlight.then(|| CodeHighlight::new(code.shown().clone(), spans).expect("valid"));
            let block = CodeBlock::new("code", code)
                .on_copy(move |text, _, _| copied.borrow_mut().push(text))
                .scroll_area(&self.state, 8, "rust, 100 lines")
                .when_some(highlight, CodeBlock::highlight);
            div().w(px(400.)).child(block)
        }
    }

    /// A highlighted block in a Scroll Area is coloured, as tall as a plain
    /// one, shows its bar with no pointer near it, and copies all its lines.
    #[test]
    fn a_highlighted_scrolling_block_keeps_its_height_its_bar_and_its_copy() {
        let draw = |highlight: bool| {
            let mut app = test_support::app();
            drawn::take();
            let copied = Rc::new(RefCell::new(Vec::new()));
            let held = copied.clone();
            let (_, cx) = app.add_window_view(move |_, cx| Scrolling { state: ScrollAreaState::new(cx), copied: held, highlight });
            cx.run_until_parked();
            let mut bounds = |name: &'static str| cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"));
            let drawn_at = ["code-block", "scroll-area", "scroll-area-content", "scroll-bar-thumb"].map(&mut bounds);
            let button = bounds("code-block-copy").center();
            cx.simulate_click(button, Modifiers::none());
            cx.run_until_parked();
            let copied = copied.borrow().clone();
            (drawn::take().last().cloned().flatten().is_some(), drawn_at, copied)
        };
        let (plain_colours, plain, plain_copied) = draw(false);
        let (colours, highlighted, copied) = draw(true);
        assert!(!plain_colours && colours);
        assert_eq!(highlighted, plain);
        let [_, area, content, _] = highlighted;
        assert!(area.size.height * 8. < content.size.height, "{area:?} shows a part of {content:?}");
        assert_eq!(copied, [SharedString::from("let a;\n".repeat(100))]);
        assert_eq!(copied, plain_copied);
    }

    /// A line whose highlight is over another text, as one that its owner
    /// wrote out after it was highlighted, is plain.
    #[test]
    fn a_line_ignores_a_highlight_over_another_text() {
        struct Written;
        impl Render for Written {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let highlight = CodeHighlight::new("let \u{202e}a;", [span(0..3, CodeToken::Keyword)]);
                let text = "let U+202Ea;".into();
                CodeBlock::lines("lines", [CodeLine { variant: CodeLineVariant::Added, number: None, text, hunk_start: false, highlight }])
            }
        }
        let mut app = test_support::app();
        drawn::take();
        let (_, cx) = app.add_window_view(|_, _| Written);
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-line-0").is_some());
        assert!(drawn::take().is_empty());
    }

    /// Lines of a diff block: a removed line with a keyword span, an added
    /// one, a plain one.
    struct Lined(bool);

    impl Render for Lined {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let highlighted = self.0;
            let line = |variant, number, text: &'static str| {
                let highlight = highlighted
                    .then(|| CodeHighlight::new(text, [span(0..2, CodeToken::Keyword)]).expect("valid"));
                CodeLine { variant, number: Some(number), text: text.into(), hunk_start: false, highlight }
            };
            div().w(px(400.)).child(CodeBlock::lines(
                "lines",
                [
                    line(CodeLineVariant::Default, 1, "fn a() {"),
                    line(CodeLineVariant::Removed, 2, "fn old() {}"),
                    line(CodeLineVariant::Added, 2, "fn new() {}"),
                ],
            ))
        }
    }

    /// The spec's "A highlighted removed line": the line keeps its place and
    /// background, and `fn` is the keyword colour; the lines are the same
    /// size as plain ones, and meet.
    #[test]
    fn highlighted_lines_keep_their_size_and_signs() {
        let t = Tokens::neutral_light();
        let measure = |highlighted: bool| {
            let mut app = test_support::app();
            drawn::take();
            let (_, cx) = app.add_window_view(move |_, _| Lined(highlighted));
            cx.run_until_parked();
            let lines: Vec<_> =
                ["code-line-0", "code-line-1", "code-line-2"].map(|name| cx.debug_bounds(name).expect("drawn")).into();
            (drawn::take(), lines)
        };
        let (plain_runs, plain) = measure(false);
        let (runs, lines) = measure(true);
        assert!(plain_runs.is_empty());
        assert_eq!(plain, lines, "highlighting moved or resized a line");
        assert_eq!(lines[0].bottom(), lines[1].top());
        assert_eq!(lines[1].bottom(), lines[2].top());
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[1], Some(vec![(2, t.code_keyword), (9, t.foreground)]));
        // The removed line's sign and tint are the plain ones.
        assert_eq!(CodeLineVariant::Removed.mark(), "\u{2212}");
        assert_eq!(code_line_background(CodeLineVariant::Removed, &t), Some(t.destructive_tint));
    }

    /// The spec's "Wrapped highlighted lines meet": 13 highlighted added
    /// lines, two of them wrapping, at fractional offsets.
    struct OffsetLines(f32);

    impl Render for OffsetLines {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let long = "word ".repeat(400);
            let rows = (0..13).map(|n| {
                let text: SharedString = if n % 6 == 3 { long.clone().into() } else { format!("line {n}").into() };
                let highlight = CodeHighlight::new(text.clone(), [span(0..4, CodeToken::Keyword)]);
                CodeLine { variant: CodeLineVariant::Added, number: Some(n + 1), text, hunk_start: false, highlight }
            });
            div()
                .w(px(1500.))
                .child(div().h(px(self.0)))
                .child(CodeBlock::lines("diff", rows).size(CodeBlockSize::Sm).title("C:/Temp/cyc-notes.md"))
        }
    }

    #[test]
    fn wrapped_highlighted_lines_meet_at_any_offset() {
        let selectors: Vec<&'static str> = (0..13).map(|n| &*Box::leak(format!("code-line-{n}").into_boxed_str())).collect();
        for offset in [0.1, 0.5, 0.9, 1.3] {
            let mut app = test_support::app();
            drawn::take();
            let (_, cx) = app.add_window_view(move |_, _| OffsetLines(offset));
            cx.run_until_parked();
            assert_eq!(drawn::take().len(), 13, "every line highlighted");
            let lines: Vec<_> = selectors.iter().map(|name| cx.debug_bounds(name).expect("drawn")).collect();
            assert!(lines.iter().any(|line| line.size.height > lines[0].size.height), "a line wraps");
            for (n, pair) in lines.windows(2).enumerate() {
                assert_eq!(pair[0].bottom(), pair[1].top(), "offset {offset}: lines {} and {}", n + 1, n + 2);
            }
        }
    }
}
