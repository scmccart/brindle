// 7.5: core restarts.

use super::*;

#[test]
fn a_turn_the_agent_finished_while_no_core_ran_is_replayed_whole() {
    let token = "token-agent-killed-mid-turn";
    let (mut dir, mut client) = agent_core("agent-killed-mid-turn", &[]);
    let (mut script, _) = started(&dir.path, "killed-mid-turn");
    script.step("expect session/prompt").step(said("before"));
    let gate = script.gate();
    script.step(said(" the kill")).step(stop("end_turn"));
    let finished = script.reached();
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    // The agent got the prompt, so the holder has the checkpoint the core
    // queued before it.
    client.transcript_until(id, "has the turn's start", |log| says(log).contains(&"agent: before".to_owned()));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&finished);
    });
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert!(alive(pid));
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log), ["user: go", "agent: before the kill"]);
}

/// A script whose first turn asks permission `perm-1` and waits at a gate
/// once answered; the turn then ends with `ending`, and the next prompt
/// is answered with `end_turn`. The client's answer reaching the agent
/// orders the core's checkpoint of a waiting prompt before a kill: the
/// core queues a checkpoint before each answer's bytes.
fn answered_then_gated(dir: &TempDir, name: &str, ending: &[String]) -> (PathBuf, PathBuf, Gate, PathBuf) {
    let (mut script, record) = started(&dir.path, name);
    script.step("expect session/prompt").step(ask("perm-1")).step(r#"expect-response "perm-1""#);
    let gate = script.gate();
    for step in ending {
        script.step(step.clone());
    }
    let finished = script.reached();
    script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
    (script.write(), record, gate, finished)
}

/// Starts `script`'s session detached, sends `one`, queues `two` while the
/// permission waits, and answers it; returns once the agent has the answer.
fn queued_behind_a_permission(client: &mut TestClient, dir: &mut TempDir, script: &Path, record: &Path) -> (SessionId, u32) {
    let (id, pid) = spawned(client, dir, detached(script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    client.prompt(id, "two").unwrap();
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(record, 1);
    assert_eq!(*client.transcript(id).slot(), waiting("two"));
    (id, pid)
}

#[test]
fn a_waiting_prompt_survives_a_core_kill_and_is_sent_once_after_end_turn() {
    let token = "token-agent-killed-waiting";
    let (mut dir, mut client) = agent_core("agent-killed-waiting", &[]);
    let ending = [said("first turn"), stop("end_turn")];
    let (script, record, gate, finished) = answered_then_gated(&dir, "killed-waiting", &ending);
    let (id, pid) = queued_behind_a_permission(&mut client, &mut dir, &script, &record);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&finished);
    });
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the second turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(says(&log), ["user: one", "agent: first turn", "user: two", "agent: next turn"]);
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(prompts(&record), ["one", "two"], "sent once");
}

/// OpenSpec change `agents-fast-start`, task 3.2 and decision 5: the core
/// is killed while the agent holds `session/new` with a prompt waiting. The
/// next core adopts the session, the agent answers, and the prompt is sent
/// once; a client attaching then sees the user entry and the answer.
#[cfg(unix)]
#[test]
fn a_prompt_waiting_at_session_new_survives_a_core_kill_and_is_sent_once() {
    let token = "token-agent-killed-starting";
    let (mut dir, mut client) = agent_core("agent-killed-starting", &[]);
    let (script, record, gate, at_new) = held_at_session_new(&dir, "killed-starting");
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    reaches(&at_new);
    client.prompt(id, "early").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("early")));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || gate.open());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: early", "agent: Hello!"]);
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(prompts(&record), ["early"], "sent once");
}

/// Task 3.3: the client's connection ends while the agent starts with a
/// prompt waiting (a detached session); the prompt is sent at ready with no
/// client attached, and a later attach replays it once.
#[test]
fn a_prompt_waiting_at_the_start_is_sent_with_no_client_attached() {
    let token = "token-agent-detached-starting";
    let (mut dir, mut client) = agent_core("agent-detached-starting", &[]);
    let (script, record, gate, at_new) = held_at_session_new(&dir, "detached-starting");
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    reaches(&at_new);
    client.prompt(id, "early").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("early")));
    drop(client);
    gate.open();
    assert!(eventually(TIMEOUT, || prompts(&record) == ["early"]), "the prompt wasn't sent: {:?}", prompts(&record));

    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: early", "agent: Hello!"]);
    assert_eq!(prompts(&record), ["early"], "replayed, not sent again");
}

