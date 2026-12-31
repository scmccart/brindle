//! The `Agent` entity over a real sink and fake requests (task 5.1).

use super::test_support::{Call, FAKE_PROFILE, Start, Zone, added, agent, app, ready, set_config, settle, user};
use super::*;
use crate::agent::model::{AgentPhase, NoOffer, NotSent, UNSENT};
use crate::agent::transcript::{AgentState, Continuation, Entry, EntryId, Event, NoticeLevel, Slot, TurnState};
use brindle_remote_protocol::client::Reply;

fn drained<T>(rx: &mut futures::channel::mpsc::UnboundedReceiver<T>) -> Vec<T> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// `agents-exit-command` 4.1: `/exit` empties the draft and asks the window
/// to close the zone, and nothing reaches the agent; `/exit now` does
/// neither and keeps its reason.
#[test]
fn exit_asks_to_close_the_zone_and_sends_nothing() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/exit", false, cx));
    assert_eq!(drained(&mut updates), [AgentUpdate::ClearDraft]);
    assert_eq!(drained(&mut asks), [AgentAsk::Close]);
    assert!(zone.take_calls().is_empty(), "nothing sent to the agent");
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/exit now", false, cx));
    assert!(drained(&mut updates).is_empty() && drained(&mut asks).is_empty());
    assert_eq!(zone.agent.read_with(&cx, |agent, _| agent.model().refusal().map(str::to_string)).as_deref(), Some("/exit takes nothing after it"));
    assert!(zone.take_calls().is_empty());
}

/// `agents-clear-rename` 5.2: `/clear` in an idle zone empties the draft and
/// sends `AGENT_CLEAR` with the profile's restart once that is built (after
/// the base environment's read, `windows-env-from-registry`); a busy one
/// asks the window first and sends nothing. A refusal goes to the notice
/// line, and a core without `WELCOME.clear` doesn't offer it.
#[test]
fn clear_sends_once_its_restart_is_built_when_idle_and_asks_the_window_when_busy() {
    let mut cx = app();
    set_config(FAKE_PROFILE, &mut cx);
    let mut zone = Zone::new(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    let mut refused = cx.events::<OptionRefused, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    // Without the core's flag, `/clear` is the agent's text.
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/brindle:clear", false, cx));
    assert!(zone.take_calls().is_empty());
    assert_eq!(
        zone.agent.read_with(&cx, |agent, _| agent.model().refusal().map(str::to_string)).as_deref(),
        Some("this server can't clear a conversation")
    );
    zone.clears.set(true);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/clear", false, cx));
    assert_eq!(drained(&mut updates), [AgentUpdate::ClearDraft]);
    assert!(drained(&mut asks).is_empty());
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Clear(Some(restart))] = calls.as_slice() else { panic!("one clear with the restart: {calls:?}") };
    assert_eq!(restart.command, "fake-acp");
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().clearing(), "a clear is under way"));
    zone.sink.reply(zone.last_request(), Err("session 7: a clear is under way".into()));
    settle(&cx);
    assert_eq!(drained(&mut refused), [OptionRefused("the conversation wasn't cleared: a clear is under way".into())]);
    zone.agent.read_with(&cx, |agent, _| assert!(!agent.model().clearing()));

    // Busy: the window asks, and nothing goes yet.
    zone.feed(&[added(1, user("go")), Event::Turn { state: TurnState::Working }]);
    settle(&cx);
    drained(&mut updates);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/clear", false, cx));
    assert_eq!(drained(&mut updates), [AgentUpdate::ClearDraft]);
    assert_eq!(drained(&mut asks), [AgentAsk::ConfirmClear]);
    assert!(zone.take_calls().is_empty());
    // Confirmed: the window clears.
    zone.agent.update(&mut cx, |agent, cx| agent.clear(cx));
    settle(&cx);
    assert!(matches!(zone.take_calls().as_slice(), [Call::Clear(Some(_))]));
}

/// `agents-prompt-ghost-text-send-now` 4.3: `Send now` sends
/// `AGENT_SEND_NOW` once for a waiting message while a turn runs and the
/// core offers it; a press with nothing waiting, or one the core refuses,
/// goes to the notice line, and a second press with the request out does
/// nothing.
#[test]
fn send_now_asks_the_core_once_and_its_refusals_go_to_the_notice_line() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut refused = cx.events::<OptionRefused, _>(&zone.agent);
    zone.send_nows.set(true);
    zone.feed(&[ready(), added(1, user("go")), Event::Turn { state: TurnState::Working }]);
    settle(&cx);
    // Nothing waits: the notice line says so, and nothing is sent.
    zone.agent.update(&mut cx, |agent, cx| agent.send_now(cx));
    assert_eq!(drained(&mut refused), [OptionRefused("nothing is queued".into())]);
    assert!(zone.take_calls().is_empty());

    zone.feed(&[Event::Queue { slot: Slot::waiting("next") }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.send_now(cx));
    zone.agent.update(&mut cx, |agent, cx| agent.send_now(cx));
    assert_eq!(zone.take_calls(), [Call::SendNow], "once: the second press finds the request out");
    assert!(drained(&mut refused).is_empty());
    // The core's refusal is the notice line's, and the button is back.
    zone.sink.reply(zone.last_request(), Err("session 7: the agent is busy".into()));
    settle(&cx);
    assert_eq!(drained(&mut refused), [OptionRefused("the message wasn't sent now: the agent is busy".into())]);
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().send_now_offer().is_some()));

    // A core that doesn't take the request: no button, and the palette's
    // press sends nothing and says so.
    zone.send_nows.set(false);
    zone.agent.update(&mut cx, |agent, cx| agent.send_now(cx));
    assert!(zone.take_calls().is_empty());
    assert_eq!(drained(&mut refused), [OptionRefused("this server can't send a queued message during a turn".into())]);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().send_now_offer(), None));
}

/// `windows-env-from-registry` review S1, `agent-zones` "When /clear is
/// available", scenario "Twice": a `/clear` is under way as soon as it is
/// chosen, though its restart waits for the base environment, so a second
/// one before that is refused with the reason and nothing more is sent.
#[test]
fn a_second_clear_before_the_first_ones_restart_is_built_is_refused() {
    let mut cx = app();
    set_config(FAKE_PROFILE, &mut cx);
    let mut zone = Zone::new(None, &mut cx);
    zone.clears.set(true);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/clear", false, cx));
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().clearing(), "under way before anything is sent"));
    assert!(zone.take_calls().is_empty(), "the restart isn't built yet");
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/clear", false, cx));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), Some("a clear is under way")));
    settle(&cx);
    let calls = zone.take_calls();
    assert!(matches!(calls.as_slice(), [Call::Clear(Some(_))]), "one clear: {calls:?}");
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().clearing()));
}

/// A base source that fails with "no profile" until `works` is set, then
/// gives `FROM_BASE=1`.
fn base_that_works_when(works: &std::sync::Arc<std::sync::atomic::AtomicBool>) -> crate::terminal::start_base::BaseSource {
    use crate::session_env::{BaseEnvError, LocalBase};
    use std::sync::atomic::Ordering;
    let works = works.clone();
    crate::terminal::start_base::BaseSource::standing_in(move || {
        if works.load(Ordering::SeqCst) {
            Ok(LocalBase::of(vec![("FROM_BASE".into(), "1".into())]))
        } else {
            Err(BaseEnvError::Block(std::io::Error::other("no profile")))
        }
    })
}

/// The reason an agent zone's overlay gives for waiting for the base
/// environment, if that is what it shows.
fn base_reason(zone: &Zone, cx: &gpui::TestAppContext) -> Option<String> {
    use crate::terminal::start_wait::Waiting;
    zone.agent.read_with(cx, |agent, cx| match agent.waiting(cx) {
        Some(Waiting::Base(base)) => Some(base.reason),
        Some(Waiting::Secrets(_)) | None => None,
    })
}

/// `windows-env-from-registry` decision 4: a Continue in a new session
/// (the same wiring as a new zone's start) whose base environment can't be
/// read waits behind the overlay with Check again, and the session's thread
/// spawns nothing; once a read works it goes on with the base.
#[test]
fn a_respawn_whose_base_couldnt_be_read_waits_and_goes_on_after_check_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let works = std::sync::Arc::new(AtomicBool::new(false));
    let mut cx = app();
    cx.update(|cx| cx.set_global(base_that_works_when(&works)));
    let mut zone = ended_zone(Continuation::Load, &mut cx);
    zone.sink.lost("the terminal server no longer has session 7");
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    let reason = base_reason(&zone, &cx).expect("the zone waits for the base");
    assert!(reason.contains("no profile"), "{reason}");
    assert_eq!(zone.agent.read_with(&cx, |agent, cx| agent.waiting(cx).map(|w| w.action().0)), Some(Some("Check again")));

    // Still failing: still waiting, with the new reason.
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    assert!(base_reason(&zone, &cx).is_some(), "still waiting");

    works.store(true, Ordering::SeqCst);
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    assert_eq!(base_reason(&zone, &cx), None, "no longer waiting");
    let starts = zone.take_starts();
    let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
    assert_eq!(request.env.get("FROM_BASE").map(String::as_str), Some("1"), "the base it waited for");
    zone.feed_new(&[conversation(Continuation::Load), ready()]);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, cx| assert!(agent.waiting(cx).is_none()));
}

/// The zone has one note: what a start says about its secrets and about
/// its base environment both show, once each.
#[test]
fn a_zones_note_holds_each_line_a_start_says_once() {
    let mut model = crate::agent::model::ChatModel::new("Fake", None);
    model.add_note("went without A");
    model.add_note("fell back");
    model.add_note("went without A");
    assert_eq!(model.note(), Some("went without A; fell back"));
}

/// `agents-clear-rename` 5.2: a live clear asks the window to drop the
/// tab's manual title, saying whether the agent lists the earlier
/// conversation; a replayed one says nothing.
#[test]
fn a_live_clear_tells_the_window() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    zone.feed(&[ready(), added(1, user("hi"))]);
    settle(&cx);
    zone.feed(&[Event::Cleared { through: crate::agent::transcript::EntryId(1), listed: true }, ready()]);
    settle(&cx);
    assert_eq!(drained(&mut asks), [AgentAsk::Cleared]);
    // An agent that lists no conversations clears the same way.
    zone.feed(&[Event::Cleared { through: crate::agent::transcript::EntryId(1), listed: false }]);
    settle(&cx);
    assert_eq!(drained(&mut asks), [AgentAsk::Cleared]);
}

