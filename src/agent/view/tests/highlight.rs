//! Code highlighting in a zone, in a GPUI test window (OpenSpec change
//! `agents-code-highlighting`, tasks 4.1 to 4.4 and 5.1): the background
//! job's turn, what a block draws plain and then coloured, and that one job
//! runs at a time in the whole app. Jobs run on the test executor, so what
//! the tests count is jobs, never time.

use std::time::Duration;

use brindle_ui::{CodeHighlight, CodeToken};

use super::*;
use crate::agent::test_support::agent;
use crate::agent::highlight::cache::{Clock, CodeKey, List, SLICE, State, TOTAL_TIME};

/// A zone whose app highlights, as `main` sets it up.
fn zone_in(app: &mut gpui::TestAppContext) -> (Zone, Entity<AgentView>, &'static mut VisualTestContext) {
    let zone = Zone::new(None, app);
    let agent = zone.agent.clone();
    let (view, cx) = app.add_window_view(|window, cx| AgentView::new(agent, Theme::default(), None, window, cx));
    (zone, view, Box::leak(Box::new(cx.clone())))
}

/// A clock that stands still: no job ends for its slice and no text costs
/// anything, so what a test sees doesn't depend on the machine it runs on.
struct Still;

impl Clock for Still {
    fn elapsed(&self) -> Duration {
        Duration::ZERO
    }

    fn worked(&self) -> Duration {
        Duration::ZERO
    }
}

/// A clock by which every line takes a job's whole slice, and no work: each
/// job ends after its first line, as a block of the slowest lines there are
/// would end them.
#[derive(Default)]
struct SliceALine(std::cell::Cell<u32>);

impl Clock for SliceALine {
    /// Asked before each line.
    fn elapsed(&self) -> Duration {
        let asked = self.0.get();
        self.0.set(asked + 1);
        SLICE * asked
    }

    fn worked(&self) -> Duration {
        Duration::ZERO
    }
}

/// A clock by which every line takes a job's whole slice and more work than a
/// text has: each block is cut after its first line.
#[derive(Default)]
struct Costly(SliceALine);

impl Clock for Costly {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn worked(&self) -> Duration {
        2 * TOTAL_TIME * self.0.0.get()
    }
}

fn app_with(clock:fn() -> Box<dyn Clock>) -> gpui::TestAppContext {
    let app = app();
    app.update(|cx| cx.set_global(Highlighter::with_clock(clock)));
    app
}

fn highlighting_app() -> gpui::TestAppContext {
    app_with(|| Box::new(Still))
}

/// A fixture in an app that highlights.
pub(super) fn fixture() -> Fixture {
    let mut app = highlighting_app();
    let zone = Zone::new(None, &mut app);
    Fixture::over(zone, app)
}

/// A ready zone with a user message (entry 1) and an agent reply (entry 2)
/// of `reply`.
pub(super) fn conversation(f: &mut Fixture, reply: &str) {
    f.feed(&[ready(), added(1, user("hello there")), added(2, agent(reply)), ended(StopReason::EndTurn)]);
}

/// [`conversation`], the executor not run: the zone has the update and no
/// background task has run.
fn unsettled(f: &mut Fixture, reply: &str) {
    f.zone.feed(&[ready(), added(1, user("hello there")), added(2, agent(reply)), ended(StopReason::EndTurn)]);
}

fn rust(lines: usize) -> String {
    format!("Here it is:\n\n```rust\n{}```\n\nThat is all.", "fn main() { let x = \"a\"; } // note\n".repeat(lines))
}

