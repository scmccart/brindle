// OpenSpec change `agents-remote-control`, task 3.1: Remote Control's state
// and a client's change of it, through a real core and holder and an agent
// that sends the lines Claude's adapter did in the captures.

use brindle_transcript::{NoticeLevel, RemoteControl};

use super::support::fake_agent::{captured, update_of};
use super::*;

const LINK: &str = "https://claude.ai/code/session_MASKED";

/// The first line of the capture whose update `pick` takes, as a step.
fn line_of(pick: impl Fn(&Value) -> bool) -> String {
    captured("claude-agent-acp-0.119.2-remote-control", |line| pick(update_of(line))).swap_remove(0)
}

fn answer_with(start: &str) -> String {
    line_of(|update| update["content"]["text"].as_str().is_some_and(|text| text.starts_with(start)))
}

/// A script whose agent offers the command and connects as it starts.
fn connecting(dir: &TempDir, name: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = started(&dir.path, name);
    script
        .step(line_of(|update| update["sessionUpdate"] == "available_commands_update"))
        .step(line_of(|update| update["sessionUpdate"] == "notice"));
    (script, record)
}

fn is_on(log: &Transcript) -> bool {
    log.remote_control().and_then(RemoteControl::link).is_some_and(|link| link.as_str() == LINK)
}

fn is_off(log: &Transcript) -> bool {
    log.remote_control() == Some(&RemoteControl::Off)
}

fn changing(on: bool) -> impl FnMut(&Transcript) -> bool {
    move |log| log.remote_control() == Some(&RemoteControl::Changing { on })
}

/// Specs "Connected at start-up", "Turned on", and "A prompt meanwhile": on
/// from the notice, off and on again by a client, each changing first, with
/// a prompt waiting behind the last, and nothing of any in the log.
#[test]
fn remote_control_connects_at_the_start_and_a_client_changes_it() {
    let (mut dir, mut client) = agent_core("remote-control", &[]);
    assert!(client.welcome().remote, "offered on protocol 4");
    let (mut script, record) = connecting(&dir, "changes");
    script.step("expect session/prompt");
    let off = script.gate();
    script.step(answer_with("Remote Control is off.")).step(stop("end_turn")).step("expect session/prompt");
    let on = script.gate();
    script
        .step(answer_with("Remote Control is active."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("Hello."))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is connected", |log| ready(log) && is_on(log));
    assert_eq!(log.entries().count(), 0, "no entry says so");

    client.remote_control(id, false).unwrap();
    client.transcript_until(id, "is turning it off", changing(false));
    assert!(client.remote_control(id, true).unwrap_err().message.contains("Remote Control is changing"));
    off.open();
    client.transcript_until(id, "is off", is_off);

    client.remote_control(id, true).unwrap();
    client.transcript_until(id, "is turning it on", changing(true));
    client.prompt(id, "hello").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("hello")));
    on.open();
    let log = client.transcript_until(id, "has the turn's end", |log| is_on(log) && ended(1)(log));
    assert_eq!(says(&log), ["user: hello", "agent: Hello."]);
    assert_eq!(log.entries().count(), 2, "nothing of the changes");
    assert_eq!(prompts(&record), ["/remote-control off", "/remote-control", "hello"]);
}

/// Specs "While the agent works", "Not offered", and "Refused by policy".
#[test]
fn a_change_the_agent_cant_make_says_why() {
    let (mut dir, mut client) = agent_core("remote-control-refused", &[]);
    let (mut script, record) = started(&dir.path, "refused");
    script.step("expect session/prompt");
    let offers = script.gate();
    script
        .step(line_of(|update| update["sessionUpdate"] == "available_commands_update"))
        .step(said("Done."))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("Could not start Remote Control: disabled by your organization"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let refused = |client: &mut TestClient| client.remote_control(id, true).unwrap_err().message;
    assert_eq!(refused(&mut client), format!("session {id}: the agent has no Remote Control"));
    client.prompt(id, "one").unwrap();
    offers.open();
    client.transcript_until(id, "has the turn's end", ended(1));
    client.remote_control(id, true).unwrap();
    let log = client.transcript_until(id, "has the warning", |log| {
        log.entries().any(|(_, entry)| matches!(entry, Entry::Notice { level: NoticeLevel::Warning, text, .. }
            if text == "Could not start Remote Control: disabled by your organization"))
    });
    assert_eq!(log.remote_control(), None, "as it was before");
    assert_eq!(prompts(&record), ["one", "/remote-control"]);
}

/// Spec "While the agent works": refused, the agent receiving nothing.
#[test]
fn a_change_during_a_turn_is_refused() {
    let (mut dir, mut client) = agent_core("remote-control-working", &[]);
    let (mut script, record) = connecting(&dir, "working");
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step(said("Done.")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is connected", |log| ready(log) && is_on(log));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    let refusal = client.remote_control(id, false).unwrap_err().message;
    assert_eq!(refusal, format!("session {id}: the agent is working"));
    gate.open();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert!(is_on(&log));
    assert_eq!(prompts(&record), ["one"]);
}

/// Spec "Across a restart": the core is killed while Remote Control
/// changes, and the next one takes the answer.
#[test]
fn a_change_goes_on_through_a_killed_core() {
    let (mut dir, mut client) = agent_core("remote-control-killed", &[]);
    let (mut script, record) = connecting(&dir, "killed");
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step(answer_with("Remote Control is off.")).step(stop("end_turn"));
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is connected", |log| ready(log) && is_on(log));
    client.remote_control(id, false).unwrap();
    client.transcript_until(id, "is turning it off", changing(false));
    let mut client = kill_and_restart_core(&mut dir, &mut client, "token-remote-control-killed", || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert!(changing(false)(&client.transcript(id)), "the replay says so");
    gate.open();
    let log = client.transcript_until(id, "is off", is_off);
    assert_eq!(log.entries().count(), 0);
    assert_eq!(prompts(&record), ["/remote-control off"], "asked once");
}
