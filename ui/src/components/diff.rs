//! Follows: https://ui.shadcn.com/docs/components/code-block (its added and removed lines, as the Tool pattern draws a diff)
//!
//! `Diff`: one file's change, a [`CodeBlock`] at the small size whose
//! lines are the owner's [`CodeLine`]s: a header with the operation's word,
//! the path (and the path it came from, for a move or copy) and a copy
//! button, then the lines, `default` for context, `added` and `removed`,
//! each with its sign and the one number the owner gives it (G11 of
//! `agents-ui-ai-elements`), a border line between hunks. The colours come
//! from the active token set, so a diff follows an agent zone's theme
//! scope.
//!
//! It does no diffing: the owner gives the lines, numbered. A long diff is
//! drawn by the owner as several blocks, one per run of lines: only the
//! first carries the header ([`Diff::header`]), and [`Diff::joined`] says
//! which edges continue another block, so the frame reads as one. The copy
//! button is pointer-only: it takes no focus and asks the owner to copy
//! (`on_copy`); the block writes no clipboard. Nothing in it takes focus.
//!
//! Accessibility: no role; its copy button is a named button.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString, Window, prelude::FluentBuilder};

use crate::components::code_block::{CodeBlock, CodeBlockSize, CodeHighlight, CodeLine};

/// The copy button's tooltip.
pub const COPY_DIFF: &str = "Copy diff";

type OnPress = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A diff block.
#[derive(IntoElement)]
pub struct Diff {
    id: ElementId,
    header: Option<(SharedString, SharedString, Option<SharedString>)>,
    rows: Vec<CodeLine>,
    highlights: Arc<[Option<CodeHighlight>]>,
    font: Option<SharedString>,
    joined: (bool, bool),
    on_copy: Option<OnPress>,
    show_all: Option<OnPress>,
}

impl Diff {
    /// `id` is unique among its siblings.
    pub fn new(id: impl Into<ElementId>, rows: impl IntoIterator<Item = CodeLine>) -> Self {
        Self {
            id: id.into(),
            header: None,
            rows: rows.into_iter().collect(),
            highlights: Arc::from([]),
            font: None,
            joined: (false, false),
            on_copy: None,
            show_all: None,
        }
    }

    /// The header: the operation's word (`Modified`), the path and, for a
    /// move or copy, the path it came from.
    pub fn header(
        mut self,
        op: impl Into<SharedString>,
        path: impl Into<SharedString>,
        from: Option<SharedString>,
    ) -> Self {
        self.header = Some((op.into(), path.into(), from));
        self
    }

    /// One optional highlight per row the diff draws, the `n`th over the
    /// `n`th row's text, which the owner computed: a row with none, or past
    /// the end of these, is drawn plain, and one over another text than the
    /// row's is ignored. A diff that draws a run of a longer one is given its
    /// run's rows' (`CodeHighlight::slice`). Signs, numbers and backgrounds
    /// are as they are without them.
    pub fn highlights(mut self, highlights: impl Into<Arc<[Option<CodeHighlight>]>>) -> Self {
        self.highlights = highlights.into();
        self
    }

    /// The family the lines are drawn in: the owner's monospace one.
    pub fn font(mut self, family: impl Into<SharedString>) -> Self {
        self.font = Some(family.into());
        self
    }

    /// Whether the block continues another above it and below it: a
    /// joined edge has no rounding and no border, so the blocks read as
    /// one frame. A block joined above has no header.
    pub fn joined(mut self, above: bool, below: bool) -> Self {
        self.joined = (above, below);
        self
    }

    /// Called on a press on the header's copy button.
    pub fn on_copy(mut self, on_copy: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(on_copy));
        self
    }

    /// The code block's `Show all` footer (G8), calling this when pressed.
    pub fn show_all(mut self, on_show_all: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.show_all = Some(Rc::new(on_show_all));
        self
    }
}

impl RenderOnce for Diff {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (above, below) = self.joined;
        let highlights = self.highlights;
        let rows = self.rows.into_iter().enumerate().map(move |(n, row)| match highlights.get(n) {
            Some(Some(highlight)) => CodeLine { highlight: Some(highlight.clone()), ..row },
            Some(None) | None => row,
        });
        let mut block = CodeBlock::lines(self.id, rows)
            .size(CodeBlockSize::Sm)
            .copy_tooltip(COPY_DIFF)
            .joined(above || self.header.is_none(), below);
        if let Some((op, path, from)) = self.header {
            let path = match from {
                Some(from) => SharedString::from(format!("{from} \u{2192} {path}")),
                None => path,
            };
            block = block.lead(op).title(path);
        }
        block
            .when_some(self.font, |block, family| block.font(family))
            .when_some(self.on_copy, |block, on_copy| block.on_copy(move |_, window, cx| on_copy(window, cx)))
            .when_some(self.show_all, |block, show_all| block.show_all(move |window, cx| show_all(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, Modifiers, ParentElement, Render, Styled, div, px};

    use super::*;
    use crate::components::CodeLineVariant;
    use crate::test_support;

    fn rows() -> Vec<CodeLine> {
        let row = |variant, number, text: &str, hunk_start| CodeLine { variant, number, text: text.to_string().into(), hunk_start, highlight: None };
        vec![
            row(CodeLineVariant::Default, Some(12), "fn main() {", false),
            row(CodeLineVariant::Removed, Some(11), "    old();", false),
            row(CodeLineVariant::Added, Some(13), "    new();", false),
            row(CodeLineVariant::Added, Some(40), "more();", true),
        ]
    }

    struct Host {
        asked: Rc<Cell<u32>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().w(px(400.)).child(
                Diff::new("diff", rows())
                    .header("Modified", "/p/main.rs", None)
                    .on_copy(move |_, _| asked.set(asked.get() + 1)),
            )
        }
    }

    /// The spec's "Two hunks" and "Copy asked of the owner": the header is
    /// above the lines, the second hunk's first line has a border above it;
    /// the copy button asks the owner and focuses nothing.
    #[test]
    fn hunks_are_separated_and_copy_asks_the_owner() {
        let mut app = test_support::app();
        let asked = Rc::new(Cell::new(0));
        let shared = asked.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host { asked: shared });
        cx.run_until_parked();
        let lines = cx.debug_bounds("code-block-code").expect("drawn");
        let path = cx.debug_bounds("code-block-label").expect("drawn");
        let op = cx.debug_bounds("code-block-lead").expect("drawn");
        assert!(op.right() <= path.left(), "the word before the path");
        assert!(path.bottom() <= lines.top(), "the header is above the lines");
        let copy = cx.debug_bounds("code-block-copy").expect("drawn");
        cx.simulate_click(copy.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(asked.get(), 1);
        let focused = cx.update(|window, cx| window.focused(cx));
        assert!(focused.is_none(), "nothing took focus");
        let (first, second) = (cx.debug_bounds("code-line-0").expect("drawn"), cx.debug_bounds("code-line-1").expect("drawn"));
        assert_eq!(first.bottom(), second.top());
    }
}
