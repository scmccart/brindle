//! An agent session's turns and ends on a real core (OpenSpec change
//! `e2e-move-down`, task 3.5): the prompt queue, waiting, held, sent again,
//! and discarded through the client; an agent that fails its ACP version or
//! exits mid-turn; and a zone whose sink breaks on an event. The zone, its
//! script's gates and its dump are [`Real`]'s, as in the parent module, and
//! the helpers here serve its sibling modules too.

use std::path::Path;

use super::*;
use crate::server::client::{AttachRequest, Attaching, Session};
use crate::test_support::wait::until;

/// What the dump shows while a turn runs and the prompt that started it is
/// answered. `turn=working` alone shows sooner: the core sends the turn's
/// event before the prompt's answer, and an enter in between is remembered
/// until it comes (`behind.rs`), so a test of an enter that goes at once
/// waits for this.
pub(super) const WORKING: &str = "--- prompt status=streaming";

/// The messages `path`'s agent recorded it was sent.
pub(super) fn record(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The prompts' texts `path`'s agent was sent, in order.
pub(super) fn prompts_in(path: &Path) -> Vec<String> {
    let prompts = record(path).into_iter().filter(|message| message["method"] == "session/prompt");
    prompts
        .map(|message| {
            let blocks = message["params"]["prompt"].as_array().cloned().unwrap_or_default();
            blocks.iter().filter_map(|block| block["text"].as_str()).collect()
        })
        .collect()
}

/// Whether the conversation has a notice containing `text`.
pub(super) fn has_notice(dump: &str, text: &str) -> bool {
    entries(dump).iter().any(|entry| entry.starts_with("notice ") && entry.contains(text))
}

/// The dump's line that starts with `start`.
pub(super) fn line<'a>(dump: &'a str, start: &str) -> Option<&'a str> {
    dump.lines().find(|line| line.starts_with(start))
}

/// The dump's lines that start with `start`.
pub(super) fn lines<'a>(dump: &'a str, start: &str) -> Vec<&'a str> {
    dump.lines().filter(|line| line.starts_with(start)).collect()
}

impl Real {
    /// A zone set up as `setup` says playing the script `steps` makes, as
    /// [`Real::new`]'s.
    fn set_up(tag: &str, setup: Setup<'_>, steps: impl FnOnce(&Files) -> Vec<String>) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let request = core.agent_request(&script);
        let mut real = Self::start(core, files, request, setup);
        real.until_running();
        Some(real)
    }

    /// Lets the zone go as a quit does (its session detached), and attaches
    /// the session from a second client, whose token is `token`, in a zone
    /// and window of its own, which the test goes on with; returns once
    /// that zone heard the session runs.
    pub(super) fn attach_again(&mut self, token: &str) {
        self.attach_again_held(token, None);
        self.until_running();
    }

    /// As [`Real::attach_again`], the second client's session held `hold`
    /// in its set-up window once the core has answered
    /// (`Session::attach_delayed`), and returning at once: the replay
    /// reaches the zone meanwhile.
    pub(super) fn attach_again_held(&mut self, token: &str, hold: Option<std::time::Duration>) {
        let agent = self.agent.clone();
        let kept = self.cx.update(|_, cx| agent.read(cx).server_session());
        let (session, key) = kept.expect("the zone keeps its session");
        self.cx.update(|_, cx| agent.update(cx, |agent, _| agent.quit_with(None)));
        self.cx.update(|window, _| window.remove_window());
        self.cx.run_until_parked();
        let first = self.connection.clone();
        until("the session listed, detached", HEARD_LIMIT, || {
            first.list().ok()?.into_iter().find(|info| info.session == session && !info.attached)
        });
        let other = self.core.connect(token, OFFER);
        let (sink, feed) = Sink::with_fault(None);
        (self.kinds, self.ran) = (Kinds::default(), Arc::new(AtomicBool::new(false)));
        let tap = Tap { sink, kinds: self.kinds.clone(), ran: self.ran.clone(), answers: self.answers.clone() };
        let attaching = other.clone();
        // As an agent zone attaches a listed session (`server::agent_link`).
        let request = AttachRequest { session, key, when: Attaching::Now { cols: 0, rows: 0 } };
        let link = match hold {
            Some(hold) => Session::attach_delayed(move || Ok(attaching), request, Box::new(tap), hold),
            None => Session::attach_with(move || Ok(attaching), request, Box::new(tap)),
        };
        let mut app = self.cx.cx.clone();
        let agent = app.new(|cx| {
            let requests = Box::new(AgentLink::of(link)) as Box<dyn Requests>;
            Agent::from_parts(ChatModel::new("Fake", None), feed, Some(requests), "fake-acp".into(), Host::Local, None, no_connect(), cx)
        });
        let (view, cx) = Self::window(&mut app, &agent);
        (self.agent, self.view, self.cx, self.connection) = (agent, view, cx, other);
    }
}