/// `agents-clear-rename` 5.2: `/rename TITLE` through the conversation's
/// title only asks the window to retitle the tab; through the agent's own
/// command it also sends the prompt `/rename TITLE`; `/rename` alone asks
/// for the title, holding the conversation's.
#[test]
fn rename_goes_by_the_title_or_the_agents_command() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    let titled = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation: Continuation::Resume,
        title: Some("Old".into()),
        usage: None,
        retitle: true,
        fork: false,
        details: Default::default(),
    };
    zone.feed(&[Event::Conversation { conversation: titled.clone() }, ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/rename   Fix the build  ", false, cx));
    assert_eq!(drained(&mut asks), [AgentAsk::Rename("Fix the build".into())]);
    assert!(zone.take_calls().is_empty(), "the tab's title renames it");
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/rename", false, cx));
    assert_eq!(drained(&mut asks), [AgentAsk::RenamePrompt { initial: "Old".into() }]);

    // An agent that renames by its own command.
    let untitled = Conversation { retitle: false, ..titled };
    let rename = crate::agent::transcript::SlashCommand { name: "rename".into(), description: String::new(), hint: None, skill: None, sets: None, prefix: false };
    zone.feed(&[Event::Conversation { conversation: untitled }, Event::commands(vec![rename])]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/rename Build", false, cx));
    assert_eq!(drained(&mut asks), [AgentAsk::Rename("Build".into())]);
    assert_eq!(zone.take_calls(), [Call::Prompt("/rename Build".into())]);
}

/// Events fed through the sink reach the model, in order; the entity says
/// what changed (splices, the status with its notice, the title) and the
/// first prompt goes once, on the first live `Ready`.
#[test]
fn events_through_the_sink_reach_the_model_and_the_first_prompt_goes_once() {
    let mut cx = app();
    let mut zone = Zone::new(Some("hello there"), &mut cx);
    let mut terminal_events = cx.events::<ZoneEvent, _>(&zone.agent);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);

    // The prompt goes to the server as the agent starts, which queues it
    // (`agents-fast-start`).
    zone.feed(&[Event::Agent { state: AgentState::starting() }]);
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("hello there".into())]);
    assert_eq!(drained(&mut terminal_events), [ZoneEvent::Status(None)], "live: idle");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().phase(), &AgentPhase::Live(AgentState::starting()));
        assert_eq!(agent.title(), "Fake");
    });

    zone.feed(&[ready()]);
    settle(&cx);
    assert!(zone.take_calls().is_empty(), "once");
    assert_eq!(
        drained(&mut terminal_events),
        [ZoneEvent::Status(None)],
        "ready; the agent's own name doesn't retitle the zone"
    );
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.title(), "Fake");
        assert_eq!(agent.status(), Some(State::Idle));
        assert_eq!(agent.model().prompt_status(), model::PromptStatus::Submitted, "the first prompt is in flight");
    });

    // The turn: the user's entry and the agent's reply are folded and
    // drawn; the reply to the first prompt changes no draft.
    zone.sink.reply(1, Ok(()));
    zone.feed(&[added(1, user("hello there")), Event::Turn { state: TurnState::Working }, added(2, agent("Hi!"))]);
    settle(&cx);
    let splices = drained(&mut updates);
    assert!(
        splices.iter().all(|update| matches!(update, AgentUpdate::Splices(_))),
        "only the list changes: {splices:?}"
    );
    // The working row's insert, after the blocks' (OpenSpec change
    // `agents-zone-focus-and-scroll`, decision 5).
    let blocks = zone.agent.read_with(&cx, |agent, _| agent.model().blocks().len());
    let last = splices
        .iter()
        .rev()
        .find_map(|update| if let AgentUpdate::Splices(splices) = update { splices.last().cloned() } else { None });
    assert_eq!(last, Some(model::Splice { range: blocks..blocks, count: 1 }), "the working row, last");
    assert_eq!(zone.agent.read_with(&cx, |agent, _| agent.model().working_row()), Some(model::WorkingRow::Working));
    assert_eq!(drained(&mut terminal_events), [ZoneEvent::Status(None)], "working");
    zone.feed(&[Event::Turn { state: TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn } }]);
    settle(&cx);
    let events = drained(&mut terminal_events);
    let [ZoneEvent::Status(Some(notice))] = events.as_slice() else { panic!("a done notice: {events:?}") };
    assert_eq!((notice.source, notice.title.as_str(), notice.body.as_str()), (Source::Agent, "Fake", "Done"));
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().blocks().len(), 2);
        assert_eq!(agent.status(), Some(State::Done));
    });

    // A replay (a reattach) sends nothing again.
    zone.sink.replay(true);
    zone.feed(&[ready(), added(1, user("hello there")), added(2, agent("Hi!"))]);
    zone.sink.replay(false);
    settle(&cx);
    assert!(zone.take_calls().is_empty(), "the first prompt went once");
    assert_eq!(zone.agent.read_with(&cx, |agent, _| agent.model().blocks().len()), 2);
}

/// The question the entity tests ask (OpenSpec change
/// `agents-form-elicitation`): `Which database?`, a required single-select
/// `Engine` and an optional text field `Version`.
fn database_question() -> Entry {
    use crate::agent::transcript::{Choice, Field, FieldKind, Form};
    let choice = |value: &str| Choice { value: value.into(), title: value.into(), description: None, preview: None };
    let engine = Field {
        key: "engine".into(),
        title: Some("Engine".into()),
        description: None,
        required: true,
        secret: false,
        kind: FieldKind::Single { choices: vec![choice("Postgres"), choice("SQLite")], default: None, other: None },
    };
    let version = Field {
        key: "version".into(),
        title: Some("Version".into()),
        description: None,
        required: false,
        secret: false,
        kind: FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: None },
    };
    let form = Form { title: None, description: None, fields: vec![engine, version] };
    Entry::Question { call: None, message: "Which database?".into(), form, outcome: None }
}

/// `agents-form-elicitation` 4.1 and 4.3: a question blocks the zone and
/// notifies once, live, with its message and its fields' titles; a replay
/// raises none. A skip goes out as `AGENT_REPLY` for its entry, a submit
/// only once the draft is valid, and a refusal shows beside its card.
#[test]
fn a_question_blocks_and_notifies_and_its_reply_goes_out() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut terminal_events = cx.events::<ZoneEvent, _>(&zone.agent);
    zone.feed(&[ready(), added(1, user("hi")), Event::Turn { state: TurnState::Working }]);
    settle(&cx);
    drained(&mut terminal_events);
    zone.feed(&[added(2, database_question())]);
    settle(&cx);
    let events = drained(&mut terminal_events);
    let [ZoneEvent::Status(Some(notice))] = events.as_slice() else { panic!("a question's notice: {events:?}") };
    assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Fake needs an answer", "Which database?\nEngine · Version"));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.status(), Some(State::Blocked)));

    // The required engine isn't picked: a submit sends nothing.
    zone.agent.update(&mut cx, |agent, cx| agent.reply(EntryId(2), true, cx));
    assert!(zone.take_calls().is_empty(), "an invalid draft sends nothing");
    zone.agent.update(&mut cx, |agent, cx| agent.reply(EntryId(2), false, cx));
    assert_eq!(zone.take_calls(), [Call::Reply(2, Reply::Skip)]);
    zone.sink.reply(1, Err("session 7: question 2 was already answered".into()));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        // Still waiting here: beside its card (decision 11).
        assert_eq!(agent.model().question_refusal(EntryId(2)), Some("session 7: question 2 was already answered"));
        assert_eq!(agent.model().refusal(), None);
    });

    // A reattach's replay of the same waiting question raises no notice.
    zone.sink.replay(true);
    zone.feed(&[ready(), added(1, user("hi")), Event::Turn { state: TurnState::Working }, added(2, database_question())]);
    zone.sink.replay(false);
    settle(&cx);
    let events = drained(&mut terminal_events);
    assert!(events.iter().all(|event| matches!(event, ZoneEvent::Status(None))), "no notice from a replay: {events:?}");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.status(), Some(State::Blocked)));
}

/// `agents-form-elicitation` 4.6 (decision 14): the agent's own turn shows
/// working and ends done, notifying as a turn of Brindle's does; one the
/// user stopped ends idle, with no notice, and a replay raises none.
#[test]
fn the_agents_own_turn_works_and_ends_done() {
    use crate::agent::transcript::AgentTurn;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut terminal_events = cx.events::<ZoneEvent, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    drained(&mut terminal_events);
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Running }]);
    settle(&cx);
    assert_eq!(drained(&mut terminal_events), [ZoneEvent::Status(None)], "working");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.status(), Some(State::Working));
        assert_eq!(agent.model().working_row(), Some(model::WorkingRow::Agent { profile: "Fake".into() }));
        assert!(agent.model().cancel(), "the agent's own turn can be stopped");
    });
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Idle }]);
    settle(&cx);
    let events = drained(&mut terminal_events);
    let [ZoneEvent::Status(Some(notice))] = events.as_slice() else { panic!("a done notice: {events:?}") };
    assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Fake", "Done"));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.status(), Some(State::Done)));

    // Stopped: idle, no notice.
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Running }]);
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Stopping }]);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().working_row(), Some(model::WorkingRow::Stopping));
        // OpenSpec change `agents-stop-own-turn`: the agent may never end it.
        assert!(agent.model().cancel(), "a second stop goes to the server");
    });
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Idle }]);
    settle(&cx);
    assert!(drained(&mut terminal_events).iter().all(|event| matches!(event, ZoneEvent::Status(None))), "no notice");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.status(), Some(State::Idle)));

    // A replay of a turn that ran and ended raises none.
    zone.sink.replay(true);
    zone.feed(&[ready(), Event::AgentTurn { state: AgentTurn::Running }, Event::AgentTurn { state: AgentTurn::Idle }]);
    zone.sink.replay(false);
    settle(&cx);
    let events = drained(&mut terminal_events);
    assert!(events.iter().all(|event| matches!(event, ZoneEvent::Status(None))), "no notice from a replay: {events:?}");
}

/// A prompt goes through the model's decision; its answer clears the draft
/// or shows the refusal; a request that couldn't go is refused locally.
#[test]
fn prompts_go_through_the_model_and_their_answers_come_back() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("  ", false, cx));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("go", true, cx));
    assert!(zone.take_calls().is_empty(), "blank and composing send nothing");
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("go", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("go".into())]);
    zone.sink.reply(1, Ok(()));
    settle(&cx);
    assert_eq!(drained(&mut updates), [AgentUpdate::PromptTaken]);

    zone.agent.update(&mut cx, |agent, cx| agent.prompt("again", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("again".into())]);
    zone.sink.reply(2, Err("the agent isn't ready".into()));
    settle(&cx);
    assert!(drained(&mut updates).is_empty(), "a refused prompt keeps its draft");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), Some("the agent isn't ready")));

    zone.refuse.set(Some(NotSent::Gone));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("lost", false, cx));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), Some(UNSENT)));
    zone.refuse.set(None);

    // Cancel, resend, unqueue and answer go only when the model has
    // something for them.
    zone.agent.update(&mut cx, |agent, cx| {
        agent.cancel(cx);
        agent.resend(cx);
        agent.unqueue(cx);
        agent.answer(EntryId(9), "allow-once", cx);
    });
    assert_eq!(zone.take_calls(), [Call::Prompt("lost".into())], "nothing else to act on");
    zone.feed(&[Event::Turn { state: TurnState::Working }, Event::Queue { slot: Slot::waiting("next") }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| {
        agent.cancel(cx);
        agent.unqueue(cx);
    });
    assert_eq!(zone.take_calls(), [Call::Cancel, Call::Unqueue]);
}