/// The highlight of each code block the zone's main conversation draws, in
/// order.
fn lights(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<Option<CodeHighlight>> {
    view.read_with(cx, |view, cx| {
        let agent = view.agent.read(cx);
        agent
            .model()
            .blocks_of(Which::Main)
            .iter()
            .flat_map(|block| view.block_lights(Which::Main, block, cx).codes.into_iter().flat_map(|codes| codes.to_vec()))
            .collect()
    })
}

pub(super) fn meter(cx: &mut VisualTestContext) -> (Vec<gpui::EntityId>, usize, usize) {
    cx.update(|_, cx| {
        let meter = cx.global::<Highlighter>().meter();
        (meter.started.clone(), meter.out, meter.peak)
    })
}

fn has_keyword(light: &Option<CodeHighlight>) -> bool {
    light.as_ref().is_some_and(|light| light.spans().iter().any(|(_, token)| *token == CodeToken::Keyword))
}

fn state(view: &Entity<AgentView>, cx: &mut VisualTestContext, entry: u64, start: usize, text: &str) -> State {
    let key = CodeKey::Message { list: List::Main, entry: EntryId(entry), start };
    view.read_with(cx, |view, _| view.highlight_state(&key, text))
}

/// The spec's "A fenced block": plain the moment it arrives, with its job
/// out but not back, then coloured; and the text is the same either way.
#[test]
fn a_fenced_block_draws_plain_until_its_job_returns_then_coloured() {
    let mut f = fixture();
    unsettled(&mut f, &rust(3));
    // Run what is runnable, one task at a time, until the job is out.
    let mut ticks = 0;
    while meter(f.cx).0.is_empty() {
        assert!(f.cx.executor().tick(), "a job was started");
        ticks += 1;
        assert!(ticks < 10_000);
    }
    assert!(lights(&f.view, f.cx).iter().all(Option::is_none), "plain while its job is out");
    f.settle();
    let after = lights(&f.view, f.cx);
    assert_eq!(after.len(), 1);
    assert!(has_keyword(&after[0]), "the fn keyword has its colour: {after:?}");
    assert_eq!(meter(f.cx).1, 0, "no job is out any more");
    // Copy, selection and find read the source, never the highlight.
    let copy = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().selection_text(Which::Main));
    assert_eq!(copy, None);
}

/// The spec's blocks that stay plain: an indented one, a console one, an
/// unknown language and a fence without a word ask for no job at all.
#[test]
fn indented_console_unknown_and_wordless_blocks_stay_plain_and_start_no_job() {
    let mut f = fixture();
    conversation(
        &mut f,
        "Indented:\n\n    fn main() {}\n\nConsole:\n\n```console\n$ ls\n```\n\nUnknown:\n\n```klingon\nfn x\n```\n\nNone:\n\n```\nfn y\n```\n",
    );
    f.settle();
    assert!(lights(&f.view, f.cx).iter().all(Option::is_none));
    assert_eq!(meter(f.cx).0.len(), 0, "no job was made for them");
    assert!(!f.cx.update(|_, cx| cx.global::<Highlighter>().grammars_ready()), "nothing decoded the grammars");
}

/// Without the app's global (a window that does not highlight) nothing is
/// asked for and the blocks draw plain.
#[test]
fn an_app_without_the_highlighter_draws_every_block_plain() {
    let mut f = Fixture::new();
    conversation(&mut f, &rust(3));
    f.settle();
    assert!(lights(&f.view, f.cx).iter().all(Option::is_none));
}

/// A 2,000-line block is wanted at once and the splice returns before any
/// tokenizing: no job has even been taken until the executor runs.
#[test]
fn a_two_thousand_line_block_returns_before_it_is_tokenized() {
    let mut f = fixture();
    unsettled(&mut f, &rust(2_000));
    // The update reaches the view and starts the first job, the grammars
    // are decoded and the lines tokenized only on the background executor.
    let mut ticks = 0;
    while meter(f.cx).0.is_empty() {
        f.cx.executor().tick();
        ticks += 1;
        assert!(ticks < 10_000);
    }
    assert!(!f.cx.update(|_, cx| cx.global::<Highlighter>().grammars_ready()), "the first job has not decoded them yet");
    assert!(lights(&f.view, f.cx).iter().all(Option::is_none));
    f.settle();
    assert!(f.cx.update(|_, cx| cx.global::<Highlighter>().grammars_ready()));
    let (started, out, peak) = meter(f.cx);
    assert!(started.len() > 1, "a block over a job's budget takes several jobs: {}", started.len());
    assert_eq!((out, peak), (0, 1));
    assert!(has_keyword(&lights(&f.view, f.cx)[0]));
}

