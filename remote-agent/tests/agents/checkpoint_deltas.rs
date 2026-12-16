// OpenSpec change `agents-checkpoint-deltas`, task 6.1: checkpoints in the
// delta shape across core kills and agent restarts.

use super::*;

/// A 64 KiB piece of a long line's text, numbered so no two are alike.
fn line_piece(n: usize) -> String {
    format!("{n:05}{}", "z".repeat(64 * 1024 - 5))
}

/// How many connection checkpoints the cores' logs say held more than
/// 512 KiB of a line (`agents-shared-process`, decision 14: the line in
/// progress is the agent process's, not a member's).
fn held_line_checkpoints(dir: &TempDir) -> usize {
    let said = ": checkpointed with ";
    dir.logs()
        .lines()
        .filter(|line| line.contains("agent process "))
        .filter_map(|line| line.split_once(said))
        .filter_map(|(_, rest)| rest.split(' ').next()?.parse::<usize>().ok())
        .filter(|&held| held > 512 * 1024)
        .count()
}

/// The log's tool entries: each one's call id and status.
fn tool_calls(log: &Transcript) -> Vec<(String, ToolStatus)> {
    log.entries()
        .filter_map(|(_, entry)| match entry {
            Entry::Tool { call, status, .. } => Some((call.clone(), *status)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_core_killed_while_a_long_line_arrives_applies_the_line_once() {
    let token = "token-agent-long-line-kill";
    let (mut dir, mut client) = agent_core("agent-long-line-kill", &[]);
    let line = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
        "sessionUpdate": "tool_call_update", "toolCallId": "call_1", "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": "@@"}}]}}})
    .to_string();
    let (head, tail) = line.split_once("@@").expect("the text's place");
    let pieces: Vec<String> = (0..32).map(line_piece).collect();
    let (mut script, _) = started(&dir.path, "long-line-kill");
    script.step("expect session/prompt");
    long_reply(&mut script, 80, MESSAGE_BYTES);
    script.step(stop("end_turn")).step("expect session/prompt");
    let second = script.reached();
    let reply = script.gate();
    script
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_1", "title": "Run",
            "kind": "execute", "status": "in_progress"})))
        .step(ask("perm-1"))
        .step(format!("send-part {head}"));
    // 1.25 MiB of the 2 MiB line, then the rest once the core is killed.
    for piece in &pieces[..20] {
        script.step(format!("send-part {piece}"));
    }
    script.step(r#"expect-response "perm-1""#);
    let answered = script.reached();
    let gate = script.gate();
    for piece in &pieces[20..] {
        script.step(format!("send-part {piece}"));
    }
    script.step(format!("send-raw {tail}")).step(said("after")).step(stop("end_turn"));
    let finished = script.reached();
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", |log| {
        said_all(80)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    client.prompt(id, "two").unwrap();
    reaches(&second);
    // The next core's first checkpoint is a base of the whole 5 MiB log,
    // so the member's checkpoints during the line are appended to it.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    reply.open();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    let entry = permissions(&log)[0].0;
    // The core checkpoints past each 512 KiB of the line; then the answer
    // is queued after those checkpoints and one of its own, so the agent
    // reading it says the holder has them all.
    until("the core checkpoints the line twice", TIMEOUT, || {
        (held_line_checkpoints(&dir) >= 2).then_some(())
    });
    client.answer(id, entry, Some("allow-once")).unwrap();
    reaches(&answered);

    // The line in progress is the agent process's (`agents-shared-process`,
    // decision 14): its connection checkpoint holds the line's first
    // bytes, more than the holder's 1 MiB tail, after its state; the
    // member's records hold none of it.
    kill(client.core_pid());
    assert!(client.closes());
    let mut core = TestCore::connect_to(&dir);
    let adopted = core.hello(77);
    let process = adopted.process_of(id);
    let records = checkpoint_parts(adopted.checkpoints.get(&id).expect("the member's checkpoint"));
    assert!(records.iter().all(|(_, _, partial)| partial.is_empty()), "a member's records hold part of the line");
    let blob = adopted.checkpoints.get(&process).expect("the process's checkpoint");
    let held = connection_line(blob);
    let whole_line = format!("{head}{}{tail}", pieces.concat());
    assert!(held.len() > 1024 * 1024, "the connection holds {} bytes of the line", held.len());
    assert!(
        whole_line.as_bytes().starts_with(&held),
        "the connection's {} bytes aren't the line's first bytes",
        held.len()
    );
    drop(core);

    // The agent finishes the line while no core runs; the next core
    // rebuilds the part checkpointed, reads the rest from the tail and
    // applies the line once.
    gate.open();
    reaches(&finished);
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the turn's end", |log| {
        says(log).last().map(String::as_str) == Some("agent: after") && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(tool_calls(&log), [("call_1".to_owned(), ToolStatus::Completed)]);
    let text = match tool_content(&log).as_slice() {
        [ToolItem::Text { text, .. }] => text.clone(),
        other => panic!("{} items, not the line's text", other.len()),
    };
    assert!(text.starts_with(&pieces[0][..64]), "{}", &text[..text.len().min(64)]);
    assert_eq!(notices(&log), Vec::<String>::new());
    assert!(!dir.logs().contains("truncated"), "{}", dir.logs());
}

