//! A conversation continued on a real core (OpenSpec change
//! `e2e-move-down`, task 3.5): after its agent exited, by a restart through
//! the client (`session/resume`, or `session/load` with its replay muted),
//! refused by the agent; after its holder was killed, on the same session;
//! and after the core was killed with the session, in a new one. A restart
//! runs the config's `Fake` profile, which here runs the fake agent on the
//! test's second script, as the e2e cases ran it on the script they put in
//! place of the first.

use std::path::Path;

use super::sessions::{WORKING, has_notice, line, prompts_in, record};
use super::*;

/// How many messages of `method` `path`'s agent was sent.
pub(super) fn sent_in(path: &Path, method: &str) -> usize {
    record(path).iter().filter(|message| message["method"] == method).count()
}

/// The conversation's user and agent messages, in order.
pub(super) fn messages(dump: &str) -> Vec<String> {
    entries(dump).into_iter().filter(|entry| entry.starts_with("user ") || entry.starts_with("agent ")).collect()
}

/// `agentCapabilities` offering `session/resume`.
pub(super) const RESUME: &str = r#"{"sessionCapabilities":{"resume":{}}}"#;

/// `agentCapabilities` offering `session/load` alone (as Copilot does).
const LOAD: &str = r#"{"loadSession":true}"#;

/// What the dump shows once the first agent has exited with status 1.
pub(super) const EXITED: &str = "state=exited:1";

/// The notice the core adds when it starts the agent again.
const RESTARTED: &str = "the agent was started again to continue the conversation";

/// The notice of a `session/load` whose replay of the first turn isn't shown.
const MUTED: &str = "replay of 2 updates wasn't shown";

/// An agent that records what it is sent in `record` and answers
/// `initialize` offering `capabilities`.
pub(super) fn initialized(record: &Path, capabilities: &str) -> Vec<String> {
    vec![
        format!("record {}", record.display()),
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities}}}"#),
    ]
}

/// As [`initialized`], its conversation `s1` started by `session/new`.
fn offering(record: &Path, capabilities: &str) -> Vec<String> {
    let mut steps = initialized(record, capabilities);
    steps.extend(["expect session/new".into(), r#"respond {"sessionId":"s1"}"#.into()]);
    steps
}

/// An agent offering `capabilities` that answers its first prompt
/// `Hello!`, waits for the gate `exit`, then exits with status 1.
fn turn_then_exit(files: &Files, capabilities: &str) -> Vec<String> {
    let mut steps = offering(&files.received(), capabilities);
    steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn"), wait_file(&files.gate("exit")), "exit 1".into()]);
    steps
}

/// A `send` step replaying the user's `text`, as `session/load` does.
fn user_says(text: &str) -> String {
    let content = serde_json::json!({"type": "text", "text": text});
    update(&format!(r#"{{"sessionUpdate":"user_message_chunk","content":{content}}}"#))
}

/// The continued agent, offering `session/load` alone, that replays the
/// first turn (`hi`, then `Hello!`: two updates) to the load.
fn loaded(files: &Files) -> Vec<String> {
    let mut steps = initialized(&files.second(), LOAD);
    steps.extend(["expect session/load".into(), user_says("hi"), says("Hello!"), "respond {}".into()]);
    steps
}

/// The continued agent, offering `session/resume`, that answers the
/// resume and then a prompt with `reply`.
fn resumed(files: &Files, reply: &str) -> Vec<String> {
    let mut steps = initialized(&files.second(), RESUME);
    steps.extend([
        "expect session/resume".into(),
        "respond {}".into(),
        "expect session/prompt".into(),
        says(reply),
        stop("end_turn"),
    ]);
    steps
}

impl Files {
    /// Where the continued agent records what it is sent.
    pub(super) fn second(&self) -> PathBuf {
        self.work.join("second.jsonl")
    }
}

/// The config's profiles with the agent profile `Fake` running the fake
/// agent `fake` on `script`: what a restart of the zone's agent runs.
fn fake_profile_on(fake: &Path, script: &Path) -> String {
    format!(
        "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\n",
        fake.display(),
        script.display()
    )
}

/// The setup of a zone whose continue runs the profile's second script:
/// the launch's first prompt `first`, a continue in a new session started
/// when `respawns`.
pub(super) fn continues(first: &str, respawns: bool) -> Setup<'_> {
    Setup { first: Some(first), agent: None, profile: String::new(), respawns, fault: None, hold: None, connection: None }
}

impl Real {
    /// A zone set up as `setup` says, playing the script `steps` makes,
    /// its profile `Fake` (what a continue runs) playing the script `next`
    /// makes; `None` when the test skips for want of the built helpers. It
    /// returns once the zone heard the session runs.
    pub(super) fn continuing(
        tag: &str,
        setup: Setup<'_>,
        steps: impl FnOnce(&Files) -> Vec<String>,
        next: impl FnOnce(&Files) -> Vec<String>,
    ) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let next = core.agent_script(&next(&files));
        let request = core.agent_request(&script);
        let profile = fake_profile_on(core.fake_agent(), &next);
        let mut real = Self::start(core, files, request, Setup { profile, ..setup });
        real.until_running();
        Some(real)
    }

    /// As [`Real::until`], waiting past the client's own `limit` first: a
    /// limit of the app's, unscaled (`testing R5`), that what the test
    /// waits for may come only after.
    #[cfg(unix)]
    fn until_after(&mut self, limit: Duration, texts: &[&str]) -> String {
        let mut dump = String::new();
        let shown = crate::test_support::wait::eventually_past(limit, HEARD_LIMIT, || {
            settle(self.cx);
            dump = self.dump();
            texts.iter().all(|text| dump.contains(text))
        });
        if !shown {
            panic!("never showed {texts:?}; the dump:\n{dump}\n{}", self.core.logs());
        }
        dump
    }
}

/// `agent-continue-resume`: an agent offering `session/resume` exits after
/// a turn. The zone reads `state=exited:1`, nothing started again on its
/// own, and Continue conversation is one Tab from the prompt; enter on it
/// restarts the agent through the client on the same session with
/// `session/resume` of `s1`: the earlier turn shows once with the restart's
/// notice, the session is open, and a new prompt reaches the new agent
/// only.
#[test]
fn an_exited_agent_is_continued_from_its_button_by_session_resume() {
    let Some(mut real) = Real::continuing("resume", continues("hi", false), |files| turn_then_exit(files, RESUME), |files| {
        resumed(files, "Again")
    }) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    real.open("exit");
    real.until(&[EXITED, "continue=restart"]);
    real.cx.simulate_keystrokes("tab");
    assert_eq!(real.focused(), "continue", "Tab from the prompt reaches the button");
    assert_eq!(sent_in(&real.files.second(), "initialize"), 0, "the agent was started again on its own");

    real.cx.simulate_keystrokes("enter");
    real.until(&[READY]);
    real.cx.simulate_input("again");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Again\""]);
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\"", "user \"again\"", "agent \"Again\""], "{dump}");
    assert!(has_notice(&dump, RESTARTED), "no restart notice: {dump}");
    assert_eq!(field(&dump, "session"), Some("open"), "{dump}");
    let second = real.files.second();
    assert_eq!((real.prompts_sent(), prompts_in(&second)), (vec!["hi".to_string()], vec!["again".to_string()]));
    let resumes: Vec<Value> = record(&second).into_iter().filter(|message| message["method"] == "session/resume").collect();
    assert!(resumes.len() == 1 && resumes[0]["params"]["sessionId"] == "s1", "{resumes:?}");
    assert_eq!(sent_in(&second, "session/new"), 0, "a new conversation was started");
    real.stop();
}

