//! The find bar: searching one terminal's scrollback from a small bar at its
//! top right. It lives inside its [`TerminalView`] (see the design of
//! `add-scrollback-search`): every terminal on screen, a tab's or a zone's,
//! gets its own, and focus moves between a terminal and its bar
//! without leaving the terminal's focus subtree.

use std::time::Duration;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::Point;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::search::{Match, RegexSearch};
use gpui::{
    Action, AnyElement, AppContext as _, Context, Entity, Focusable as _, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, Styled, Subscription, Task, Window, div, px, relative,
};

use crate::actions::*;
use crate::terminal::search::{self, COUNT_CAP, Count, SearchOptions, Step, VisibleMatches};
use crate::terminal_view::TerminalView;
use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use brindle_ui::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, Input, Separator, TextInput, TextInputEvent, Toggle,
    ToggleSize, Tooltip, TooltipFor as _,
};

/// Delay before counting after the query changes, so fast typing scans once.
const COUNT_AFTER_EDIT: Duration = Duration::from_millis(100);
/// Delay before recounting after new output while the bar is open.
const COUNT_AFTER_OUTPUT: Duration = Duration::from_millis(300);

pub struct FindBar {
    /// The query. The bar's focus is the input's, so the bar's own actions
    /// (`FindBar` context) bubble up from it, as the palette's do. A query
    /// restored when the bar opens is selected, so typing replaces it.
    query: Entity<TextInput>,
    _query_changed: Subscription,
    options: SearchOptions,
    /// `None` for an empty query or an invalid regex.
    regex: Option<RegexSearch>,
    invalid: bool,
    focused: Option<Match>,
    /// Where incremental search starts: the bottom of the view when the bar
    /// opened, then the current match after stepping.
    origin: Point,
    /// The display offset to restore on close.
    saved_offset: usize,
    /// `None` until counted (or for an empty query).
    count: Option<Count>,
    recount: Option<Task<()>>,
    /// The last edit's search was limited to nearby lines and found
    /// nothing; the next count searches the whole buffer once.
    full_search_pending: bool,
    /// The matches in view, found when the query, the options, the output
    /// or the view changed, for `prepaint` to draw without a scan
    /// (`process R14`). `None` until searched, and for no regex.
    visible: Option<VisibleMatches>,
}

/// Finds the matches in `term`'s view for `bar`'s regex, and keeps them
/// with that view.
fn refresh_visible<T>(bar: &mut FindBar, term: &Term<T>) {
    bar.visible = bar.regex.as_mut().map(|regex| VisibleMatches {
        key: search::view_key(term),
        matches: search::visible_matches(term, regex).into(),
    });
}

/// What a closed bar leaves behind for the next one.
#[derive(Clone, Debug, Default)]
pub struct LastFind {
    query: String,
    options: SearchOptions,
}

/// The highlights a frame draws: the cached matches in view (for the view
/// they were found in) and the current match.
pub struct Highlights {
    pub visible: Option<VisibleMatches>,
    pub focused: Option<Match>,
}

