//! Paints a terminal grid with GPUI's GPU renderer.
//!
//! Each row is split into batches of adjacent cells sharing a style; every
//! batch is shaped once (GPUI caches shaped lines across frames) and placed
//! at its exact column, so a glyph with an odd advance can never push the
//! rest of the row out of alignment. Backgrounds are merged into runs, and
//! box-drawing / block characters are drawn as rectangles so borders and
//! TUI frames join seamlessly regardless of line height.

use std::sync::Arc;

use alacritty_terminal::index::Point as GridPoint;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::Match;
use alacritty_terminal::vte::ansi::{self, CursorShape, NamedColor, Rgb};
use gpui::{
    App, Bounds, ContentMask, CursorStyle, DispatchPhase, Element, ElementId, ElementInputHandler,
    Entity, FontStyle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, ModifiersChangedEvent, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollWheelEvent, ShapedLine, SharedString,
    StrikethroughStyle, Style, TextRun, UnderlineStyle, Window, fill, outline, point, px, relative,
    size,
};

use brindle_term_core::emulator::MIN_COLS;

use crate::latency::Latency;
use crate::settings::Settings;
use crate::terminal::{DIM_FACTOR, GridSize, resolve_color};
use crate::terminal::{pointer, search};
use crate::terminal_view::{GridLayout, TerminalView};
use crate::theme::Color;

pub struct CellMetrics {
    pub font: gpui::Font,
    pub font_size: Pixels,
    pub cell_width: Pixels,
    pub line_height: Pixels,
}

/// Font and cell size for a terminal. Everything that positions cells must
/// use this so cells line up exactly with the grid.
pub fn cell_metrics(font_size_override: Option<f32>, window: &Window, cx: &App) -> CellMetrics {
    let settings = Settings::get(cx);
    let font = settings.font();
    let font_size = settings.font_size(font_size_override);
    let text_system = window.text_system();
    let font_id = text_system.resolve_font(&font);
    let cell_width = text_system
        .advance(font_id, font_size, 'm')
        .map(|s| s.width)
        .unwrap_or(font_size * 0.6);
    let line_height = (font_size * settings.line_height()).round();
    CellMetrics {
        font,
        font_size,
        cell_width,
        line_height,
    }
}

/// How many whole cells fit in `size` after `padding` on every side, at
/// least [`MIN_COLS`] columns and 2 rows.
pub fn fit_grid(
    size: gpui::Size<Pixels>,
    padding: Pixels,
    cell_width: Pixels,
    line_height: Pixels,
) -> (usize, usize) {
    let width = size.width - padding * 2.0;
    let height = size.height - padding * 2.0;
    (
        ((width / cell_width).floor() as usize).max(usize::from(MIN_COLS)),
        ((height / line_height).floor() as usize).max(2),
    )
}

/// Which highlight a cell gets; the earlier variants win.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Highlight {
    Selection,
    FocusedMatch,
    Match,
    None,
}

fn cell_highlight(selected: bool, in_match: bool, in_focused: bool) -> Highlight {
    if selected {
        Highlight::Selection
    } else if in_focused {
        Highlight::FocusedMatch
    } else if in_match {
        Highlight::Match
    } else {
        Highlight::None
    }
}

pub struct TerminalElement {
    view: Entity<TerminalView>,
}

impl TerminalElement {
    pub fn new(view: Entity<TerminalView>) -> Self {
        Self { view }
    }
}

impl IntoElement for TerminalElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

pub struct Frame {
    hitbox: Hitbox,
    /// Failed-command bars (shell integration), painted over everything.
    marks: Vec<(Bounds<Pixels>, Hsla)>,
    background: Hsla,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    lines: Vec<(gpui::Point<Pixels>, ShapedLine)>,
    cursor: Option<(Bounds<Pixels>, Hsla, CursorShape)>,
    preedit: Option<(gpui::Point<Pixels>, ShapedLine, Bounds<Pixels>)>,
    line_height: Pixels,
    /// The pointer over the grid ([`pointer::choose`]).
    pointer: CursorStyle,
    /// The terminal's output generation and its time when the grid was
    /// read, for latency probes.
    output: (u64, std::time::Instant),
}

fn rgb_hsla(c: Rgb) -> Hsla {
    Color::from(c).hsla()
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Color::from(a).mix(b.into(), t).into()
}

#[derive(Clone, PartialEq)]
struct RunStyle {
    fg: Hsla,
    bold: bool,
    italic: bool,
    underline: Option<UnderlineStyle>,
    strikethrough: bool,
}