/// A first prompt the agent never got ready for becomes the draft.
#[test]
fn a_first_prompt_becomes_the_draft_when_the_agent_fails_to_start() {
    let mut cx = app();
    let mut zone = Zone::new(Some("do it"), &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.sink.failed(&anyhow::anyhow!("no helper"));
    settle(&cx);
    assert_eq!(drained(&mut updates), [AgentUpdate::SetDraft("do it".into())]);
    assert!(zone.take_calls().is_empty());
    zone.agent.read_with(&cx, |agent, _| {
        assert!(matches!(agent.model().phase(), AgentPhase::NotStarted(_)));
        assert_eq!(agent.server_session(), None, "a session that never started isn't kept");
    });
}

/// The link going down and coming back, the exit, closing and quitting.
#[test]
fn life_events_and_leaving_the_session() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready()]);
    zone.sink.link_down();
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().link(), Link::Reconnecting);
        assert_eq!(agent.server_session(), Some((7, None)));
    });
    zone.sink.replay(true);
    zone.feed(&[ready()]);
    zone.sink.replay(false);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().link(), Link::Up));

    zone.agent.read_with(&cx, |agent, _| agent.set_layout(Some(serde_json::json!({"zones": 1}))));
    zone.agent.update(&mut cx, |agent, _| {
        agent.quit_with(None);
        agent.close();
    });
    assert_eq!(
        zone.take_calls(),
        [Call::Layout(Some(serde_json::json!({"zones": 1}))), Call::Detach(None)],
        "a quit detaches once; nothing more goes"
    );
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.server_session(), None));

    let mut ended = Zone::new(None, &mut cx);
    ended.feed(&[ready()]);
    ended.sink.exited(Some(0));
    settle(&cx);
    ended.agent.read_with(&cx, |agent, _| assert_eq!(agent.server_session(), None, "an ended session isn't kept"));
    ended.agent.update(&mut cx, |agent, _| agent.close());
    assert_eq!(ended.take_calls(), [Call::Close]);
}

/// Once a quit has left the session, nothing more goes through it: no
/// prompt, layout, close or second detach.
#[test]
fn a_quit_leaves_and_sends_nothing_more() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready()]);
    settle(&cx);
    let layout = Some(serde_json::json!({"zones": 1}));
    zone.agent.update(&mut cx, |agent, cx| {
        agent.quit_with(layout.clone());
        agent.prompt("after the quit", false, cx);
        agent.set_layout(layout.clone());
        agent.close();
        agent.quit_with(None);
    });
    assert_eq!(zone.take_calls(), [Call::Detach(layout)], "one detach, then nothing");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.server_session(), None));
}

/// A zone whose start failed has no session to send to: its input is
/// disabled as not started, a prompt sends nothing, and so does leaving.
#[test]
fn a_failed_start_refuses_a_prompt_as_today() {
    let mut cx = app();
    let mut zone = Zone::no_server(&mut cx);
    zone.sink.failed(&anyhow::anyhow!("the terminal server is too old"));
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("hello", false, cx));
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().prompt_status(), model::PromptStatus::Disabled(model::DisabledWhy::NotStarted));
        assert_eq!(agent.server_session(), None);
    });
    zone.agent.update(&mut cx, |agent, _| {
        agent.set_layout(None);
        agent.close();
    });
    assert!(zone.take_calls().is_empty());
}

// `agents-session-recovery` 4.3: continuing a conversation.

fn conversation(continuation: Continuation) -> Event {
    let conversation = Conversation {
        id: "sess-1".into(),
        cwd: "/home/u/src".into(),
        continuation,
        title: None,
        usage: None,
        retitle: false,
        fork: false,
        details: Default::default(),
    };
    Event::Conversation { conversation }
}

fn exited() -> Event {
    Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "boom".into() } }
}

fn notice(text: &str) -> Entry {
    Entry::Notice { level: NoticeLevel::Info, weight: crate::agent::transcript::NoticeWeight::Normal, text: text.into() }
}

/// A zone of the `Fake` agent profile whose agent ran one turn, with a
/// conversation `continuation` offers, then exited.
fn ended_zone(continuation: Continuation, cx: &mut gpui::TestAppContext) -> Zone {
    set_config(FAKE_PROFILE, cx);
    let mut zone = Zone::new(None, cx);
    zone.feed(&[conversation(continuation), ready(), added(1, user("hi")), added(2, agent("Hello!")), exited()]);
    settle(cx);
    zone
}

/// `Restart`: `AGENT_RESTART` with the profile's command, arguments and
/// environment (as a new zone's: no terminal variables); the zone says the
/// agent is starting, then the continue's events show the agent ready on
/// the same session, the earlier turn kept.
#[test]
fn a_restart_sends_agent_restart_and_the_agent_comes_back_on_the_same_session() {
    let mut cx = app();
    let mut zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.read_with(&cx, |agent, cx| assert_eq!(agent.offer(cx), Offer::Restart));
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    // The restart's base environment is read off the UI thread first.
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Restart(request)] = calls.as_slice() else { panic!("one restart: {calls:?}") };
    assert_eq!((request.command.as_str(), request.args.as_slice()), ("fake-acp", &["--acp".to_string()][..]));
    for name in crate::agent::spawn::TERMINAL_ONLY {
        assert!(!request.env.contains_key(name), "{name}");
    }
    assert!(zone.take_starts().is_empty(), "the same session");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().phase(), &AgentPhase::Live(AgentState::starting()));
    });

    zone.sink.reply(1, Ok(()));
    zone.feed(&[
        added(3, notice("the agent was started again to continue the conversation")),
        Event::Agent { state: AgentState::starting() },
        conversation(Continuation::Resume),
        ready(),
    ]);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        assert!(matches!(agent.model().phase(), AgentPhase::Live(AgentState::Ready { .. })));
        assert_eq!(agent.model().blocks().len(), 3, "the earlier turn and the notice");
        assert_eq!(agent.server_session(), Some((7, None)));
    });
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("again", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("again".into())]);
}

/// `windows-env-from-registry` 2.2: a restart is built over the base
/// environment its source gives, read off the UI thread, so a variable added
/// since Brindle launched reaches an agent started again.
#[test]
fn a_restart_runs_over_the_base_environment_read_for_it() {
    use crate::session_env::LocalBase;
    let mut cx = app();
    cx.update(|cx| {
        cx.set_global(crate::terminal::start_base::BaseSource::standing_in(|| {
            Ok(LocalBase::of(vec![("OPENAI_BASE_URL".into(), "https://example.test".into())]))
        }));
    });
    let zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Restart(request)] = calls.as_slice() else { panic!("one restart: {calls:?}") };
    assert_eq!(request.env.get("OPENAI_BASE_URL").map(String::as_str), Some("https://example.test"), "{:?}", request.env);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().note(), None));
}

/// Decision 4: a restart whose base can't be read isn't sent, and the zone
/// shows the overlay with the reason (the Continue conversation button's
/// scenario while the Windows environment can't be read); it is sent, with
/// the base, once a read works.
#[test]
fn a_restart_whose_base_couldnt_be_read_waits_and_goes_on_after_check_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let works = std::sync::Arc::new(AtomicBool::new(false));
    let mut cx = app();
    cx.update(|cx| cx.set_global(base_that_works_when(&works)));
    let zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    assert!(zone.take_calls().is_empty(), "no restart is sent while the base can't be read");
    assert!(base_reason(&zone, &cx).is_some_and(|reason| reason.contains("no profile")), "the overlay's reason");
    // Pressing Continue again replaces the wait, and still sends nothing.
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    assert!(zone.take_calls().is_empty());

    works.store(true, Ordering::SeqCst);
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Restart(request)] = calls.as_slice() else { panic!("one restart: {calls:?}") };
    assert_eq!(request.env.get("FROM_BASE").map(String::as_str), Some("1"), "the base it waited for");
    assert_eq!(base_reason(&zone, &cx), None, "no longer waiting");
}

/// `agents-resume-asks-directory` decision 4: a chooser started for a
/// directory a person chose sends it as they wrote it and requires it, so
/// the server refuses one that went away; one started where it was asked
/// (`Asked`) requires nothing; and a zone started in a chosen directory
/// (`spawn_in`) requires it too. This reads the request the zone's
/// start builds, not a test's own copy of the shaping.
#[test]
fn a_start_in_a_chosen_directory_requires_it_and_one_asked_for_doesnt() {
    use crate::agent::spawn::ChoosingDir;
    use brindle_remote_protocol::client::SpawnStart;
    let mut cx = app();
    set_config(FAKE_PROFILE, &mut cx);
    let profile = cx.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let request_of = |zone: Zone, cx: &gpui::TestAppContext| {
        settle(cx);
        let starts = zone.take_starts();
        let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
        (**request).clone()
    };

    let chosen = Zone::spawning_choosing(&profile, ChoosingDir::Chosen("~/src/web".into()), &mut cx);
    let request = request_of(chosen, &cx);
    assert_eq!(request.start, Some(SpawnStart::Choose));
    assert_eq!((request.cwd.as_deref(), request.cwd_required), (Some("~/src/web"), true), "as typed, and required");

    let asked = Zone::spawning_choosing(&profile, ChoosingDir::Asked(Some("/srv/app".into())), &mut cx);
    let request = request_of(asked, &cx);
    assert_eq!(request.start, Some(SpawnStart::Choose));
    assert_eq!((request.cwd.as_deref(), request.cwd_required), (Some("/srv/app"), false), "asked, not required");

    let anywhere = Zone::spawning_choosing(&profile, ChoosingDir::Asked(None), &mut cx);
    assert!(!request_of(anywhere, &cx).cwd_required);

    let picked = Zone::spawning_in(&profile, "/srv/api".into(), &mut cx);
    let request = request_of(picked, &cx);
    assert_eq!((request.start, request.cwd.as_deref(), request.cwd_required), (None, Some("/srv/api"), true));
}

/// Task 2.3, "new agent zones": a new zone's start whose base can't be read
/// is made, but its session's thread builds no request and spawns nothing
/// while the zone shows the overlay with Check again; once a read works
/// the one spawn it makes carries the base.
#[test]
fn a_new_zone_whose_base_couldnt_be_read_waits_and_spawns_once_after_check_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let works = std::sync::Arc::new(AtomicBool::new(false));
    let mut cx = app();
    cx.update(|cx| cx.set_global(base_that_works_when(&works)));
    set_config(FAKE_PROFILE, &mut cx);
    let profile = cx.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = Zone::spawning(&profile, &mut cx);
    settle(&cx);
    let reason = base_reason(&zone, &cx).expect("the zone waits for the base");
    assert!(reason.contains("no profile"), "{reason}");
    assert_eq!(zone.agent.read_with(&cx, |agent, cx| agent.waiting(cx).map(|w| w.action().0)), Some(Some("Check again")));
    assert_eq!(zone.starts.borrow().len(), 1, "the start was made; its thread waits for the base");

    // Still failing: still waiting, nothing sent.
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    assert!(base_reason(&zone, &cx).is_some(), "still waiting");

    works.store(true, Ordering::SeqCst);
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    assert_eq!(base_reason(&zone, &cx), None, "no longer waiting");
    let starts = zone.take_starts();
    let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
    assert_eq!(request.env.get("FROM_BASE").map(String::as_str), Some("1"), "the base it waited for");
}