impl TerminalView {
    /// `Find`: opens the bar, or focuses it if it is open.
    pub fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find_bar(window, cx);
        if let Some(bar) = &self.find {
            bar.query.update(cx, |input, cx| input.select_all(cx));
        }
        cx.notify();
    }

    fn open_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let (origin, saved_offset) = {
                let term = self.terminal.read(cx).term().lock();
                (search::view_bottom(&term), term.grid().display_offset())
            };
            let last = self.last_find.clone().unwrap_or_default();
            let query = cx.new(|cx| TextInput::new(&last.query, cx).with_placeholder("Find").with_name(FIND).search());
            let changed = cx.subscribe(&query, |this, _, _: &TextInputEvent, cx| this.research(cx));
            self.find = Some(FindBar {
                query,
                _query_changed: changed,
                options: last.options,
                regex: None,
                invalid: false,
                focused: None,
                origin,
                saved_offset,
                count: None,
                recount: None,
                full_search_pending: false,
                visible: None,
            });
            self.research(cx);
        }
        if let Some(bar) = &self.find {
            window.focus(&bar.query.focus_handle(cx), cx);
        }
    }

    /// Debug hook for `--find`: opens the bar with `query`, as if typed.
    pub fn find_text(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find_bar(window, cx);
        if let Some(bar) = &self.find {
            bar.query.update(cx, |input, cx| input.set_text(query, cx));
        }
        self.research(cx);
    }

    /// The find bar's query input, while the bar is open.
    pub fn find_input(&self) -> Option<Entity<TextInput>> {
        self.find.as_ref().map(|bar| bar.query.clone())
    }

    /// Recompiles the query and finds the first match from the origin.
    fn research(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        let compiled = search::compile(bar.query.read(cx).text(), bar.options);
        bar.invalid = matches!(compiled, Some(Err(_)));
        bar.regex = compiled.and_then(Result::ok);
        bar.focused = None;
        bar.count = None;
        bar.recount = None;
        bar.full_search_pending = false;
        bar.visible = None;
        if let Some(regex) = &mut bar.regex {
            let mut term = self.terminal.read(cx).term().lock();
            bar.focused = search::find_from(&term, regex, bar.origin, Some(search::MAX_LINES_WHILE_TYPING));
            match &bar.focused {
                Some(m) => search::scroll_to(&mut term, m),
                None => bar.full_search_pending = true,
            }
            refresh_visible(bar, &term);
            drop(term);
            self.schedule_count(COUNT_AFTER_EDIT, cx);
        }
        cx.notify();
    }

    fn step_match(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        let Some(regex) = &mut bar.regex else { return };
        let mut term = self.terminal.read(cx).term().lock();
        let next = match &bar.focused {
            Some(current) => search::step(&term, regex, current, step),
            None => search::find_from(&term, regex, search::view_bottom(&term), None),
        };
        if let Some(m) = &next {
            bar.origin = *m.start();
            search::scroll_to(&mut term, m);
        }
        bar.focused = next;
        bar.count = Some(search::count(&term, regex, bar.focused.as_ref(), COUNT_CAP));
        bar.recount = None;
        bar.full_search_pending = false;
        refresh_visible(bar, &term);
        drop(term);
        cx.notify();
    }

    fn schedule_count(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        bar.recount = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.recount(cx)).ok();
        }));
    }

    /// Counts the matches, and drops the current match if output has moved
    /// the text out from under it.
    fn recount(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        bar.recount = None;
        let Some(regex) = &mut bar.regex else { return };
        let mut term = self.terminal.read(cx).term().lock();
        if std::mem::take(&mut bar.full_search_pending) {
            bar.focused = search::find_from(&term, regex, bar.origin, None);
            if let Some(m) = &bar.focused {
                search::scroll_to(&mut term, m);
            }
        }
        let count = search::count(&term, regex, bar.focused.as_ref(), COUNT_CAP);
        refresh_visible(bar, &term);
        drop(term);
        if bar.focused.is_some() && count.index.is_none() && !count.capped {
            bar.focused = None;
        }
        bar.count = Some(count);
        cx.notify();
    }

    /// The terminal has new content, or its view moved: finds the matches
    /// in view again now, and recounts soon, once.
    pub fn find_terminal_changed(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        if bar.regex.is_none() {
            return;
        }
        refresh_visible(bar, &self.terminal.read(cx).term().lock());
        if bar.recount.is_none() {
            self.schedule_count(COUNT_AFTER_OUTPUT, cx);
        }
    }

    /// `prepaint` found the cached matches were for another view (a resize,
    /// or output that moved a scrolled-back view before its notify came):
    /// finds them for this one and draws again.
    pub fn find_view_moved(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        if bar.regex.is_none() {
            return;
        }
        refresh_visible(bar, &self.terminal.read(cx).term().lock());
        cx.notify();
    }

    pub fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(Step::Up, cx);
    }

    pub fn find_previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(Step::Down, cx);
    }

    pub fn find_toggle_case(&mut self, _: &FindToggleCase, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_option(|o| o.case_sensitive = !o.case_sensitive, cx);
    }

    pub fn find_toggle_regex(&mut self, _: &FindToggleRegex, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_option(|o| o.regex = !o.regex, cx);
    }

    fn toggle_option(&mut self, f: impl FnOnce(&mut SearchOptions), cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else { return };
        f(&mut bar.options);
        self.research(cx);
    }

    pub fn find_close(&mut self, _: &FindClose, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find_bar(window, cx);
    }

    /// Closes the bar, puts the view back where it was when the bar opened,
    /// and gives focus back to the terminal if the bar had it.
    fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find.take() else { return };
        let query = bar.query.read(cx);
        self.last_find = Some(LastFind { query: query.text().to_string(), options: bar.options });
        let had_focus = query.is_focused(window);
        {
            let mut term = self.terminal.read(cx).term().lock();
            let grid = term.grid();
            let history = grid.total_lines() - grid.screen_lines();
            let target = bar.saved_offset.min(history) as i32;
            let delta = target - grid.display_offset() as i32;
            if delta != 0 {
                term.scroll_display(Scroll::Delta(delta));
            }
        }
        if had_focus {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    /// The matches to draw this frame: the cache, with no lock and no scan,
    /// since it is called from `prepaint`. `prepaint` checks that the cache
    /// is for the view it draws (`search::cached`).
    pub fn find_highlights(&self) -> Option<Highlights> {
        let bar = self.find.as_ref()?;
        bar.regex.as_ref()?;
        Some(Highlights { visible: bar.visible.clone(), focused: bar.focused.clone() })
    }

    /// The bar's state for `--dump-screen-after`.
    pub fn describe_find(&self, cx: &gpui::App) -> Option<String> {
        let bar = self.find.as_ref()?;
        let count = match (&bar.regex, bar.count) {
            (None, _) => "none".to_string(),
            (Some(_), None) => "pending".to_string(),
            (Some(_), Some(c)) => format!("{}{}", c.total, if c.capped { "+" } else { "" }),
        };
        let index = bar.count.and_then(|c| c.index).map_or("-".to_string(), |i| i.to_string());
        let focused = match &bar.focused {
            None => "none".to_string(),
            Some(m) => {
                let term = self.terminal.read(cx).term().lock();
                match search::viewport_position(*m.start(), term.grid().display_offset(), term.screen_lines()) {
                    Some((row, col)) => format!("{row},{col}"),
                    None => "offscreen".to_string(),
                }
            }
        };
        Some(format!(
            "--- find query={:?} case={} regex={} count={count} index={index} focused={focused} invalid={}\n",
            bar.query.read(cx).text(),
            bar.options.case_sensitive,
            bar.options.regex,
            bar.invalid
        ))
    }

    /// The bar, drawn over the terminal's top-right corner in the window's
    /// chrome tokens (`cx.ui_theme()`), not the terminal's theme: a
    /// popover-styled panel holding the query's `Input`, the count, the
    /// option `Toggle`s and ghost buttons for the matches and closing.
    ///
    /// The controls take no focus (the query keeps it): they have no focus
    /// handle, and each sits in a wrapper that keeps a press from moving
    /// focus anywhere. The panel's own press handler then stops the press
    /// before it reaches the terminal. Each control's tooltip names it and
    /// the key the keymap binds to its action from the query, looked up
    /// when the tooltip is shown.
    pub fn render_find_bar(&self, _window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = self.find.as_ref()?;
        let t = cx.ui_theme();
        let query_focus = bar.query.focus_handle(cx);

        let status: (SharedString, Hsla) = if bar.invalid {
            ("Invalid regex".into(), t.destructive)
        } else {
            let muted = t.muted_foreground;
            match (&bar.regex, bar.count) {
                (None, _) => ("".into(), muted),
                (Some(_), None) => ("…".into(), muted),
                (Some(_), Some(c)) if c.total == 0 => ("No results".into(), muted),
                (Some(_), Some(c)) => {
                    let index = c.index.map_or("–".to_string(), |i| i.to_string());
                    (format!("{index}/{}{}", c.total, if c.capped { "+" } else { "" }).into(), muted)
                }
            }
        };

        // A tooltip naming the control and the key bound to `action` where
        // the query has focus (the `FindBar` context's keys).
        let tip = |label: &'static str, action: Box<dyn Action>| {
            let focus = query_focus.clone();
            move |window: &mut Window, _: &mut gpui::App| {
                Tooltip::new(label).shortcut_opt(shortcut(action.as_ref(), &focus, window))
            }
        };
        // A press on a control moves focus nowhere (as a `Toggle` without a
        // handle does), so the query keeps it.
        let inert = |id: &'static str, control: AnyElement| {
            div()
                .id(id)
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .child(control)
        };
        // Each control is named by its tooltip's text: `Aa` and `.*` name
        // nothing to a screen reader.
        let toggle = |id: &'static str, label: &'static str, name: &'static str, on: bool| {
            Toggle::new(id, label).name(name).size(ToggleSize::Sm).pressed(on)
        };
        let button = |id: &'static str, icon: Icon, name: &'static str| {
            Button::icon_only(id, icon, name).variant(ButtonVariant::Ghost).size(ButtonSize::IconXs)
        };

        let case = toggle("find-case", "Aa", "Match case", bar.options.case_sensitive)
            .tooltip_with(tip("Match case", Box::new(FindToggleCase)))
            .on_click(cx.listener(|this, _, w, cx| this.find_toggle_case(&FindToggleCase, w, cx)));
        let regex = toggle("find-regex", ".*", "Regular expression", bar.options.regex)
            .tooltip_with(tip("Regular expression", Box::new(FindToggleRegex)))
            .on_click(cx.listener(|this, _, w, cx| this.find_toggle_regex(&FindToggleRegex, w, cx)));
        // Next is up, towards older output (`find_next`), so it is the up
        // arrow; previous is down.
        let next = button("find-up", Icon::ArrowUp, "Next match")
            .tooltip_with(tip("Next match", Box::new(FindNext)))
            .on_click(cx.listener(|this, _, _, cx| this.step_match(Step::Up, cx)));
        let previous = button("find-down", Icon::ArrowDown, "Previous match")
            .tooltip_with(tip("Previous match", Box::new(FindPrevious)))
            .on_click(cx.listener(|this, _, _, cx| this.step_match(Step::Down, cx)));
        let close = button("find-close", Icon::X, "Close find bar")
            .tooltip_with(tip("Close", Box::new(FindClose)))
            .on_click(cx.listener(|this, _, w, cx| this.close_find_bar(w, cx)));
        // The count's status node, while it has something to say.
        let spoken = match_count_text(bar.invalid, bar.regex.is_some(), bar.count);
        let count = div().flex_none().text_xs().text_color(status.1).child(status.0);
        let count = match spoken {
            Some(spoken) => count.id("find-count").semantics(&Semantics::new(Role::Status).name(spoken)).into_any_element(),
            None => count.into_any_element(),
        };

        Some(
            div()
                .id("find-bar")
                .semantics(&Semantics::new(Role::Search).name(FIND))
                .key_context("FindBar")
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        // A click on the bar outside the query still focuses it;
                        // the input handles clicks in its own text.
                        if let Some(bar) = &this.find
                            && !bar.query.read(cx).is_focused(window)
                        {
                            window.focus(&bar.query.focus_handle(cx), cx);
                        }
                        cx.stop_propagation();
                    }),
                )
                .absolute()
                .top(px(6.0))
                .right(px(10.0))
                .w(px(400.0))
                .max_w(relative(0.9))
                .flex()
                .items_center()
                .gap_1()
                .p_1()
                .bg(t.popover)
                .text_color(t.popover_foreground)
                .border_1()
                .border_color(t.border)
                .rounded(t.radius_md())
                .shadow_md()
                .text_sm()
                .cursor(gpui::CursorStyle::Arrow)
                // The field's ring marks focus; the input clips a long query
                // and scrolls it to keep the caret in view.
                .child(Input::new(&bar.query).invalid(bar.invalid).flex_1().min_w_0().h_8().overflow_hidden())
                .child(count)
                .child(Separator::vertical().h_4().mx_0p5())
                .child(inert("find-case-press", case.into_any_element()))
                .child(inert("find-regex-press", regex.into_any_element()))
                .child(inert("find-up-press", next.into_any_element()))
                .child(inert("find-down-press", previous.into_any_element()))
                .child(inert("find-close-press", close.into_any_element()))
                .into_any_element(),
        )
    }
}

