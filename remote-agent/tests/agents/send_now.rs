// OpenSpec change `agents-prompt-ghost-text-send-now`, tasks 2.6 and 2.7:
// a waiting prompt sent now, through a real core and holder and an agent
// that takes a message into its running turn, or doesn't.

use super::support::fake_agent::{STEERS, declaring, hash, png_bytes, prompt_summaries};
use super::*;

/// How the notice about a message the agent may have starts.
const MAY_HAVE_IT: &str = "the agent may have received the queued message";

/// The outcome of a steer, answered by the last request an `expect` matched.
fn steered(outcome: &str) -> String {
    format!(r#"respond {{"outcome":"{outcome}"}}"#)
}

/// Ends `s1`'s turn, whose prompt an `expect-in s1` matched, with `stop`:
/// a `respond` would answer the steer that came after it.
fn turn_ends(stop: &str) -> String {
    format!(r#"respond-in s1 {{"stopReason":"{stop}"}}"#)
}

/// A script whose agent takes steering, opens `s1`, and has read its first
/// prompt.
fn steering_script(dir: &TempDir, name: &str) -> (AgentScript, PathBuf) {
    let capabilities = r#"{"loadSession":true,"sessionCapabilities":{"resume":{}},"promptCapabilities":{"image":true}}"#;
    let (mut script, record) = declaring(&dir.path, name, capabilities, STEERS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect-in s1 session/prompt");
    (script, record)
}

/// Starts `script`'s session detached, sends `one`, and queues `next`
/// behind its turn.
fn queued(client: &mut TestClient, dir: &mut TempDir, script: &Path) -> (SessionId, u32) {
    let (id, pid) = spawned(client, dir, detached(script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    client.prompt(id, "next").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("next")));
    (id, pid)
}

/// How often the agent was sent `text`, by a prompt or a steer.
fn times_sent(record: &Path, text: &str) -> usize {
    recorded(record).iter().filter(|line| line["params"]["prompt"][0]["text"] == text).count()
}

/// Spec "Injected", with an image: one steer carries both, the turn goes
/// on, and the log holds the message once.
#[test]
fn a_waiting_prompt_and_its_image_join_the_running_turn() {
    let (mut dir, mut client) = agent_core("send-now-steer", &[]);
    assert!(client.welcome().send_now, "offered on protocol 4");
    let (mut script, record) = steering_script(&dir, "steer");
    let summaries = script.record_prompts();
    script.step("expect _session/steering").step(steered("injected"));
    let gate = script.gate();
    script.step(said("Both done.")).step(turn_ends("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is ready", ready);
    assert!(matches!(log.agent(), AgentState::Ready { steering: true, .. }), "{:?}", log.agent());
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    let image = png_bytes(2048, 7);
    client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
    client.prompt_with(id, "next", vec![client::PromptAttachment::Upload { upload: 1, at: None }]).unwrap();

    client.send_now(id).unwrap();
    let log = client.transcript_until(id, "has the message in the log", |log| says(log).contains(&"user: next".to_owned()));
    assert_eq!((log.slot(), log.turn()), (&Slot::Empty, &TurnState::Working));
    assert!(log.entries().any(|(_, entry)| entry.attachments().len() == 1 && matches!(entry, Entry::User { text, .. } if text == "next")));
    let steer = recorded(&record).into_iter().find(|line| line["method"] == "_session/steering").expect("a steer");
    assert_eq!(steer["params"]["sessionId"], json!("s1"));
    assert_eq!(steer["params"]["_meta"], json!({"steering": {"idleBehavior": "promptRequired"}}));
    let summed = prompt_summaries(&summaries);
    assert_eq!(summed.len(), 1, "the one steer");
    assert_eq!(summed[0][1]["hash"], json!(hash(&image)));
    gate.open();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log), ["user: one", "user: next", "agent: Both done."]);
    assert_eq!(times_sent(&record, "next"), 1);
}

/// Spec "Stopped, then sent": an agent that takes no steering is
/// cancelled, its open permission request with it, and then prompted.
#[test]
fn an_agent_without_steering_is_stopped_and_then_sent_the_prompt() {
    let (mut dir, mut client) = agent_core("send-now-stop", &[]);
    let (mut script, record) = started(&dir.path, "stop");
    script
        .step("expect-in s1 session/prompt")
        .step(ask("perm-1"))
        .step("expect session/cancel")
        .step(r#"expect-response "perm-1""#)
        .step(turn_ends("cancelled"))
        .step("expect session/prompt")
        .step(said("Now this."))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is ready", ready);
    assert!(matches!(log.agent(), AgentState::Ready { steering: false, .. }));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    client.prompt(id, "next").unwrap();
    client.send_now(id).unwrap();
    let log = client.transcript_until(id, "has the second turn's end", ended(1));
    assert_eq!(says(&log), ["user: one", "user: next", "agent: Now this."]);
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(outcome_sent(&answered(&record, 1)[0], "perm-1"), json!({"outcome": "cancelled"}));
    assert!(matches!(&permissions(&log)[0].1, Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. }));
    let sent = methods(&record);
    assert_eq!(sent[sent.len() - 2..], ["session/cancel", "session/prompt"], "{sent:?}");
}

/// Task 2.6: each refusal, saying why, with nothing sent to the agent.
#[test]
fn nothing_waiting_a_starting_agent_and_another_client_are_refused() {
    let (mut dir, mut client) = agent_core("send-now-refused", &[]);
    let (script, record, gate, at_new) = held_at_session_new(&dir, "refused");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    reaches(&at_new);
    let refused = |client: &mut TestClient| client.send_now(id).unwrap_err().message;
    assert_eq!(refused(&mut client), format!("session {id}: nothing is queued"));
    client.prompt(id, "early").unwrap();
    assert_eq!(
        refused(&mut client),
        format!("session {id}: the agent isn't ready; the queued message is sent once it is")
    );
    gate.open();
    client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(refused(&mut client), format!("session {id}: nothing is queued"), "it went once the agent was ready");
    // A client that doesn't have the session attached, and no session.
    let mut other = TestClient::hello(&dir.path, "someone-else");
    assert_eq!(refused(&mut other), format!("session {id} isn't attached to this client"));
    assert!(other.send_now(id + 100).is_err());
    assert_eq!(prompts(&record), ["early"]);
    assert!(!methods(&record).contains(&"session/cancel".to_owned()));
}

/// Spec "A restart mid-steer": the core is killed once the agent has the
/// steer, and the agent answers while none runs. The next core reads the
/// answer once, and sends the message no second time.
#[test]
fn a_core_killed_mid_steer_settles_the_message_on_the_answer() {
    for (outcome, name, says_then) in [
        ("injected", "killed-injected", ["user: one", "user: next", "agent: Done."]),
        ("later", "killed-unknown", ["user: one", "agent: Done.", ""]),
    ] {
        let token = format!("token-send-now-{name}");
        let (mut dir, mut client) = agent_core(&format!("send-now-{name}"), &[]);
        let (mut script, record) = steering_script(&dir, name);
        script.step("expect _session/steering");
        let got = script.reached();
        let gate = script.gate();
        script.step(steered(outcome)).step(said("Done.")).step(turn_ends("end_turn"));
        let finished = script.reached();
        let (id, pid) = queued(&mut client, &mut dir, &script.write());
        client.send_now(id).unwrap();
        client.transcript_until(id, "is sending", slot_is(Slot::sending("next", SendingHow::Steering)));
        reaches(&got);

        let mut client = kill_and_restart_core(&mut dir, &mut client, &token, || {
            gate.open();
            reaches(&finished);
        });
        let (start, _) = client.reconnect_replay();
        assert_eq!((start.session, start.pid), (id, pid));
        let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
        let wanted: Vec<&str> = says_then.into_iter().filter(|line| !line.is_empty()).collect();
        assert_eq!(says(&log), wanted, "{outcome}");
        if outcome == "injected" {
            assert_eq!(*log.slot(), Slot::Empty);
        } else {
            assert_eq!(*log.slot(), held("next", HoldReason::Unconfirmed));
            assert!(notices(&log).iter().any(|text| text.starts_with(MAY_HAVE_IT)));
        }
        assert_eq!(times_sent(&record, "next"), 1, "{outcome}");
    }
}

/// Spec "The agent exits mid-steer".
#[test]
fn an_agent_that_exits_mid_steer_leaves_the_message_held() {
    let (mut dir, mut client) = agent_core("send-now-exit", &[]);
    let (mut script, record) = steering_script(&dir, "exit");
    script.step("expect _session/steering").step("exit 3");
    let (id, _) = queued(&mut client, &mut dir, &script.write());
    client.send_now(id).unwrap();
    let log = client.transcript_until(id, "has the agent's exit", |log| matches!(log.agent(), AgentState::Exited { .. }));
    assert_eq!(*log.slot(), held("next", HoldReason::Unconfirmed));
    assert!(notices(&log).iter().any(|text| text.starts_with(MAY_HAVE_IT)), "{:?}", notices(&log));
    assert_eq!(times_sent(&record, "next"), 1);
}

/// Steering one conversation never touches another on the same agent
/// process: the other's turn runs on, and its own waiting prompt waits.
#[test]
fn a_steer_and_its_answer_stay_in_their_session_on_a_shared_process() {
    let (mut dir, mut client) = agent_core("send-now-shared", &[]);
    let (mut script, record) = declaring(&dir.path, "shared", RESUME_AND_LOAD, STEERS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect-in s1 session/prompt")
        .step("expect-in s2 session/prompt")
        .step("expect _session/steering")
        .step(steered("injected"))
        .step(turn_ends("end_turn"));
    let gate = script.gate();
    script.step(r#"respond-in s2 {"stopReason":"end_turn"}"#).step("expect-in s2 session/prompt");
    let path = script.write();
    let (a, a_pid) = spawned(&mut client, &mut dir, client_agent(&path));
    client.transcript_until(a, "is ready", ready);
    let (b, b_pid) = spawned(&mut client, &mut dir, client_agent(&path));
    client.transcript_until(b, "is ready", ready);
    assert_eq!(a_pid, b_pid, "one agent process");
    for (id, text) in [(a, "a one"), (b, "b one"), (a, "a next"), (b, "b next")] {
        client.prompt(id, text).unwrap();
    }
    client.transcript_until(b, "has its prompt waiting", slot_is(waiting("b next")));

    client.send_now(a).unwrap();
    let log = client.transcript_until(a, "has its turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!((says(&log), log.slot()), (vec!["user: a one".to_owned(), "user: a next".to_owned()], &Slot::Empty));
    let other = client.transcript(b);
    assert_eq!((other.turn(), other.slot()), (&TurnState::Working, &waiting("b next")));
    assert_eq!(says(&other), ["user: b one"]);
    gate.open();
    client.transcript_until(b, "is sent its own", slot_is(Slot::Empty));
    prompted(&record, &["a one", "b one", "b next"]);
    let steers: Vec<Value> = recorded(&record).into_iter().filter(|line| line["method"] == "_session/steering").collect();
    assert_eq!(steers.len(), 1);
    assert_eq!(steers[0]["params"]["sessionId"], json!("s1"));
}
