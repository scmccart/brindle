//! What highlighting costs a zone, and what it holds, by counts (OpenSpec
//! change `agents-code-highlighting`, design decisions 4, 5 and 10): the
//! spans a redraw is handed, the rows rebuilt on the UI thread, the jobs run
//! for code that doesn't fit, and the texts held for sheets that closed. Jobs
//! run on the test executor and their clock stands still, so nothing here
//! goes by time.

use std::sync::Arc;

use brindle_ui::{CodeHighlight, CodeToken};

use super::background::child_named;
use super::highlight::{conversation, edit, fixture, meter};
use super::*;
use crate::actions::{AgentBackToMain, AgentNextSubagent};
use crate::agent::highlight::cache::MAX_KEYS;
use crate::agent::highlight::drawn::DRAWN_SPANS;
use crate::agent::test_support::agent;
use crate::agent::transcript::{Ask, ChildState, DiffLine, FileChange, FileOp, Hunk, ThreadId, ToolItem, ToolKind, ToolStatus};

/// More one-line fences than a cache takes in.
fn too_many_fences() -> String {
    "```rust\nfn a() {}\n```\n\n".repeat(MAX_KEYS + 100)
}

/// Lines of `<a<a<a`, a span for each byte or two, to about 20 KB: as many
/// spans as one text may have, in five rows.
fn dense() -> String {
    let line = "<a".repeat(2_000);
    format!("{line}\n").repeat(5)
}

/// One list, a block drawn whole, whose `count` items are each a dense fence.
fn dense_list(count: usize) -> String {
    let fence: String = dense().lines().map(|line| format!("  {line}\n")).collect();
    format!("- item\n\n  ```html\n{fence}  ```\n\n").repeat(count)
}

fn coloured(light: &Option<CodeHighlight>) -> bool {
    light.as_ref().is_some_and(|light| !light.spans().is_empty())
}

/// The highlight of each code block list `which` draws, in order.
fn lights(f: &mut Fixture, which: Which) -> Vec<Option<CodeHighlight>> {
    f.view.read_with(f.cx, |view, cx| {
        let agent = view.agent.read(cx);
        let blocks = agent.model().blocks_of(which).iter();
        blocks.flat_map(|block| view.block_lights(which, block, cx).codes.into_iter().flat_map(|codes| codes.to_vec())).collect()
    })
}

/// A frame drawn now: the spans it was handed.
fn drawn_spans(f: &mut Fixture) -> usize {
    f.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    f.view.read_with(f.cx, |view, _| view.drawn_spans())
}

fn jobs(f: &mut Fixture) -> usize {
    meter(f.cx).0.len()
}

/// Shows subagent `thread`, the next in line, whose conversation is `entries`.
fn show_subagent(f: &mut Fixture, thread: u32, entries: &[Event]) {
    f.cx.dispatch_action(AgentNextSubagent);
    f.settle();
    let watch = f.zone.last_request();
    f.zone.sink.thread_page(watch, ThreadId(thread), entries.iter().map(Event::to_value).collect(), Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    f.settle();
}

/// Review S1: a subagent's code is in view while its conversation shows, so
/// a cache full of the main conversation's makes room for it.
#[test]
fn a_subagents_code_is_coloured_though_the_main_conversation_fills_the_cache() {
    let mut f = fixture();
    conversation(&mut f, &too_many_fences());
    f.feed(&[child_named(1, "explore", ChildState::Running)]);
    show_subagent(&mut f, 1, &[added(1, agent("```rust\nfn main() {}\n```"))]);
    let shown = lights(&mut f, Which::Subagent);
    assert_eq!(shown.len(), 1);
    assert!(coloured(&shown[0]), "the subagent's fence");
    // Back in the main conversation, what is in view there is shown again.
    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    assert!(coloured(lights(&mut f, Which::Main).last().unwrap()), "the end of the main conversation");
}

/// Review S1: code that appears in a block already in view, by its fence's
/// word being completed, is shown at once: no scroll is needed.
#[test]
fn code_that_appears_in_place_is_coloured_though_the_cache_is_full() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, agent(&too_many_fences())), added(3, agent("```rus"))]);
    f.feed(&[Event::Appended { id: EntryId(3), text: "t\nfn a() {}\n".into() }]);
    assert!(coloured(lights(&mut f, Which::Main).last().unwrap()), "the fence that was completed");
}

