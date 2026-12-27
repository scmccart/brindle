// OpenSpec change `agents-shared-process`, task group 4: agent sessions of
// one key served by one agent process, through a real core and holder.

use super::*;

/// What a fake agent offers for these tests: resume, and `session/close`.
const CLOSES: &str = r#"{"sessionCapabilities":{"resume":{},"close":{}}}"#;

/// A `send` step of a `session/update` for `session` with `update`.
fn update_in(session: &str, update: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}});
    format!("send {message}")
}

/// A `send` step of an agent message `text` in `session`.
fn said_in(session: &str, text: &str) -> String {
    update_in(session, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
}

/// A `respond-in` step ending `session`'s turn with `end_turn`.
fn ends_in(session: &str) -> String {
    format!(r#"respond-in {session} {{"stopReason":"end_turn"}}"#)
}

/// A `send` step of a permission request `id` in `session`.
fn ask_in(session: &str, id: &str) -> String {
    let options = json!([
        {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
        {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"},
    ]);
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": session,
        "toolCall": {"toolCallId": "call_1", "title": "Write a file"},
        "options": options,
    }});
    format!("send {message}")
}

/// A script greeted with `capabilities` that opens `s1` and then `s2`, one
/// `session/new` each; the test adds the rest.
fn two_sessions(dir: &TempDir, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = initialized(&dir.path, name, capabilities);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#);
    (script, record)
}

/// Starts two sessions of `script`, one after the other, each ready; gives
/// their ids and pids.
fn both_ready(client: &mut TestClient, dir: &mut TempDir, script: &Path) -> [(SessionId, u32); 2] {
    let first = spawned(client, dir, client_agent(script));
    client.transcript_until(first.0, "is ready", ready);
    let second = spawned(client, dir, client_agent(script));
    client.transcript_until(second.0, "is ready", ready);
    [first, second]
}

/// The log's agent messages.
fn agent_says(log: &Transcript) -> Vec<String> {
    says(log).into_iter().filter(|line| line.starts_with("agent: ")).collect()
}

#[test]
fn two_sessions_of_one_key_share_one_agent_process_greeted_once() {
    let (mut dir, mut client) = agent_core("share-two", &[]);
    let (mut script, record) = two_sessions(&dir, "two", CLOSES);
    script
        .step("expect-in s1 session/prompt")
        .step(said_in("s1", "one"))
        .step(ends_in("s1"))
        .step("expect-in s2 session/prompt")
        .step(said_in("s2", "two"))
        .step(ends_in("s2"));
    let [(a, a_pid), (b, b_pid)] = both_ready(&mut client, &mut dir, &script.write());
    assert_eq!(a_pid, b_pid, "one agent process");
    assert_eq!(listed(&mut client, a).expect("listed").pid, listed(&mut client, b).expect("listed").pid);
    assert_eq!(client.list().len(), 2, "the process isn't listed");
    assert_eq!(methods(&record), ["initialize", "session/new", "session/new"]);

    client.prompt(a, "first").unwrap();
    client.transcript_until(a, "has its turn", ended(1));
    client.prompt(b, "second").unwrap();
    client.transcript_until(b, "has its turn", ended(1));
    assert_eq!(agent_says(&client.transcript(a)), ["agent: one"]);
    assert_eq!(agent_says(&client.transcript(b)), ["agent: two"]);
}

#[test]
fn alone_or_another_profile_starts_a_process_of_its_own() {
    let (mut dir, mut client) = agent_core("share-alone", &[]);
    let (script, record) = agent_script(&dir, "alone", &[]);
    let (shared, shared_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(shared, "is ready", ready);
    let alone = client::SpawnAgent { alone: true, ..client_agent(&script) };
    let (alone, alone_pid) = spawned(&mut client, &mut dir, alone);
    client.transcript_until(alone, "is ready", ready);
    let other = client::SpawnAgent { profile: Some("other".into()), ..client_agent(&script) };
    let (other, other_pid) = spawned(&mut client, &mut dir, other);
    client.transcript_until(other, "is ready", ready);
    assert_ne!(shared_pid, alone_pid);
    assert_ne!(shared_pid, other_pid);
    assert_ne!(alone_pid, other_pid);
    // Each process ran the script from its start.
    assert_eq!(methods(&record).iter().filter(|method| *method == "initialize").count(), 3);
}

#[test]
fn turns_overlap_and_a_permission_and_a_cancel_stay_in_their_session() {
    let (mut dir, mut client) = agent_core("share-overlap", &[]);
    let (mut script, record) = two_sessions(&dir, "overlap", CLOSES);
    script.step("expect-in s1 session/prompt").step(ask_in("s1", "perm-1"));
    script
        .step("expect-in s2 session/prompt")
        .step(said_in("s2", "two"))
        .step(ends_in("s2"))
        .step(r#"expect-response "perm-1""#)
        .step(said_in("s1", "one"))
        .step(ends_in("s1"))
        .step("expect-in s2 session/prompt")
        .step("expect-in s2 session/cancel")
        .step(r#"respond-in s2 {"stopReason":"cancelled"}"#);
    let [(a, _), (b, _)] = both_ready(&mut client, &mut dir, &script.write());

    client.prompt(a, "first").unwrap();
    let log = client.transcript_until(a, "waits on the permission", blocked);
    client.prompt(b, "second").unwrap();
    // The other session's turn runs while the permission waits.
    client.transcript_until(b, "has its turn", ended(1));
    assert!(permissions(&client.transcript(b)).is_empty(), "the permission is the first session's alone");
    client.answer(a, permissions(&log)[0].0, Some("allow-once")).unwrap();
    client.transcript_until(a, "has its turn", ended(1));

    client.prompt(b, "third").unwrap();
    client.transcript_until(b, "is working", turn_is(TurnState::Working));
    client.cancel(b);
    client.transcript_until(b, "is cancelled", turn_is(end(StopReason::Cancelled)));
    assert_eq!(*client.transcript(a).turn(), end(StopReason::EndTurn), "the first session's turn is untouched");
    let cancels: Vec<Value> = recorded(&record).into_iter().filter(|value| value["method"] == "session/cancel").collect();
    assert_eq!(cancels.len(), 1);
    assert_eq!(cancels[0]["params"]["sessionId"], json!("s2"));
}

/// Decision 12: two prompts of about 11 MiB each, together past the
/// holder's 16 MiB of stdin, both reach an agent that reads late, whole:
/// the second waits in its slot until the agent has shown it read the
/// first.
#[test]
fn two_large_image_prompts_both_reach_the_agent_whole() {
    use support::fake_agent::{hash, png_bytes, prompt_summaries};
    const SEES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;
    const MIB: usize = 1024 * 1024;
    let (mut dir, mut client) = agent_core("share-images", &[]);
    let (mut script, _) = two_sessions(&dir, "images", SEES);
    let summaries = script.record_prompts();
    // It reads nothing more until both prompts have been asked for.
    let gate = script.gate();
    script
        .step("expect-in s1 session/prompt")
        .step(said_in("s1", "one"))
        .step(ends_in("s1"))
        .step("expect-in s2 session/prompt")
        .step(said_in("s2", "two"))
        .step(ends_in("s2"));
    let [(a, _), (b, _)] = both_ready(&mut client, &mut dir, &script.write());
    let images: Vec<Vec<u8>> = (0..4).map(|n| png_bytes(4 * MIB, 10 + n)).collect();
    for (n, image) in images.iter().enumerate() {
        let id = if n < 2 { a } else { b };
        client.upload(id, n as u64 + 1, client::UploadKind::Png, &format!("{n}.png"), image).unwrap();
    }
    let upload = |upload: u64| client::PromptAttachment::Upload { upload, at: None };
    client.prompt_with(a, "first", vec![upload(1), upload(2)]).unwrap();
    client.prompt_with(b, "second", vec![upload(3), upload(4)]).unwrap();
    gate.open();
    client.transcript_until(a, "has its turn", ended(1));
    client.transcript_until(b, "has its turn", ended(1));
    let summed = prompt_summaries(&summaries);
    assert_eq!(summed.len(), 2);
    for (parts, pair) in summed.iter().zip(images.chunks(2)) {
        assert_eq!(parts.len(), 3, "{parts:?}");
        for (part, image) in parts[1..].iter().zip(pair) {
            assert_eq!((part["bytes"].clone(), part["hash"].clone()), (json!(image.len()), json!(hash(image))));
        }
    }
}

/// Lines every member counts (a request naming no session) are answered
/// once, and a session's updates sent before its `session/new` answer
/// (as Copilot sends its commands) reach the session that opens it.
#[test]
fn a_line_for_everyone_is_answered_once_and_early_updates_reach_their_session() {
    let (mut dir, mut client) = agent_core("share-everyone", &[]);
    let (mut script, record) = initialized(&dir.path, "everyone", CLOSES);
    let all = dir.path.join("everyone.all.jsonl");
    script.step(format!("record-all {}", all.display()));
    let commands = json!({"sessionUpdate": "available_commands_update",
        "availableCommands": [{"name": "compact", "description": "Compacts", "input": null}]});
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(update_in("s2", commands))
        .step(r#"respond {"sessionId":"s2"}"#)
        .step(r#"send {"jsonrpc":"2.0","id":"v1","method":"_vendor/ask","params":{}}"#)
        .step(r#"expect-response "v1""#)
        .step("expect-in s1 session/prompt")
        .step(said_in("s1", "after"))
        .step(ends_in("s1"));
    let [(a, _), (b, _)] = both_ready(&mut client, &mut dir, &script.write());
    client.transcript_until(b, "has the early commands", |log| log.commands().len() == 1);
    assert!(client.transcript(a).commands().is_empty(), "the commands are the second session's");
    // The script skips what comes before the answer, a prompt too.
    until("the agent has its answer", TIMEOUT, || responses(&record).iter().any(|value| value["id"] == "v1").then_some(()));
    client.prompt(a, "go").unwrap();
    client.transcript_until(a, "has its turn", ended(1));
    assert_eq!(responses(&record).iter().filter(|value| value["id"] == "v1").count(), 1);
    // Everything the agent read: the answer came once.
    let read = recorded(&all);
    assert_eq!(read.iter().filter(|value| value["id"] == "v1").count(), 1, "{read:?}");
}

/// Decision 11: the process's stream pauses while one member's client is
/// behind; once it reads again, both members' logs are whole.
#[test]
fn a_slow_client_of_one_member_loses_neither_log() {
    const COUNT: usize = 60;
    let (mut dir, mut fast) = agent_core("share-slow", &[]);
    let mut slow = TestClient::hello(&dir.path, "token-share-slow-other");
    let (mut script, _) = two_sessions(&dir, "slow", CLOSES);
    script.step("expect-in s1 session/prompt").step("expect-in s2 session/prompt");
    for n in 0..COUNT {
        for session in ["s1", "s2"] {
            script.step(said_in(session, &format!("{session}-{n:03}:{}", "x".repeat(128 * 1024))));
            script.step(update_in(session, json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
        }
    }
    script.step(ends_in("s1")).step(ends_in("s2"));
    let script = script.write();
    let (a, pid) = spawned(&mut fast, &mut dir, client_agent(&script));
    fast.transcript_until(a, "is ready", ready);
    let (b, b_pid) = spawned(&mut slow, &mut dir, client_agent(&script));
    slow.transcript_until(b, "is ready", ready);
    assert_eq!(pid, b_pid);
    fast.prompt(a, "first").unwrap();
    // The slow client sends its prompt, then reads nothing for a while as
    // the flood passes its marks, then reads with pauses; the fast one
    // reads as it comes.
    let req = 9_000;
    slow.send(client::ToCore::AgentPrompt(client::AgentPrompt::text(req, b, "second")));
    let (log, log_b) = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            throttle(Duration::from_secs(1));
            let mut seen = 0;
            slow.transcript_until(b, "has its whole turn", |log| {
                let now = agent_says(log).len();
                if now >= seen + 8 {
                    seen = now;
                    throttle(Duration::from_millis(50));
                }
                ended(COUNT)(log)
            })
        });
        let log = fast.transcript_until(a, "has its whole turn", ended(COUNT));
        (log, reader.join().expect("the slow reader"))
    });
    for (log, session) in [(log, "s1"), (log_b, "s2")] {
        let said = agent_says(&log);
        assert_eq!(said.len(), COUNT);
        for (n, line) in said.iter().enumerate() {
            assert!(line.starts_with(&format!("agent: {session}-{n:03}:")), "{n}: {}", &line[..20]);
        }
    }
}

#[test]
fn closing_one_of_two_closes_its_acp_session_and_leaves_the_other() {
    let (mut dir, mut client) = agent_core("share-close", &[]);
    let (mut script, record) = two_sessions(&dir, "close", CLOSES);
    script
        .step("expect session/close")
        .step("respond {}")
        .step("expect-in s2 session/prompt")
        .step(said_in("s2", "still here"))
        .step(ends_in("s2"));
    let [(a, pid), (b, _)] = both_ready(&mut client, &mut dir, &script.write());

    client.send(client::ToCore::Close(client::SessionRef { session: a }));
    exit_of(&mut client, a);
    assert!(listed(&mut client, a).is_none());
    assert!(alive(pid), "the process runs on for the other");
    assert_eq!(listed(&mut client, b).expect("listed").pid, pid);
    client.prompt(b, "go").unwrap();
    client.transcript_until(b, "has its turn", ended(1));
    assert_eq!(sent(&record, "session/close", 0)["params"]["sessionId"], json!("s1"));
}

#[test]
fn an_agent_without_close_is_sent_nothing_when_one_leaves() {
    let (mut dir, mut client) = agent_core("share-no-close", &[]);
    let (mut script, record) = two_sessions(&dir, "no-close", "{}");
    script.step("expect-in s2 session/prompt").step(said_in("s2", "on")).step(ends_in("s2"));
    let [(a, pid), (b, _)] = both_ready(&mut client, &mut dir, &script.write());

    client.send(client::ToCore::Close(client::SessionRef { session: a }));
    exit_of(&mut client, a);
    client.prompt(b, "go").unwrap();
    client.transcript_until(b, "has its turn", ended(1));
    assert!(alive(pid));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/new", "session/prompt"]);
}

/// Decision 7: the last close leaves the process warm, and the next
/// session joins it. The minute is the real one, so the join never races
/// its end (`testing R7`); the end is the next test's.
#[test]
fn the_last_close_leaves_the_process_warm_for_the_next_session() {
    let (mut dir, mut client) = agent_core("share-warm", &[]);
    let (mut script, record) = initialized(&dir.path, "warm", CLOSES);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect session/close")
        .step("respond {}");
    let script = script.write();
    let (a, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "is ready", ready);
    client.send(client::ToCore::Close(client::SessionRef { session: a }));
    exit_of(&mut client, a);
    assert!(alive(pid), "the process stays warm");
    assert!(client.list().is_empty(), "a warm process isn't listed");

    let (b, b_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(b, "is ready", ready);
    assert_eq!(b_pid, pid, "the next session joins the warm process");
    assert_eq!(methods(&record), ["initialize", "session/new", "session/close", "session/new"]);
}

/// Decision 7: a warm process ends at its time, shortened here by
/// `BRINDLE_TEST_AGENT_WARM_MS` (scaled by the run's wait factor), with
/// nothing joining it.
#[test]
fn a_warm_process_ends_at_its_time() {
    let warm = limit(Duration::from_millis(500)).as_millis().to_string();
    let (mut dir, mut client) = agent_core("share-warm-end", &[("BRINDLE_TEST_AGENT_WARM_MS", warm.as_str())]);
    let (mut script, _) = initialized(&dir.path, "warm-end", CLOSES);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/close").step("respond {}");
    let (a, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(a, "is ready", ready);
    client.send(client::ToCore::Close(client::SessionRef { session: a }));
    exit_of(&mut client, a);
    assert!(eventually(TIMEOUT, || !alive(pid)), "the warm process ended at its time");
}

#[test]
fn a_process_closed_mid_turn_ends_rather_than_warming() {
    let (mut dir, mut client) = agent_core("share-mid-turn", &[]);
    let (mut script, _) = started(&dir.path, "mid-turn");
    script.step("expect session/prompt");
    let _gate = script.gate();
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(eventually(Duration::from_secs(10), || !alive(pid)), "the process outlived its last member's close");
}

/// Decision 14: a core killed with two members mid-turn; the next core
/// rebuilds the process's connection and both members, and both turns end.
#[test]
fn a_core_killed_with_two_members_mid_turn_lets_both_turns_end() {
    let token = "token-share-kill";
    let (mut dir, mut client) = agent_core("share-kill", &[]);
    let (mut script, record) = two_sessions(&dir, "kill", CLOSES);
    script.step("expect-in s1 session/prompt").step("expect-in s2 session/prompt");
    let gate = script.gate();
    script
        .step(said_in("s1", "one"))
        .step(ends_in("s1"))
        .step(said_in("s2", "two"))
        .step(ends_in("s2"))
        .step("expect-in s2 session/prompt")
        .step(said_in("s2", "after"))
        .step(ends_in("s2"));
    let script = script.write();
    let a = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(a.0, "is ready", ready);
    let b = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(b.0, "is ready", ready);
    client.prompt(a.0, "first").unwrap();
    client.prompt(b.0, "second").unwrap();
    for (id, _) in [a, b] {
        client.transcript_until(id, "is working", turn_is(TurnState::Working));
    }
    // A round trip: what the prompts stored is in the holder's connection.
    listed(&mut client, a.0);

    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let replays: Vec<_> = (0..2).map(|_| client.reconnect_replay().0).collect();
    for (id, pid) in [a, b] {
        assert!(replays.iter().any(|start| (start.session, start.pid) == (id, pid)), "{replays:?}");
    }
    gate.open();
    client.transcript_until(a.0, "has its turn", ended(1));
    client.transcript_until(b.0, "has its turn", ended(1));
    assert_eq!(agent_says(&client.transcript(a.0)), ["agent: one"]);
    assert_eq!(agent_says(&client.transcript(b.0)), ["agent: two"]);
    // The adopted process takes prompts still.
    client.prompt(b.0, "third").unwrap();
    client.transcript_until(b.0, "has the next turn", ended(2));
    assert_eq!(methods(&record).iter().filter(|method| *method == "initialize").count(), 1);
}

/// Decision 7: a core killed while a process is warm; the next core adopts
/// the process with no records and hangs it up, and the next session
/// starts a new process.
#[test]
fn a_core_killed_while_a_process_is_warm_ends_it() {
    let token = "token-share-kill-warm";
    let (mut dir, mut client) = agent_core("share-kill-warm", &[]);
    let (mut script, _) = initialized(&dir.path, "kill-warm", CLOSES);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/close").step("respond {}");
    let script = script.write();
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(alive(pid), "warm");

    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    assert!(eventually(Duration::from_secs(10), || !alive(pid)), "the adopted warm process was hung up");
    let (next, next_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(next, "is ready", ready);
    assert_ne!(next_pid, pid);
}

/// Decision 13: a routing fault is the process's, and reaches every member.
#[test]
fn a_routing_fault_reaches_every_member() {
    const MARKER: &str = "route-me-not";
    let (mut dir, mut client) = agent_core("share-route-fault", &[("BRINDLE_TEST_SHARE_PANIC", MARKER)]);
    let (mut script, _) = two_sessions(&dir, "route-fault", CLOSES);
    script.step("expect-in s1 session/prompt").step(said_in("s1", MARKER));
    let [(a, pid), (b, _)] = both_ready(&mut client, &mut dir, &script.write());
    client.prompt(a, "go").unwrap();
    for id in [a, b] {
        client.transcript_until(id, "says the process's handling failed", |log| {
            matches!(log.agent(), AgentState::Failed { message } if message.contains("handling of the shared agent process failed"))
        });
    }
    assert!(alive(pid), "the process runs until its members leave");
}

/// `process R3`, decision 13: routing an adopted process's tail is guarded
/// as live output is. A core started with the fault armed adopts a tail
/// holding the marker: every member is told, and the core runs on rather
/// than crashing on each start.
#[test]
fn a_routing_fault_in_an_adopted_tail_reaches_every_member_and_the_core_runs_on() {
    const MARKER: &str = "route-me-not-adopted";
    let token = "token-share-adopt-fault";
    let (mut dir, mut client) = agent_core("share-adopt-fault", &[]);
    let (mut script, _) = two_sessions(&dir, "adopt-fault", CLOSES);
    script.step("expect-in s1 session/prompt").step(said_in("s1", MARKER));
    let script = script.write();
    let a = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(a.0, "is ready", ready);
    let b = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(b.0, "is ready", ready);
    client.prompt(a.0, "go").unwrap();
    // Delivered by this core, which has no fault armed; the idle second
    // member keeps the tail from before it.
    client.transcript_until(a.0, "shows the marker", |log| says(log).iter().any(|line| line.contains(MARKER)));
    listed(&mut client, a.0);

    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[("BRINDLE_TEST_SHARE_PANIC", MARKER)]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    for _ in 0..2 {
        client.reconnect_replay();
    }
    for (id, _) in [a, b] {
        client.transcript_until(id, "says the process's handling failed", |log| {
            matches!(log.agent(), AgentState::Failed { message } if message.contains("handling of the shared agent process failed"))
        });
    }
    // The core runs on: it answers a listing.
    assert!(listed(&mut client, b.0).is_some());
}

/// `railway R1`: an adopted process whose connection checkpoint doesn't
/// read is neither fed, written to, nor greeted again: each member is
/// told it is lost, and the process is hung up.
#[test]
fn an_unreadable_connection_checkpoint_loses_the_members_and_stops_the_process() {
    use brindle_remote_protocol::holder::ToHolder;
    let token = "token-share-bad-bacn";
    let (mut dir, mut client) = agent_core("share-bad-bacn", &[]);
    let (script, record) = two_sessions(&dir, "bad-bacn", CLOSES);
    let script = script.write();
    let a = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(a.0, "is ready", ready);
    let b = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(b.0, "is ready", ready);
    assert_eq!(a.1, b.1, "one agent process");
    listed(&mut client, a.0);

    // A test core spoils the process's stored checkpoint in between.
    kill(client.core_pid());
    assert!(client.closes());
    let mut core = TestCore::connect_to(&dir);
    let process = core.hello(77).process_of(a.0);
    for message in ToHolder::checkpoint(process, b"BACN\x00\x01 not a checkpoint", 0) {
        core.send(message);
    }
    drop(core);
    let mut core = TestCore::connect_to(&dir);
    let adopted = core.hello(78);
    assert_eq!(adopted.checkpoints.get(&process).map(Vec::as_slice), Some(&b"BACN\x00\x01 not a checkpoint"[..]));
    drop(core);

    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    for _ in 0..2 {
        client.reconnect_replay();
    }
    for (id, _) in [a, b] {
        client.transcript_until(id, "is lost with why", |log| {
            matches!(log.agent(), AgentState::Lost { message } if message.contains("checkpoint couldn't be read"))
        });
    }
    assert!(eventually(Duration::from_secs(10), || !alive(a.1)), "the process was hung up");
    assert_eq!(methods(&record).iter().filter(|method| *method == "initialize").count(), 1, "not greeted again");
}

/// `types R7`: a member record whose agent process the holder no longer
/// has is lost at adoption, its record hung up, and isn't listed with a
/// made-up pid.
#[test]
fn a_record_whose_process_is_gone_is_lost_at_adoption() {
    use brindle_remote_protocol::holder::{SessionRef, ToCore, ToHolder};
    let token = "token-share-orphan";
    let (mut dir, mut client) = agent_core("share-orphan", &[]);
    let (script, _) = agent_script(&dir, "orphan", &[]);
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    listed(&mut client, id);

    // A test core hangs the process up behind the record's back.
    kill(client.core_pid());
    assert!(client.closes());
    let mut core = TestCore::connect_to(&dir);
    let process = core.hello(77).process_of(id);
    core.send(ToHolder::Hangup(SessionRef { session: process }));
    loop {
        if let ToCore::Exited(exited) = core.recv()
            && exited.session == process
        {
            break;
        }
    }
    drop(core);
    assert!(eventually(Duration::from_secs(10), || !alive(pid)));

    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    assert!(client.list().iter().all(|session| session.session != id), "{:?}", client.list());
    assert!(listed(&mut client, id).is_none());
}

/// What an agent that forks offers: load, fork, and close.
const FORKS: &str = r#"{"loadSession":true,"sessionCapabilities":{"fork":{},"close":{}}}"#;

/// A script whose agent forks: ready in `s1`, then a whole fork `f1`,
/// closed. The test adds the rest.
fn forking(dir: &TempDir, name: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = initialized(&dir.path, name, FORKS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f1"}"#)
        .step("expect session/close")
        .step("respond {}");
    (script, record)
}

/// `SPAWN_AGENT` continuing `fork` with `script`.
fn continuing(script: &Path, fork: client::AgentConversation) -> client::SpawnAgent {
    client::SpawnAgent { conversation: Some(fork), ..client_agent(script) }
}

/// Decision 8: a shared fork's continue joins its source's process and
/// loads the fork there.
#[test]
fn a_forks_continue_joins_its_sources_process() {
    let (mut dir, mut client) = agent_core("share-fork", &[]);
    let (mut script, record) = forking(&dir, "fork");
    script.step("expect session/load").step(said_in("f1", "replayed")).step("respond {}");
    let script = script.write();
    let (source, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(source, "is ready", ready);
    let fork = client.fork(source, None).unwrap();

    let (forked, forked_pid) = spawned(&mut client, &mut dir, continuing(&script, fork));
    client.transcript_until(forked, "is ready in the fork", ready);
    assert_eq!(forked_pid, pid, "the fork's zone joins its source's process");
    assert_eq!(sent(&record, "session/load", 0)["params"]["sessionId"], json!("f1"));
    assert_eq!(methods(&record).iter().filter(|method| *method == "initialize").count(), 1);
}

/// Decision 7 and 8: a fork continued after its source closed joins the
/// warm process.
#[test]
fn a_fork_continued_after_its_source_closed_joins_the_warm_process() {
    let (mut dir, mut client) = agent_core("share-fork-warm", &[]);
    let (mut script, record) = forking(&dir, "fork-warm");
    script
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/load")
        .step("respond {}");
    let script = script.write();
    let (source, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(source, "is ready", ready);
    let fork = client.fork(source, None).unwrap();
    client.send(client::ToCore::Close(client::SessionRef { session: source }));
    exit_of(&mut client, source);
    assert!(alive(pid), "warm");

    let (forked, forked_pid) = spawned(&mut client, &mut dir, continuing(&script, fork));
    client.transcript_until(forked, "is ready in the fork", ready);
    assert_eq!(forked_pid, pid);
    assert_eq!(sent(&record, "session/load", 0)["params"]["sessionId"], json!("f1"));
}

/// Decision 8 with sharing off: the fork's zone starts its own process,
/// which the agent refuses as Codex does while the source's process runs;
/// the zone's start fails with the agent's words, and the source runs on.
#[test]
fn an_alone_forks_continue_starts_its_own_process_and_shows_a_refusal() {
    let (mut dir, mut client) = agent_core("share-fork-alone", &[]);
    // A second run (the fork's own process) refuses the load.
    let (mut script, _) = initialized(&dir.path, "fork-alone", FORKS);
    let ran = dir.path.join("fork-alone.ran");
    script
        .step(format!("once {}", ran.display()))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f1"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("still here"))
        .step(stop("end_turn"))
        .step("again")
        .step("expect session/load")
        .step(r#"respond-error -32600 "Invalid request" {"details":"This Codex session is in use by another Codex client"}"#);
    let script = script.write();
    let (source, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(source, "is ready", ready);
    let fork = client.fork(source, None).unwrap();

    let alone = client::SpawnAgent { alone: true, ..continuing(&script, fork) };
    let (forked, forked_pid) = spawned(&mut client, &mut dir, alone);
    assert_ne!(forked_pid, pid, "a process of its own");
    let wanted = "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client";
    client.transcript_until(forked, "failed its start", |log| {
        matches!(log.agent(), AgentState::Failed { message } if message == wanted)
    });
    client.prompt(source, "go").unwrap();
    client.transcript_until(source, "has its turn", ended(1));
}

/// Decision 10: an agent that serves one session per process refuses the
/// second `session/new`; that session starts on its own with the notice,
/// and the first runs on in the first process.
#[test]
fn a_joiner_the_agent_refuses_is_started_on_its_own() {
    let (mut dir, mut client) = agent_core("share-refuse", &[]);
    let (mut script, _) = initialized(&dir.path, "refuse", CLOSES);
    let ran = dir.path.join("refuse.ran");
    script
        .step(format!("once {}", ran.display()))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond-error -32603 "one session per process""#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("again")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s9"}"#)
        .step("expect-in s9 session/prompt")
        .step(said_in("s9", "alone"))
        .step(ends_in("s9"));
    let script = script.write();
    let (a, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "is ready", ready);
    let (b, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(b, "is ready on its own", |log| {
        ready(log) && notices(log).iter().any(|text| text.contains("it was started on its own"))
    });
    let pids: std::collections::BTreeSet<u32> = client.list().into_iter().map(|info| info.pid).collect();
    assert_eq!(pids.len(), 2, "two processes, the first {pid}");
    // The log names the reason, no login (`agents-stop-own-turn`).
    let again = format!("session {b}: its agent starts again ");
    let whys: Vec<String> =
        core_messages(&dir).iter().filter_map(|line| line.strip_prefix(&again).map(str::to_owned)).collect();
    assert!(
        matches!(whys.as_slice(), [why] if why.starts_with("in a process of its own, refused in a shared one (")),
        "{whys:?}"
    );
    client.prompt(a, "go").unwrap();
    client.prompt(b, "go").unwrap();
    assert_eq!(agent_says(&client.transcript_until(a, "has its turn", ended(1))), ["agent: first"]);
    assert_eq!(agent_says(&client.transcript_until(b, "has its turn", ended(1))), ["agent: alone"]);
}

/// Decision 9: one account serves the process, so a login by one session
/// starts the other waiting for one.
#[test]
fn a_login_in_one_session_starts_the_other_waiting_for_one() {
    let (mut dir, mut client) = agent_core("share-login", &[]);
    let (mut script, record) = login_at_start(&dir, "share-login");
    script
        .step("expect session/new")
        .step(r#"respond-error -32000 "log in first""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#);
    let script = script.write();
    let (a, pid) = needing_login(&mut client, &mut dir, &script, "log in first");
    let (b, b_pid) = needing_login(&mut client, &mut dir, &script, "log in first");
    assert_eq!(pid, b_pid);

    client.login(a, "oauth-personal").unwrap();
    client.transcript_until(a, "is ready", ready);
    client.transcript_until(b, "is ready without a login of its own", ready);
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/new", "authenticate", "session/new", "session/new"]
    );
}

/// Decision 9: a terminal login's restart retires the process; the session
/// and the other waiting for a login move to a new process, together.
#[test]
fn a_terminal_logins_restart_moves_the_sessions_waiting_for_a_login() {
    let (mut dir, mut client) = agent_core("share-terminal-login", &[]);
    let (mut script, _) = offering_logins(&dir.path, "share-terminal-login", NEITHER, TERMINAL_LOGIN);
    script
        .step("expect session/new")
        .step(r#"respond-error -32000 "log in first""#)
        .step("expect session/new")
        .step(r#"respond-error -32000 "log in first""#);
    let script = script.write();
    let (a, old) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(a, "needs a login", needs_any_login);
    let (b, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(b, "needs a login", needs_any_login);

    let (mut again, record) = offering_logins(&dir.path, "share-terminal-login-again", NEITHER, TERMINAL_LOGIN);
    again
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#);
    client.restart(a, &again.write()).unwrap();
    client.transcript_until(a, "is ready", ready);
    client.transcript_until(b, "is ready", ready);
    let (a_pid, b_pid) = (listed(&mut client, a).expect("listed").pid, listed(&mut client, b).expect("listed").pid);
    assert_eq!(a_pid, b_pid, "they moved together");
    assert_ne!(a_pid, old);
    assert!(eventually(Duration::from_secs(10), || !alive(old)), "the retired process ended with its last member");
    assert_eq!(methods(&record), ["initialize", "session/new", "session/new"]);
}

/// Decision 6: a process killed from outside under three sessions tells
/// each that two other zones stopped with it.
#[test]
fn a_kill_from_outside_under_three_sessions_tells_each_of_the_other_two() {
    let (mut dir, mut client) = agent_core("share-kill-three", &[]);
    let (mut script, _) = two_sessions(&dir, "kill-three", CLOSES);
    script.step("expect session/new").step(r#"respond {"sessionId":"s3"}"#);
    let script = script.write();
    let [(a, pid), (b, _)] = both_ready(&mut client, &mut dir, &script);
    let (c, c_pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(c, "is ready", ready);
    assert_eq!(c_pid, pid);
    kill(pid);
    const SHARED_END: &str = "2 other zones used this agent process and stopped with it";
    for id in [a, b, c] {
        client.transcript_until(id, "has exited, with the notice", |log| {
            matches!(log.agent(), AgentState::Exited { .. }) && notices(log).iter().any(|notice| notice == SHARED_END)
        });
    }
}

/// Decision 7: the core's unused exit (no session, no client) hangs a warm
/// process up rather than leaving it to the holder.
#[test]
fn the_cores_unused_exit_hangs_a_warm_process_up() {
    let (mut dir, mut client) = agent_core("share-unused", &[]);
    let (mut script, _) = initialized(&dir.path, "unused", CLOSES);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/close").step("respond {}");
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let core = client.core_pid();
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(alive(pid), "warm");
    drop(client);
    assert!(gone(pid), "the warm process was hung up");
    assert!(gone(core), "the core exits unused though a process was warm");
    // It waited for the process's end, so its holder, left with nothing,
    // exits too rather than starting a core for it.
    assert!(eventually(Duration::from_secs(10), || server_processes(&dir.path, "hold").is_empty()));
    assert!(server_processes(&dir.path, "serve").is_empty(), "no core started again");
}

/// `brindle-remote stop` with a warm process leaves nothing running.
#[test]
fn a_stop_with_a_warm_process_leaves_nothing_running() {
    let (mut dir, mut client) = agent_core("share-stop", &[]);
    let (mut script, _) = initialized(&dir.path, "stop", CLOSES);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/close").step("respond {}");
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let core = client.core_pid();
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(alive(pid), "warm");
    client.send(client::ToCore::Stop(client::Request { req: 900 }));
    assert!(client.closes());
    assert!(gone(pid) && gone(core));
    assert!(eventually(Duration::from_secs(10), || server_processes(&dir.path, "hold").is_empty()));
    assert!(server_processes(&dir.path, "serve").is_empty(), "no core started again");
}

#[test]
fn a_crash_tells_every_member_and_each_continue_shares_a_new_process() {
    let (mut dir, mut client) = agent_core("share-crash", &[]);
    let (mut script, _) = two_sessions(&dir, "crash", RESUME_ONLY);
    let gate = script.gate();
    script.step("stderr fatal: gone").step("exit 3");
    let [(a, pid), (b, _)] = both_ready(&mut client, &mut dir, &script.write());
    gate.open();
    const SHARED_END: &str = "one other zone used this agent process and stopped with it";
    for id in [a, b] {
        let log = client.transcript_until(id, "has exited, with the notice", |log| {
            matches!(log.agent(), AgentState::Exited { .. }) && notices(log).iter().any(|notice| notice == SHARED_END)
        });
        match log.agent() {
            AgentState::Exited { code: Some(3), stderr } => assert!(stderr.contains("fatal: gone"), "{stderr:?}"),
            other => panic!("session {id}'s agent is {other:?}"),
        }
    }
    assert!(gone(pid));

    let (mut again, record) = initialized(&dir.path, "crash-again", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}").step("expect session/resume").step("respond {}");
    let again = again.write();
    client.restart(a, &again).unwrap();
    client.transcript_until(a, "is ready again", ready);
    client.restart(b, &again).unwrap();
    client.transcript_until(b, "is ready again", ready);
    let (a_pid, b_pid) = (listed(&mut client, a).expect("listed").pid, listed(&mut client, b).expect("listed").pid);
    assert_eq!(a_pid, b_pid, "the second continue joins the first's process");
    assert_ne!(a_pid, pid);
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/resume"]);
}