struct Batch {
    line: usize,
    start_col: usize,
    next_col: usize,
    text: String,
    style: RunStyle,
    /// Single-cell batch for a non-ASCII glyph; never extended.
    isolated: bool,
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let view = self.view.read(cx);
        // Search matches in view, found when the query, the output or the
        // view changed: no scan here (`process R14`).
        let highlights = view.find_highlights();
        let CellMetrics {
            font: base_font,
            font_size,
            cell_width,
            line_height,
        } = cell_metrics(view.font_size_override, window, cx);
        let padding = px(Settings::get(cx).config.padding);
        let text_system = window.text_system().clone();

        let origin = bounds.origin + point(padding, padding);
        let (fit_cols, fit_rows) = fit_grid(bounds.size, padding, cell_width, line_height);

        let terminal_entity = view.terminal.clone();
        let focused = view.focus_handle.is_focused(window) && window.is_window_active();
        let blink_visible = view.blink_visible;
        let marked_text = view.marked_text.clone();
        let mark_failed = Settings::get(cx).config.mark_failed_commands;
        let layout_cell = view.layout.clone();
        let hovered_link = view.hovered_link.clone();
        let selecting = view.is_selecting();

        terminal_entity.update(cx, |t, _| {
            t.resize(GridSize {
                cols: fit_cols as u16,
                rows: fit_rows as u16,
                cell_width: f32::from(cell_width) as u16,
                cell_height: f32::from(line_height) as u16,
            })
        });