/// Task 2.3, "agent restarts": `/clear` whose restart can't be built for
/// want of the base sends no `AGENT_CLEAR` and keeps the clear under way
/// behind the overlay; once a read works it sends one, with the base.
#[test]
fn a_clear_whose_base_couldnt_be_read_waits_and_is_sent_once_after_check_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let works = std::sync::Arc::new(AtomicBool::new(false));
    let mut cx = app();
    cx.update(|cx| cx.set_global(base_that_works_when(&works)));
    set_config(FAKE_PROFILE, &mut cx);
    let mut zone = Zone::new(None, &mut cx);
    zone.clears.set(true);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("/clear", false, cx));
    settle(&cx);
    assert!(base_reason(&zone, &cx).is_some_and(|reason| reason.contains("no profile")), "the overlay's reason");
    assert!(zone.take_calls().is_empty(), "no AGENT_CLEAR while the base can't be read");
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().clearing(), "the clear is still under way"));

    works.store(true, Ordering::SeqCst);
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Clear(Some(restart))] = calls.as_slice() else { panic!("one clear with the restart: {calls:?}") };
    assert_eq!(restart.env.get("FROM_BASE").map(String::as_str), Some("1"), "the base it waited for");
    assert_eq!(base_reason(&zone, &cx), None, "no longer waiting");
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().clearing(), "a clear is under way until the agent answers"));
}

/// Design 4, "a start held by secrets takes its secrets first and reads the
/// base after", for a restart: while the store is locked the restart shows
/// the secrets overlay and has read nothing; after the unlock it reads the
/// base once, shows that read's reason, and goes on, with the secret and the
/// base, once a read works.
#[test]
fn a_restart_held_by_secrets_reads_the_base_only_after_them() {
    use crate::secrets::Secrets;
    use crate::secrets::store::Store;
    use crate::secrets::store::stand_in::{Fixture, Outcome};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    let (works, reads) = (std::sync::Arc::new(AtomicBool::new(false)), std::sync::Arc::new(AtomicU32::new(0)));
    let mut cx = app();
    cx.update(|cx| {
        let (works, reads) = (works.clone(), reads.clone());
        cx.set_global(crate::terminal::start_base::BaseSource::standing_in(move || {
            let read = reads.fetch_add(1, Ordering::SeqCst) + 1;
            if works.load(Ordering::SeqCst) {
                Ok(crate::session_env::LocalBase::of(vec![("FROM_BASE".into(), "1".into())]))
            } else {
                Err(crate::session_env::BaseEnvError::Block(std::io::Error::other(format!("no profile (read {read})"))))
            }
        }));
    });
    let zone = ended_zone(Continuation::Resume, &mut cx);
    set_config(&format!("{FAKE_PROFILE}secrets = {{ AGENT_KEY = \"tok\" }}\n"), &mut cx);
    let fixture = Fixture {
        unavailable: None,
        locked: true,
        prompts: vec![Outcome::Accept],
        secrets: [("tok".to_string(), "v1".to_string())].into_iter().collect(),
        ..Default::default()
    };
    let (_locks, watch) = futures::channel::mpsc::unbounded();
    cx.update(|cx| Secrets::install(Store::stand_in(fixture), watch, cx));
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    let secrets_first = zone.agent.read_with(&cx, |agent, cx| agent.waiting(cx).is_some_and(|waiting| waiting.secrets().is_some()));
    assert!(secrets_first, "the secrets overlay while locked");
    assert_eq!(reads.load(Ordering::SeqCst), 0, "no base read while secrets hold the restart");

    cx.update(Secrets::ask_unlock);
    settle(&cx);
    assert_eq!(reads.load(Ordering::SeqCst), 1, "one read, after the unlock");
    assert!(base_reason(&zone, &cx).is_some_and(|reason| reason.contains("read 1")), "the reason of that read");
    assert!(zone.take_calls().is_empty(), "nothing sent while the base can't be read");

    works.store(true, Ordering::SeqCst);
    cx.update(crate::terminal::start_base::BaseWaits::ask_recheck);
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Restart(request)] = calls.as_slice() else { panic!("one restart: {calls:?}") };
    assert_eq!(request.env.get("AGENT_KEY").map(String::as_str), Some("v1"), "the secret");
    assert_eq!(request.env.get("FROM_BASE").map(String::as_str), Some("1"), "the base");
}

/// Another machine's start waits for no local base, and a local start's
/// session thread waits for the base it was handed.
#[test]
fn only_a_local_start_waits_for_a_base() {
    use crate::terminal::start_base;
    assert_eq!(Agent::base_vars(None), Some(Vec::new()), "a remote start has its own environment");
    let (send, receive) = std::sync::mpsc::channel();
    send.send(crate::session_env::LocalBase::of(vec![("A".into(), "1".into())])).unwrap();
    let held = |receive| Some(start_base::Base::Held(start_base::OnThread::for_test(receive)));
    assert_eq!(Agent::base_vars(held(receive)), Some(vec![("A".into(), "1".into())]));
    let (send, receive) = std::sync::mpsc::channel::<crate::session_env::LocalBase>();
    drop(send);
    assert_eq!(Agent::base_vars(held(receive)), None, "a dropped start");
}

/// A refused restart shows the refusal and the ended agent again.
#[test]
fn a_refused_restart_shows_why() {
    let mut cx = app();
    let mut zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    assert!(matches!(zone.take_calls().as_slice(), [Call::Restart(_)]));
    zone.sink.reply(zone.last_request(), Err("session 7: the agent can't continue this conversation".into()));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, cx| {
        assert!(matches!(agent.model().phase(), AgentPhase::Live(AgentState::Exited { .. })));
        assert_eq!(agent.model().refusal(), Some("session 7: the agent can't continue this conversation"));
        assert_eq!(agent.offer(cx), Offer::Restart, "offered again");
    });
    // One that couldn't go says so.
    zone.refuse.set(Some(NotSent::Gone));
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), Some(UNSENT)));
}

/// `Respawn`: the server lost the session, so a new one continues the
/// conversation (`SPAWN_AGENT` naming it, in its directory); the zone
/// keeps its place and shows the old conversation until the new session's
/// events replace it, then sends through the new session.
#[test]
fn a_respawn_starts_a_new_session_continuing_the_conversation() {
    let mut cx = app();
    let mut zone = ended_zone(Continuation::Load, &mut cx);
    zone.sink.lost("the terminal server no longer has session 7");
    settle(&cx);
    zone.agent.read_with(&cx, |agent, cx| {
        assert!(matches!(agent.offer(cx), Offer::Respawn { .. }));
        assert_eq!(agent.server_session(), None);
    });
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    settle(&cx);
    let starts = zone.take_starts();
    let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
    assert_eq!(
        request.conversation,
        Some(brindle_remote_protocol::client::AgentConversation { id: "sess-1".into(), cwd: "/home/u/src".into(), kept: Vec::new() })
    );
    assert_eq!((request.cwd.as_deref(), request.command.as_str()), (Some("/home/u/src"), "fake-acp"));
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().phase(), &AgentPhase::Connecting);
        assert_eq!(agent.model().blocks().len(), 2, "the old conversation, until the new one comes");
        assert_eq!(agent.directory().map(|dir| dir.to_string_lossy().into_owned()).as_deref(), Some("/home/u/src"));
    });

    zone.feed_new(&[
        added(1, notice("this continues an earlier conversation; what follows is the agent's replay of it")),
        added(2, user("hi")),
        added(3, agent("Hello!")),
        conversation(Continuation::Load),
        ready(),
    ]);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        assert!(matches!(agent.model().phase(), AgentPhase::Live(AgentState::Ready { .. })));
        assert_eq!(agent.model().blocks().len(), 3, "the new session's log");
        assert_eq!(agent.server_session(), Some((8, None)), "the new session");
    });
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("next", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("next".into())]);
}

/// `agents-session-list` 5.4: a stopped zone's New conversation closes its
/// session and starts a new one in its directory with no conversation;
/// a listed conversation chosen into it starts one continuing that; a
/// choosing zone's New conversation is `AGENT_CHOOSE` with none, and
/// Conversations… asks the window.
#[test]
fn a_stopped_zone_starts_anew_or_takes_a_listed_conversation() {
    let mut cx = app();
    let zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.update(&mut cx, |agent, cx| agent.new_conversation(cx));
    assert_eq!(zone.take_calls(), [Call::Close]);
    settle(&cx);
    let starts = zone.take_starts();
    let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
    assert_eq!((request.conversation.as_ref(), request.start), (None, None));
    assert_eq!(request.cwd.as_deref(), Some("/home/u/src"), "the conversation's directory");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().phase(), &AgentPhase::Connecting);
        assert_eq!(agent.model().conversation(), None, "the old conversation is forgotten");
    });

    let listed = ended_zone(Continuation::Resume, &mut cx);
    listed.agent.update(&mut cx, |agent, cx| agent.continue_listed("other", None, cx));
    assert_eq!(listed.take_calls(), [Call::Close]);
    settle(&cx);
    let starts = listed.take_starts();
    let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
    let conversation = request.conversation.as_ref().map(|c| (c.id.as_str(), c.cwd.as_str()));
    assert_eq!(conversation, Some(("other", "/home/u/src")));

    let mut choosing = Zone::new(None, &mut cx);
    choosing.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    settle(&cx);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = cx.update(|cx| {
        let asked = asked.clone();
        cx.subscribe(&choosing.agent, move |_, event: &AgentAsk, _| asked.borrow_mut().push(event.clone()))
    });
    choosing.agent.update(&mut cx, |agent, cx| agent.ask_conversations(cx));
    settle(&cx);
    assert_eq!(asked.borrow().as_slice(), [AgentAsk::Conversations]);
    choosing.agent.update(&mut cx, |agent, cx| agent.new_conversation(cx));
    assert_eq!(choosing.take_calls(), [Call::Choose(None, Vec::new())]);
    assert!(choosing.take_starts().is_empty(), "the same session");
}

/// `agents-remote-home-paths` decision 1: a zone on a remote started in
/// `~/src` starts again there as it was written, not in the directory the
/// host's stated home makes of it: the agent's `HOME` may be another (here
/// `/data/u`, which its conversation ran under).
#[test]
fn a_zone_started_from_home_starts_again_in_its_directory_as_written() {
    let mut cx = app();
    set_config(FAKE_PROFILE, &mut cx);
    let target =
        crate::config::RemoteTarget::Ssh { host: "a8.invalid".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() };
    let a8 = Host::named("A8", target);
    let stopped = || {
        let mut zone = cx.update(|cx| {
            let profile = Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone();
            Zone::linked_on(&a8, &profile, None, Some(PathBuf::from("~/src")), cx)
        });
        *zone.home.borrow_mut() = HostHome::parse("/home/u", brindle_term_core::shell_integration::PathStyle::Posix);
        let Event::Conversation { conversation } = conversation(Continuation::Resume) else { unreachable!("a conversation") };
        let conversation = Conversation { cwd: "/data/u/src".into(), ..conversation };
        zone.feed(&[Event::Conversation { conversation }, ready(), added(1, user("hi")), exited()]);
        settle(&cx);
        zone
    };
    let (anew, listed) = (stopped(), stopped());
    anew.agent.update(&mut cx, |agent, cx| agent.new_conversation(cx));
    // A listed conversation is tied to the full path its lister was in.
    listed.agent.update(&mut cx, |agent, cx| agent.continue_listed("other", Some("/data/u/src".into()), cx));
    settle(&cx);
    for (zone, dir, conversation) in [(&anew, "~/src", None), (&listed, "/data/u/src", Some("/data/u/src"))] {
        let starts = zone.take_starts();
        let [Start::Spawn(request)] = starts.as_slice() else { panic!("one spawn: {starts:?}") };
        assert_eq!(request.cwd.as_deref(), Some(dir));
        assert_eq!(request.conversation.as_ref().map(|conversation| conversation.cwd.as_str()), conversation);
        zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.directory(), Some(&PathBuf::from(dir))));
    }
}