/// Review S2: one block may hold many fences, each with as many spans as a
/// text may have; a redraw is handed a bounded number of them in all.
#[test]
fn a_redraw_is_handed_a_bounded_number_of_spans_whatever_the_fences() {
    let mut f = fixture();
    conversation(&mut f, &dense_list(12));
    let spans = drawn_spans(&mut f);
    assert!(spans > 0, "what fits is coloured");
    assert!(spans <= DRAWN_SPANS, "{spans} spans, {} runs", 2 * spans + 12);
    // Many blocks in view are bounded together, as one with many fences is.
    let mut f = fixture();
    conversation(&mut f, &format!("```html\n{}```\n\n", dense()).repeat(12));
    let spans = drawn_spans(&mut f);
    assert!(spans > 0 && spans <= DRAWN_SPANS, "{spans} spans");
}

/// Review S2: of shown code that doesn't fit the cache, what came first stays
/// and the rest is left plain: noting it again, as a scroll does, runs no job.
#[test]
fn shown_code_that_does_not_fit_is_not_tokenized_again_and_again() {
    let mut f = fixture();
    conversation(&mut f, &dense_list(40));
    let after = |f: &mut Fixture| {
        let count = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().item_count());
        f.view.update(f.cx, |view, cx| view.highlight_view(Which::Main, 0..count, cx));
        f.settle();
        jobs(f)
    };
    // What was put out before it was read is read once more at most.
    let settled = (0..4).map(|_| after(&mut f)).last().unwrap();
    let held = lights(&mut f, Which::Main).iter().filter(|light| coloured(light)).count();
    for _ in 0..5 {
        assert_eq!(after(&mut f), settled, "no job for what doesn't fit");
    }
    assert_eq!(lights(&mut f, Which::Main).iter().filter(|light| coloured(light)).count(), held, "and nothing coloured goes plain");
}

/// A call that changes `rows` lines of `path`.
fn long_edit(call: &str, path: &str, rows: usize) -> Entry {
    let lines = (0..rows).map(|n| DiffLine::Added(format!("let a{n} = {n};"))).collect();
    let change = FileChange { op: FileOp::Modify, path: path.into(), hunks: vec![Hunk { old_start: 1, new_start: 1, lines }], omitted: 0 };
    call_with(call, &format!("Edit {path}"), ToolKind::Edit, ToolStatus::Completed, vec![ToolItem::Diff(change)])
}

fn open_tool(f: &mut Fixture, entry: u64) {
    f.cx.update(|window, cx| f.view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Tool { entry: EntryId(entry) }, window, cx)));
    f.settle();
}

fn close(f: &mut Fixture) {
    f.cx.update(|window, cx| f.view.update(cx, |view, cx| view.close_sheet(window, cx)));
    f.settle();
}

/// Review S3: a sheet that closes takes its file change with it, and a job
/// for other code rebuilds no row of one.
#[test]
fn a_closed_sheets_change_is_forgotten_and_a_stream_rebuilds_no_rows() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working()]);
    for n in 0..6 {
        f.feed(&[added(2 + n, long_edit(&format!("call_{n}"), &format!("/p/{n}.rs"), 200))]);
    }
    f.feed(&[added(8, agent("```rust\nfn a() {}\n"))]);
    for n in 0..6 {
        open_tool(&mut f, 2 + n);
        assert!(f.view.read_with(f.cx, |view, _| view.rows_rebuilt()) > 0, "the open sheet's rows are built");
        close(&mut f);
    }
    assert_eq!(f.view.read_with(f.cx, |view, _| view.highlighting_len()), 1, "the fence alone: nothing kept for closed sheets");
    let before = f.view.read_with(f.cx, |view, _| view.rows_rebuilt());
    for n in 0..10 {
        f.feed(&[Event::Appended { id: EntryId(8), text: format!("fn b{n}() {{}}\n") }]);
    }
    assert_eq!(f.view.read_with(f.cx, |view, _| view.rows_rebuilt()) - before, 0, "rows rebuilt by ten chunks of another block");
    // Nor does a stream rebuild the rows of a sheet that is open beside it.
    open_tool(&mut f, 2);
    let before = f.view.read_with(f.cx, |view, _| view.rows_rebuilt());
    for n in 0..10 {
        f.feed(&[Event::Appended { id: EntryId(8), text: format!("fn c{n}() {{}}\n") }]);
    }
    assert_eq!(f.view.read_with(f.cx, |view, _| view.rows_rebuilt()) - before, 0, "nor by ten chunks beside an open sheet");
}

