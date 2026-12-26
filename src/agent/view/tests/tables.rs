//! A table's copy buttons and the two palette commands in a GPUI test
//! window (OpenSpec changes `agents-table-copy`, tasks 2.1 and 4.1, and
//! `agents-table-copy-below`): presses through the window's own dispatch,
//! the clipboard read back, and where the buttons sit under the table the
//! conversation measures.

use super::*;
use crate::actions::{CopyLastTableHtml, CopyLastTableMarkdown};
use crate::agent::test_support::agent;

/// The spec's table.
const NAME_SIZE: &str = "| name | size |\n| :--- | ---: |\n| **a** | 1 |\n";

/// A ready zone with a user message (entry 1) and an agent reply (entry 2)
/// of `reply`.
fn conversation(f: &mut Fixture, reply: &str) {
    f.feed(&[ready(), added(1, user("hello there")), added(2, agent(reply)), ended(StopReason::EndTurn)]);
}

/// What the clipboard holds as text, and how many entries it holds.
fn clipboard(f: &mut Fixture) -> Option<(String, usize)> {
    f.cx.read_from_clipboard().map(|item| (item.text().unwrap_or_default(), item.entries().len()))
}

fn text(f: &mut Fixture) -> Option<String> {
    clipboard(f).map(|(text, _)| text)
}

fn fill(f: &mut Fixture, with: &str) {
    f.cx.write_to_clipboard(ClipboardItem::new_string(with.into()));
}

/// The spec's "Markdown" and "HTML": each button puts the whole table on
/// the clipboard as plain text, and nothing else.
#[test]
fn each_button_puts_the_whole_table_on_the_clipboard_as_text() {
    let mut f = Fixture::new();
    conversation(&mut f, NAME_SIZE);
    f.press("copy-table-md:2.0.0");
    assert_eq!(clipboard(&mut f), Some((NAME_SIZE.to_string(), 1)), "one plain text entry");
    f.press("copy-table-html:2.0.0");
    let (html, entries) = clipboard(&mut f).expect("copied");
    assert_eq!(entries, 1, "one plain text entry");
    assert_eq!(
        html,
        "<table>\n<thead>\n<tr><th>name</th><th>size</th></tr>\n</thead>\n<tbody>\n<tr><td><strong>a</strong></td><td>1</td></tr>\n</tbody>\n</table>\n"
    );
}

/// A press moves focus nowhere, and, being a press that starts no
/// selection, clears the conversation's, as a press on a code block's copy
/// button does (the zone's press rule, `agents-chat-selection`).
#[test]
fn a_press_leaves_focus_and_clears_the_selection_as_a_code_blocks_does() {
    let mut f = Fixture::new();
    conversation(&mut f, &format!("Intro words.\n\n{NAME_SIZE}\n```\ncode\n```\n\nTail words."));
    let selected = |f: &mut Fixture| f.zone.agent.read_with(f.cx, |agent, _| agent.model().selection_text(Which::Main));
    let prompt = f.prompt_handle();
    for (button, copied) in [("copy-table-md:2.1.0", Some(NAME_SIZE)), ("copy-code:2.2.0", None)] {
        f.focus(&prompt);
        // A drag from the intro to the tail selects across the table.
        let (from, to) = (f.hit_or_panic("text:2.0.0"), f.hit_or_panic("text:2.3.0"));
        f.cx.simulate_mouse_move(from, None, Modifiers::none());
        f.cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
        f.cx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), Modifiers::none());
        f.cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
        f.settle();
        assert!(selected(&mut f).is_some_and(|text| text.contains("Tail")), "{button}: something is selected first");
        f.press(button);
        assert!(f.focused().is_some_and(|handle| handle == prompt), "{button}: the press moved focus");
        assert_eq!(selected(&mut f), None, "{button}: the press cleared the selection");
        if let Some(copied) = copied {
            assert_eq!(text(&mut f).as_deref(), Some(copied));
        }
    }
}