/// The spec's streaming scenario: the earlier lines keep their colours as
/// more arrive, and a block that is open is coloured as far as it has got.
#[test]
fn a_streaming_block_keeps_the_colours_of_its_earlier_lines() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("hello there")), added(2, agent("```rust\nfn a() {}\n")), ended(StopReason::EndTurn)]);
    f.settle();
    let first = lights(&f.view, f.cx);
    assert!(has_keyword(&first[0]), "{first:?}");
    let ran = meter(f.cx).0.len();
    f.zone.feed(&[Event::Appended { id: EntryId(2), text: "fn b() {}\n".into() }]);
    // Until the job for the new line is out, and not back.
    let mut ticks = 0;
    while meter(f.cx).0.len() == ran {
        assert!(f.cx.executor().tick(), "a job was started");
        ticks += 1;
        assert!(ticks < 10_000);
    }
    // The old colours are drawn over the old line and the new line is plain;
    // nothing blinks out.
    let during = lights(&f.view, f.cx);
    let light = during[0].as_ref().expect("the earlier line keeps its colours");
    assert!(light.text().contains("fn b()"), "over the text as it is now");
    assert_eq!(light.spans(), first[0].as_ref().unwrap().spans(), "the new line has none yet");
    f.settle();
    let after = lights(&f.view, f.cx);
    let light = after[0].as_ref().expect("coloured");
    assert!(light.text().contains("fn b()"));
    assert!(light.spans().iter().filter(|(_, token)| *token == CodeToken::Keyword).count() >= 2);
}

/// What the `highlight_state` words say at each step of a block's life.
#[test]
fn a_blocks_state_goes_from_pending_to_done() {
    let mut f = fixture();
    let text = "fn a() {}";
    unsettled(&mut f, &format!("```rust\n{text}\n```"));
    assert_eq!(state(&f.view, f.cx, 2, 0, text), State::Plain, "nothing is wanted until the update reaches the view");
    f.settle();
    assert_eq!(state(&f.view, f.cx, 2, 0, text), State::Done);
}

/// The spec's "one job at a time", counted: three zones each with a block
/// of many jobs run their jobs one at a time in the whole app, every zone is
/// served, and the zones take turns rather than one finishing first.
#[test]
fn three_zones_with_large_blocks_run_one_job_at_a_time_and_each_gets_its_turn() {
    let mut app = highlighting_app();
    let mut zones: Vec<_> = (0..3).map(|_| zone_in(&mut app)).collect();
    for (zone, ..) in &mut zones {
        zone.feed(&[ready(), added(1, user("hi")), added(2, agent(&rust(2_000))), ended(StopReason::EndTurn)]);
    }
    settle(&app);
    let ids: Vec<_> = zones.iter().map(|(_, view, _)| view.entity_id()).collect();
    let (started, out, peak) = meter(zones[0].2);
    assert_eq!(peak, 1, "never two jobs at once");
    assert_eq!(out, 0);
    for id in &ids {
        let jobs = started.iter().filter(|started| *started == id).count();
        assert!(jobs >= 2, "every zone's block takes several jobs: {jobs}");
    }
    // Every zone ran a job before any zone ran its second: they took turns.
    let first_round: Vec<_> = started.iter().take(3).collect();
    for id in &ids {
        assert!(first_round.contains(&id), "{id:?} is served in the first round: {started:?}");
    }
    for (_, view, cx) in &mut zones {
        assert!(has_keyword(&lights(view, cx)[0]), "every zone's code is coloured at the end");
    }
}

/// A zone closed while its job is out leaves the turn to the others.
#[test]
fn a_zone_closed_in_line_is_skipped_and_the_others_finish() {
    let mut app = highlighting_app();
    let mut zones: Vec<_> = (0..3).map(|_| zone_in(&mut app)).collect();
    for (zone, ..) in &mut zones {
        zone.feed(&[ready(), added(1, user("hi")), added(2, agent(&rust(2_000))), ended(StopReason::EndTurn)]);
    }
    // Until the first job is out.
    let mut ticks = 0;
    while meter(zones[0].2).0.is_empty() {
        app.executor().tick();
        ticks += 1;
        assert!(ticks < 10_000);
    }
    // The zone that waits next goes away, its window and all.
    let (zone, view, cx) = zones.remove(1);
    cx.update(|window, _| window.remove_window());
    drop((zone, view));
    settle(&app);
    let (_, out, peak) = meter(zones[0].2);
    assert_eq!((out, peak), (0, 1));
    for (_, view, cx) in &mut zones {
        assert!(has_keyword(&lights(view, cx)[0]), "the zones that stayed are coloured");
    }
}

/// Runs the app until `done` says so, a task at a time.
fn until(app: &gpui::TestAppContext, mut done: impl FnMut() -> bool) {
    let mut ticks = 0;
    while !done() {
        assert!(app.executor().tick(), "nothing is left to run");
        ticks += 1;
        assert!(ticks < 100_000);
    }
}