#[test]
fn a_truncated_tail_fails_the_turn_and_holds_the_waiting_prompt() {
    let token = "token-agent-truncated";
    let (mut dir, mut client) = agent_core("agent-truncated", &[]);
    // The turn's end, then more than the holder's 1 MiB tail keeps: the
    // end is lost.
    let filler: Vec<String> = (0..40)
        .map(|n| {
            let ping = json!({"jsonrpc": "2.0", "method": "_vendor/ping", "params": {"n": n, "pad": "p".repeat(64 * 1024)}});
            format!("send {ping}")
        })
        .collect();
    let ending: Vec<String> = [said("lost words"), stop("end_turn")].into_iter().chain(filler).collect();
    let (script, record, gate, finished) = answered_then_gated(&dir, "truncated", &ending);
    let (id, pid) = queued_behind_a_permission(&mut client, &mut dir, &script, &record);

    // With no core a holder keeps the tail whole (the agent blocks once it
    // is full), so a core that reads the output and never checkpoints
    // (the test's) stands in for a core that fell behind and died.
    kill(client.core_pid());
    assert!(client.closes());
    let mut test_core = TestCore::connect_to(&dir);
    // The agent's output is its process's (`agents-shared-process`).
    let process = test_core.hello(7).process_of(id);
    gate.open();
    test_core.output_until(process, br#""n":39,"#);
    reaches(&finished);
    drop(test_core);
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the prompt held", slot_is(held("two", HoldReason::OutputLost)));
    assert_eq!(
        *log.turn(),
        TurnState::Failed { message: "output was lost while the terminal server restarted".into() }
    );
    assert!(says(&log).iter().all(|line| !line.contains("lost words")), "{:?}", says(&log));
    let notices = notices(&log);
    assert!(notices.iter().any(|notice| notice.contains("lost while the terminal server restarted")), "{notices:?}");
    assert!(dir.logs().contains("its stdout was truncated"), "{}", dir.logs());

    // The agent runs on, and the next prompt works.
    client.prompt(id, "three").unwrap();
    let log = client.transcript_until(id, "has the next turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(*log.slot(), held("two", HoldReason::OutputLost));
    assert_eq!(prompts(&record), ["one", "three"]);
}

/// OpenSpec change `agents-bounds-no-silent-loss`, task 3.4 (decision 4):
/// the agent asks a permission in output the truncated tail loses, then
/// waits on it; the next core, failing the turn, cancels it, so the agent
/// isn't left waiting.
#[test]
fn a_truncated_tail_cancels_the_turn_it_failed() {
    let token = "token-agent-truncated-cancel";
    let (mut dir, mut client) = agent_core("agent-truncated-cancel", &[]);
    let filler: Vec<String> = (0..40)
        .map(|n| {
            let ping = json!({"jsonrpc": "2.0", "method": "_vendor/ping", "params": {"n": n, "pad": "p".repeat(64 * 1024)}});
            format!("send {ping}")
        })
        .collect();
    let (mut script, record) = started(&dir.path, "truncated-cancel");
    script.step("expect session/prompt").step(ask("perm-1")).step(r#"expect-response "perm-1""#);
    let gate = script.gate();
    script.step(ask("lost-1"));
    for step in filler {
        script.step(step);
    }
    let finished = script.reached();
    script.step("expect session/cancel");
    let cancelled = script.reached();
    script.step(stop("cancelled")).step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
    let (id, pid) = queued_behind_a_permission(&mut client, &mut dir, &script.write(), &record);

    kill(client.core_pid());
    assert!(client.closes());
    let mut test_core = TestCore::connect_to(&dir);
    // The agent's output is its process's (`agents-shared-process`).
    let process = test_core.hello(7).process_of(id);
    gate.open();
    test_core.output_until(process, br#""n":39,"#);
    reaches(&finished);
    drop(test_core);
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    reaches(&cancelled);
    let log = client.transcript_until(id, "has the prompt held", slot_is(held("two", HoldReason::OutputLost)));
    assert_eq!(
        *log.turn(),
        TurnState::Failed { message: "output was lost while the terminal server restarted".into() }
    );
    assert!(permissions(&log).iter().all(|(_, entry)| !matches!(entry, Entry::Permission { outcome: None, .. })));

    // The agent ended its turn, and the next prompt works.
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "has the next turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(prompts(&record), ["one", "three"]);
}

/// OpenSpec change `agents-bounds-no-silent-loss`, task 3.5: the core is
/// killed part-way through a permission request of about 9.6 MiB, after it
/// has checkpointed past the line's bound; the next core adopts the scan,
/// reads the rest from the holder's tail, and answers `cancelled` for the
/// request's id once the agent finishes the line.
#[test]
#[ignore = "open question for agents-shared-process: decision 14 keeps no partial line in the connection checkpoint, so a line past the holder's 1 MiB tail spanning a core kill is lost"]
fn an_over_long_request_cut_by_a_core_kill_is_answered_by_the_next_core() {
    let token = "token-agent-long-request-kill";
    let (mut dir, mut client) = agent_core("agent-long-request-kill", &[]);
    const PIECE: usize = 960 * 1024;
    const BEFORE: usize = 10;
    let head = r#"{"jsonrpc":"2.0","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"call_1","title":"Write a file"},"options":[{"optionId":"allow-once","name":"Allow","kind":"allow_once"}],"pad":""#;
    let tail = r#""},"id":"p1"}"#;
    let (mut script, record) = started(&dir.path, "long-request-kill");
    script.step("expect session/prompt").step(format!("send-part {head}"));
    let piece = "x".repeat(PIECE);
    for _ in 0..BEFORE {
        script.step(format!("send-part {piece}"));
    }
    let sent = script.reached();
    let gate = script.gate();
    // The rest, with what the last checkpoint left, within the holder's
    // 1 MiB tail.
    script.step(format!("send-part {}", "x".repeat(256 * 1024))).step(format!("send-raw {tail}"));
    let rest = script.reached();
    script.step(r#"expect-response "p1""#).step(said("went on")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    reaches(&sent);
    // The core checkpoints each 512 KiB of the line past its bound; wait
    // for the one within 576 KiB of what the agent sent.
    let written = head.len() + BEFORE * PIECE;
    let said = format!("session {id}: checkpointed past ");
    until("the core checkpoints the line's scan", TIMEOUT, || {
        dir.logs()
            .lines()
            .filter_map(|line| line.split_once(&said))
            .filter_map(|(_, rest)| rest.split(' ').next()?.parse::<usize>().ok())
            .any(|len| len + 576 * 1024 >= written)
            .then_some(())
    });

    // The core logs a checkpoint as it queues it, behind the earlier ones,
    // which hold the line whole (up to 8 MiB each), so the holder may store
    // it well after. A spawn queued now goes to the same holder, which
    // handles the core's messages in order: its `SPAWNED` means the holder
    // has that checkpoint, and its tail is within 576 KiB of the line's end.
    let (barrier, _) = client.spawn(programs::sleeps());
    client.send(client::ToCore::Close(client::SessionRef { session: barrier }));
    client.hung_up(barrier);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&rest);
    });
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the turn's end", |log| {
        says(log).contains(&"agent: went on".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(
        responses(&record),
        [json!({"jsonrpc": "2.0", "id": "p1", "result": {"outcome": {"outcome": "cancelled"}}})]
    );
    assert!(
        notices(&log).iter().any(|notice| notice.contains("over the 8 MiB limit, which was answered cancelled")),
        "{:?}",
        notices(&log)
    );
    assert!(!dir.logs().contains("its stdout was truncated"), "{}", dir.logs());
}

/// OpenSpec change `agents-login`, task 5.2: the core is killed while the
/// agent logs in, and the agent answers `authenticate` only once the next
/// core has adopted it; that core carries the login on.
#[test]
fn a_login_running_when_the_core_is_killed_is_carried_on_by_the_next_core() {
    let token = "token-agent-killed-logging-in";
    let (mut dir, mut client) = agent_core("agent-killed-logging-in", &[]);
    let (mut script, record) = login_at_start(&dir, "killed-logging-in");
    script.step("expect authenticate");
    let gate = script.gate();
    script.step("respond {}").step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "needs a login", |log| *log.agent() == needs_login("log in first"));
    client.login(id, "oauth-personal").unwrap();
    // The agent has the request, so the holder has the checkpoint the core
    // queued before it.
    until("the agent gets authenticate", TIMEOUT, || methods(&record).contains(&"authenticate".to_owned()).then_some(()));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(*client.transcript(id).agent(), logging_in("oauth-personal", "Log in with Google"));
    gate.open();
    client.transcript_until(id, "is ready", ready);
    // The replay's state, then the login's answer carried on.
    assert_eq!(
        agent_states(&client.events(id)),
        [
            logging_in("oauth-personal", "Log in with Google"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()) },
        ]
    );
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "session/new"]);
    assert_eq!(sent(&record, "session/new", 1)["id"], json!(member_id(3)), "the request ids go on");
}

/// `agents-bounds-no-silent-loss` 4.7: lists the core sent in pages are
/// restored whole by the next core, which replays them in pages.
#[test]
fn long_lists_survive_a_core_restart() {
    let token = "token-agent-long-lists-kill";
    let (mut dir, mut client) = agent_core("agent-long-lists-kill", &[]);
    let (script, _) = with_long_lists(&dir.path, "long-lists-kill", RESUME_AND_LOAD);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let before = client.transcript_until(id, "holds both long lists", holds_long_lists);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript(id);
    assert_eq!(log.commands(), before.commands());
    assert_eq!(log.options(), before.options());
    assert!(holds_long_lists(&log));
}