/// The spec's "Two tables" and "A table in a quote".
#[test]
fn the_second_table_and_a_quoted_one_are_copied_alone() {
    let mut f = Fixture::new();
    conversation(&mut f, "| a |\n| - |\n| 1 |\n\nBetween.\n\n| b | c |\n| - | - |\n| 2 | 3 |\n\n> | q |\n> | :-: |\n> | 4 |\n");
    f.press("copy-table-md:2.2.0");
    assert_eq!(text(&mut f).as_deref(), Some("| b | c |\n| --- | --- |\n| 2 | 3 |\n"));
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| a |\n| --- |\n| 1 |\n"));
    f.press("copy-table-md:2.3.0");
    assert_eq!(text(&mut f).as_deref(), Some("| q |\n| :---: |\n| 4 |\n"), "no `>` in front of the rows");
    f.press("copy-table-html:2.3.0");
    let html = text(&mut f).expect("copied");
    assert!(html.contains("<th>q</th>") && !html.contains("&gt;") && !html.contains("blockquote"), "{html}");
}

/// A table in a list item and one in a thought.
#[test]
fn a_table_in_a_list_and_one_in_a_thought_are_copied_too() {
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, Entry::Thought { text: "Why:\n\n| t |\n| - |\n| 1 |\n\n| u |\n| - |\n| 2 |\n".into() }),
        added(3, agent("- item\n\n  | l |\n  | - |\n  | 3 |\n")),
        ended(StopReason::EndTurn),
    ]);
    f.cx.dispatch_action(ToggleAgentThoughts);
    f.settle();
    f.press("copy-table-md:3.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| l |\n| --- |\n| 3 |\n"));
    f.press("copy-table-md:2.2.0");
    assert_eq!(text(&mut f).as_deref(), Some("| u |\n| --- |\n| 2 |\n"), "the thought's second table");
    f.press("copy-table-html:2.1.0");
    assert!(text(&mut f).is_some_and(|html| html.contains("<th>t</th>")), "the thought's first table");
}

/// The spec's "A long table" and "A long table's last part": one table of
/// 1,000 rows, its buttons once, under its last part, however the view is
/// scrolled; a press there copies every row, not the last part's.
#[test]
fn a_long_table_has_its_buttons_once_at_its_end_and_is_copied_whole() {
    let mut f = Fixture::new();
    let mut table = String::from("| a | b |\n| - | - |\n");
    for n in 0..1000 {
        table.push_str(&format!("| r{n} | c{n} |\n"));
    }
    conversation(&mut f, &table);
    // The message is its first part's table pieces, one item each.
    let pieces = f.zone.agent.read_with(f.cx, |agent, _| agent.model().part_places(EntryId(2)).len());
    assert_eq!(pieces, 1000_usize.div_ceil(crate::agent::markdown::TABLE_ROWS));
    let mut with_buttons = Vec::new();
    for ix in 1..=pieces {
        f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.reveal(ix, cx)));
        f.settle();
        if f.hit_names().iter().any(|name| name == "copy-table-md:2.0.0") {
            with_buttons.push(ix);
        }
    }
    assert_eq!(with_buttons, [pieces], "the last piece alone has the buttons");
    // The buttons are under the last piece's rows, at the end.
    f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
    f.settle();
    f.press("copy-table-html:2.0.0");
    let html = text(&mut f).expect("copied");
    assert_eq!(html.matches("<table>").count(), 1);
    assert_eq!(html.matches("<tr>").count(), 1001, "the header and every row");
    assert!(html.contains("<tr><td>r0</td><td>c0</td></tr>"), "the first rows, which the last part doesn't draw");
    assert!(html.contains("<tr><td>r999</td><td>c999</td></tr>"));
    f.press("copy-table-md:2.0.0");
    let markdown = text(&mut f).expect("copied");
    assert_eq!(markdown.lines().count(), 1002);
    assert!(markdown.starts_with("| a | b |\n| --- | --- |\n| r0 | c0 |\n"));
}