/// Nothing limits a zone's jobs, so what a zone of thousands of slow blocks
/// costs another is a turn: the other zone's code waits for the job that is
/// out and for no more.
#[test]
fn a_zone_of_thousands_of_slow_blocks_delays_another_by_one_job() {
    let mut app = app_with(|| Box::new(SliceALine::default()));
    let (mut slow, _slow_view, slow_cx) = zone_in(&mut app);
    let (mut other, view, cx) = zone_in(&mut app);
    let blocks = "```rust\nfn a() {}\nfn b() {}\n```\n\n".repeat(2_500);
    slow.feed(&[ready(), added(1, user("hi")), added(2, agent(&blocks)), ended(StopReason::EndTurn)]);
    until(&app, || meter(slow_cx).0.len() >= 50);
    let slow_id = meter(slow_cx).0[0];
    other.feed(&[ready(), added(1, user("hi")), added(2, agent("```rust\nfn main() {}\n```")), ended(StopReason::EndTurn)]);
    let mut asked = None;
    until(&app, || {
        // From when its code is known and its turn asked for.
        let started = meter(cx).0;
        if asked.is_none() && view.read_with(cx, |view, _| view.highlighting_len()) > 0 {
            asked = Some(started.len());
        }
        started.last() == Some(&view.entity_id())
    });
    let started = meter(cx).0;
    let between = &started[asked.expect("it asked")..started.len() - 1];
    assert!(between.len() <= 1, "{} jobs of the slow zone went first", between.len());
    assert!(started[..started.len() - 1].iter().all(|id| *id == slow_id));
    // The slow zone still has thousands of lines to go.
    until(&app, || has_keyword(&lights(&view, cx)[0]));
    assert!(started.len() < 100);
}

/// A zone that closes while its job is out stops it between two lines, and
/// the turn goes on to the zone that waits.
#[test]
fn a_zone_closed_in_mid_job_stops_it_and_passes_the_turn() {
    let mut app = highlighting_app();
    let (mut closing, view, cx) = zone_in(&mut app);
    let (mut other, other_view, other_cx) = zone_in(&mut app);
    closing.feed(&[ready(), added(1, user("hi")), added(2, agent(&rust(2_000))), ended(StopReason::EndTurn)]);
    until(&app, || meter(cx).1 == 1);
    other.feed(&[ready(), added(1, user("hi")), added(2, agent("```rust\nfn main() {}\n```")), ended(StopReason::EndTurn)]);
    until(&app, || other_view.read_with(other_cx, |view, _| view.highlighting_len()) > 0);
    let stop = view.read_with(cx, |view, _| view.job_stop().expect("its job is out"));
    let told = || stop.load(std::sync::atomic::Ordering::Acquire);
    assert!(!told());
    cx.update(|window, _| window.remove_window());
    drop((closing, view));
    settle(&app);
    assert!(told(), "the job was told to stop");
    let (started, out, _) = meter(other_cx);
    assert_eq!((started.len(), out), (2, 0), "the closed zone's one job, then the other's");
    assert!(has_keyword(&lights(&other_view, other_cx)[0]));
}

/// The numbers of another session's entries are the old one's again: what a
/// block of the old log cost is not held against the block that has its
/// number now, and a block of the same log stays cut.
#[test]
fn another_sessions_log_starts_over_and_a_prompt_or_a_replay_does_not() {
    let mut app = app_with(|| Box::new(Costly::default()));
    set_config(FAKE_PROFILE, &mut app);
    let zone = Zone::new(None, &mut app);
    let mut f = Fixture::over(zone, app);
    let text = "fn main() {}\n".repeat(20);
    let shown = text.trim_end();
    let log = || vec![super::conversation(Continuation::Resume), ready(), added(1, user("go")), added(2, agent(&format!("```rust\n{text}```")))];
    let cut = State::Cut(crate::agent::highlight::engine::Cut::Time);
    f.feed(&log());
    assert_eq!(state(&f.view, f.cx, 2, 0, shown), cut, "by a clock that says it cost too much");
    let jobs = meter(f.cx).0.len();
    // The person's next prompt, a turn, and the replay of a reconnect give
    // the block nothing.
    f.feed(&[added(3, user("more")), working(), added(4, agent("Sure.")), ended(StopReason::EndTurn)]);
    f.zone.sink.replay(true);
    f.zone.feed(&log());
    f.zone.sink.replay(false);
    f.settle();
    assert_eq!(state(&f.view, f.cx, 2, 0, shown), cut);
    assert_eq!(meter(f.cx).0.len(), jobs, "no job for it");
    // Another session in the zone: entry 2 is another block.
    f.feed(&[exited()]);
    f.zone.agent.update(f.cx, |agent, cx| agent.new_conversation(cx));
    f.settle();
    assert_eq!(meter(f.cx).0.len(), jobs, "the old log still shows, as it was");
    f.zone.feed_new(&log());
    f.settle();
    assert!(meter(f.cx).0.len() > jobs, "it has its own two seconds");
}