// OpenSpec change `agents-checkpoint-partial-line`, tasks 4.1 and 4.2: a
// long line in a session with no long log before it, its bytes sent to the
// holder about once.

/// 64 KiB pieces in a line that stays within the 8 MiB bound.
const LINE_PIECES: usize = 127;

/// A `tool_call_update` of `call_1`'s text, split where the text goes.
fn long_line_ends() -> (String, String) {
    let line = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {
        "sessionUpdate": "tool_call_update", "toolCallId": "call_1", "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": "@@"}}]}}})
    .to_string();
    let (head, tail) = line.split_once("@@").expect("the text's place");
    (head.to_owned(), tail.to_owned())
}

/// The turn's steps up to the long line: a tool call, then the line's head.
fn to_the_long_line(script: &mut AgentScript, head: &str) {
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_1", "title": "Run",
            "kind": "execute", "status": "in_progress"})))
        .step(format!("send-part {head}"));
}

/// The log has the long line applied once: one tool call, completed, its
/// text the line's, and no notice.
fn applied_once(log: &Transcript, first: &str) {
    assert_eq!(tool_calls(log), [("call_1".to_owned(), ToolStatus::Completed)]);
    let text = match tool_content(log).as_slice() {
        [ToolItem::Text { text, .. }] => text.clone(),
        other => panic!("{} items, not the line's text", other.len()),
    };
    assert!(text.starts_with(&first[..64]), "{}", &text[..text.len().min(64)]);
    assert_eq!(notices(log), Vec::<String>::new());
}

fn after_the_turn(log: &Transcript) -> bool {
    says(log).last().map(String::as_str) == Some("agent: after") && *log.turn() == end(StopReason::EndTurn)
}