/// `agent-continue-load`: an agent offering `session/load` alone is
/// continued by a load whose replay isn't shown: the earlier turn once,
/// then the notice that the replay of 2 updates wasn't shown.
#[test]
fn an_agent_offering_only_load_is_continued_with_its_replay_muted() {
    let Some(mut real) = Real::continuing("load", continues("hi", false), |files| turn_then_exit(files, LOAD), loaded) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    real.open("exit");
    real.until(&[EXITED]);
    real.cx.dispatch_action(AgentContinue);
    let dump = real.until(&[READY, MUTED]);
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(sent_in(&real.files.second(), "session/load"), 1, "no session/load was sent");
    real.stop();
}

/// `agent-continue-held`: the agent exits mid-turn with a prompt waiting,
/// held `agent-stopped` and not to be sent again; continued, it can be
/// sent again once the agent is ready, and Send Again sends it to the new
/// agent; the turn in flight at the exit is never sent again.
#[test]
fn a_prompt_waiting_at_an_exit_is_sent_again_to_the_continued_agent() {
    let Some(mut real) = Real::continuing(
        "cont-held",
        continues("one", false),
        |files| {
            let mut steps = offering(&files.received(), RESUME);
            steps.extend(["expect session/prompt".into(), wait_file(&files.gate("exit")), "exit 1".into()]);
            steps
        },
        |files| resumed(files, "B"),
    ) else {
        return;
    };
    real.until(&[WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.open("exit");
    real.until(&[EXITED, "--- queued held reason=agent-stopped resend=no \"two\""]);
    real.cx.dispatch_action(AgentContinue);
    real.until(&[READY, "--- queued held reason=agent-stopped resend=yes \"two\""]);
    real.cx.dispatch_action(AgentResend);
    let dump = real.until(&["agent \"B\""]);
    assert!(!dump.contains("--- queued"), "{dump}");
    assert_eq!(messages(&dump), ["user \"one\"", "user \"two\"", "agent \"B\""], "{dump}");
    assert_eq!(real.prompts_sent(), ["one"], "the first agent's prompts");
    assert_eq!(prompts_in(&real.files.second()), ["two"], "the continued agent's prompts");
    real.stop();
}

/// `agent-continue-refused`: a continue whose `session/resume` the agent
/// answers `no such session` leaves the zone `state=failed` with the
/// agent's words, its session ended and offering no continue
/// (`none:not-ended`), the earlier turn kept.
#[test]
fn a_continue_the_agent_refuses_ends_the_session_and_keeps_the_turn() {
    let Some(mut real) = Real::continuing("refused", continues("hi", false), |files| turn_then_exit(files, RESUME), |files| {
        let mut steps = initialized(&files.second(), RESUME);
        steps.extend(["expect session/resume".into(), r#"respond-error -32603 "no such session""#.into()]);
        steps
    }) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    real.open("exit");
    real.until(&[EXITED]);
    real.cx.dispatch_action(AgentContinue);
    let dump = real.until(&["state=failed", "session=ended"]);
    assert!(line(&dump, "--- agent ").is_some_and(|line| line.contains("no such session")), "the agent's words: {dump}");
    assert_eq!(field(&dump, "continue"), Some("none:not-ended"), "{dump}");
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    real.stop();
}

/// The parent of the process `pid`, from `/proc`.
#[cfg(unix)]
fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `pid (comm) state ppid …`: the name may hold spaces and parentheses.
    stat[stat.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok()
}

/// `agent-continue-holder-lost` (a Linux case, as its e2e case was: the
/// holder is found as the agent's parent): the holder running an agent
/// that offered `session/load` is killed; the zone reads
/// `state=holder-lost` and offers to continue on the same session, which a
/// muted load does through the client: the earlier turn once, the
/// replay's notice, the session open.
#[cfg(unix)]
#[test]
fn an_agent_whose_holder_is_killed_is_continued_on_the_same_session() {
    let Some(mut real) = Real::continuing(
        "holder",
        continues("hi", false),
        |files| {
            let mut steps = offering(&files.received(), LOAD);
            steps.extend(["expect session/prompt".into(), says("Hello!"), stop("end_turn")]);
            steps
        },
        loaded,
    ) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    let listed = real.connection.list().unwrap();
    let [agent] = listed.as_slice() else { panic!("sessions: {listed:?}") };
    let holder = parent(agent.pid).unwrap_or_else(|| panic!("the agent {} has no parent", agent.pid));
    assert!(real.core.role_pids("hold").contains(&holder), "the agent {}'s parent {holder} isn't a holder", agent.pid);
    real.core.kill(holder);
    real.until(&["state=holder-lost", "continue=restart"]);
    real.cx.dispatch_action(AgentContinue);
    let dump = real.until(&[READY, MUTED]);
    assert_eq!(messages(&dump), ["user \"hi\"", "agent \"Hello!\""], "{dump}");
    assert_eq!(field(&dump, "session"), Some("open"), "the same session: {dump}");
    assert_eq!(sent_in(&real.files.second(), "session/load"), 1, "no session/load was sent");
    real.stop();
}

/// `agent-continue-lost` (a Linux case, as its e2e case was): the core is
/// killed after the agent exited, and the client, reconnecting to the core
/// it starts again, finds the session gone: the zone reads `state=lost`
/// and offers to continue in a new session, whose log is the notice that
/// it continues an earlier conversation, then the agent's replay of the
/// earlier turn.
#[cfg(unix)]
#[test]
fn a_session_lost_with_its_core_is_continued_in_a_new_session() {
    let Some(mut real) = Real::continuing("lost", continues("hi", true), |files| turn_then_exit(files, LOAD), loaded) else {
        return;
    };
    real.until(&["agent \"Hello!\"", ENDED]);
    real.open("exit");
    real.until(&[EXITED]);
    let cores = real.core.role_pids("serve");
    let [core] = cores.as_slice() else { panic!("cores: {cores:?}") };
    real.core.kill(*core);
    // The client starts a core `START_AFTER` after it lost one, and that
    // core's listing tells the session gone; it gives up `RECONNECT_LIMIT`
    // after the loss.
    real.until_after(crate::server::client::real_core::RECONNECT_LIMIT, &["state=lost", "continue=respawn"]);
    real.cx.dispatch_action(AgentContinue);
    let dump = real.until(&[READY, "agent \"Hello!\""]);
    let logged = entries(&dump);
    assert!(
        logged.len() == 3
            && logged[0].starts_with("notice ")
            && logged[0].contains("this continues an earlier conversation")
            && logged[1..] == ["user \"hi\"", "agent \"Hello!\""],
        "a fresh log of the replay: {dump}"
    );
    assert_eq!(field(&dump, "session"), Some("open"), "{dump}");
    assert_eq!(sent_in(&real.files.second(), "session/load"), 1, "no session/load was sent");
    real.stop();
}