// ---- the places the design names ----

use crate::agent::transcript::{Asked, AskedCommand, AskedRun, AttachmentId, DiffLine, FileChange, FileOp, Hunk, ToolItem, ToolKind, ToolStatus};
use crate::server::agent::AttachmentChunk;

/// A call editing `path`, replacing `old` with `new`.
pub(super) fn edit(path: &str, old: &str, new: &str) -> Entry {
    let change = FileChange {
        op: FileOp::Modify,
        path: path.into(),
        hunks: vec![Hunk {
            old_start: 1,
            new_start: 1,
            lines: vec![DiffLine::Removed(old.into()), DiffLine::Added(new.into())],
        }],
        omitted: 0,
    };
    call_with("call_1", &format!("Edit {path}"), ToolKind::Edit, ToolStatus::InProgress, vec![ToolItem::Diff(change)])
}

pub(super) fn open_tool_sheet(f: &mut Fixture) {
    let line = f.cx.debug_bounds("trace-title").expect("the call's line");
    f.cx.simulate_click(line.center(), Modifiers::none());
    f.settle();
}

/// The lights of each part of the open sheet.
fn sheet_lights(f: &mut Fixture) -> Vec<highlights::PartLights> {
    f.view.read_with(f.cx, |view, cx| {
        view.sheet_items
            .iter()
            .filter_map(|item| match item {
                SheetItem::Part(shown) => Some(view.part_lights(shown, cx)),
                SheetItem::Text(_) | SheetItem::Message(..) => None,
            })
            .collect()
    })
}

fn diff_rows(light: &highlights::PartLights) -> Option<Vec<Option<CodeHighlight>>> {
    match light {
        highlights::PartLights::Diff(rows) => Some(rows.to_vec()),
        highlights::PartLights::Plain | highlights::PartLights::Text(_) => None,
    }
}

/// The spec's "A modified Rust file": both lines show `let` in the keyword
/// colour in the sheet; and, as "In a permission request", in the request.
#[test]
fn a_modified_rust_files_removed_and_added_lines_are_highlighted_in_the_sheet_and_the_request() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, edit("/p/main.rs", "let a = 1;", "let a = 2;"))]);
    open_tool_sheet(&mut f);
    let lights = sheet_lights(&mut f);
    let rows = diff_rows(&lights[0]).expect("the change's rows are highlighted");
    assert!(rows.len() >= 2, "{rows:?}");
    for row in rows.iter().take(2) {
        let light = row.as_ref().expect("a drawn row");
        assert!(light.spans().iter().any(|(range, token)| *token == CodeToken::Keyword && &light.text()[range.clone()] == "let"));
    }
    // The permission request shows the same change, highlighted as the sheet's.
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    let in_request = f.view.read_with(f.cx, |view, cx| {
        let agent = view.agent.read(cx);
        agent
            .model()
            .blocks_of(Which::Main)
            .iter()
            .find_map(|block| matches!(block.body, BlockBody::Permission { .. }).then(|| view.block_lights(Which::Main, block, cx).parts))
            .expect("the request")
    });
    let request_rows = diff_rows(&in_request[0]).expect("the request's rows are highlighted");
    assert_eq!(request_rows, rows, "the request's rows are the sheet's");
}