/// No offer, nothing sent: an agent that can't continue, a profile that
/// is gone, a session started with another profile than the zone's.
#[test]
fn nothing_is_continued_without_an_offer() {
    let mut cx = app();
    let zone = ended_zone(Continuation::Neither, &mut cx);
    zone.agent.read_with(&cx, |agent, cx| assert_eq!(agent.offer(cx), Offer::None(NoOffer::NotOffered)));
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    assert!(zone.take_calls().is_empty());

    let gone = ended_zone(Continuation::Resume, &mut cx);
    set_config("[[profiles]]\nname = \"Shell\"\n", &mut cx);
    gone.agent.read_with(&cx, |agent, cx| {
        assert_eq!(agent.offer(cx), Offer::None(NoOffer::ProfileGone { name: "Fake".into() }));
    });
    gone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    assert!(gone.take_calls().is_empty() && gone.take_starts().is_empty());

    let substitute = ended_zone(Continuation::Resume, &mut cx);
    substitute.agent.update(&mut cx, |agent, _| agent.set_started_with("Old"));
    substitute.agent.read_with(&cx, |agent, cx| {
        assert_eq!(agent.offer(cx), Offer::None(NoOffer::ProfileGone { name: "Old".into() }));
    });
    substitute.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    assert!(substitute.take_calls().is_empty());

    // A renamed profile is still the zone's.
    let renamed = ended_zone(Continuation::Resume, &mut cx);
    set_config(&FAKE_PROFILE.replace("\"Fake\"", "\"Renamed\""), &mut cx);
    renamed.agent.update(&mut cx, |agent, cx| agent.set_profile_name("Renamed", cx));
    renamed.agent.read_with(&cx, |agent, cx| assert_eq!(agent.offer(cx), Offer::Restart));
}

/// A closed zone continues nothing.
#[test]
fn a_closed_zone_continues_nothing() {
    let mut cx = app();
    let zone = ended_zone(Continuation::Resume, &mut cx);
    zone.agent.update(&mut cx, |agent, cx| {
        agent.close();
        agent.continue_conversation(cx);
    });
    assert_eq!(zone.take_calls(), [Call::Close]);
}

// OpenSpec change `agents-login`, task 7.1.

fn methods() -> Vec<crate::agent::transcript::LoginMethod> {
    use crate::agent::transcript::{LoginKind, LoginMethod};
    vec![
        LoginMethod { id: "google".into(), name: "Log in with Google".into(), description: None, kind: LoginKind::Agent },
        LoginMethod {
            id: "cli".into(),
            name: "Log in from the terminal".into(),
            description: None,
            kind: LoginKind::Terminal { args: vec!["--login".into()], env: [("LOGIN_MODE".to_string(), "device".to_string())].into() },
        },
    ]
}

fn login_required() -> Event {
    Event::Agent { state: AgentState::LoginRequired { message: "Authentication required".into(), methods: methods() } }
}

/// An agent method's choice sends `AGENT_LOGIN` once; its refusal shows
/// beside the row; Cancel login while logging in sends `AGENT_CANCEL`.
#[test]
fn a_login_choice_sends_agent_login_and_cancel_login_cancels() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[login_required()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| {
        agent.choose_login("google", cx);
        agent.choose_login("google", cx);
    });
    assert_eq!(zone.take_calls(), [Call::Login("google".into())], "once while it is on its way");
    zone.sink.reply(1, Err("session 7: a login is already running".into()));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().login_note(), Some("session 7: a login is already running")));

    zone.agent.update(&mut cx, |agent, cx| agent.choose_login("google", cx));
    assert_eq!(zone.take_calls(), [Call::Login("google".into())]);
    zone.sink.reply(2, Ok(()));
    zone.feed(&[Event::Agent { state: AgentState::LoggingIn { method: "google".into(), name: "Log in with Google".into() } }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.cancel_login(cx));
    assert_eq!(zone.take_calls(), [Call::Cancel]);
    zone.refuse.set(Some(NotSent::Gone));
    zone.agent.update(&mut cx, |agent, cx| agent.cancel_login(cx));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), Some(UNSENT)));
}

/// A terminal method's choice asks the tree for a login zone; Cancel
/// login asks it to close; the zone's status 0 restarts the agent
/// (`AGENT_RESTART` with the profile's command), another status sends
/// nothing.
#[test]
fn a_terminal_login_opens_a_zone_and_its_success_restarts_the_agent() {
    let mut cx = app();
    set_config(FAKE_PROFILE, &mut cx);
    let mut zone = Zone::new(None, &mut cx);
    let mut login_zones = cx.events::<LoginZone, _>(&zone.agent);
    zone.feed(&[login_required()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.choose_login("cli", cx));
    let opened = drained(&mut login_zones);
    let [LoginZone::Open(plan)] = opened.as_slice() else { panic!("a login zone: {opened:?}") };
    assert_eq!(plan.appended, ["--login"]);
    assert_eq!(plan.env.get("LOGIN_MODE").map(String::as_str), Some("device"));
    assert!(zone.take_calls().is_empty(), "nothing goes to the server");
    zone.agent.update(&mut cx, |agent, cx| agent.cancel_login(cx));
    assert!(matches!(drained(&mut login_zones).as_slice(), [LoginZone::Close]));
    zone.agent.update(&mut cx, |agent, cx| agent.login_zone_ended(model::LoginZoneEnd::Closed, cx));

    zone.agent.update(&mut cx, |agent, cx| agent.choose_login("cli", cx));
    drained(&mut login_zones);
    zone.agent.update(&mut cx, |agent, cx| agent.login_zone_ended(model::LoginZoneEnd::Exited { code: Some(2) }, cx));
    assert!(zone.take_calls().is_empty());
    zone.agent.update(&mut cx, |agent, cx| {
        agent.choose_login("cli", cx);
        agent.login_zone_ended(model::LoginZoneEnd::Exited { code: Some(0) }, cx);
    });
    settle(&cx);
    let calls = zone.take_calls();
    let [Call::Restart(request)] = calls.as_slice() else { panic!("one restart: {calls:?}") };
    assert_eq!((request.command.as_str(), request.args.as_slice()), ("fake-acp", &["--acp".to_string()][..]));
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().phase(), &AgentPhase::Live(AgentState::starting())));
}

/// The first prompt is held, not shown in the input, while the agent needs
/// a login, and goes once the agent starts again (`agents-fast-start`,
/// decision 6).
#[test]
fn a_first_prompt_after_a_login_is_sent_when_the_agent_starts_again() {
    let mut cx = app();
    let mut zone = Zone::new(Some("hello there"), &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[login_required()]);
    settle(&cx);
    assert!(!drained(&mut updates).iter().any(|update| matches!(update, AgentUpdate::SetDraft(_))), "held, not shown");
    assert!(zone.take_calls().is_empty());
    zone.feed(&[Event::Agent { state: AgentState::starting() }, ready()]);
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("hello there".into())]);
}

/// D-1 (`agents-client-state-fixes` task 4.5): a launch's first prompt
/// whose agent is ready before the session's thread handed over the
/// session waits for it, refusing nothing, and goes once it runs, once.
#[test]
fn a_first_prompt_waits_for_the_session_to_run_and_goes_once() {
    let mut cx = app();
    let mut zone = Zone::starting(Some("hello there"), &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    assert!(zone.take_calls().is_empty(), "not sent before the session runs");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().refusal(), None);
        assert_eq!(agent.model().prompt_status(), model::PromptStatus::Starting);
    });

    zone.sink.running();
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("hello there".into())]);
    zone.feed(&[added(1, user("hello there")), ready()]);
    settle(&cx);
    assert!(zone.take_calls().is_empty(), "sent once");
    let drafts = drained(&mut updates).into_iter().filter(|update| matches!(update, AgentUpdate::SetDraft(_)));
    assert_eq!(drafts.count(), 0, "never the draft");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), None));
}

/// `agents-fast-start` decision 10: a prompt with an attachment sent while
/// the agent starts uploads it and then sends the prompt, which the server
/// queues; a second enter in between sends nothing.
#[test]
fn a_prompt_with_an_attachment_sent_while_the_agent_starts_uploads_and_is_queued() {
    use crate::agent::model::{Draft, PromptStatus};
    use brindle_remote_protocol::client::{PromptAttachment, UploadKind};
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[Event::Agent { state: AgentState::starting() }]);
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().prompt_status(), PromptStatus::Starting));
    zone.agent.update(&mut cx, |agent, cx| agent.attach_draft(Draft::text("cargo test", "ok\n"), "the output", cx));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("why?", false, cx));
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Text, "cargo test".into(), b"ok\n".to_vec())]);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("again?", false, cx));
    assert_eq!(zone.take_calls(), [], "no second send while the upload goes");
    zone.sink.reply(1, Ok(()));
    settle(&cx);
    let parts = vec![PromptAttachment::Upload { upload: 1, at: None }];
    assert_eq!(zone.take_calls(), [Call::PromptWith("why?".into(), parts)]);
}

/// `agents-fast-start` decision 6: an older core refuses the handed prompt
/// as not ready; it is held again and goes once more at the next change, and
/// a reply that isn't that refuses it for good, as the draft.
#[test]
fn a_prompt_an_older_core_refused_as_not_ready_is_handed_again_at_ready() {
    use crate::agent::model::ReplyError;
    let mut cx = app();
    let mut zone = Zone::new(Some("hello there"), &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[Event::Agent { state: AgentState::starting() }]);
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("hello there".into())]);
    zone.sink.reply(1, Err(ReplyError::Failed("session 8: the agent isn't ready".into())));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), None));
    assert!(zone.take_calls().is_empty(), "held, not sent in a loop");
    zone.feed(&[ready()]);
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("hello there".into())]);
    zone.sink.reply(2, Err(ReplyError::Failed("session 8: a prompt is already queued".into())));
    settle(&cx);
    assert!(drained(&mut updates).contains(&AgentUpdate::SetDraft("hello there".into())));
}

/// `agents-client-state-fixes` task 4.5: enter before the session runs
/// sends nothing and keeps the text, with no refusal; a send that meets
/// a session still being set up (`NotSent::Starting`) is the same.
#[test]
fn enter_before_the_session_runs_keeps_the_text_without_a_refusal() {
    let mut cx = app();
    let mut zone = Zone::starting(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("early", false, cx));
    assert!(zone.take_calls().is_empty(), "the model holds it");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().refusal(), None));

    // Once it runs the held prompt goes, once (`agents-fast-start`).
    zone.sink.running();
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("early".into())]);
    zone.sink.reply(1, Ok(()));
    settle(&cx);
    assert!(drained(&mut updates).contains(&AgentUpdate::PromptTaken), "its answer empties the input");
    zone.refuse.set(Some(NotSent::Starting));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("raced", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("raced".into())]);
    settle(&cx);
    assert!(drained(&mut updates).is_empty(), "the input keeps its text");
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().refusal(), None);
        assert_eq!(agent.model().prompt_status(), model::PromptStatus::Ready, "nothing waits for an answer");
    });
}