        let terminal = terminal_entity.read(cx);
        let theme = &terminal.theme;
        let grid_size = terminal.size();
        let (cols, rows) = (grid_size.cols as usize, grid_size.rows as usize);

        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);

        let term = terminal.term().lock();
        // Read under the lock, so it matches the grid being snapshotted.
        let output = (
            terminal.output_marker().generation(),
            terminal.output_marker().at(),
        );
        let content = term.renderable_content();
        let colors = content.colors;
        let display_offset = content.display_offset as i32;
        let default_bg = resolve_color(ansi::Color::Named(NamedColor::Background), colors, theme);
        let default_fg = resolve_color(ansi::Color::Named(NamedColor::Foreground), colors, theme);
        let cursor_color = resolve_color(ansi::Color::Named(NamedColor::Cursor), colors, theme);
        let cursor_text = theme.cursor_text.map(Rgb::from).unwrap_or(default_bg);
        let selection_bg = Rgb::from(theme.selection_background);
        let selection_fg = theme.selection_foreground.map(Rgb::from);
        let (match_bg, match_fg) = theme.search_match();
        let (focused_bg, focused_fg) = theme.search_focused_match();
        // Matches found in another view (a resize just now, or output that
        // moved a scrolled-back view before its notify) would land on the
        // wrong rows: none are drawn this frame, and the view finds them
        // for this one and draws again.
        let cached = highlights
            .as_ref()
            .map(|h| search::cached(h.visible.as_ref(), search::view_key(&term)));
        let (fresh, stale_matches): (Option<Arc<[Match]>>, bool) = match cached {
            Some(search::Cached::Fresh(matches)) => (Some(matches), false),
            Some(search::Cached::Stale) => (None, true),
            Some(search::Cached::Empty) | None => (None, false),
        };
        let matches: &[Match] = fresh.as_deref().unwrap_or_default();
        let focused_match = highlights.as_ref().and_then(|h| h.focused.as_ref());
        // Matches are in order, like the cells: walk them with an index.
        let mut next_match = 0;
        let mouse_mode = content.mode.intersects(TermMode::MOUSE_MODE);
        // The program's shape on the screen being drawn: a field read.
        let program_pointer = terminal.pointer().top(pointer::Screen::of(
            content.mode.contains(TermMode::ALT_SCREEN),
        ));

        // Cursor placement in viewport coordinates.
        let cursor_point = content.cursor.point;
        let cursor_line = cursor_point.line.0 + display_offset;
        let mut cursor_shape = content.cursor.shape;
        if !focused && cursor_shape != CursorShape::Hidden {
            cursor_shape = CursorShape::HollowBlock;
        } else if !blink_visible {
            cursor_shape = CursorShape::Hidden;
        }
        if marked_text.is_some() {
            cursor_shape = CursorShape::Hidden;
        }
        let cursor_visible = cursor_shape != CursorShape::Hidden
            && cursor_line >= 0
            && (cursor_line as usize) < rows;
        let cursor_cell = (cursor_line.max(0) as usize, cursor_point.column.0);
        let mut cursor_is_wide = false;

        let cell_x = |col: usize| origin.x + cell_width * col as f32;
        let cell_y = |line: usize| origin.y + line_height * line as f32;
        let cell_bounds = |line: usize, col: usize, width: usize| {
            // Snap to whole pixels so adjacent runs never leave hairline gaps.
            let x0 = cell_x(col).round();
            let x1 = cell_x(col + width).round();
            let y0 = cell_y(line).round();
            let y1 = cell_y(line + 1).round();
            Bounds::new(point(x0, y0), size(x1 - x0, y1 - y0))
        };

        let mut rects: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();
        let mut bg_run: Option<(usize, usize, usize, Rgb)> = None; // line, start, end, color
        let mut batches: Vec<Batch> = Vec::new();
        let mut box_rects: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();

        let flush_bg = |run: &mut Option<(usize, usize, usize, Rgb)>, rects: &mut Vec<_>| {
            if let Some((line, start, end, color)) = run.take() {
                rects.push((cell_bounds(line, start, end - start), rgb_hsla(color)));
            }
        };

        for indexed in content.display_iter {
            let cell = indexed.cell;
            let line = indexed.point.line.0 + display_offset;
            if line < 0 || line as usize >= rows {
                continue;
            }
            let line = line as usize;
            let col = indexed.point.column.0;
            if col >= cols
                || cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };

            let (mut fg, mut bg) = (cell.fg, cell.bg);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            let mut fg_rgb = resolve_color(fg, colors, theme);
            let mut bg_rgb = resolve_color(bg, colors, theme);
            if cell.flags.contains(Flags::DIM) {
                fg_rgb = mix(fg_rgb, bg_rgb, DIM_FACTOR);
            }
            let selected = content.selection.is_some_and(|s| {
                s.contains(GridPoint::new(indexed.point.line, indexed.point.column))
            });
            let point = GridPoint::new(indexed.point.line, indexed.point.column);
            while next_match < matches.len() && *matches[next_match].end() < point {
                next_match += 1;
            }
            let in_match = matches.get(next_match).is_some_and(|m| *m.start() <= point);
            let in_focused = focused_match.is_some_and(|m| m.contains(&point));
            match cell_highlight(selected, in_match, in_focused) {
                Highlight::Selection => {
                    bg_rgb = selection_bg;
                    if let Some(sfg) = selection_fg {
                        fg_rgb = sfg;
                    }
                }
                Highlight::FocusedMatch => {
                    (bg_rgb, fg_rgb) = (focused_bg.into(), focused_fg.into())
                }
                Highlight::Match => (bg_rgb, fg_rgb) = (match_bg.into(), match_fg.into()),
                Highlight::None => {}
            }
            if cell.flags.contains(Flags::HIDDEN) {
                fg_rgb = bg_rgb;
            }
            let is_cursor = cursor_visible && (line, col) == cursor_cell;
            if is_cursor {
                cursor_is_wide = width == 2;
                if cursor_shape == CursorShape::Block {
                    fg_rgb = cursor_text;
                }
            }

            // Background runs.
            let needs_bg = bg_rgb != default_bg;
            match &mut bg_run {
                Some((l, _, end, color))
                    if *l == line && *end == col && *color == bg_rgb && needs_bg =>
                {
                    *end = col + width;
                }
                _ => {
                    flush_bg(&mut bg_run, &mut rects);
                    if needs_bg {
                        bg_run = Some((line, col, col + width, bg_rgb));
                    }
                }
            }

            let c = cell.c;
            let fg_hsla = rgb_hsla(fg_rgb);

            // Box drawing and block elements are drawn as geometry.
            if let Some(shapes) = box_drawing::rects(c) {
                let cb = cell_bounds(line, col, 1);
                for r in shapes {
                    box_rects.push((r.place(cb), fg_hsla));
                }
                continue;
            }

            let underline_color = cell
                .underline_color()
                .map(|c| rgb_hsla(resolve_color(c, colors, theme)))
                .unwrap_or(fg_hsla);
            let in_link = hovered_link
                .as_ref()
                .is_some_and(|l| l.contains(indexed.point));
            let underline = if in_link {
                Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(fg_hsla),
                    wavy: false,
                })
            } else if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                Some(UnderlineStyle {
                    thickness: if cell.flags.contains(Flags::DOUBLE_UNDERLINE) {
                        px(2.0)
                    } else {
                        px(1.0)
                    },
                    color: Some(underline_color),
                    wavy: cell.flags.contains(Flags::UNDERCURL),
                })
            } else {
                None
            };
            let style = RunStyle {
                fg: fg_hsla,
                bold: cell.flags.contains(Flags::BOLD),
                italic: cell.flags.contains(Flags::ITALIC),
                underline,
                strikethrough: cell.flags.contains(Flags::STRIKEOUT),
            };
            let decorated = style.underline.is_some() || style.strikethrough;
            if c == ' ' && !decorated {
                continue;
            }
            let isolated = !c.is_ascii() || is_cursor || width != 1 || cell.zerowidth().is_some();

            if let Some(last) = batches.last_mut()
                && !isolated
                && !last.isolated
                && last.line == line
                && last.style == style
            {
                // Bridge undecorated blank gaps so a row needs fewer shapes.
                if last.next_col <= col && col - last.next_col <= 4 {
                    for _ in last.next_col..col {
                        last.text.push(' ');
                    }
                    last.text.push(c);
                    last.next_col = col + 1;
                    continue;
                }
            }
            let mut text = String::new();
            text.push(c);
            if let Some(extra) = cell.zerowidth() {
                text.extend(extra.iter());
            }
            batches.push(Batch {
                line,
                start_col: col,
                next_col: col + width,
                text,
                style,
                isolated,
            });
        }
        flush_bg(&mut bg_run, &mut rects);

        // Cursor geometry.
        let cursor = cursor_visible.then(|| {
            let (line, col) = cursor_cell;
            let cb = cell_bounds(
                line,
                col.min(cols.saturating_sub(1)),
                if cursor_is_wide { 2 } else { 1 },
            );
            let thickness = px((f32::from(cell_width) / 8.0).max(1.0).round());
            #[allow(
                clippy::wildcard_enum_match_arm,
                reason = "foreign enum: alacritty's CursorShape, whose other shapes fill the cell"
            )]
            let b = match cursor_shape {
                CursorShape::Beam => Bounds::new(cb.origin, size(thickness * 2.0, cb.size.height)),
                CursorShape::Underline => Bounds::new(
                    point(cb.origin.x, cb.origin.y + cb.size.height - thickness * 2.0),
                    size(cb.size.width, thickness * 2.0),
                ),
                _ => cb,
            };
            (b, rgb_hsla(cursor_color), cursor_shape)
        });
        let cursor_cell_bounds = {
            let (line, col) = cursor_cell;
            cell_bounds(
                line.min(rows.saturating_sub(1)),
                col.min(cols.saturating_sub(1)),
                1,
            )
        };

        // Failed commands get a thin bar at the grid's left edge: in the
        // padding when there is room, else over the first column's edge.
        let mut marks = Vec::new();
        if mark_failed {
            let top = -(display_offset as i64);
            let spans = terminal
                .marks()
                .lock()
                .failed_spans(top, top + rows as i64 - 1);
            if !spans.is_empty() {
                let width = if f32::from(padding) >= 6.0 {
                    px(3.0)
                } else {
                    px(2.0)
                };
                let x = if padding >= width + px(1.0) {
                    origin.x - width - px(1.0)
                } else {
                    origin.x
                };
                let color = rgb_hsla(resolve_color(
                    ansi::Color::Named(NamedColor::Red),
                    colors,
                    theme,
                ));
                for (first, last) in spans {
                    let first = (first - top).max(0) as usize;
                    let last = ((last - top) as usize).min(rows.saturating_sub(1));
                    let y0 = cell_y(first).round();
                    let y1 = cell_y(last + 1).round();
                    marks.push((
                        Bounds::new(point(x.round(), y0), size(width, y1 - y0)),
                        color,
                    ));
                }
            }
        }
        drop(term);

        // Shape text.
        let mut lines = Vec::with_capacity(batches.len());
        for batch in batches {
            let mut font = base_font.clone();
            if batch.style.bold {
                font.weight = FontWeight::BOLD;
            }
            if batch.style.italic {
                font.style = FontStyle::Italic;
            }
            let run = TextRun {
                len: batch.text.len(),
                font,
                color: batch.style.fg,
                background_color: None,
                underline: batch.style.underline,
                strikethrough: batch.style.strikethrough.then_some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(batch.style.fg),
                }),
            };
            let shaped =
                text_system.shape_line(SharedString::from(batch.text), font_size, &[run], None);
            lines.push((point(cell_x(batch.start_col), cell_y(batch.line)), shaped));
        }

        // IME pre-edit text is drawn at the cursor with an underline.
        let preedit = marked_text.map(|text| {
            let run = TextRun {
                len: text.len(),
                font: base_font.clone(),
                color: rgb_hsla(default_fg),
                background_color: None,
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: None,
                    wavy: false,
                }),
                strikethrough: None,
            };
            let shaped = text_system.shape_line(SharedString::from(text), font_size, &[run], None);
            let width = shaped.width;
            let origin = cursor_cell_bounds.origin;
            (
                origin,
                shaped,
                Bounds::new(origin, size(width, line_height)),
            )
        });

        rects.extend(box_rects);

        layout_cell.set(Some(GridLayout {
            origin,
            cell_width,
            line_height,
            cols,
            rows,
            cursor: Some(cursor_cell_bounds),
        }));

        if stale_matches {
            // Deferred: no entity is updated while painting.
            let view = self.view.clone();
            cx.defer(move |cx| view.update(cx, |view, cx| view.find_view_moved(cx)));
        }

        Frame {
            hitbox,
            marks,
            background: rgb_hsla(default_bg),
            rects,
            lines,
            cursor,
            preedit,
            line_height,
            pointer: pointer::choose(
                hovered_link.is_some(),
                selecting,
                program_pointer,
                mouse_mode,
            ),
            output,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, frame.background));
            for (b, color) in &frame.rects {
                window.paint_quad(fill(*b, *color));
            }
            if let Some((b, color, shape)) = frame.cursor
                && shape == CursorShape::Block
            {
                window.paint_quad(fill(b, color));
            }
            for (origin, line) in &frame.lines {
                line.paint(*origin, frame.line_height, window, cx).ok();
            }
            match frame.cursor {
                Some((b, color, CursorShape::HollowBlock)) => {
                    window.paint_quad(outline(b, color, gpui::BorderStyle::Solid));
                }
                Some((b, color, CursorShape::Beam | CursorShape::Underline)) => {
                    window.paint_quad(fill(b, color));
                }
                _ => {}
            }
            if let Some((origin, line, b)) = &frame.preedit {
                window.paint_quad(fill(*b, frame.background));
                line.paint(*origin, frame.line_height, window, cx).ok();
            }
            for (b, color) in &frame.marks {
                window.paint_quad(fill(*b, *color));
            }
        });

        if Latency::enabled(cx) {
            let terminal = self.view.read(cx).terminal.entity_id();
            let (generation, output_at) = frame.output;
            Latency::painted(terminal, generation, output_at, window, cx);
        }

        let focus = self.view.read(cx).focus_handle.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        // Over the grid only: the program's shape never reaches the chrome.
        window.set_cursor_style(frame.pointer, &frame.hitbox);
        // A pointer that changed with no mouse move (a drag's press or
        // release, a ctrl press, a program's OSC 22) is shown now, not at
        // the next move (`pointer::Shown`).
        let over_grid = frame.hitbox.is_hovered(window);
        if self.view.read(cx).pointer_painted(frame.pointer, over_grid) {
            crate::cursor::show_now(window, cx);
        }

        // Down and wheel only count over this terminal; move and up are
        // global so drags keep tracking outside it.
        let view = self.view.clone();
        let hitbox = frame.hitbox.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                view.update(cx, |view, cx| view.mouse_down(e, window, cx));
                cx.stop_propagation();
            }
        });
        let view = self.view.clone();
        let hitbox = frame.hitbox.clone();
        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                view.update(cx, |view, cx| view.scroll_wheel(e, window, cx));
                cx.stop_propagation();
            }
        });
        let view = self.view.clone();
        let hitbox = frame.hitbox.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            if hitbox.is_hovered(window) || view.read(cx).is_dragging() {
                view.update(cx, |view, cx| view.mouse_move(e, window, cx));
            } else if view.read(cx).hovered_link.is_some() {
                // The pointer left with a link underlined.
                view.update(cx, |view, cx| view.clear_hover(cx));
            }
        });
        // Ctrl pressed or released (delivered while this terminal has focus).
        let view = self.view.clone();
        let hitbox = frame.hitbox.clone();
        window.on_modifiers_changed(move |e: &ModifiersChangedEvent, window, cx| {
            if hitbox.is_hovered(window) {
                let position = window.mouse_position();
                view.update(cx, |view, cx| {
                    view.modifiers_changed(position, e.modifiers, cx)
                });
            } else if view.read(cx).hovered_link.is_some() {
                view.update(cx, |view, cx| view.clear_hover(cx));
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && view.read(cx).is_dragging() {
                view.update(cx, |view, cx| view.mouse_up(e, window, cx));
            }
        });
    }
}