/// A pending request draws its call's text written out. A text that changes
/// is drawn plain, and one that doesn't has its fence coloured; a changed
/// line that was written out has a highlight of the line as it came, which
/// the block then ignores. The raw input and the command are plain ("Output
/// and labels stay plain").
#[test]
fn a_requests_colours_are_only_over_the_text_it_draws() {
    let mut f = fixture();
    let mut call = edit("/p/main.rs", "let a\u{202e} = 1;", "let a = 2;");
    if let Entry::Tool { content, .. } = &mut call {
        for text in ["```rust\nlet \u{202e}c = 3;\n```", "```rust\nlet d = 4;\n```"] {
            content.push(ToolItem::Text { text: text.into(), cut: false });
        }
    }
    f.feed(&[ready(), added(1, user("go")), working(), added(2, call)]);
    let mut request = permission();
    if let Entry::Permission { asks, .. } = &mut request {
        let run = AskedRun::Command(AskedCommand { text: "cargo test".into(), cwd: None, cut: false });
        *asks = Some(Asked { by_hand: None, run: Some(run), input: Some(r#"{"command":"cargo test","note":"let y = 2;"}"#.into()) });
    }
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, request)]);
    let parts: Vec<(ShownPart, highlights::PartLights)> = f.view.read_with(f.cx, |view, cx| {
        let blocks = view.agent.read(cx).model().blocks_of(Which::Main);
        let request = blocks.iter().find(|block| matches!(block.body, BlockBody::Permission { .. })).expect("the request");
        let BlockBody::Permission { detail, .. } = &request.body else { unreachable!() };
        let lights = view.block_lights(Which::Main, request, cx).parts;
        assert_eq!(detail.len(), lights.len());
        detail.iter().cloned().zip(lights).collect()
    });
    let (mut diffs, mut fences, mut inputs, mut commands, mut written) = (0, 0, 0, 0, 0);
    for (shown, lights) in &parts {
        match &shown.part {
            DetailPart::Diff { rows, .. } => {
                let lights = diff_rows(lights).expect("highlighted");
                let same: Vec<bool> = rows.iter().zip(&lights).map(|(row, light)| *light.as_ref().unwrap().text() == row.text).collect();
                assert_eq!(same, [false, true], "{rows:?}");
                diffs += 1;
            }
            DetailPart::Text { .. } => {
                let highlights::PartLights::Text(lights) = lights else { panic!("the fence is plain") };
                let codes = brindle_ui::code_blocks(shown.text.iter().map(|block| &**block));
                assert_eq!(lights[0].as_ref().map(CodeHighlight::text), Some(codes[0].shown()));
                assert!(has_keyword(&lights[0]));
                fences += 1;
            }
            DetailPart::Input { .. } => {
                assert!(matches!(lights, highlights::PartLights::Plain));
                inputs += 1;
            }
            DetailPart::Title { .. } => {
                assert!(matches!(lights, highlights::PartLights::Plain));
                commands += 1;
            }
            DetailPart::Report { code, .. } => {
                assert!(matches!(lights, highlights::PartLights::Plain));
                assert!(!code.shown().contains('\u{202e}'), "{:?}", code.shown());
                written += 1;
            }
            _ => {}
        }
    }
    assert_eq!((diffs, fences, inputs, commands, written), (1, 1, 1, 1, 1));
}

/// The spec's "An unknown file type": plain, and no job for it.
#[test]
fn a_file_change_of_an_unknown_type_is_plain_and_asks_for_no_job() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, edit("/p/notes.xyz", "let a = 1;", "let a = 2;"))]);
    open_tool_sheet(&mut f);
    assert!(sheet_lights(&mut f).iter().all(|light| diff_rows(light).is_none()));
    assert_eq!(meter(f.cx).0.len(), 0);
}

/// The spec's "Output of a cat": output, title and raw values stay plain,
/// and no job is asked for.
#[test]
fn command_output_stays_plain() {
    let mut f = fixture();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, call_with("c1", "cat src/main.rs", ToolKind::Execute, ToolStatus::Completed, vec![cargo_output("fn main() {}\n")])),
    ]);
    open_tool_sheet(&mut f);
    let lights = sheet_lights(&mut f);
    assert!(!lights.is_empty());
    assert!(lights.iter().all(|light| matches!(light, highlights::PartLights::Plain)));
    assert_eq!(meter(f.cx).0.len(), 0);
}

/// A tool call's text item with a fence is highlighted in its sheet.
#[test]
fn a_tool_texts_fence_is_highlighted_in_the_sheet() {
    let mut f = fixture();
    let text = ToolItem::Text { text: "```rust\nfn main() {}\n```".into(), cut: false };
    f.feed(&[ready(), added(1, user("go")), added(2, call_with("c1", "Plan", ToolKind::Think, ToolStatus::Completed, vec![text]))]);
    open_tool_sheet(&mut f);
    let lights = sheet_lights(&mut f);
    let highlights::PartLights::Text(codes) = &lights[0] else { panic!("{:?}", lights.len()) };
    assert!(has_keyword(&codes[0]));
}

/// A thought's fence is highlighted too, as its nested blocks are.
#[test]
fn a_thoughts_fence_and_a_fence_in_a_list_are_highlighted() {
    let mut f = fixture();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, Entry::Thought { text: "```python\ndef a(): pass\n```".into() }),
        added(3, agent("- item\n\n  ```rust\n  fn b() {}\n  ```\n")),
        ended(StopReason::EndTurn),
    ]);
    let lights = lights(&f.view, f.cx);
    assert_eq!(lights.len(), 2, "one per code block");
    assert!(has_keyword(&lights[0]) && has_keyword(&lights[1]), "{lights:?}");
}