/// `agents-option-restore-fresh` 5.3: a choosing zone's choice (the
/// palette's, `-c`'s or `-r`'s) brings the values the app keeps for the
/// conversation, and New conversation none.
#[test]
fn a_choice_brings_the_conversations_kept_values() {
    use brindle_remote_protocol::client::{KeptOption, OptionValue};
    let mut cx = app();
    let kept = vec![KeptOption {
        id: "model".into(),
        name: "Model".into(),
        value: OptionValue::Choice { value: "sonnet".into() },
        shown: "Sonnet".into(),
    }];
    cx.update(|cx| {
        let mut store = crate::session::AgentOptionsStore::default();
        store.record_conversation(&crate::server::Host::Local, "c1", kept.clone());
        cx.set_global(store);
    });
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.choose(Some("c1".into()), cx));
    assert_eq!(zone.take_calls(), [Call::Choose(Some("c1".into()), kept)]);
    let mut other = Zone::new(None, &mut cx);
    other.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    settle(&cx);
    other.agent.update(&mut cx, |agent, cx| agent.choose(Some("c2".into()), cx));
    assert_eq!(other.take_calls(), [Call::Choose(Some("c2".into()), Vec::new())], "never shown here");
}

/// D-11 (`agents-client-state-fixes` task 1.8): a conversation chosen
/// while the link is down isn't sent, and the choosing screen says why.
#[test]
fn a_choice_while_reconnecting_says_why() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[Event::Agent { state: AgentState::Choosing { message: None } }]);
    zone.sink.link_down();
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.choose(Some("c1".into()), cx));
    assert!(!zone.take_calls().contains(&Call::Choose(Some("c1".into()), Vec::new())), "not sent");
    zone.agent.read_with(&cx, |agent, _| {
        let reason = agent.model().choosing_reason();
        assert!(reason.contains("connection to the terminal server"), "{reason}");
    });
}

/// What the entity emitted, in order, across the event types the test
/// watches.
fn emitted(zone: &Zone, cx: &mut gpui::TestAppContext) -> (std::rc::Rc<std::cell::RefCell<Vec<String>>>, [gpui::Subscription; 2]) {
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let subscriptions = cx.update(|cx| {
        let (statuses, updates) = (log.clone(), log.clone());
        [
            cx.subscribe(&zone.agent, move |_, event: &ZoneEvent, _| {
                if let ZoneEvent::Status(_) = event {
                    statuses.borrow_mut().push("status".to_string());
                }
            }),
            cx.subscribe(&zone.agent, move |_, event: &AgentUpdate, _| {
                updates.borrow_mut().push(match event {
                    AgentUpdate::Splices(_) => "splices".to_string(),
                    AgentUpdate::PromptTaken => "prompt-taken".to_string(),
                    other => format!("{other:?}"),
                })
            }),
        ]
    });
    (log, subscriptions)
}

/// OpenSpec change `agents-absorb-cost` decision 4: a drained update's
/// statuses and draft changes come in event order, and its splices once,
/// after them. (The sink's gate folds every change it holds into one
/// pending `Changed`, so a chunk holds one; the `Reply` after it is the
/// update's second event.)
#[test]
fn an_update_emits_its_statuses_in_order_and_its_splices_once_after_them() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("go", false, cx));
    assert_eq!(zone.take_calls(), [Call::Prompt("go".into())]);
    let (log, _subscriptions) = emitted(&zone, &mut cx);
    zone.feed(&[added(1, user("go")), Event::Turn { state: TurnState::Working }, added(2, agent("Hi"))]);
    zone.sink.reply(1, Ok(()));
    zone.feed(&[Event::Appended { id: EntryId(2), text: " there".into() }]);
    settle(&cx);
    assert_eq!(log.borrow().as_slice(), ["status", "prompt-taken", "splices"]);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().message_text(EntryId(2)), Some("Hi there")));
}

/// Decision 2: `AgentShared`'s lock is free whenever the zone renders, so
/// the reader thread never waits on a render.
#[test]
fn the_lock_is_free_while_the_zone_renders() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let free = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (shared, seen) = (zone.shared.clone(), free.clone());
    crate::agent::model::RENDER_PROBE.with(|probe| {
        *probe.borrow_mut() = Some(Box::new(move || seen.borrow_mut().push(shared.try_lock().is_some())));
    });
    zone.feed(&[ready(), added(1, user("go")), added(2, agent("**Hi**"))]);
    settle(&cx);
    zone.feed(&[Event::Appended { id: EntryId(2), text: " there".into() }]);
    settle(&cx);
    crate::agent::model::RENDER_PROBE.with(|probe| *probe.borrow_mut() = None);
    let free = free.borrow();
    assert!(free.len() >= 2, "the zone rendered: {free:?}");
    assert!(free.iter().all(|free| *free), "the lock was held across a render: {free:?}");
}

/// Decision 5's frame gate: a message growing in updates less than a
/// frame apart is rendered once per frame, its last text drawn when the
/// frame ends; one that grows after a quiet frame is drawn at once.
#[test]
fn a_growing_message_is_drawn_once_per_frame() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready(), added(1, user("go")), added(2, agent("a"))]);
    settle(&cx);
    let entity = zone.agent.clone();
    let renders = |cx: &gpui::TestAppContext| entity.read_with(cx, |agent, _| agent.model().render_stats().renders);
    let blocks = |cx: &gpui::TestAppContext| entity.read_with(cx, |agent, _| agent.model().blocks().to_vec());
    let executor = cx.executor();

    // A frame after the last draw: drawn at once.
    let before = renders(&cx);
    zone.feed(&[Event::Appended { id: EntryId(2), text: " b".into() }]);
    executor.run_until_parked();
    assert_eq!(renders(&cx), before + 1, "after a quiet frame");

    // Within the frame: left for its end.
    let drawn = blocks(&cx);
    for text in [" c", " d"] {
        zone.feed(&[Event::Appended { id: EntryId(2), text: text.into() }]);
        executor.run_until_parked();
    }
    assert_eq!(renders(&cx), before + 1, "within the frame");
    assert_eq!(blocks(&cx), drawn, "drawn as it was");
    executor.advance_clock(crate::zone_feed::pace::FRAME);
    executor.run_until_parked();
    assert_eq!(renders(&cx), before + 2, "once, at the frame's end");
    zone.agent.read_with(&cx, |agent, _| {
        let model = agent.model();
        assert_ne!(model.blocks(), drawn.as_slice());
        assert_eq!(model.message_text(EntryId(2)), Some("a b c d"));
    });
}

/// `remotes-pace-transfers` 5.1: an opened attachment is one read, told what
/// was taken of it; its row closed, opened again, or left for a sheet, the
/// read is dropped before anything else is asked for, and a piece of it that
/// comes all the same is nothing.
#[test]
fn a_closed_attachments_read_is_dropped_before_it_is_read_again() {
    use crate::agent::transcript::{Attachment, AttachmentId};
    use crate::server::agent::AttachmentChunk;
    use gpui::TestAppContext;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let kept = |id| Attachment::Text { id: AttachmentId(id), name: "log".into(), bytes: 6, at: None };
    let message = Entry::User { text: "why?".into(), attachments: vec![kept(5), kept(6)], point: None, steered: false };
    zone.feed(&[ready(), added(1, message)]);
    settle(&cx);
    zone.take_calls();
    let press = |zone: &Zone, index: usize, cx: &mut TestAppContext| zone.agent.update(cx, |agent, cx| agent.press_row(EntryId(1), index, cx));
    let piece = |zone: &mut Zone, request: RequestId, offset: u64, data: &[u8], cx: &TestAppContext| {
        zone.sink.attachment(request, AttachmentChunk { id: 5, offset, total: 6, data: data.to_vec() });
        settle(cx);
    };
    press(&zone, 0, &mut cx);
    let first = zone.last_request();
    assert_eq!(zone.take_calls(), [Call::ReadAttachment(5, 6)]);
    piece(&mut zone, first, 0, b"abc", &cx);
    assert_eq!(zone.take_calls(), [Call::ReadTaken(first, 3)]);
    press(&zone, 0, &mut cx);
    assert_eq!(zone.take_calls(), [Call::DropRead(first)], "closed");
    press(&zone, 0, &mut cx);
    let second = zone.last_request();
    assert_eq!(zone.take_calls(), [Call::ReadAttachment(5, 6)], "from its first byte");
    piece(&mut zone, first, 3, b"def", &cx);
    piece(&mut zone, second, 0, b"abc", &cx);
    piece(&mut zone, second, 3, b"def", &cx);
    zone.agent.read_with(&cx, |agent, _| {
        let state = agent.model().row_state(EntryId(1), 0);
        assert!(matches!(state, model::AttachedState::Text { text, .. } if text.as_ref() as &str == "abcdef"), "{state:?}");
    });
    zone.take_calls();
    press(&zone, 1, &mut cx);
    let third = zone.last_request();
    zone.agent.update(&mut cx, |agent, cx| agent.close_sheet(cx));
    assert_eq!(zone.take_calls(), [Call::ReadAttachment(6, 6), Call::DropRead(third)]);
}