/// The find bar's name, and its query's.
pub const FIND: &str = "Find";

/// What the bar's count says to a screen reader: `3 of 12` for the third
/// match of twelve, `12 matches` while none is focused, `at least` when
/// counting stopped at the cap; `None` with no query.
pub fn match_count_text(invalid: bool, searching: bool, count: Option<Count>) -> Option<SharedString> {
    if invalid {
        return Some("Invalid regex".into());
    }
    if !searching {
        return None;
    }
    let text = match count {
        None => "Counting".to_string(),
        Some(Count { total: 0, .. }) => "No results".to_string(),
        Some(Count { total, capped, index }) => {
            let total = if capped { format!("at least {total}") } else { total.to_string() };
            match index {
                Some(index) => format!("{index} of {total}"),
                None => format!("{total} matches"),
            }
        }
    };
    Some(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_reads_as_words() {
        let count = |total, capped, index| Some(Count { total, capped, index });
        assert_eq!(match_count_text(false, true, count(12, false, Some(3))).as_deref(), Some("3 of 12"));
        assert_eq!(match_count_text(false, true, count(12, false, None)).as_deref(), Some("12 matches"));
        assert_eq!(match_count_text(false, true, count(1000, true, Some(1))).as_deref(), Some("1 of at least 1000"));
        assert_eq!(match_count_text(false, true, count(0, false, None)).as_deref(), Some("No results"));
        assert_eq!(match_count_text(false, true, None).as_deref(), Some("Counting"));
        assert_eq!(match_count_text(false, false, None), None);
        assert_eq!(match_count_text(true, true, None).as_deref(), Some("Invalid regex"));
    }
}