// ---- a session held in its set-up window (OpenSpec change
// `agents-client-state-fixes`, D-1; e2e `agent-first-prompt-before-the-session-runs`
// and `agent-prompt-before-the-attached-session-runs`, moved with the
// start-delay seam in e2e-move-down's group 8) ----

/// How long a test holds a session once the core has answered: long enough
/// that the agent's `Ready`, which the client's reader folds meanwhile,
/// comes inside it (the e2e cases held it 3 s too).
fn hold() -> std::time::Duration {
    crate::test_support::wait::limit(std::time::Duration::from_secs(3))
}

/// `agent-first-prompt-before-the-session-runs`: with the session held
/// after the core's answer, the zone shows the agent ready before the
/// session runs and sends nothing; once it runs, the launch's first prompt
/// goes once, with no refusal, and its answer shows.
#[test]
fn a_first_prompt_waits_for_a_held_session_and_goes_once() {
    let Some(core) = RealCore::new("held-first") else { return };
    let files = Files { work: core.work().to_path_buf() };
    let mut steps = ready_script(&files);
    steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
    let request = core.agent_request(&core.agent_script(&steps));
    let setup =
        Setup { first: Some("one"), agent: None, profile: FAKE_PROFILE.into(), respawns: false, fault: None, hold: Some(hold()), connection: None };
    let mut real = Real::start(core, files, request, setup);
    let dump = real.until(&["state=ready"]);
    // Read after the dump: the session hadn't run when the zone showed it.
    assert!(!real.ran.load(Ordering::SeqCst), "the session ran before the agent showed ready, so the race wasn't reached: {dump}");
    assert!(entries(&dump).is_empty(), "sent while the session was held: {dump}");

    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    assert!(!dump.contains("refusal="), "refused: {dump}");
    assert_eq!(entries(&dump), ["user \"one\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one"], "the first prompt went once");
    real.stop();
}

/// `agent-prompt-before-the-attached-session-runs`: a second client
/// attaches the detached session, held in its set-up window: the replay
/// shows the agent ready while the input isn't; once the session runs the
/// input is ready, and enter sends `hi` once, with no refusal.
#[test]
fn an_attached_zone_held_in_its_set_up_takes_no_prompt_until_it_runs() {
    let Some(mut real) = Real::new("held-attach", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), says("again"), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    real.attach_again_held(&format!("held-attach-{}", std::process::id()), Some(hold()));
    let dump = real.until(&["state=ready", "agent \"Hello!\""]);
    assert!(!real.ran.load(Ordering::SeqCst), "the attached session ran before the replay showed, so the race wasn't reached: {dump}");
    let input = line(&dump, "--- prompt ").unwrap_or_default();
    assert!(!input.contains("status=ready"), "the input was ready while the session was held: {input}\n{dump}");

    real.until_running();
    real.until(&["--- prompt status=ready"]);
    real.cx.simulate_input("hi");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"again\"", ENDED]);
    assert!(!dump.contains("refusal="), "refused: {dump}");
    assert_eq!(real.prompts_sent(), ["one", "hi"], "hi went once");
    real.stop();
}