/// `agents-prompt-images` 4.3 and 6.3: a prompt with a draft uploads each
/// kept attachment in turn, the next once the last is kept, its progress
/// shown as the connection takes its pieces, then sends the prompt naming
/// them by their numbers; escape stops a send with the draft kept and the
/// upload stopped; an upload that can't go ends it with the draft kept; a
/// refusal shown on the notice line leaves the draft unchanged.
#[test]
fn a_prompt_uploads_its_attachments_in_turn_and_names_them() {
    use crate::agent::model::{Draft, PromptStatus, ReplyError};
    use brindle_remote_protocol::client::{PromptAttachment, UploadKind};
    use gpui::TestAppContext;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut refused = cx.events::<AttachNotice, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(b"pixels");
    let shot = Draft::image("shot.png", png.clone()).expect("a PNG");
    zone.agent.update(&mut cx, |agent, cx| {
        assert!(agent.attach_draft(Draft::text("cargo test", "ok\n"), "the output", cx));
        assert!(agent.attach_draft(Draft::link("src/a.rs"), "a.rs", cx));
        assert!(agent.attach_draft(shot, "shot.png", cx));
    });
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("why?", false, cx));
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Text, "cargo test".into(), b"ok\n".to_vec())]);
    let status = |zone: &Zone, cx: &TestAppContext| zone.agent.read_with(cx, |agent, _| agent.model().prompt_status());
    assert_eq!(status(&zone, &cx), PromptStatus::Sending { sent: 0, total: 3 + 14 });
    zone.sink.upload_progress(1, 3);
    settle(&cx);
    assert_eq!(status(&zone, &cx), PromptStatus::Sending { sent: 3, total: 17 });
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("again?", false, cx));
    assert_eq!(zone.take_calls(), [], "no second send while one goes");
    zone.sink.reply(1, Ok(()));
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Png, "shot.png".into(), png)]);
    zone.sink.upload_progress(2, 6);
    settle(&cx);
    assert_eq!(status(&zone, &cx), PromptStatus::Sending { sent: 9, total: 17 }, "counted on from the first");
    zone.sink.reply(2, Ok(()));
    settle(&cx);
    let link = PromptAttachment::Link { path: "src/a.rs".into(), name: "a.rs".into(), at: None };
    let parts = vec![PromptAttachment::Upload { upload: 1, at: None }, link, PromptAttachment::Upload { upload: 2, at: None }];
    assert_eq!(zone.take_calls(), [Call::PromptWith("why?".into(), parts)]);
    assert_eq!(status(&zone, &cx), PromptStatus::Submitted);
    zone.sink.reply(3, Ok(()));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().attachments().is_empty(), "taken, the draft clears"));
    assert_eq!(zone.take_calls(), [Call::Prompt("again?".into())], "the enter meanwhile was remembered");
    zone.sink.reply(4, Ok(()));
    settle(&cx);

    // Escape mid-send: the upload stops, the draft stays, nothing more
    // goes, and its late answer changes nothing. An enter remembered behind
    // it is forgotten with it.
    zone.agent.update(&mut cx, |agent, cx| agent.attach_draft(Draft::text("out", "x\n"), "the output", cx));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("stop me", false, cx));
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Text, "out".into(), b"x\n".to_vec())]);
    zone.agent.update(&mut cx, |agent, cx| {
        assert!(agent.prompt("and me", false, cx), "remembered");
        agent.cancel(cx);
    });
    assert_eq!(zone.take_calls(), [Call::StopUpload(5)], "the send stops, not the agent");
    assert_eq!(status(&zone, &cx), PromptStatus::Ready);
    zone.sink.reply(5, Err(ReplyError::Failed("upload 5 is incomplete".into())));
    settle(&cx);
    assert_eq!(zone.take_calls(), []);
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().attachments().len(), 1, "the draft is kept");
        assert_eq!(agent.model().refusal(), None, "a stop isn't a refusal");
    });

    zone.refuse.set(Some(NotSent::Gone));
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("again", false, cx));
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Text, "out".into(), b"x\n".to_vec())], "the prompt doesn't go");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().attachments().len(), 1, "the draft is kept"));
    assert_eq!(status(&zone, &cx), PromptStatus::Ready);
    zone.refuse.set(None);

    zone.agent.update(&mut cx, |agent, cx| {
        for n in 1..crate::agent::transcript::MAX_ATTACHMENTS {
            agent.attach_draft(Draft::link(&format!("f{n}")), "f", cx);
        }
        assert!(!agent.attach_draft(Draft::link("ninth"), "ninth", cx));
    });
    settle(&cx);
    assert_eq!(drained(&mut refused), [AttachNotice("a prompt takes at most 8 attachments".into())]);
}

/// `agents-enter-while-sending` decision 4: a command entered behind the
/// text of a prompt that waits runs once that is taken, taking only its own
/// text out of the input; one refused, or a prompt refused ahead of it,
/// leaves the input. One alone in the input runs at once.
#[test]
fn a_command_behind_a_prompt_runs_after_it() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    let enter = |zone: &Zone, cx: &mut gpui::TestAppContext, text: &str| zone.agent.update(cx, |agent, cx| agent.prompt(text, false, cx));
    let behind = |zone: &Zone, cx: &mut gpui::TestAppContext, text: &str| zone.agent.update(cx, |agent, cx| agent.prompt_rest(text, &[], false, cx));
    drained(&mut updates);

    assert!(enter(&zone, &mut cx, "one") && behind(&zone, &mut cx, "/exit"));
    zone.sink.reply(1, Err("no".into()));
    settle(&cx);
    assert_eq!((drained(&mut asks), drained(&mut updates)), (vec![], vec![]), "refused: nothing runs");

    assert!(enter(&zone, &mut cx, "one") && behind(&zone, &mut cx, "/exit now"));
    zone.sink.reply(2, Ok(()));
    settle(&cx);
    assert_eq!((drained(&mut asks), drained(&mut updates)), (vec![], vec![AgentUpdate::PromptTaken]));
    zone.agent.read_with(&cx, |agent, _| assert!(agent.model().refusal().is_some(), "its reason shows"));

    assert!(enter(&zone, &mut cx, "one") && behind(&zone, &mut cx, "/exit"));
    assert_eq!(drained(&mut asks), [], "not over the prompt ahead");
    zone.sink.reply(3, Ok(()));
    settle(&cx);
    assert_eq!(drained(&mut asks), [AgentAsk::Close]);
    assert_eq!(drained(&mut updates), [AgentUpdate::PromptTaken, AgentUpdate::PromptTaken], "each its own text");
    assert_eq!(zone.take_calls(), ["one"; 3].map(|text| Call::Prompt(text.into())), "the commands reach no agent");

    assert!(enter(&zone, &mut cx, "one") && !enter(&zone, &mut cx, "/exit"));
    assert_eq!((drained(&mut asks), drained(&mut updates)), (vec![AgentAsk::Close], vec![AgentUpdate::ClearDraft]));
}

/// A clear that goes ahead stops the uploads of a prompt on its way, so
/// that prompt never reaches the new conversation; its attachment stays. One
/// the server has already is the server's.
#[test]
fn a_clear_stops_the_uploads_of_a_prompt_first() {
    use crate::agent::model::{Draft, ReplyError};
    use brindle_remote_protocol::client::UploadKind;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.clears.set(true);
    let mut asks = cx.events::<AgentAsk, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| {
        agent.attach_draft(Draft::text("out", "x\n"), "the output", cx);
        assert!(agent.prompt("one", false, cx));
        agent.prompt("/clear", false, cx);
    });
    assert_eq!(drained(&mut asks), [AgentAsk::ConfirmClear]);
    assert_eq!(zone.take_calls(), [Call::Upload(UploadKind::Text, "out".into(), b"x\n".to_vec())], "it asks, and the upload goes on");
    zone.agent.update(&mut cx, |agent, cx| agent.clear(cx));
    zone.sink.reply(1, Err(ReplyError::Failed("upload 1 is incomplete".into())));
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::StopUpload(1), Call::Clear(None)], "never the prompt");
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().attachments().len(), 1));

    // Handed to the server already.
    let mut zone = Zone::new(None, &mut cx);
    zone.clears.set(true);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| {
        assert!(agent.prompt("one", false, cx));
        agent.clear(cx);
    });
    assert_eq!(zone.take_calls(), [Call::Prompt("one".into()), Call::Clear(None)]);
}

/// Escape, the stop button and `agent_cancel` stop the turn and forget the
/// remembered enter with one press.
#[test]
fn a_stop_forgets_the_enter_behind_the_prompt() {
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.prompt("one", false, cx));
    zone.feed(&[Event::Turn { state: TurnState::Working }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| {
        assert!(agent.prompt("two", false, cx));
        agent.cancel(cx);
    });
    zone.sink.reply(1, Ok(()));
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Prompt("one".into()), Call::Cancel]);
}

/// OpenSpec change `agents-stop-own-turn`: each stop of the agent's own
/// turn goes to the server, also while the row reads `Stopping…`; none goes
/// once the turn has ended.
#[test]
fn every_stop_of_the_agents_own_turn_goes_to_the_server() {
    use crate::agent::transcript::AgentTurn;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready()]);
    for state in [AgentTurn::Running, AgentTurn::Stopping] {
        zone.feed(&[Event::AgentTurn { state }]);
        settle(&cx);
        zone.agent.update(&mut cx, |agent, cx| agent.cancel(cx));
        assert_eq!(zone.take_calls(), [Call::Cancel], "{state:?}");
    }
    zone.feed(&[Event::AgentTurn { state: AgentTurn::Idle }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.cancel(cx));
    assert!(zone.take_calls().is_empty(), "nothing to stop");
}

/// `agents-file-mentions` 4.4: typing an `@` word sends a search, its
/// answer becomes the list, the next query waits for it, and enter attaches
/// the file and writes its path out; a search that can't go shows nothing.
#[test]
fn a_mention_searches_through_the_sink_and_a_choice_attaches_the_file() {
    use crate::agent::commands::CompletionKey;
    use crate::agent::model::Draft;
    use crate::server::agent::FoundFiles;
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let mut updates = cx.events::<AgentUpdate, _>(&zone.agent);
    zone.feed(&[ready()]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.typed("fix @m", 6, false, cx));
    assert_eq!(zone.take_calls(), [Call::FindFiles("m".into())]);
    zone.agent.update(&mut cx, |agent, cx| agent.typed("fix @ma", 7, false, cx));
    assert!(zone.take_calls().is_empty(), "one search at a time");
    let found = |query: &str, paths: &[&str]| FoundFiles {
        query: query.into(),
        paths: paths.iter().map(|path| path.to_string()).collect(),
        partial: false,
    };
    zone.sink.files(1, found("m", &["src/main.rs", "Cargo.toml"]));
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::FindFiles("ma".into())], "the query behind it");
    zone.sink.files(2, found("ma", &["src/main.rs", "docs/main.md"]));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        let rows: Vec<&str> = agent.model().completion().unwrap().items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(rows, ["src/main.rs", "docs/main.md"]);
    });
    zone.agent.update(&mut cx, |agent, cx| agent.completion(Some(CompletionKey::Enter), None, cx));
    settle(&cx);
    assert_eq!(drained(&mut updates), [AgentUpdate::SetDraftAt("fix @src/main.rs ".into(), 17)]);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().drafts(), [Draft::link("src/main.rs")]));

    zone.refuse.set(Some(NotSent::NotOffered));
    zone.agent.update(&mut cx, |agent, cx| agent.typed("fix @x", 6, false, cx));
    assert_eq!(zone.take_calls(), [Call::FindFiles("x".into())]);
    zone.agent.read_with(&cx, |agent, _| {
        assert!(agent.model().completion().is_none());
        assert_eq!(agent.model().refusal(), None, "silent");
    });
}