/// A long table's pointer targets name the table by its group, and a table
/// before it in the same message is the group before's.
#[test]
fn a_long_tables_buttons_and_an_earlier_tables_are_named_by_their_groups() {
    let mut f = Fixture::new();
    let mut long = String::from("| a |\n| - |\n");
    for n in 0..120 {
        long.push_str(&format!("| r{n} |\n"));
    }
    conversation(&mut f, &format!("| z |\n| - |\n| 9 |\n\nBetween.\n\n{long}"));
    let pieces = f.zone.agent.read_with(f.cx, |agent, _| agent.model().part_places(EntryId(2)).len());
    assert_eq!(pieces, 2 + 3, "the small table, the paragraph, three pieces");
    f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.reveal(1, cx)));
    f.settle();
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| z |\n| --- |\n| 9 |\n"), "the table before the long one");
    f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
    f.settle();
    let names = f.hit_names();
    assert_eq!(names.iter().filter(|name| name.starts_with("copy-table-md:")).collect::<Vec<_>>(), ["copy-table-md:2.2.0"], "{names:?}");
    f.press("copy-table-md:2.2.0");
    let markdown = text(&mut f).expect("copied");
    assert_eq!(markdown.lines().count(), 122, "the long table whole, from its last piece's button");
    assert!(markdown.contains("| r0 |") && markdown.contains("| r119 |"));
}

/// The spec's "A streaming table": the buttons are under the last row
/// drawn, whole while the table is whole, then on whichever piece is last,
/// and a press copies every row that has come.
#[test]
fn a_streaming_tables_buttons_stay_under_the_last_row_drawn() {
    let mut f = Fixture::new();
    let rows = |from: usize, to: usize| (from..to).map(|n| format!("| r{n} |\n")).collect::<String>();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, agent(&format!("| a |\n| - |\n{}", rows(0, 30))))]);
    let after = |f: &mut Fixture| -> (usize, gpui::Bounds<Pixels>, gpui::Bounds<Pixels>) {
        let pieces = f.zone.agent.read_with(f.cx, |agent, _| agent.model().part_places(EntryId(2)).len());
        f.view.update(f.cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
        f.settle();
        let frame = f.cx.debug_bounds("response-table-frame 0.0").expect("the last piece's frame");
        f.record_hits();
        let buttons = f.cx.update(|window, cx| brindle_ui::hit_targets(window, cx)).into_iter().find(|record| record.name == "copy-table-md:2.0.0");
        (pieces, frame, buttons.expect("the buttons are drawn").bounds)
    };
    let (pieces, frame, buttons) = after(&mut f);
    assert_eq!(pieces, 1);
    assert!(buttons.top() >= frame.bottom() && buttons.top() - frame.bottom() < px(12.), "under the last row: {buttons:?} {frame:?}");
    for (from, to, expected) in [(30, 70, 2), (70, 160, 4)] {
        f.feed(&[Event::Appended { id: EntryId(2), text: rows(from, to) }]);
        let (pieces, frame, buttons) = after(&mut f);
        assert_eq!(pieces, expected, "rows to {to}");
        assert!(buttons.top() >= frame.bottom() && buttons.top() - frame.bottom() < px(12.), "under the last row of {to}: {buttons:?} {frame:?}");
    }
    f.press("copy-table-md:2.0.0");
    let markdown = text(&mut f).expect("copied");
    assert!(markdown.contains("| r0 |") && markdown.lines().last().is_some_and(|line| line.starts_with("| r")), "{markdown}");
}

/// A table still streaming is copied as far as it has come; the buttons
/// take the next chunk's text.
#[test]
fn a_table_still_streaming_is_copied_as_far_as_it_has_come() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, agent("| a | b |\n| - | - |\n| 1 | 2 |\n| 3"))]);
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 |  |\n"));
    f.feed(&[Event::Appended { id: EntryId(2), text: " | 4 |\n| 5 | 6 |\n".into() }]);
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |\n"));
}