/// Procedural box-drawing (U+2500–U+257F subset) and block elements
/// (U+2580–U+259F).
pub mod box_drawing {
    use gpui::{Bounds, Pixels, point, px, size};
    use smallvec::{SmallVec, smallvec};

    /// A rectangle in cell-relative units (0..1), with `stroke` units for
    /// line thickness measured in multiples of the base stroke.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Rect {
        pub x0: f32,
        pub y0: f32,
        pub x1: f32,
        pub y1: f32,
        /// Additional half-thickness in base strokes added around a
        /// zero-width/height center line (0 = use the coordinates as-is).
        pub stroke_x: f32,
        pub stroke_y: f32,
        /// Offset from the center line in base strokes (for double lines).
        pub offset_x: f32,
        pub offset_y: f32,
    }

    impl Rect {
        const fn area(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
            Rect {
                x0,
                y0,
                x1,
                y1,
                stroke_x: 0.0,
                stroke_y: 0.0,
                offset_x: 0.0,
                offset_y: 0.0,
            }
        }

        pub fn place(&self, cell: Bounds<Pixels>) -> Bounds<Pixels> {
            let w = f32::from(cell.size.width);
            let h = f32::from(cell.size.height);
            let base = (w / 8.0).max(1.0).round();
            let ox = f32::from(cell.origin.x);
            let oy = f32::from(cell.origin.y);
            let mut x0 = ox + self.x0 * w;
            let mut x1 = ox + self.x1 * w;
            let mut y0 = oy + self.y0 * h;
            let mut y1 = oy + self.y1 * h;
            if self.stroke_x > 0.0 {
                let t = (base * self.stroke_x).max(1.0);
                let c = (x0 + self.offset_x * base * 2.0 - t / 2.0).round();
                x0 = c;
                x1 = c + t;
            }
            if self.stroke_y > 0.0 {
                let t = (base * self.stroke_y).max(1.0);
                let c = (y0 + self.offset_y * base * 2.0 - t / 2.0).round();
                y0 = c;
                y1 = c + t;
            }
            Bounds::new(
                point(px(x0.round()), px(y0.round())),
                size(
                    px((x1 - x0).round().max(1.0)),
                    px((y1 - y0).round().max(1.0)),
                ),
            )
        }
    }

    /// Arm weights: 0 none, 1 light, 2 heavy, 3 double. Order: up, right, down, left.
    pub fn arms(c: char) -> Option<[u8; 4]> {
        Some(match c {
            '─' => [0, 1, 0, 1],
            '━' => [0, 2, 0, 2],
            '│' => [1, 0, 1, 0],
            '┃' => [2, 0, 2, 0],
            '┄' | '┈' | '╌' => [0, 1, 0, 1],
            '┅' | '┉' | '╍' => [0, 2, 0, 2],
            '┆' | '┊' | '╎' => [1, 0, 1, 0],
            '┇' | '┋' | '╏' => [2, 0, 2, 0],
            '┌' | '╭' => [0, 1, 1, 0],
            '┍' => [0, 2, 1, 0],
            '┎' => [0, 1, 2, 0],
            '┏' => [0, 2, 2, 0],
            '┐' | '╮' => [0, 0, 1, 1],
            '┑' => [0, 0, 1, 2],
            '┒' => [0, 0, 2, 1],
            '┓' => [0, 0, 2, 2],
            '└' | '╰' => [1, 1, 0, 0],
            '┕' => [1, 2, 0, 0],
            '┖' => [2, 1, 0, 0],
            '┗' => [2, 2, 0, 0],
            '┘' | '╯' => [1, 0, 0, 1],
            '┙' => [1, 0, 0, 2],
            '┚' => [2, 0, 0, 1],
            '┛' => [2, 0, 0, 2],
            '├' => [1, 1, 1, 0],
            '┝' => [1, 2, 1, 0],
            '┠' => [2, 1, 2, 0],
            '┣' => [2, 2, 2, 0],
            '┤' => [1, 0, 1, 1],
            '┥' => [1, 0, 1, 2],
            '┨' => [2, 0, 2, 1],
            '┫' => [2, 0, 2, 2],
            '┬' => [0, 1, 1, 1],
            '┯' => [0, 2, 1, 2],
            '┰' => [0, 1, 2, 1],
            '┳' => [0, 2, 2, 2],
            '┴' => [1, 1, 0, 1],
            '┷' => [1, 2, 0, 2],
            '┸' => [2, 1, 0, 1],
            '┻' => [2, 2, 0, 2],
            '┼' => [1, 1, 1, 1],
            '┿' => [1, 2, 1, 2],
            '╂' => [2, 1, 2, 1],
            '╋' => [2, 2, 2, 2],
            '═' => [0, 3, 0, 3],
            '║' => [3, 0, 3, 0],
            '╔' => [0, 3, 3, 0],
            '╗' => [0, 0, 3, 3],
            '╚' => [3, 3, 0, 0],
            '╝' => [3, 0, 0, 3],
            '╠' => [3, 3, 3, 0],
            '╣' => [3, 0, 3, 3],
            '╦' => [0, 3, 3, 3],
            '╩' => [3, 3, 0, 3],
            '╬' => [3, 3, 3, 3],
            '╴' => [0, 0, 0, 1],
            '╵' => [1, 0, 0, 0],
            '╶' => [0, 1, 0, 0],
            '╷' => [0, 0, 1, 0],
            '╸' => [0, 0, 0, 2],
            '╹' => [2, 0, 0, 0],
            '╺' => [0, 2, 0, 0],
            '╻' => [0, 0, 2, 0],
            '╼' => [0, 2, 0, 1],
            '╽' => [1, 0, 2, 0],
            '╾' => [0, 1, 0, 2],
            '╿' => [2, 0, 1, 0],
            _ => return None,
        })
    }

    pub type Rects = SmallVec<[Rect; 8]>;

    fn line_rects(arms: [u8; 4]) -> Rects {
        let [up, right, down, left] = arms;
        let mut out = Rects::new();
        // Vertical arms. Each arm extends past the center by half the
        // thickest crossing stroke so joints are filled.
        let vertical = |from: f32, to: f32, weight: u8, out: &mut Rects| match weight {
            1 | 2 => out.push(Rect {
                stroke_x: weight as f32,
                ..Rect::area(0.5, from, 0.5, to)
            }),
            3 => {
                for off in [-0.5, 0.5] {
                    out.push(Rect {
                        stroke_x: 1.0,
                        offset_x: off,
                        ..Rect::area(0.5, from, 0.5, to)
                    });
                }
            }
            _ => {}
        };
        let horizontal = |from: f32, to: f32, weight: u8, out: &mut Rects| match weight {
            1 | 2 => out.push(Rect {
                stroke_y: weight as f32,
                ..Rect::area(from, 0.5, to, 0.5)
            }),
            3 => {
                for off in [-0.5, 0.5] {
                    out.push(Rect {
                        stroke_y: 1.0,
                        offset_y: off,
                        ..Rect::area(from, 0.5, to, 0.5)
                    });
                }
            }
            _ => {}
        };
        // Overlap generously past the center; the exact amount hidden under
        // the crossing stroke doesn't matter visually.
        let has_h = left > 0 || right > 0;
        let has_v = up > 0 || down > 0;
        let v_end = if has_h { 0.56 } else { 0.5 };
        let h_end = if has_v { 0.56 } else { 0.5 };
        vertical(0.0, v_end, up, &mut out);
        vertical(1.0 - v_end, 1.0, down, &mut out);
        horizontal(0.0, h_end, left, &mut out);
        horizontal(1.0 - h_end, 1.0, right, &mut out);
        out
    }

    fn block_rects(c: char) -> Option<Rects> {
        let eighth = |n: f32| n / 8.0;
        Some(match c {
            '█' => smallvec![Rect::area(0.0, 0.0, 1.0, 1.0)],
            '▀' => smallvec![Rect::area(0.0, 0.0, 1.0, 0.5)],
            '▄' => smallvec![Rect::area(0.0, 0.5, 1.0, 1.0)],
            '▌' => smallvec![Rect::area(0.0, 0.0, 0.5, 1.0)],
            '▐' => smallvec![Rect::area(0.5, 0.0, 1.0, 1.0)],
            '▁'..='▇' => {
                let n = (c as u32 - '▁' as u32 + 1) as f32;
                smallvec![Rect::area(0.0, 1.0 - eighth(n), 1.0, 1.0)]
            }
            '▉'..='▏' => {
                let n = (8 - (c as u32 - '▉' as u32 + 1)) as f32;
                smallvec![Rect::area(0.0, 0.0, eighth(n), 1.0)]
            }
            '▔' => smallvec![Rect::area(0.0, 0.0, 1.0, eighth(1.0))],
            '▕' => smallvec![Rect::area(1.0 - eighth(1.0), 0.0, 1.0, 1.0)],
            '▖' => smallvec![Rect::area(0.0, 0.5, 0.5, 1.0)],
            '▗' => smallvec![Rect::area(0.5, 0.5, 1.0, 1.0)],
            '▘' => smallvec![Rect::area(0.0, 0.0, 0.5, 0.5)],
            '▝' => smallvec![Rect::area(0.5, 0.0, 1.0, 0.5)],
            '▙' => smallvec![
                Rect::area(0.0, 0.0, 0.5, 1.0),
                Rect::area(0.5, 0.5, 1.0, 1.0)
            ],
            '▚' => smallvec![
                Rect::area(0.0, 0.0, 0.5, 0.5),
                Rect::area(0.5, 0.5, 1.0, 1.0)
            ],
            '▛' => smallvec![
                Rect::area(0.0, 0.0, 1.0, 0.5),
                Rect::area(0.0, 0.5, 0.5, 1.0)
            ],
            '▜' => smallvec![
                Rect::area(0.0, 0.0, 1.0, 0.5),
                Rect::area(0.5, 0.5, 1.0, 1.0)
            ],
            '▞' => smallvec![
                Rect::area(0.5, 0.0, 1.0, 0.5),
                Rect::area(0.0, 0.5, 0.5, 1.0)
            ],
            '▟' => smallvec![
                Rect::area(0.5, 0.0, 1.0, 0.5),
                Rect::area(0.0, 0.5, 1.0, 1.0)
            ],
            _ => return None,
        })
    }

    pub fn rects(c: char) -> Option<Rects> {
        if !('\u{2500}'..='\u{259f}').contains(&c) {
            return None;
        }
        if let Some(arms) = arms(c) {
            return Some(line_rects(arms));
        }
        block_rects(c)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn cell() -> Bounds<Pixels> {
            Bounds::new(point(px(100.0), px(200.0)), size(px(8.0), px(20.0)))
        }

        #[test]
        fn a_tiny_width_fits_min_cols_and_two_rows() {
            use super::super::{MIN_COLS, fit_grid};
            let tiny = size(px(5.0), px(5.0));
            assert_eq!(
                fit_grid(tiny, px(4.0), px(8.0), px(16.0)),
                (usize::from(MIN_COLS), 2)
            );
            let roomy = size(px(808.0), px(400.0));
            assert_eq!(fit_grid(roomy, px(4.0), px(8.0), px(16.0)), (100, 24));
        }

        #[test]
        fn vertical_line_spans_full_cell_height() {
            let rects = rects('│').unwrap();
            let top = rects
                .iter()
                .map(|r| r.place(cell()).origin.y)
                .fold(f32::MAX, |a, b| a.min(f32::from(b)));
            let bottom = rects
                .iter()
                .map(|r| r.place(cell()).bottom())
                .fold(0.0f32, |a, b| a.max(f32::from(b)));
            assert_eq!(top, 200.0);
            assert_eq!(bottom, 220.0);
        }

        #[test]
        fn cross_has_four_arms() {
            assert_eq!(rects('┼').unwrap().len(), 4);
            assert_eq!(rects('╬').unwrap().len(), 8);
            assert_eq!(rects('─').unwrap().len(), 2);
        }

        #[test]
        fn blocks() {
            let full = rects('█').unwrap()[0].place(cell());
            assert_eq!(full, cell());
            let lower = rects('▄').unwrap()[0].place(cell());
            assert_eq!(f32::from(lower.origin.y), 210.0);
            assert_eq!(
                f32::from(rects('▏').unwrap()[0].place(cell()).size.width),
                1.0
            );
            assert_eq!(
                f32::from(rects('▉').unwrap()[0].place(cell()).size.width),
                7.0
            );
        }

        #[test]
        fn highlight_precedence() {
            use super::super::{Highlight, cell_highlight};
            assert_eq!(cell_highlight(true, true, true), Highlight::Selection);
            assert_eq!(cell_highlight(false, true, true), Highlight::FocusedMatch);
            assert_eq!(cell_highlight(false, true, false), Highlight::Match);
            assert_eq!(cell_highlight(false, false, false), Highlight::None);
        }

        #[test]
        fn other_chars_are_text() {
            assert!(rects('a').is_none());
            assert!(rects('░').is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size};

    use super::{MIN_COLS, fit_grid};

    /// The padding comes off both sides of each axis: 816 - 2 × 8 is 800
    /// wide, 100 cells of 8, where once would leave 101.
    #[test]
    fn fit_grid_takes_the_padding_off_both_sides() {
        assert_eq!(
            fit_grid(size(px(816.0), px(416.0)), px(8.0), px(8.0), px(16.0)),
            (100, 25)
        );
        assert_eq!(
            fit_grid(size(px(800.0), px(400.0)), px(0.0), px(8.0), px(16.0)),
            (100, 25)
        );
    }

    /// Only whole cells count: a part of a cell or a line is dropped.
    #[test]
    fn fit_grid_rounds_down() {
        let fit = |width: f32, height: f32| {
            fit_grid(size(px(width), px(height)), px(4.0), px(8.0), px(16.0))
        };
        // 807 / 8 = 100.875 and 399 / 16 = 24.94.
        assert_eq!(fit(815.0, 407.0), (100, 24));
        // 799 / 8 = 99.875 and 384 / 16 = 24 exactly.
        assert_eq!(fit(807.0, 392.0), (99, 24));
        // A fractional cell width: 100 / 8.4 = 11.9.
        assert_eq!(
            fit_grid(size(px(100.0), px(100.0)), px(0.0), px(8.4), px(16.0)),
            (11, 6)
        );
    }

    /// No grid is narrower than `MIN_COLS` or shorter than 2 rows, also
    /// when the padding leaves nothing, or less than nothing.
    #[test]
    fn fit_grid_keeps_min_cols_and_two_rows() {
        let fit = |width: f32, height: f32, padding: f32| {
            fit_grid(size(px(width), px(height)), px(padding), px(8.0), px(16.0))
        };
        let floor = (usize::from(MIN_COLS), 2);
        // 5 columns and 0 rows fit.
        assert_eq!(fit(48.0, 23.0, 4.0), floor);
        // Exactly one row fits: still two.
        assert_eq!(fit(800.0, 24.0, 4.0), (99, 2));
        // Padding wider than the size.
        assert_eq!(fit(10.0, 10.0, 20.0), floor);
        assert_eq!(fit(0.0, 0.0, 0.0), floor);
        // Exactly `MIN_COLS` and 3 rows fit: kept as they are.
        assert_eq!(
            fit(f32::from(MIN_COLS) * 8.0, 48.0, 0.0),
            (usize::from(MIN_COLS), 3)
        );
    }
}