/// Subagent `thread`'s request `entry` to change `/p/main.rs`.
fn ask_to_edit(thread: u32, entry: u64, old: &str, new: &str) -> Event {
    Event::Asked(Box::new(Ask {
        thread: ThreadId(thread),
        entry: EntryId(entry),
        request: permission(),
        call: Some(edit("/p/main.rs", old, new)),
    }))
}

/// The text of each word drawn as a keyword in each row of subagent
/// `thread`'s request in the main conversation; `None` while it is plain.
fn ask_rows(f: &mut Fixture, thread: u32) -> Option<Vec<(String, bool)>> {
    f.view.read_with(f.cx, |view, cx| {
        let model = view.agent.read(cx).model();
        let row = model.ask_rows().iter().find(|row| row.thread == ThreadId(thread))?;
        let rows: Arc<[Option<CodeHighlight>]> = view.ask_lights(row).into_iter().find_map(|part| match part {
            highlights::PartLights::Diff(rows) => Some(rows),
            highlights::PartLights::Plain | highlights::PartLights::Text(_) => None,
        })?;
        let row = |light: &CodeHighlight| (light.text().to_string(), light.spans().iter().any(|(_, token)| *token == CodeToken::Keyword));
        Some(rows.iter().flatten().map(row).collect())
    })
}

/// Review S4, the spec's "In a permission request" for a subagent's: its
/// request in the main conversation is highlighted, under keys of its own, so
/// two subagents' requests with one entry number, and an entry of the main
/// conversation with that number, share nothing; and it is forgotten with its
/// answer.
#[test]
fn a_subagents_request_is_highlighted_under_keys_of_its_own() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, agent("```rust\nfn main() {}\n```"))]);
    f.feed(&[child_named(1, "one", ChildState::Blocked), child_named(2, "two", ChildState::Blocked)]);
    f.feed(&[ask_to_edit(1, 2, "let a = 1;", "let a = 2;"), ask_to_edit(2, 2, "let b = 1;", "let b = 2;")]);
    let rows = |old: &str, new: &str| Some(vec![(old.to_string(), true), (new.to_string(), true)]);
    assert_eq!(ask_rows(&mut f, 1), rows("let a = 1;", "let a = 2;"));
    assert_eq!(ask_rows(&mut f, 2), rows("let b = 1;", "let b = 2;"));
    assert!(coloured(&lights(&mut f, Which::Main)[0]), "main's own entry 2");
    let ran = jobs(&mut f);
    f.feed(&[Event::Appended { id: EntryId(2), text: "\n\nMore.".into() }]);
    assert_eq!(jobs(&mut f), ran, "none of them started another again");
    // Answered: its texts go, and the other's stay.
    let held = f.view.read_with(f.cx, |view, _| view.highlighting_len());
    f.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(2) }]);
    assert_eq!(f.view.read_with(f.cx, |view, _| view.highlighting_len()), held - 3, "two sides and the change");
    assert_eq!(ask_rows(&mut f, 2), rows("let b = 1;", "let b = 2;"));
    f.feed(&[Event::AskSettled { thread: ThreadId(2), entry: EntryId(2) }]);
    assert_eq!(f.view.read_with(f.cx, |view, _| view.highlighting_len()), 1, "main's fence alone");
}