/// `agents-air-background-work` 5.1 (decisions 13 and 14): showing a
/// subagent sends its watch, whose page and events reach the shown list
/// through the sink; a replay ends the watch and its end sends it again;
/// main sends the watch's end; a refusal goes back to main with why.
#[test]
fn a_shown_subagent_is_watched_folded_and_watched_again_after_a_replay() {
    use crate::agent::transcript::{Child, ChildState, ThreadId};
    let child = |thread| Event::Child {
        child: Child {
            thread: ThreadId(thread),
            parent: None,
            name: format!("sub{thread}"),
            task: String::new(),
            call: None,
            state: ChildState::Running,
        },
    };
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    zone.feed(&[ready(), added(1, user("go")), child(1), child(2)]);
    settle(&cx);
    zone.take_calls();
    zone.agent.update(&mut cx, |agent, cx| agent.show(model::Shown::Child(ThreadId(1)), cx));
    assert_eq!(zone.take_calls(), [Call::Watch(Some(1))]);
    let watch = zone.last_request();
    let page = |text: &str| vec![added(1, agent(text)).to_value()];
    zone.sink.thread_page(watch, ThreadId(1), page("from the subagent"), Some(false)).unwrap();
    zone.sink.reply(watch, Ok(()));
    zone.sink.thread_transcript(ThreadId(1), vec![added(2, agent("and more")).to_value()]).unwrap();
    // Another subagent's events don't land in it.
    zone.sink.thread_transcript(ThreadId(2), vec![added(3, agent("not shown")).to_value()]).unwrap();
    settle(&cx);
    let entity = zone.agent.clone();
    let shown = |cx: &mut gpui::TestAppContext| {
        entity.read_with(cx, |agent, _| {
            let model = agent.model();
            (model.shown(), model.shown_entry_lines())
        })
    };
    let (thread, entries) = shown(&mut cx);
    assert_eq!(thread, model::Shown::Child(ThreadId(1)));
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries[0].contains("from the subagent") && entries[1].contains("and more"), "{entries:?}");

    // A reconnect's replay ends the watch; its end sends it again.
    zone.sink.replay(true);
    zone.feed(&[ready(), added(1, user("go")), child(1), child(2)]);
    zone.sink.replay(false);
    settle(&cx);
    assert_eq!(zone.take_calls(), [Call::Watch(Some(1))]);

    // Main: the watch's end, and main's entries shown.
    zone.agent.update(&mut cx, |agent, cx| agent.show(model::Shown::Main, cx));
    assert_eq!(zone.take_calls(), [Call::Watch(None)]);
    assert_eq!(shown(&mut cx).0, model::Shown::Main);

    // A refused watch goes back to main, saying why.
    zone.agent.update(&mut cx, |agent, cx| agent.show(model::Shown::Child(ThreadId(2)), cx));
    assert_eq!(zone.take_calls(), [Call::Watch(Some(2))]);
    zone.sink.reply(zone.last_request(), Err(crate::server::agent::ReplyError::Failed("session 9: no subagent thread 2".into())));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        assert_eq!(agent.model().shown(), model::Shown::Main);
        assert_eq!(agent.model().refusal(), Some("no subagent thread 2"));
    });
}

/// `agents-air-background-work` 6.2 (decisions 9 and 13): a shown
/// subagent's permission is answered in its thread (`AGENT_PERMISSION`
/// with the thread), its older entries are fetched from its thread
/// (`AGENT_FETCH` with the thread) and go in front of its copy; a refused
/// answer leaves the subagent shown (its words go to the window's notice
/// line, as the window test of a refused stop shows).
#[test]
fn a_shown_subagent_is_answered_and_paged_back_in_its_thread() {
    use crate::agent::transcript::{Child, ChildState, PAGE_BYTES, PermissionKind, PermissionOption, ThreadId};
    let mut cx = app();
    let mut zone = Zone::new(None, &mut cx);
    let child = Child {
        thread: ThreadId(1),
        parent: None,
        name: "explorer".into(),
        task: String::new(),
        call: None,
        state: ChildState::Blocked,
    };
    zone.feed(&[ready(), added(1, user("go")), Event::Child { child }]);
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.show(model::Shown::Child(ThreadId(1)), cx));
    assert_eq!(zone.take_calls(), [Call::Watch(Some(1))]);
    let watch = zone.last_request();
    let ask = Entry::Permission {
        call: None,
        title: "Run ls?".into(),
        description: None,
        asks: None,
        options: vec![PermissionOption { id: "allow".into(), name: "Allow".into(), kind: PermissionKind::AllowOnce, cut: false }],
        outcome: None,
    };
    let page = vec![
        Event::Window { from: EntryId(2), earlier: 1 }.to_value(),
        added(2, agent("later")).to_value(),
        added(3, ask).to_value(),
    ];
    zone.sink.thread_page(watch, ThreadId(1), page, Some(true)).unwrap();
    zone.sink.reply(watch, Ok(()));
    settle(&cx);

    zone.agent.update(&mut cx, |agent, cx| agent.answer(EntryId(3), "allow", cx));
    assert_eq!(zone.take_calls(), [Call::AnswerIn(1, 3, Some("allow".into()))]);
    let answer = zone.last_request();
    zone.sink.reply(answer, Err(crate::server::agent::ReplyError::Failed("session 1: the request is gone".into())));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().shown(), model::Shown::Child(ThreadId(1))));

    // Its Earlier row in view: the fetch names the thread.
    zone.agent.update(&mut cx, |agent, cx| agent.subagent_fetch_if_due(true, false, cx));
    let max = u32::try_from(PAGE_BYTES).unwrap_or(u32::MAX);
    assert_eq!(zone.take_calls(), [Call::FetchIn(1, 2, max)]);
    let fetch = zone.last_request();
    zone.sink.thread_page(fetch, ThreadId(1), vec![added(1, agent("earlier")).to_value()], Some(false)).unwrap();
    zone.sink.reply(fetch, Ok(()));
    settle(&cx);
    zone.agent.read_with(&cx, |agent, _| {
        let entries = agent.model().shown_entry_lines();
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert!(entries[0].contains("earlier"), "in front: {entries:?}");
    });
}

/// `env-secrets` 5.2 and `secrets-unlock-on-request`: Continue
/// conversation resolves the profile's secrets at each restart, never with
/// a prompt. While locked it sends no `AGENT_RESTART` and waits; once the
/// person unlocked, it sends it with the value; after the secret is
/// replaced, the next Continue sends the new value; after a workstation
/// lock, the next waits again, with no prompt ("Agent restart while the
/// workstation is locked").
#[test]
fn continue_conversation_resolves_the_secrets_again() {
    use crate::secrets::Secrets;
    use crate::secrets::names::{SecretName, SecretValue};
    use crate::secrets::store::Store;
    use crate::secrets::store::stand_in::{Fixture, Outcome};
    let mut cx = app();
    let mut zone = ended_zone(Continuation::Resume, &mut cx);
    set_config(&format!("{FAKE_PROFILE}secrets = {{ AGENT_KEY = \"tok\" }}\n"), &mut cx);
    let fixture = Fixture {
        unavailable: None,
        locked: true,
        prompts: vec![Outcome::Accept],
        secrets: [("tok".to_string(), "v1".to_string())].into_iter().collect(),
        ..Default::default()
    };
    let (locks, watch) = futures::channel::mpsc::unbounded();
    let secrets = cx.update(|cx| Secrets::install(Store::stand_in(fixture), watch, cx));
    // The restart's value, or `None` while the restart waits for an unlock.
    let sent = |zone: &mut Zone, cx: &mut gpui::TestAppContext| {
        settle(cx);
        let calls = zone.take_calls();
        match calls.as_slice() {
            [] => None,
            [Call::Restart(request)] => Some(request.env.get("AGENT_KEY").cloned()),
            other => panic!("one restart or none: {other:?}"),
        }
    };
    let continued = |zone: &mut Zone, cx: &mut gpui::TestAppContext| {
        zone.agent.update(cx, |agent, cx| agent.continue_conversation(cx));
        sent(zone, cx).expect("a restart")
    };
    let prompts = |cx: &mut gpui::TestAppContext| {
        secrets.read_with(cx, |s, _| s.store().as_stand_in().expect("the stand-in").prompts_shown())
    };
    let restarted = |zone: &mut Zone, cx: &mut gpui::TestAppContext| {
        zone.sink.reply(zone.last_request(), Ok(()));
        zone.feed(&[Event::Agent { state: AgentState::starting() }, conversation(Continuation::Resume), ready(), exited()]);
        settle(cx);
    };
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    assert_eq!(sent(&mut zone, &mut cx), None, "locked: the restart waits");
    let waiting = zone.agent.read_with(&cx, |agent, cx| agent.waiting(cx));
    let reason = waiting.as_ref().and_then(|waiting| waiting.secrets()).map(|secrets| secrets.reason.clone());
    assert_eq!(reason, Some(crate::secrets::plan::WaitReason::Locked { failed: None }), "the zone shows the overlay");
    assert_eq!(prompts(&mut cx), 0, "a restart never prompts");
    cx.update(Secrets::ask_unlock);
    settle(&cx);
    assert_eq!(prompts(&mut cx), 1);
    assert_eq!(sent(&mut zone, &mut cx), Some(Some("v1".to_string())), "the unlock sent it, with the value");
    restarted(&mut zone, &mut cx);
    assert_eq!(continued(&mut zone, &mut cx).as_deref(), Some("v1"));

    restarted(&mut zone, &mut cx);
    secrets.read_with(&cx, |s, _| s.store().set(&SecretName::parse("tok").unwrap(), &SecretValue::new("v2".into()))).unwrap();
    assert_eq!(continued(&mut zone, &mut cx).as_deref(), Some("v2"));
    assert_eq!(prompts(&mut cx), 1, "no second prompt");

    restarted(&mut zone, &mut cx);
    locks.unbounded_send(()).unwrap();
    settle(&cx);
    zone.agent.update(&mut cx, |agent, cx| agent.continue_conversation(cx));
    assert_eq!(sent(&mut zone, &mut cx), None, "after a workstation lock: the restart waits");
    assert_eq!(prompts(&mut cx), 1, "a restart after a workstation lock never prompts");
}

/// `secrets` "Limit reads never ask for an unlock", at the zone: an
/// Antigravity zone whose profile maps a secret asks no limit reader while
/// secrets are locked (nothing waits, nothing prompts), and asks at the
/// next trigger once the person has unlocked.
#[test]
fn a_limit_reader_with_secrets_is_skipped_while_locked_and_asked_after_the_unlock() {
    use crate::agent::model::EpochSeconds;
    use crate::secrets::Secrets;
    use crate::secrets::store::Store;
    use crate::secrets::store::stand_in::{Fixture, Outcome};
    let mut cx = app();
    let profile_text = "[[profiles]]\nname = \"Antigravity\"\ntype = \"agent\"\ncommand = \"agy\"\nsecrets = { AGY_KEY = \"tok\" }\n";
    set_config(profile_text, &mut cx);
    let fixture = Fixture {
        unavailable: None,
        locked: true,
        prompts: vec![Outcome::Accept],
        secrets: [("tok".to_string(), "v1".to_string())].into_iter().collect(),
        ..Default::default()
    };
    let secrets = cx.update(|cx| Secrets::install(Store::stand_in(fixture), futures::channel::mpsc::unbounded().1, cx));
    let profile = cx.update(|cx| Settings::get(cx).config.profiles[0].clone());
    let mut zone = cx.update(|cx| Zone::linked(&profile, None, None, cx));
    settle(&cx);
    zone.take_calls();
    let shown = |zone: &mut Zone, cx: &mut gpui::TestAppContext, shown: bool, now: u64| {
        zone.agent.update(cx, |agent, cx| agent.set_shown(shown, EpochSeconds(now), cx));
        settle(cx);
        zone.take_calls()
    };
    assert_eq!(shown(&mut zone, &mut cx, true, 1_000), [], "locked: the reader isn't started");
    let (waiting, prompts) = secrets.read_with(&cx, |s, _| (s.waiting_len(), s.store().as_stand_in().unwrap().prompts_shown()));
    assert_eq!((waiting, prompts), (0, 0), "a reader doesn't wait for an unlock, and prompts nothing");
    assert!(zone.agent.read_with(&cx, |agent, cx| agent.waiting(cx)).is_none(), "no overlay for a reader");

    // Unlocked by the person, the next trigger reads.
    cx.update(Secrets::ask_recheck);
    settle(&cx);
    cx.update(Secrets::ask_unlock);
    settle(&cx);
    assert_eq!(shown(&mut zone, &mut cx, false, 1_001), []);
    assert_eq!(shown(&mut zone, &mut cx, true, 1_002), [Call::AskQuota(Some("Antigravity".into()))]);
}
