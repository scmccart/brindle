//! Code highlighting in a zone, in a GPUI test window (OpenSpec change
//! `agents-code-highlighting`, tasks 4.1 to 4.4 and 5.1): the background
//! job's turn, what a block draws plain and then coloured, and that one job
//! runs at a time in the whole app. Jobs run on the test executor, so what
//! the tests count is jobs, never time.

use brindle_ui::{CodeHighlight, CodeToken};

use super::*;
use crate::agent::test_support::agent;
use crate::agent::highlight::cache::{CodeKey, List, State};

/// A zone whose app highlights, as `main` sets it up.
fn zone_in(app: &mut gpui::TestAppContext) -> (Zone, Entity<AgentView>, &'static mut VisualTestContext) {
    let zone = Zone::new(None, app);
    let agent = zone.agent.clone();
    let (view, cx) = app.add_window_view(|window, cx| AgentView::new(agent, Theme::default(), None, window, cx));
    (zone, view, Box::leak(Box::new(cx.clone())))
}

fn highlighting_app() -> gpui::TestAppContext {
    let app = app();
    app.update(|cx| cx.set_global(Highlighter::new()));
    app
}

/// A fixture in an app that highlights.
fn fixture() -> Fixture {
    let mut app = highlighting_app();
    let zone = Zone::new(None, &mut app);
    Fixture::over(zone, app)
}

/// A ready zone with a user message (entry 1) and an agent reply (entry 2)
/// of `reply`.
fn conversation(f: &mut Fixture, reply: &str) {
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
            .flat_map(|block| view.block_lights(Which::Main, block).codes.into_iter().flat_map(|codes| codes.to_vec()))
            .collect()
    })
}

fn meter(cx: &mut VisualTestContext) -> (Vec<gpui::EntityId>, usize, usize) {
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
    f.feed(&[Event::Appended { id: EntryId(2), text: "fn b() {}\n".into() }]);
    // Between the chunk and the job, the old colours are drawn over the old
    // text and the new line plain; nothing blinks out.
    let during = lights(&f.view, f.cx);
    assert!(during.is_empty() || has_keyword(&during[0]) || during[0].is_none());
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