/// `agent-acp-version`: an agent refusing ACP 1, and one answering with
/// version 2, each fail through the client: the zone ends `state=failed
/// session=ended` with the version's words and a notice holding what the
/// agent wrote to its standard error, no exit status, and the agent is
/// never sent `session/new`.
#[test]
fn an_agent_of_another_acp_version_fails_and_its_session_ends() {
    let cases = [
        (
            "acp-refused",
            r#"respond-error -32022 "Unsupported protocol version" {"requested":1,"supported":[2]}"#,
            "only ACP v2",
            "the agent supports ACP version 2; Brindle speaks 1",
        ),
        ("acp-other", r#"respond {"protocolVersion":2,"agentCapabilities":{}}"#, "v2 only", "the agent speaks ACP version 2; Brindle speaks 1"),
    ];
    for (tag, answer, stderr, says) in cases {
        let Some(mut real) = Real::new(tag, None, None, |files| {
            vec![
                format!("record {}", files.received().display()),
                "expect initialize".into(),
                answer.into(),
                format!("stderr {stderr}"),
                "expect session/new".into(),
            ]
        }) else {
            return;
        };
        let dump = real.until(&["session=ended"]);
        assert_eq!(field(&dump, "state"), Some("failed"), "{tag}: {dump}");
        assert!(line(&dump, "--- agent ").is_some_and(|line| line.contains(says)), "{tag}: no {says:?}: {dump}");
        assert!(has_notice(&dump, stderr), "{tag}: no notice with the agent's standard error: {dump}");
        assert!(!dump.contains("exited"), "{tag}: an exit status: {dump}");
        assert_eq!(real.sent("session/new"), 0, "{tag}: session/new was sent");
        real.stop();
    }
}

/// `agent-exit`: an agent that exits with status 3 mid-turn while a prompt
/// waits: the zone reads `state=exited:3`, the waiting prompt held
/// `agent-stopped` and not to be sent again; Remove Queued Prompt clears
/// its row, the zone reads `status=error`, and only `one` was sent.
#[test]
fn an_agent_exiting_mid_turn_holds_the_waiting_prompt_until_discarded() {
    let Some(mut real) = Real::new("exit", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("exit")), "exit 3".into()]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.open("exit");
    real.until(&["state=exited:3", "--- queued held reason=agent-stopped resend=no \"two\""]);
    real.cx.dispatch_action(AgentUnqueue);
    let dump = real.until_that("the held prompt discarded", |dump| !dump.contains("--- queued"));
    assert_eq!(field(&dump, "status"), Some("error"), "{dump}");
    assert_eq!(real.prompts_sent(), ["one"]);
    real.stop();
}