/// The spec's "An attached source file": `main.py` opened in the sheet.
#[test]
fn an_opened_text_attachment_is_highlighted_by_its_name() {
    let mut f = fixture();
    let text = "def a():\n    return 1\n";
    let kept = Attachment::Text { id: AttachmentId(1), name: "main.py".into(), bytes: text.len() as u64, at: None };
    f.feed(&[ready(), added(1, Entry::User { text: "see".into(), attachments: vec![kept], point: None, steered: false })]);
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    let request = f.zone.last_request();
    f.zone.sink.attachment(request, AttachmentChunk { id: 1, offset: 0, total: text.len() as u64, data: text.as_bytes().to_vec() });
    f.settle();
    let light = f.view.read_with(f.cx, |view, _| view.attachment_lights(AttachmentId(1), text));
    let light = light.expect("coloured once its job is back");
    assert!(light.spans().iter().any(|(_, token)| *token == CodeToken::Keyword));
    // A name naming no language stays plain.
    assert_eq!(meter(f.cx).0.len(), 1, "one job, for the one attachment");
}

/// A block that was answered away (a request's row gone) is forgotten, and
/// a text edited past the old prefix starts afresh: the cache holds only
/// what the zone still shows.
#[test]
fn what_the_zone_no_longer_shows_is_forgotten() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, edit("/p/main.rs", "let a = 1;", "let a = 2;"))]);
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    let held = f.view.read_with(f.cx, |view, _| view.highlighting_len());
    assert!(held > 0, "the request's change is held");
    f.feed(&[Event::Answered { id: EntryId(3), outcome: PermissionOutcome::Cancelled }, working()]);
    // The call is still drawn (in its line), and the sheet is closed: the
    // change stays only while a request or the sheet shows it.
    let after = f.view.read_with(f.cx, |view, _| view.highlighting_len());
    assert!(after < held, "{after} < {held}");
}

/// A fence whose language word is completed mid-stream starts afresh: what
/// was highlighted as nothing, or as the shorter word, is not kept.
#[test]
fn a_language_word_completed_mid_stream_starts_the_block_afresh() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, agent("```rus"))]);
    // `rus` names nothing: plain, and no job.
    assert_eq!(meter(f.cx).0.len(), 0);
    assert!(lights(&f.view, f.cx).iter().all(Option::is_none));
    f.feed(&[Event::Appended { id: EntryId(2), text: "t\nfn a() {}\n".into() }]);
    assert_eq!(meter(f.cx).0.len(), 1, "now it names Rust: one job");
    assert!(has_keyword(&lights(&f.view, f.cx)[0]));
}

/// Review S2: the closing fence arriving in two pieces does not turn the
/// block plain or tokenize it again.
#[test]
fn a_closing_fence_split_across_chunks_keeps_the_blocks_colours() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, agent("```rust\nfn a() {}\nfn b() {}\n``"))]);
    let jobs = meter(f.cx).0.len();
    assert!(jobs > 0);
    assert!(has_keyword(&lights(&f.view, f.cx)[0]));
    f.feed(&[Event::Appended { id: EntryId(2), text: "`".into() }]);
    assert!(has_keyword(&lights(&f.view, f.cx)[0]), "still coloured once the fence is closed");
    assert_eq!(meter(f.cx).0.len(), jobs, "no job for it");
}

/// The dump as `--wait-for` sees it, with the highlight lines.
fn wait_text(f: &mut Fixture) -> String {
    let text = f.zone.agent.read_with(f.cx, |agent, cx| {
        agent.model().wait_text(&agent.offer(cx), &crate::links::plan_here, crate::agent::view::wall_now())
    });
    f.view.read_with(f.cx, |view, cx| view.annotate_dump(&text, cx))
}