#[test]
fn a_long_line_in_a_new_session_is_sent_to_the_holder_about_once() {
    let (mut dir, mut client) = agent_core("agent-long-line-new", &[]);
    let (head, tail) = long_line_ends();
    let pieces: Vec<String> = (0..LINE_PIECES).map(line_piece).collect();
    let (mut script, _) = started(&dir.path, "long-line-new");
    to_the_long_line(&mut script, &head);
    for piece in &pieces {
        script.step(format!("send-part {piece}"));
    }
    script.step(format!("send-raw {tail}")).step(said("after")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn's end", after_the_turn);
    applied_once(&log, &pieces[0]);

    // The line is the agent process's (`agents-shared-process`, decision
    // 14): each of its connection's checkpoints while the line arrived
    // appended only the line's new bytes.
    let line = (head.len() + pieces.concat().len() + tail.len()) as u64;
    let held = held_connection_checkpoints(&dir.logs(), client.core_pid());
    assert!(held.len() >= 4, "{held:?}");
    assert!(held.iter().all(|checkpoint| checkpoint.appended), "a whole checkpoint while the line arrived: {held:?}");
    let sent: u64 = held.iter().map(|checkpoint| checkpoint.len).sum();
    eprintln!("long line in a new session: line={line} sent={sent} checkpoints={}", held.len());
    assert!(sent < line + 1024 * 1024, "{sent} bytes sent for a line of {line}: {held:?}");
}

#[test]
fn a_core_killed_while_a_long_line_arrives_in_a_new_session_stores_the_line_once() {
    let token = "token-agent-long-line-new-kill";
    let (mut dir, mut client) = agent_core("agent-long-line-new-kill", &[]);
    let (head, tail) = long_line_ends();
    let pieces: Vec<String> = (0..LINE_PIECES).map(line_piece).collect();
    const BEFORE: usize = 48;
    let (mut script, _) = started(&dir.path, "long-line-new-kill");
    to_the_long_line(&mut script, &head);
    for piece in &pieces[..BEFORE] {
        script.step(format!("send-part {piece}"));
    }
    let sent = script.reached();
    let gate = script.gate();
    for piece in &pieces[BEFORE..] {
        script.step(format!("send-part {piece}"));
    }
    script.step(format!("send-raw {tail}")).step(said("after")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    reaches(&sent);
    // At least four checkpoints of the line, the last within 576 KiB of
    // what the agent sent; then a spawn to the same holder, which handles
    // the core's messages in order, so its `SPAWNED` means the holder has
    // every checkpoint queued before it.
    let written = (head.len() + BEFORE * 64 * 1024) as u64;
    let core = client.core_pid();
    until("the core checkpoints the line", TIMEOUT, || {
        let held = held_connection_checkpoints(&dir.logs(), core);
        (held.len() >= 4 && held.last().is_some_and(|last| last.held + 576 * 1024 >= written)).then_some(())
    });
    let (barrier, _) = client.spawn(programs::sleeps());
    client.send(client::ToCore::Close(client::SessionRef { session: barrier }));
    client.hung_up(barrier);

    kill(core);
    assert!(client.closes());
    let mut test_core = TestCore::connect_to(&dir);
    let adopted = test_core.hello(77);
    let member = checkpoint_parts(adopted.checkpoints.get(&id).expect("the member's checkpoint"));
    assert!(member.iter().all(|(_, _, partial)| partial.is_empty()), "a member's records hold part of the line");
    // The connection's: the one base written before the line, then
    // segments holding the line's first bytes once, in order.
    let blob = adopted.checkpoints.get(&adopted.process_of(id)).expect("the process's checkpoint");
    let records = connection_records(blob);
    assert!(records.len() >= 5, "{} records", records.len());
    assert!(records[0].1.is_empty(), "the base holds {} bytes of the line", records[0].1.len());
    let held = connection_line(blob);
    let carried: usize = records.iter().map(|(_, bytes)| bytes.len()).sum();
    assert_eq!(carried, held.len(), "each byte once");
    let whole_line = format!("{head}{}{tail}", pieces.concat());
    assert!(held.len() as u64 + 576 * 1024 >= written, "the connection holds {} bytes of the line", held.len());
    assert!(whole_line.as_bytes().starts_with(&held), "the connection's bytes aren't the line's first bytes");
    drop(test_core);

    // The next core writes its first checkpoint of the line whole, then
    // appends, and applies the line once.
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    gate.open();
    let log = client.transcript_until(id, "has the turn's end", after_the_turn);
    applied_once(&log, &pieces[0]);
    let held = held_connection_checkpoints(&dir.logs(), client.core_pid());
    assert!(held.len() >= 2, "{held:?}");
    assert!(!held[0].appended, "the first after the adoption is whole: {held:?}");
    assert!(held[1..].iter().all(|checkpoint| checkpoint.appended), "{held:?}");
    assert!(!dir.logs().contains("truncated"), "{}", dir.logs());
}

#[test]
fn tool_calls_after_a_restart_keep_their_entries_across_a_core_kill() {
    let token = "token-agent-tools-restarted";
    let (mut dir, mut client) = agent_core("agent-tools-restarted", &[]);
    let (mut first, _) = continuable(&dir.path, "tools-restarted", RESUME_AND_LOAD);
    first.step("expect session/prompt").step(tool_call("call_1", "Before")).step(stop("end_turn"));
    let exit = first.gate();
    first.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&first.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", turn_is(end(StopReason::EndTurn)));
    exit.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);

    let (mut again, _) = initialized(&dir.path, "tools-restarted-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(tool_call("call_2", "After"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let prompted = again.reached();
    let updates = again.gate();
    again
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_2", "status": "completed"})))
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_1", "status": "completed"})))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", |log| {
        tool_calls(log).len() == 2 && *log.turn() == end(StopReason::EndTurn)
    });
    // The agent read the third prompt, so the holder has every checkpoint
    // queued before it.
    client.prompt(id, "three").unwrap();
    reaches(&prompted);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    updates.open();
    let log = client.transcript_until(id, "has the third turn", |log| {
        tool_calls(log).len() == 3 && *log.turn() == end(StopReason::EndTurn)
    });
    // The new agent's call is updated in place; the earlier agent's id is
    // a new call of this agent's, as it was before the kill.
    assert_eq!(
        tool_calls(&log),
        [
            ("call_1".to_owned(), ToolStatus::Pending),
            ("call_2".to_owned(), ToolStatus::Completed),
            ("call_1".to_owned(), ToolStatus::Completed),
        ]
    );
}

#[test]
fn a_restarts_first_checkpoint_is_whole_after_a_partial_line() {
    let token = "token-agent-restart-partial";
    let (mut dir, mut client) = agent_core("agent-restart-partial", &[]);
    let left = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"left by the first agent"#;
    let (mut first, _) = continuable(&dir.path, "restart-partial", RESUME_AND_LOAD);
    first.step("expect session/prompt").step(said("first")).step(stop("end_turn"));
    let exit = first.gate();
    first.step(format!("send-part {left}")).step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&first.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    exit.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);

    let (mut again, _) = initialized(&dir.path, "restart-partial-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("second"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let prompted = again.reached();
    let _held = again.gate();
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(2));
    client.prompt(id, "three").unwrap();
    reaches(&prompted);

    // The base was written after the restart, so it holds its notice, and
    // nothing of the line the first agent left is stored.
    let blob = stored_blob(&dir, &mut client, id);
    let records = checkpoint_parts(&blob);
    assert_eq!(records[0].0, 'B');
    assert!(String::from_utf8_lossy(&records[0].1).contains(RESTARTED), "the base is from before the restart");
    assert!(records.iter().all(|(_, _, partial)| partial.is_empty()));
    assert!(!String::from_utf8_lossy(&blob).contains("left by the first agent"));

    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the third prompt", |log| {
        says(log).last().map(String::as_str) == Some("user: three")
    });
    assert_eq!(says(&log), ["user: one", "agent: first", "user: two", "agent: second", "user: three"]);
}