/// The spec's "A table still streaming": rows that came within a frame of
/// the last draw are in the entry's text but not yet drawn, and the
/// buttons and the palette commands copy them too, every row so far.
#[test]
fn rows_that_came_within_a_frame_are_copied_before_they_are_drawn() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, agent("Rows:\n\n| a | b |\n| - | - |\n| 1 | 2 |\n"))]);
    let executor = f.cx.executor();
    executor.advance_clock(crate::zone_feed::pace::FRAME);
    // The first chunk after a quiet frame is drawn at once; the second,
    // within its frame, waits for the frame's end.
    f.zone.feed(&[Event::Appended { id: EntryId(2), text: "| 3 | 4 |\n".into() }]);
    executor.run_until_parked();
    f.zone.feed(&[Event::Appended { id: EntryId(2), text: "| 5 | 6 |\n".into() }]);
    executor.run_until_parked();
    assert!(f.zone.agent.read_with(f.cx, |agent, _| agent.model().draw_left()), "the last chunk is not drawn yet");
    let all = "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |\n";
    fill(&mut f, "before");
    f.cx.dispatch_action(CopyLastTableMarkdown);
    assert_eq!(text(&mut f).as_deref(), Some(all), "the palette command");
    fill(&mut f, "before");
    f.press("copy-table-md:2.1.0");
    assert_eq!(text(&mut f).as_deref(), Some(all), "the button");
    fill(&mut f, "before");
    f.press("copy-table-html:2.1.0");
    assert!(text(&mut f).is_some_and(|html| html.contains("<td>5</td>")), "the HTML button");
}

/// Find belongs to the terminal's view: with a table on screen in an agent
/// zone the action finds nothing to do, draws no bar, and leaves the
/// buttons and the clipboard as they were.
#[test]
fn find_with_a_table_on_screen_changes_nothing() {
    let mut f = Fixture::new();
    conversation(&mut f, NAME_SIZE);
    let before = f.hit_names();
    fill(&mut f, "before");
    f.cx.dispatch_action(crate::actions::Find);
    f.settle();
    assert_eq!(f.hit_names(), before);
    assert_eq!(text(&mut f).as_deref(), Some("before"));
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some(NAME_SIZE));
}

/// Hostile cells through the whole path: the HTML on the clipboard holds
/// no element the spec doesn't list.
#[test]
fn hostile_cells_reach_the_clipboard_as_text() {
    let mut f = Fixture::new();
    conversation(
        &mut f,
        "| <script>x</script> | [x](javascript:alert(1)) |\n| - | - |\n| <img src=x onerror=y> | [ok](https://e.example/?a=1&b=2) |\n",
    );
    f.press("copy-table-html:2.0.0");
    let html = text(&mut f).expect("copied");
    assert!(!html.contains("<script") && !html.contains("<img") && !html.contains("javascript"), "{html}");
    assert!(html.contains("&lt;script&gt;x&lt;/script&gt;"), "{html}");
    assert!(html.contains("<a href=\"https://e.example/?a=1&amp;b=2\">ok</a>"), "{html}");
}