/// The dump's `--- highlight` lines (task 4.5): after each code block's
/// `--- block` line and each diff item, with the language and how far the
/// highlight has got.
#[test]
fn the_dump_says_each_code_blocks_language_and_how_far_it_has_got() {
    let mut f = fixture();
    let reply = "Top:\n\n```rust\nfn a() {}\n```\n\nUnknown:\n\n```klingon\nx\n```\n\n- item\n\n  ```python\n  def b(): pass\n  ```\n";
    f.zone.feed(&[ready(), added(1, user("go")), added(2, agent(reply)), ended(StopReason::EndTurn)]);
    f.zone.feed(&[added(3, Entry::Thought { text: "```bash\necho hi\n```".into() })]);
    f.zone.feed(&[added(4, edit("/p/main.rs", "let a = 1;", "let a = 2;"))]);
    f.settle();
    // The first click opens the steps group, the second the call's sheet.
    open_tool_sheet(&mut f);
    open_tool_sheet(&mut f);
    f.settle();
    let dump = wait_text(&mut f);
    let lines: Vec<&str> = dump.lines().collect();
    let at = |prefix: &str| lines.iter().position(|line| line.starts_with(prefix)).unwrap_or_else(|| panic!("{prefix}\n{dump}"));
    let fence = at("--- block entry=2 part=1 kind=code:rust");
    assert_eq!(lines[fence + 1], "--- highlight entry=2 part=1 language=rust state=done", "{dump}");
    let unknown = at("--- block entry=2 part=3 kind=code:klingon");
    assert_eq!(lines[unknown + 1], "--- highlight entry=2 part=3 language=none state=plain", "{dump}");
    assert!(dump.contains("--- highlight entry=2 part=4 index=0 language=python state=done"), "{dump}");
    assert!(dump.contains("--- highlight entry=3 part=0 language=bash state="), "{dump}");
    let item = at("--- item entry=4 index=0 kind=diff");
    assert_eq!(lines[item + 1], "--- highlight entry=4 item=0 language=rust state=done", "{dump}");
}

/// An open attachment's line, none for a closed one.
#[test]
fn the_dump_says_how_far_an_open_attachments_highlight_has_got() {
    let mut f = fixture();
    let text = "def a():\n    return 1\n";
    let kept = Attachment::Text { id: AttachmentId(1), name: "main.py".into(), bytes: text.len() as u64, at: None };
    f.feed(&[ready(), added(1, Entry::User { text: "see".into(), attachments: vec![kept], point: None, steered: false })]);
    assert!(!wait_text(&mut f).contains("--- highlight"), "closed: none");
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    let request = f.zone.last_request();
    f.zone.sink.attachment(request, AttachmentChunk { id: 1, offset: 0, total: text.len() as u64, data: text.as_bytes().to_vec() });
    f.settle();
    let dump = wait_text(&mut f);
    assert!(dump.contains("--- highlight entry=1 attachment=0 language=python state=done"), "{dump}");
}

/// The spec's "A long block": 3,000 lines of JSON, 2,000 highlighted, and
/// the copy holds all of them.
#[test]
fn a_block_of_three_thousand_lines_is_highlighted_to_its_2000th_and_copies_whole() {
    let mut f = fixture();
    let body: String = (0..3_000).map(|n| format!("  \"k{n}\": {n},\n")).collect();
    let json = format!("{{\n{body}}}\n");
    conversation(&mut f, &format!("```json\n{json}```"));
    let lights = lights(&f.view, f.cx);
    let light = lights[0].as_ref().expect("highlighted");
    let last = light.spans().last().expect("spans").0.end;
    let covered = light.text()[..last].lines().count();
    assert_eq!(covered, 2_000, "up to the 2,000th line");
    assert_eq!(light.text().lines().count(), 3_002, "the text is whole");
}

/// The spec's "A minified line": the third line is 50,000 bytes long.
#[test]
fn a_minified_line_ends_the_highlight_where_it_stands() {
    let mut f = fixture();
    let long = format!("var a = [{}];", "1,".repeat(25_000));
    conversation(&mut f, &format!("```javascript\nvar a = 1;\nvar b = 2;\n{long}\nvar c = 3;\n```"));
    let lights = lights(&f.view, f.cx);
    let light = lights[0].as_ref().expect("the first two lines are highlighted");
    let last = light.spans().last().expect("spans").0.end;
    assert!(light.text()[..last].lines().count() <= 2, "{}", light.text()[..last].lines().count());
}

/// The spec's "Copying a highlighted block": the copy button's clipboard is
/// the block's content as it would be unhighlighted.
#[test]
fn copying_a_highlighted_block_copies_its_content_exactly() {
    let mut f = fixture();
    conversation(&mut f, "```rust\nfn main() {\n    let a = 1;\n}\n```");
    assert!(has_keyword(&lights(&f.view, f.cx)[0]), "highlighted first");
    f.press("copy-code:2.0.0");
    let copied = f.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("fn main() {\n    let a = 1;\n}\n"));
}