/// `agent-queue`'s `queue` run: a prompt sent during a turn waits; Remove
/// Queued Prompt takes it back through the client; the next waits in its
/// place and a third stays in the input; the turn's `end_turn` sends the
/// waiting one.
#[test]
fn a_waiting_prompt_is_removed_or_goes_when_the_turn_ends() {
    let Some(mut real) = Real::new("queue", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            wait_file(&files.gate("go")),
            says("A"),
            stop("end_turn"),
            "expect session/prompt".into(),
            says("B"),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("gone");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"gone\""]);
    real.cx.dispatch_action(AgentUnqueue);
    real.until_that("the waiting prompt removed", |dump| !dump.contains("--- queued"));
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.cx.simulate_input("three");
    real.cx.simulate_keystrokes("enter");
    real.open("go");
    let dump = real.until(&["agent \"B\"", ENDED]);
    assert_eq!(entries(&dump), ["user \"one\"", "agent \"A\"", "user \"two\"", "agent \"B\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    assert_eq!(real.draft(), "three", "the third prompt kept");
    assert!(!dump.contains("--- queued"), "{dump}");
    real.stop();
}

/// `agent-queue`'s `held` run: a `max_tokens` ending holds the waiting
/// prompt, to be sent again, and leaves the input as it was; a new prompt
/// goes beside it; Send Again during that turn queues the held one, and the
/// turn's end sends it.
#[test]
fn a_prompt_held_at_max_tokens_is_sent_again_after_the_next_turn() {
    let Some(mut real) = Real::new("held", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            wait_file(&files.gate("held-1")),
            stop("max_tokens"),
            "expect session/prompt".into(),
            wait_file(&files.gate("held-2")),
            stop("end_turn"),
            "expect session/prompt".into(),
            stop("end_turn"),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.open("held-1");
    real.until(&["--- queued held reason=stopped:max_tokens resend=yes \"two\""]);
    assert_eq!(real.draft(), "", "the input as it was");
    real.cx.simulate_input("three");
    real.cx.simulate_keystrokes("enter");
    real.until(&["user \"three\"", WORKING]);
    real.cx.dispatch_action(AgentResend);
    real.until(&["--- queued waiting \"two\""]);
    real.open("held-2");
    let record = real.files.received();
    let dump = real.until_that("the held prompt sent and answered", |dump| {
        dump.contains(ENDED) && !dump.contains("--- queued") && prompts_in(&record).len() == 3
    });
    assert_eq!(entries(&dump), ["user \"one\"", "user \"three\"", "user \"two\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "three", "two"]);
    assert_eq!(real.draft(), "", "the input untouched");
    real.stop();
}

/// `agent-queue`'s `stop` run: escape stops the turn and holds the waiting
/// prompt; the row's Send again, from the keyboard, sends it while idle; a
/// failed turn holds the next one, and the row's Discard clears it. Only
/// `one` and `two` were sent.
#[test]
fn a_stop_holds_the_waiting_prompt_and_its_rows_buttons_send_or_discard_it() {
    let Some(mut real) = Real::new("stop", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            "expect session/cancel".into(),
            stop("cancelled"),
            "expect session/prompt".into(),
            wait_file(&files.gate("fail")),
            r#"respond-error -32603 "boom""#.into(),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.cx.simulate_input("draft");
    real.cx.simulate_keystrokes("escape");
    real.until(&["--- queued held reason=cancelled resend=yes \"two\""]);
    real.cx.simulate_keystrokes("tab enter");
    real.until(&["user \"two\"", WORKING]);
    assert_eq!(real.focused(), "prompt", "the row's button gave the focus back");
    real.cx.simulate_input("x");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"draftx\""]);
    real.open("fail");
    real.until(&["--- queued held reason=failed resend=yes \"draftx\""]);
    real.cx.simulate_keystrokes("tab tab enter");
    let dump = real.until_that("the held prompt discarded", |dump| !dump.contains("--- queued"));
    assert_eq!(field(&dump, "turn"), Some("failed"), "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    assert_eq!(real.draft(), "", "the input untouched");
    real.stop();
}

/// The held row shows at the stop, before the agent has answered it (issue
/// #346): a Send again pressed in between isn't undone by that answer, and
/// the prompt goes once the turn has ended.
#[test]
fn a_held_prompt_sent_again_before_the_agent_answers_the_stop_is_sent_at_the_turns_end() {
    let Some(mut real) = Real::new("stop-send", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            "expect session/cancel".into(),
            wait_file(&files.gate("cancelled")),
            stop("cancelled"),
            "expect session/prompt".into(),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.cx.simulate_input("draft");
    real.cx.simulate_keystrokes("escape");
    real.until(&["turn=cancelling", "--- queued held reason=cancelled resend=yes \"two\""]);
    real.cx.simulate_keystrokes("tab enter");
    real.until_that("the held prompt taken again", |dump| !dump.contains("--- queued held"));
    assert_eq!(real.prompts_sent(), ["one"], "not before the turn has ended");
    real.open("cancelled");
    // The prompt's row, since the zone reads as working while the turn stops
    // too, and the agent can have the prompt before the zone hears of it.
    let record = real.files.received();
    let dump = real.until_that("the held prompt sent", |dump| {
        dump.contains("user \"two\"") && dump.contains(WORKING) && prompts_in(&record).len() == 2
    });
    assert_eq!(entries(&dump), ["user \"one\"", "user \"two\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    assert_eq!(real.focused(), "prompt", "the row's button gave the focus back");
    assert_eq!(real.draft(), "draft", "the input untouched");
    real.stop();
}

/// `agent-queue`'s `restore` run, its client half (the relaunch's is held
/// by `agent-quit-restore`): a prompt held by a stop reads held again when
/// a second client attaches the session after the zone let it go as a
/// quit does, and nothing is sent again.
#[test]
fn a_held_prompt_is_held_again_after_another_client_attaches() {
    let Some(mut real) = Real::new("held-attach", Some("one"), None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            "expect session/prompt".into(),
            "expect session/cancel".into(),
            stop("cancelled"),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    let held = "--- queued held reason=cancelled resend=yes \"two\"";
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.cx.simulate_keystrokes("escape");
    real.until(&[held]);
    real.attach_again(&format!("other-{}", std::process::id()));
    let dump = real.until(&[held]);
    assert_eq!(entries(&dump).first().map(String::as_str), Some("user \"one\""), "{dump}");
    assert_eq!(real.prompts_sent(), ["one"], "sent again");
    real.stop();
}

/// What the zone's sink panics on, as `BRINDLE_TEST_SINK_PANIC` makes it.
const SINK_PANIC: &str = "brindle-test-agent-panic";

/// `agent-broken`: a sink that fails on an event the client delivers
/// leaves the zone in place reading `state=broken`, and lets go of the
/// session, which keeps running on the server, listed with no client.
#[test]
fn a_sink_failing_on_an_event_breaks_the_zone_and_leaves_the_session_running() {
    let setup =
        Setup { first: Some("hi"), agent: None, profile: FAKE_PROFILE.into(), respawns: false, fault: Some(SINK_PANIC), hold: None, connection: None };
    let Some(mut real) = Real::set_up("broken", setup, |files| {
        let mut steps = ready_script(files);
        steps.extend(["expect session/prompt".into(), says(SINK_PANIC), stop("end_turn"), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    let dump = real.until(&["state=broken"]);
    assert_eq!(field(&dump, "state"), Some("broken"), "{dump}");
    let connection = real.connection.clone();
    let listed = until("the session listed, detached", HEARD_LIMIT, || {
        let listed = connection.list().ok()?;
        listed.iter().all(|info| !info.attached).then_some(listed)
    });
    assert_eq!(listed.len(), 1, "the session keeps running: {listed:?}");
    assert_eq!(listed[0].profile.as_deref(), Some("Fake"));
    real.stop();
}