/// The spec's "From the palette": Copy Last Table as Markdown copies the
/// last message's last table, as its button does; with no table the
/// clipboard stays.
#[test]
fn the_palette_commands_copy_the_last_table_and_otherwise_leave_the_clipboard() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("hi")), added(2, agent("No table here."))]);
    fill(&mut f, "before");
    f.cx.dispatch_action(CopyLastTableMarkdown);
    f.cx.dispatch_action(CopyLastTableHtml);
    assert_eq!(text(&mut f).as_deref(), Some("before"), "untouched");
    f.feed(&[
        added(3, agent("| a |\n| - |\n| 1 |\n\n| b |\n| :- |\n| 2 |\n")),
        added(4, Entry::Thought { text: "| t |\n| - |\n| 9 |\n".into() }),
        ended(StopReason::EndTurn),
    ]);
    f.cx.dispatch_action(CopyLastTableMarkdown);
    assert_eq!(clipboard(&mut f), Some(("| b |\n| :--- |\n| 2 |\n".to_string(), 1)), "the second table, the thought skipped");
    f.cx.dispatch_action(CopyLastTableHtml);
    assert_eq!(
        text(&mut f).as_deref(),
        Some("<table>\n<thead>\n<tr><th>b</th></tr>\n</thead>\n<tbody>\n<tr><td>2</td></tr>\n</tbody>\n</table>\n")
    );
    f.feed(&[added(5, agent("plain again"))]);
    fill(&mut f, "before");
    f.cx.dispatch_action(CopyLastTableMarkdown);
    assert_eq!(text(&mut f).as_deref(), Some("| b |\n| :--- |\n| 2 |\n"), "the latest message that has one");
}

/// The frame holds only the table, and the buttons lie under it, inside
/// the part, their text at the frame's left edge (the `ui` test
/// `without_an_owner_a_table_has_no_buttons_and_is_unchanged` compares with
/// a table drawn with no owner).
#[test]
fn the_buttons_sit_under_the_frame_inside_the_part() {
    let mut f = Fixture::new();
    conversation(&mut f, NAME_SIZE);
    let frame = f.cx.debug_bounds("response-table-frame 0.0").expect("a frame");
    let cell = f.cx.debug_bounds("response-cell 0,0").expect("the head's first cell");
    let part = f.cx.debug_bounds("agent-part 2-0").expect("the part");
    assert!(f.cx.debug_bounds("response-table-header").is_none(), "no row above the head");
    assert!((cell.top() - frame.top()).abs() <= px(1.5), "the head is the frame's first row: {cell:?} in {frame:?}");
    f.record_hits();
    let hits = f.cx.update(|window, cx| brindle_ui::hit_targets(window, cx));
    for name in ["copy-table-md:2.0.0", "copy-table-html:2.0.0"] {
        let button = hits.iter().find(|record| record.name == name).expect(name).bounds;
        assert!(button.top() >= frame.bottom(), "{name} is under the frame: {button:?} {frame:?}");
        assert!(part.bottom() >= button.bottom(), "{name} is inside the part: {part:?} {button:?}");
    }
    let markdown = hits.iter().find(|record| record.name == "copy-table-md:2.0.0").expect("markdown").bounds;
    assert!((markdown.left() - frame.left()).abs() <= px(0.5), "its text at the frame's left edge: {markdown:?} {frame:?}");
}

/// A table in a quote and one in a list keep their buttons, under their own
/// frames, at the frames' left edges, inside the quote's bar and the list's
/// indent.
#[test]
fn a_nested_tables_buttons_sit_under_its_own_frame() {
    let mut f = Fixture::new();
    conversation(&mut f, "> Quoted:\n>\n> | q |\n> | - |\n> | 4 |\n");
    let frame = f.cx.debug_bounds("response-table-frame 0.0").expect("the quoted table's frame");
    f.record_hits();
    let hits = f.cx.update(|window, cx| brindle_ui::hit_targets(window, cx));
    let markdown = hits.iter().find(|record| record.name == "copy-table-md:2.0.0").expect("the quoted table's button").bounds;
    assert!(markdown.top() >= frame.bottom(), "{markdown:?} under {frame:?}");
    assert!((markdown.left() - frame.left()).abs() <= px(0.5), "{markdown:?} against {frame:?}");
    f.press("copy-table-md:2.0.0");
    assert_eq!(text(&mut f).as_deref(), Some("| q |\n| --- |\n| 4 |\n"), "no `>` in front of the rows");
    let mut f = Fixture::new();
    conversation(&mut f, "- item\n\n  | l |\n  | - |\n  | 3 |\n");
    let frame = f.cx.debug_bounds("response-table-frame 0.0").expect("the listed table's frame");
    f.record_hits();
    let hits = f.cx.update(|window, cx| brindle_ui::hit_targets(window, cx));
    let markdown = hits.iter().find(|record| record.name == "copy-table-md:2.0.0").expect("the listed table's button").bounds;
    assert!(markdown.top() >= frame.bottom() && (markdown.left() - frame.left()).abs() <= px(0.5), "{markdown:?} against {frame:?}");
}

/// Streaming rows into a table the view is reading back in keeps the rows
/// in view where they were, as a growing fence does.
#[test]
fn rows_streaming_into_a_table_being_read_keep_the_view_put() {
    let mut app = app();
    let mut zone = Zone::new(None, &mut app);
    let agent_model = zone.agent.clone();
    let (host, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|cx| AgentView::new(agent_model, Theme::default(), None, window, cx));
        SplitHost { view, split: false }
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    let rows = |from: usize, to: usize| (from..to).map(|n| format!("| r{n} | c{n} |\n")).collect::<String>();
    // Three pieces of 50 rows at most: the last has room for the rows
    // that follow.
    zone.feed(&[ready(), added(1, user("go")), added(2, agent(&format!("| a | b |\n| - | - |\n{}", rows(0, 140)))), ended(StopReason::EndTurn)]);
    settle(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    let last = view.read_with(cx, |view, cx| view.agent.read(cx).model().blocks().len() - 1);
    let mut top = None;
    for _ in 0..10 {
        view.update(cx, |view, cx| view.page(PageDirection::Up, cx));
        cx.run_until_parked();
        let at = view.read_with(cx, |view, cx| view.scroller.read(cx).scroll_top());
        if at.item_ix == last && at.offset_in_item > px(0.) {
            top = Some(at);
            break;
        }
    }
    assert!(top.is_some(), "the table's last piece's middle never reached the top");
    let (ix, before, _) = top_item(&view, cx);
    zone.feed(&[Event::Appended { id: EntryId(2), text: rows(140, 148) }]);
    settle(cx);
    let (after_ix, after, _) = top_item(&view, cx);
    assert_eq!((after_ix, after.top()), (ix, before.top()), "the rows in view stayed put");
    assert!(after.size.height > before.size.height, "the piece grew");
}

/// Following the end while a table streams in: the view stays at the end
/// and the last row stays in view, however many pieces the table becomes.
#[test]
fn a_streaming_table_is_followed_to_its_last_row() {
    let mut f = Fixture::new();
    let rows = |from: usize, to: usize| (from..to).map(|n| format!("| r{n} | c{n} |\n")).collect::<String>();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, agent(&format!("| a | b |\n| - | - |\n{}", rows(0, 30))))]);
    let follow = |f: &mut Fixture| f.view.read_with(f.cx, |view, cx| view.scroller.read(cx).follow());
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd);
    for (from, to) in [(30, 70), (70, 160), (160, 330)] {
        f.feed(&[Event::Appended { id: EntryId(2), text: rows(from, to) }]);
        assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd, "rows {from} to {to}");
        let viewport = f.cx.debug_bounds("message-scroller").expect("drawn");
        let last = f.zone.agent.read_with(f.cx, |agent, _| agent.model().part_places(EntryId(2)).len()) - 1;
        let selector: &'static str = Box::leak(format!("agent-part 2-{last}").into_boxed_str());
        let part = f.cx.debug_bounds(selector).expect("the last piece is drawn");
        assert!(part.bottom() <= viewport.bottom() + px(1.), "the last row is below the view: {part:?} {viewport:?}");
        assert!(part.bottom() > viewport.bottom() - px(120.), "the end isn't at the bottom: {part:?} {viewport:?}");
    }
    f.feed(&[ended(StopReason::EndTurn)]);
    assert_eq!(follow(&mut f), brindle_ui::Follow::AtEnd);
}
