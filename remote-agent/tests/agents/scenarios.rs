// 7.4: a test per scenario of the `agent-sessions` spec.

use super::*;

#[test]
fn the_agent_is_initialized_and_given_a_session_in_an_absolute_directory() {
    let (mut dir, mut client) = agent_core("agent-init", &[]);
    let (script, record) = agent_script(&dir, "init", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);

    assert_eq!(methods(&record), ["initialize", "session/new"]);
    let sent = recorded(&record);
    let init = &sent[0]["params"];
    assert_eq!(init["protocolVersion"], json!(1));
    // No file system and no terminal offered: left out, or all false.
    let offers_nothing = |value: &Value| match value {
        Value::Null | Value::Bool(false) => true,
        Value::Object(fields) => fields.values().all(|field| *field == json!(false)),
        _ => false,
    };
    let capabilities = &init["clientCapabilities"];
    assert!(capabilities.is_object(), "{init}");
    for capability in ["fs", "terminal"] {
        assert!(offers_nothing(&capabilities[capability]), "{capability} offered: {init}");
    }
    // Form elicitation alone (`agents-form-elicitation`, decision 2).
    assert_eq!(capabilities["elicitation"], json!({"form": {}}), "{init}");
    assert_eq!(init["clientInfo"]["name"], json!("brindle"));
    assert!(init["clientInfo"]["version"].is_string(), "{init}");
    let new = &sent[1]["params"];
    let cwd = new["cwd"].as_str().expect("a directory");
    assert!(Path::new(cwd).is_absolute(), "{cwd}");
    assert_eq!(new["mcpServers"], json!([]));
}

#[test]
fn a_home_relative_directory_is_given_and_listed_absolute() {
    let (mut dir, mut client) = agent_core("agent-home", &[]);
    let home = dir.path.join("home");
    std::fs::create_dir_all(home.join("src")).unwrap();
    let (script, record) = agent_script(&dir, "home", &[]);
    let mut spawn = client_agent(&script);
    spawn.cwd = Some("~/src".into());
    for name in ["HOME", "USERPROFILE"] {
        spawn.env.insert(name.into(), home.display().to_string());
    }
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);

    let sent = recorded(&record);
    let given = sent[1]["params"]["cwd"].as_str().expect("a directory").to_owned();
    assert_eq!(Path::new(&given), home.join("src"));
    let info = listed(&mut client, id).expect("listed");
    assert_eq!(info.cwd.as_deref(), Some(given.as_str()));
}

#[test]
fn an_agent_that_cant_start_is_refused_naming_it_and_isnt_listed() {
    let (dir, mut client) = agent_core("agent-missing", &[]);
    let missing = dir.path.join("no-such-agent").display().to_string();
    let spawn = client::SpawnAgent { command: missing, ..client_agent(Path::new("x")) };
    match client.spawn_agent_reply(spawn) {
        ToClient::Error(error) => {
            assert!(error.message.contains("no-such-agent"), "{}", error.message);
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty());
}

/// A start the agent fails (`answer` to `initialize`): its exit doesn't
/// replace the failed state, which says `message`, and its stderr is a
/// notice; the session then ends.
fn a_failed_start_is_the_last_agent_state(tag: &str, answer: &str, message: &str) {
    let (mut dir, mut client) = agent_core(tag, &[]);
    let mut script = AgentScript::new(&dir.path, tag);
    let record = script.record();
    script.step("expect initialize").step(answer).step("stderr fake: speaks version 2 only");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));

    let exit = exit_of(&mut client, id);
    assert_eq!(exit.lost, None);
    let events = client.events(id);
    let states = agent_states(&events);
    assert_eq!(states.last(), Some(&AgentState::Failed { message: message.into() }), "{states:?}");
    assert!(!states.iter().any(|state| matches!(state, AgentState::Exited { .. })), "{states:?}");
    let log = client.transcript(id);
    assert!(
        notices(&log).iter().any(|notice| notice.contains("fake: speaks version 2 only")),
        "{:?}",
        notices(&log)
    );
    assert_eq!(methods(&record), ["initialize"], "nothing more was sent");
    // Gone, and nothing came after its exit.
    assert!(listed(&mut client, id).is_none());
    assert_eq!(client.events(id), events);
}

#[test]
fn an_agent_refusing_acp_version_1_fails_with_the_versions_it_speaks() {
    a_failed_start_is_the_last_agent_state(
        "agent-refuses-v1",
        r#"respond-error -32022 "Unsupported protocol version" {"requested":1,"supported":[2]}"#,
        "the agent supports ACP version 2; Brindle speaks 1",
    );
}

#[test]
fn an_agent_answering_acp_version_2_fails_with_its_version() {
    a_failed_start_is_the_last_agent_state(
        "agent-answers-v2",
        r#"respond {"protocolVersion":2,"agentInfo":{"name":"fake","version":"2.0"}}"#,
        "the agent speaks ACP version 2; Brindle speaks 1",
    );
}

#[test]
fn an_unoffered_request_gets_32601_and_an_unknown_notification_nothing() {
    let (mut dir, mut client) = agent_core("agent-unoffered", &[]);
    let (mut script, record) = started(&dir.path, "unoffered");
    let read = json!({"jsonrpc": "2.0", "id": "fs-1", "method": "fs/read_text_file",
                      "params": {"sessionId": "s1", "path": "/etc/hostname"}});
    let ping = json!({"jsonrpc": "2.0", "method": "_vendor/ping", "params": {"n": 1}});
    script
        .step("expect session/prompt")
        .step(format!("send {read}"))
        .step(r#"expect-response "fs-1""#)
        .step(format!("send {ping}"))
        .step(said("carried on"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "read it").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));

    let answers = responses(&record);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["id"], json!("fs-1"));
    assert_eq!(answers[0]["error"]["code"], json!(-32601), "{}", answers[0]);
    // Neither the request nor the notification is in the log.
    assert_eq!(says(&log), ["user: read it", "agent: carried on"]);
    assert_eq!(log.entries().count(), 2);
}

#[test]
fn chunks_of_one_message_merge_into_one_entry() {
    let (mut dir, mut client) = agent_core("agent-chunks", &[]);
    let (mut script, _) = started(&dir.path, "chunks");
    script
        .step("expect session/prompt")
        .step(said("Hel"))
        .step(said("lo"))
        .step(said("!"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log), ["user: hi", "agent: Hello!"]);
}

#[test]
fn an_unknown_update_kind_changes_nothing() {
    let (mut dir, mut client) = agent_core("agent-unknown-update", &[]);
    let (mut script, _) = started(&dir.path, "unknown-update");
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "hologram", "frames": 3})))
        .step(said("after"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: after"]);
    assert_eq!(log.entries().count(), 2, "{:?}", notices(&log));
}

#[test]
fn a_tool_call_is_one_entry_updated_by_its_id() {
    let (mut dir, mut client) = agent_core("agent-tool", &[]);
    let (mut script, _) = started(&dir.path, "tool");
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_1",
                            "title": "Edit main.rs", "kind": "edit", "status": "pending"})))
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_1", "status": "completed"})))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "edit").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let tools: Vec<&Entry> = log.entries().map(|(_, entry)| entry).filter(|entry| matches!(entry, Entry::Tool { .. })).collect();
    assert_eq!(
        tools,
        [&Entry::tool(
            "call_1".into(),
            "Edit main.rs".into(),
            ToolKind::Edit,
            ToolStatus::Completed,
        )]
    );
}

#[test]
fn text_passes_unchanged_and_control_characters_are_replaced() {
    let (mut dir, mut client) = agent_core("agent-text", &[]);
    let (mut script, _) = started(&dir.path, "text");
    let kept = "tab\there\r\nnext line: é, 漢字, 🦀";
    script
        .step("expect session/prompt")
        .step(said(kept))
        .step("send {\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s1\",\"update\":{\"sessionUpdate\":\"agent_thought_chunk\",\"content\":{\"type\":\"text\",\"text\":\"clear \\u001b[2J screen\"}}}}")
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let entries: Vec<&Entry> = log.entries().map(|(_, entry)| entry).collect();
    assert_eq!(
        entries,
        [
            &Entry::user("hi"),
            &Entry::agent(kept),
            &Entry::Thought { text: "clear \u{FFFD}[2J screen".into() },
        ]
    );
}

#[test]
fn a_turn_reaches_the_client_in_order() {
    let (mut dir, mut client) = agent_core("agent-order", &[]);
    let (script, _) = agent_script(&dir, "order", &["hello"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    assert_in_order(&client.events(id), &["user hi", "turn Working", "agent hello", "turn Ended { stop: EndTurn }"]);
}

#[test]
fn a_prompt_answered_with_an_error_fails_its_turn_with_the_message() {
    let (mut dir, mut client) = agent_core("agent-prompt-error", &[]);
    let (mut script, _) = started(&dir.path, "prompt-error");
    script.step("expect session/prompt").step(r#"respond-error -32603 "rate limited""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "fails the turn", |log| matches!(log.turn(), TurnState::Failed { .. }));
    let TurnState::Failed { message, .. } = log.turn() else { unreachable!() };
    assert!(message.contains("rate limited"), "{message}");
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
}

#[test]
fn a_prompt_during_a_turn_waits_and_is_sent_after_end_turn() {
    let (mut dir, mut client) = agent_core("agent-waits", &[]);
    let ending = [said("first"), stop("end_turn")];
    let (script, record, gate) = gated_turn(&dir, "waits", &ending, 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("two")));
    prompted(&record, &["one"]);

    gate.open();
    client.transcript_until(id, "has both turns' ends", ended(2));
    assert_in_order(
        &client.events(id),
        &[
            "user one",
            "queue waiting two",
            "agent first",
            "turn Ended { stop: EndTurn }",
            "queue empty",
            "user two",
            "turn Working",
            "agent later 0",
            "turn Ended { stop: EndTurn }",
        ],
    );
    assert_eq!(prompts(&record), ["one", "two"]);
}

#[test]
fn a_third_prompt_is_refused_while_one_waits() {
    let (mut dir, mut client) = agent_core("agent-third", &[]);
    let ending = [stop("end_turn")];
    let (script, record, gate) = gated_turn(&dir, "third", &ending, 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    let refusal = client.prompt(id, "three").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a prompt is already queued"));
    assert_eq!(*client.transcript_until(id, "has the prompt waiting", slot_is(waiting("two"))).slot(), waiting("two"));

    gate.open();
    let log = client.transcript_until(id, "has the second turn's end", |log| {
        *log.slot() == Slot::Empty && *log.turn() == end(StopReason::EndTurn) && says(log).len() == 3
    });
    assert_eq!(says(&log), ["user one", "user two", "agent later 0"].map(|line| line.replacen(' ', ": ", 1)));
    assert_eq!(prompts(&record), ["one", "two"]);
}

/// OpenSpec change `agents-fast-start`, task 3.1: a prompt sent right after
/// `SPAWNED`, while the agent still holds `session/new`, is queued; a second
/// is refused; once the agent answers, the first goes out after `session/new`
/// and the slot is empty.
#[test]
fn a_prompt_before_the_agent_is_ready_is_queued_and_sent_once_it_is() {
    let (mut dir, mut client) = agent_core("agent-not-ready", &[]);
    let mut script = AgentScript::new(&dir.path, "not-ready");
    let record = script.record();
    script
        .step("expect initialize")
        .step(r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#)
        .step("expect session/new");
    let gate = script.gate();
    script
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("Hello!"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));

    client.prompt(id, "too soon").unwrap();
    let refusal = client.prompt(id, "and again").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a prompt is already queued"));
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("too soon")));
    assert!(!methods(&record).iter().any(|method| method == "session/prompt"), "nothing is sent before the conversation");
    gate.open();
    let log = client.transcript_until(id, "has its turn's end", ended(1));
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt"]);
    assert_eq!(prompts(&record), ["too soon"], "sent once");
}

#[test]
fn a_prompt_over_256_kib_is_refused_and_one_at_the_limit_is_sent() {
    let (mut dir, mut client) = agent_core("agent-oversized", &[]);
    let (script, record) = agent_script(&dir, "oversized", &["took it"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);

    let refusal = client.prompt(id, &"x".repeat(300 * 1024)).unwrap_err();
    assert!(refusal.message.contains("256 KiB"), "{}", refusal.message);
    let log = client.transcript(id);
    assert_eq!((log.entries().count(), log.slot()), (0, &Slot::Empty));

    let most = "y".repeat(256 * 1024);
    client.prompt(id, &most).unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(prompts(&record), [most]);
}

/// A prompt waiting while the first turn runs is held as `reason` once
/// `finish` (the client's part, after the gate) and the gated `ending`
/// end that turn; the hold is told before the turn's end, and the agent
/// never gets it: a third prompt, sent then, is the next it gets.
fn held_when(tag: &str, ending: &[String], finish: impl FnOnce(&mut TestClient, SessionId, &Gate), reason: HoldReason, turn: &str) {
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (script, record, gate) = gated_turn(&dir, tag, ending, 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    finish(&mut client, id, &gate);

    let hold = held("two", reason);
    let log = client.transcript_until(id, "holds the prompt", |log| {
        *log.slot() == hold && !matches!(log.turn(), TurnState::Working | TurnState::Cancelling)
    });
    assert_in_order(&client.events(id), &["queue held two", turn]);
    assert!(says(&log).iter().all(|line| line != "user: two"), "{:?}", says(&log));

    client.prompt(id, "three").unwrap();
    let log = client.transcript_until(id, "has the third prompt's turn", |log| says(log).contains(&"agent: later 0".to_owned()));
    assert_eq!(*log.slot(), hold, "a new prompt leaves the held one held");
    let sent = prompts(&record);
    assert_eq!(sent, ["one", "three"]);
    // A cancel the core took is answered by nothing: no `ERROR` naming
    // the session, which the client would show beside the prompt.
    assert_eq!(client.unrequested_errors(id), Vec::<String>::new());
}

#[test]
fn a_failed_turn_holds_the_waiting_prompt() {
    let ending = [r#"respond-error -32603 "the model is down""#.to_owned()];
    held_when("agent-hold-failed", &ending, |_, _, gate| gate.open(), HoldReason::Failed, "turn Failed");
}

#[test]
fn a_max_tokens_ending_holds_the_waiting_prompt_with_its_reason() {
    let ending = [stop("max_tokens")];
    let reason = HoldReason::Stopped { stop: StopReason::MaxTokens };
    held_when("agent-hold-max", &ending, |_, _, gate| gate.open(), reason, "turn Ended { stop: MaxTokens }");
}

#[test]
fn a_cancel_holds_the_waiting_prompt_before_the_turn_ends() {
    let ending = ["expect session/cancel".to_owned(), stop("cancelled")];
    let cancel = |client: &mut TestClient, id: SessionId, gate: &Gate| {
        client.cancel(id);
        client.transcript_until(id, "is cancelling", turn_is(TurnState::Cancelling));
        gate.open();
    };
    held_when("agent-hold-cancel", &ending, cancel, HoldReason::Cancelled, "turn Ended { stop: Cancelled }");
}

#[test]
fn an_agent_exit_holds_the_waiting_prompt_then_reports_the_exit() {
    let (mut dir, mut client) = agent_core("agent-hold-exit", &[]);
    let ending = ["stderr fake: crashed".to_owned(), "exit 1".to_owned()];
    let (script, record, gate) = gated_turn(&dir, "hold-exit", &ending, 0);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();

    assert_eq!(exit_of(&mut client, id).code, Some(1));
    assert_in_order(&client.events(id), &["queue held two AgentStopped", "state Exited"]);
    assert_eq!(*client.transcript(id).slot(), held("two", HoldReason::AgentStopped));
    assert_eq!(prompts(&record), ["one"]);
}

#[test]
fn a_prompt_held_while_detached_is_in_the_replay() {
    let (mut dir, mut client) = agent_core("agent-hold-detached", &[]);
    let ending = [r#"respond-error -32603 "the model is down""#.to_owned()];
    let (script, record, gate) = gated_turn(&dir, "hold-detached", &ending, 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    client.detach(id);
    gate.open();
    assert!(eventually(TIMEOUT, || activity_of(&mut client, id) == Some(AgentActivity::Error)));

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(*later.transcript(id).slot(), held("two", HoldReason::Failed));
    assert!(later.events(id).iter().any(|event| shape(event).starts_with("queue held two Failed")));
    later.prompt(id, "three").unwrap();
    later.transcript_until(id, "has the next turn's end", |log| says(log).contains(&"agent: later 0".to_owned()));
    assert_eq!(prompts(&record), ["one", "three"]);
}

/// A session whose first turn held `two` (`max_tokens`), the agent
/// answering later prompts as [`gated_turn`] does.
fn with_a_held_prompt(tag: &str, later: usize) -> (TempDir, TestClient, SessionId, PathBuf) {
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (script, record, gate) = gated_turn(&dir, tag, &[stop("max_tokens")], later);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();
    let reason = HoldReason::Stopped { stop: StopReason::MaxTokens };
    client.transcript_until(id, "holds the prompt", slot_is(held("two", reason)));
    (dir, client, id, record)
}

/// `AGENT_RETRY` (`agents-air-extensions`, decision 13): after a failed
/// turn, user entry `one` is sent again as a new prompt and the fake agent
/// receives it; a retry of an entry that isn't a prompt is refused with its
/// reason.
#[test]
fn a_failed_turns_prompt_retried_is_sent_again() {
    let (mut dir, mut client) = agent_core("agent-retry", &[]);
    let ending = [r#"respond-error -32603 "the model is down""#.to_owned()];
    let (script, record, gate) = gated_turn(&dir, "retry", &ending, 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    gate.open();
    assert!(eventually(TIMEOUT, || activity_of(&mut client, id) == Some(AgentActivity::Error)));
    let log = client.transcript(id);
    let one = log
        .entries()
        .find_map(|(entry, kept)| matches!(kept, Entry::User { text, .. } if text == "one").then_some(entry))
        .expect("the prompt's entry");
    let refused = client.retry(id, log.next_id().0 + 5).unwrap_err();
    assert_eq!(refused.message, format!("session {id}: entry {} isn't a prompt the log holds", log.next_id().0 + 5));
    client.retry(id, one.0).unwrap();
    let log = client.transcript_until(id, "has the retried turn", |log| says(log).contains(&"agent: later 0".to_owned()));
    assert_eq!(says(&log).iter().filter(|said| *said == "user: one").count(), 2, "{:?}", says(&log));
    assert_eq!(prompts(&record), ["one", "one"]);
}

#[test]
fn a_held_prompt_sent_again_when_idle_is_a_new_turn() {
    let (_dir, mut client, id, record) = with_a_held_prompt("agent-resend-idle", 1);
    client.resend(id).unwrap();
    let log = client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: later 0".to_owned()));
    assert_eq!(*log.slot(), Slot::Empty);
    assert_in_order(&client.events(id), &["queue empty", "user two", "turn Working", "agent later 0"]);
    assert_eq!(prompts(&record), ["one", "two"]);
}

#[test]
fn a_held_prompt_sent_again_during_a_turn_waits_for_it() {
    let (mut dir, mut client) = agent_core("agent-resend-busy", &[]);
    let (mut script, record) = started(&dir.path, "resend-busy");
    script.step("expect session/prompt");
    let first = script.gate();
    script.step(stop("max_tokens")).step("expect session/prompt");
    let second = script.gate();
    script
        .step(said("three done"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("two done"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    first.open();
    let reason = HoldReason::Stopped { stop: StopReason::MaxTokens };
    client.transcript_until(id, "holds the prompt", slot_is(held("two", reason.clone())));

    client.prompt(id, "three").unwrap();
    assert_eq!(*client.transcript(id).slot(), held("two", reason));
    client.resend(id).unwrap();
    client.transcript_until(id, "has it waiting again", slot_is(waiting("two")));
    prompted(&record, &["one", "three"]);
    second.open();
    let log = client.transcript_until(id, "has its turn", |log| says(log).contains(&"agent: two done".to_owned()));
    assert_eq!(*log.slot(), Slot::Empty);
    assert_eq!(prompts(&record), ["one", "three", "two"]);
}

#[test]
fn a_waiting_prompt_discarded_is_never_sent_and_an_empty_slot_refuses_both() {
    let (mut dir, mut client) = agent_core("agent-discard", &[]);
    let (script, record, gate) = gated_turn(&dir, "discard", &[stop("end_turn")], 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    let empty = client.unqueue(id).unwrap_err();
    assert_eq!(empty.message, format!("session {id}: nothing is queued"));
    let none = client.resend(id).unwrap_err();
    assert_eq!(none.message, format!("session {id}: no prompt is held"));

    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    // A waiting prompt isn't held.
    assert_eq!(client.resend(id).unwrap_err().message, format!("session {id}: no prompt is held"));
    client.unqueue(id).unwrap();
    client.transcript_until(id, "has the slot empty", slot_is(Slot::Empty));
    assert_in_order(&client.events(id), &["queue waiting two", "queue empty"]);
    gate.open();
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));

    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "has the next turn", |log| says(log).contains(&"agent: later 0".to_owned()));
    assert_eq!(prompts(&record), ["one", "three"]);
    assert_eq!(client.unqueue(id).unwrap_err().message, format!("session {id}: nothing is queued"));
}

#[test]
fn a_cancel_answers_a_pending_permission_cancelled() {
    let (mut dir, mut client) = agent_core("agent-cancel-permission", &[]);
    let (mut script, record) = started(&dir.path, "cancel-permission");
    script
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step("expect session/cancel")
        .step(r#"expect-response "perm-1""#)
        .step(stop("cancelled"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    client.cancel(id);

    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::Cancelled)));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt", "session/cancel"]);
    let answers = responses(&record);
    assert_eq!(outcome_sent(&answers[0], "perm-1"), json!({"outcome": "cancelled"}));
    let asked = permissions(&log);
    let [(_, Entry::Permission { outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, Some(PermissionOutcome::Cancelled));
}

#[test]
fn a_permission_waits_for_a_client_and_is_answered_after_an_attach() {
    let (mut dir, mut client) = agent_core("agent-permission-detached", &[]);
    let (script, record) = asks_permission(&dir, "permission-detached");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    drop(client);

    let mut later = TestClient::hello(&dir.path, "later");
    assert!(eventually(TIMEOUT, || listed(&mut later, id).is_some_and(|info| !info.attached)));
    assert_eq!(activity_of(&mut later, id), Some(AgentActivity::Blocked));
    later.attach_agent(id).unwrap();
    // Nobody answered it meanwhile.
    let log = later.transcript(id);
    let asked = permissions(&log);
    let [(entry, Entry::Permission { options, outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, None);
    let offered: Vec<&str> = options.iter().map(|option| option.id.as_str()).collect();
    assert_eq!(offered, ["allow-once", "reject-once"]);
    assert!(responses(&record).is_empty());

    later.answer(id, *entry, Some("reject-once")).unwrap();
    let answers = answered(&record, 1);
    assert_eq!(outcome_sent(&answers[0], "perm-1"), json!({"outcome": "selected", "optionId": "reject-once"}));
    later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_in_order(&later.events(id), &["answered Selected", "turn Working", "agent done"]);
}

#[test]
fn a_permission_answered_twice_is_refused_naming_it() {
    let (mut dir, mut client) = agent_core("agent-permission-twice", &[]);
    let (script, record) = asks_permission(&dir, "permission-twice");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    let entry = permissions(&log)[0].0;

    let unknown = client.answer(id, entry, Some("allow-always")).unwrap_err();
    assert_eq!(unknown.message, format!("session {id}: permission request {entry} doesn't offer option \"allow-always\""));
    client.answer(id, entry, Some("allow-once")).unwrap();
    let again = client.answer(id, entry, Some("reject-once")).unwrap_err();
    assert_eq!(again.message, format!("session {id}: permission request {entry} was already answered"));
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let asked = permissions(&log);
    let [(_, Entry::Permission { outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, Some(PermissionOutcome::Selected { option: "allow-once".into() }));
    let answers = answered(&record, 1);
    assert_eq!(outcome_sent(&answers[0], "perm-1"), json!({"outcome": "selected", "optionId": "allow-once"}));
}

#[test]
fn a_replay_then_live_events_give_nothing_twice() {
    let (mut dir, mut first) = agent_core("agent-replay-live", &[]);
    let (mut script, _) = started(&dir.path, "replay-live");
    script.step("expect session/prompt").step(said("a"));
    let gate = script.gate();
    script
        .step(said("b"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("c"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut first, &mut dir, client_agent(&script.write()));
    first.transcript_until(id, "is ready", ready);
    first.prompt(id, "one").unwrap();
    first.transcript_until(id, "has the first chunk", |log| says(log).contains(&"agent: a".to_owned()));
    first.prompt(id, "two").unwrap();
    first.detach(id);

    let mut second = TestClient::hello(&dir.path, "second");
    second.attach_agent(id).unwrap();
    let replayed = second.transcript(id);
    assert_eq!(says(&replayed), ["user: one", "agent: a"]);
    assert_eq!(*replayed.slot(), waiting("two"), "the waiting prompt is in the replay");
    gate.open();
    let log = second.transcript_until(id, "has both turns", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: ab", "user: two", "agent: c"]);
}

#[test]
fn attaching_again_replays_the_whole_log_from_the_start() {
    let (mut dir, mut client) = agent_core("agent-reattach", &[]);
    let (mut script, _) = started(&dir.path, "reattach");
    script.step("expect session/prompt").step(said("part one"));
    let gate = script.gate();
    script.step(said(", part two")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let seen = client.transcript_until(id, "has part of the turn", |log| says(log).contains(&"agent: part one".to_owned()));
    client.detach(id);

    client.attach_agent(id).unwrap();
    assert_eq!(client.transcript(id), seen, "the replay is the whole log");
    let events = client.events(id);
    assert!(matches!(events.first(), Some(Event::Added { id: EntryId::FIRST, .. })), "{events:?}");
    gate.open();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log), ["user: go", "agent: part one, part two"]);
}

fn layout(keys: &[&str]) -> Value {
    json!({"v": 1, "quit": "q", "index": 0, "keys": keys})
}

#[test]
fn agent_sessions_detached_with_a_layout_list_it_until_attached() {
    let (mut dir, mut client) = agent_core("agent-layout", &[]);
    let (script, _) = agent_script(&dir, "layout", &[]);
    let (left, _) = spawned(&mut client, &mut dir, client_agent(&script));
    let (right, _) = spawned(&mut client, &mut dir, client_agent(&script));
    let key = |client: &mut TestClient, id| listed(client, id).expect("listed").key;
    let keys = [key(&mut client, left), key(&mut client, right)];
    let tab = layout(&[&keys[0], &keys[1]]);
    client.detach_with(left, Some(tab.clone()));
    client.detach_with(right, Some(tab.clone()));
    for id in [left, right] {
        assert_eq!(listed(&mut client, id).and_then(|info| info.layout), Some(tab.clone()));
    }

    client.attach_agent(left).unwrap();
    assert_eq!(listed(&mut client, left).and_then(|info| info.layout), None, "dropped on attach");
    assert_eq!(listed(&mut client, right).and_then(|info| info.layout), Some(tab));
}

#[test]
fn an_agent_sessions_set_layout_outlives_its_killed_client_and_core() {
    let (mut dir, mut client) = agent_core("agent-layout-kept", &[]);
    let (script, _) = agent_script(&dir, "layout-kept", &[]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.set_layout(id, Some(layout(&["agent"])));
    // A round trip orders it before the client's end.
    client.list();
    let core = client.core_pid();
    let mut gone_client = client.into_process();
    kill(gone_client.id());
    let _ = gone_client.wait();

    let mut other = TestClient::hello(&dir.path, "other");
    assert!(eventually(TIMEOUT, || listed(&mut other, id).is_some_and(|info| !info.attached)));
    assert_eq!(listed(&mut other, id).and_then(|info| info.layout), Some(layout(&["agent"])));
    kill(core);
    assert!(other.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut after = TestClient::hello(&dir.path, "after");
    dir.track(after.core_pid());
    let info = listed(&mut after, id).expect("adopted");
    assert_eq!((info.layout, info.cols, info.rows), (Some(layout(&["agent"])), 0, 0));
}

#[test]
fn an_agent_session_has_no_size_and_refuses_a_resize() {
    let (mut dir, mut client) = agent_core("agent-no-size", &[]);
    let (script, record) = agent_script(&dir, "no-size", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    let ready_log = client.transcript_until(id, "is ready", ready);
    let info = listed(&mut client, id).expect("listed");
    assert_eq!((info.cols, info.rows), (0, 0));
    client.detach(id);
    client.attach_agent(id).unwrap();
    assert_eq!(client.transcript(id), ready_log, "the attach replays it");

    client.send(client::ToCore::Resize(client::Resize { session: id, cols: 80, rows: 24, cell_w: 0, cell_h: 0 }));
    let refusal = unrequested_error(&mut client, id);
    assert!(refusal.contains(&format!("session {id}")), "{refusal}");
    let info = listed(&mut client, id).expect("listed");
    assert_eq!((info.cols, info.rows), (0, 0));
    assert_eq!(methods(&record), ["initialize", "session/new"], "the agent got nothing");
}

#[test]
fn a_turn_finished_while_detached_is_all_in_the_next_replay() {
    let (mut dir, mut client) = agent_core("agent-detached-turn", &[]);
    let (mut script, _) = started(&dir.path, "detached-turn");
    script.step("expect session/prompt").step(said("started"));
    let gate = script.gate();
    script.step(said(" and finished")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has started", |log| says(log).contains(&"agent: started".to_owned()));
    client.detach(id);
    gate.open();
    assert!(eventually(TIMEOUT, || activity_of(&mut client, id) == Some(AgentActivity::Done)));

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let log = later.transcript(id);
    assert_eq!(says(&log), ["user: go", "agent: started and finished"]);
    assert_eq!(*log.turn(), end(StopReason::EndTurn));
}

#[test]
fn closing_ends_an_agent_that_ignores_the_end_of_its_input() {
    let (mut dir, mut client) = agent_core("agent-close", &[]);
    let (mut script, _) = started(&dir.path, "close");
    // Never opened: the agent reads no more of its stdin.
    let _gate = script.gate();
    let script = script.write();
    #[cfg(unix)]
    let spawn = client::SpawnAgent {
        command: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            r#"sleep 600 & exec "$0" "$1""#.into(),
            FAKE_AGENT.into(),
            script.display().to_string(),
        ],
        ..client_agent(&script)
    };
    #[cfg(windows)]
    let spawn = client_agent(&script);
    // Its own process, which its close ends rather than keeping warm
    // (OpenSpec change `agents-shared-process`, decision 7).
    let spawn = client::SpawnAgent { alone: true, ..spawn };
    let (id, pid) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    // On Linux it started a process of its own; the holder tests check a
    // Windows job's children.
    #[cfg(unix)]
    let started_child = until("the agent's child", TIMEOUT, || children_named(pid, "sleep").pop());

    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(eventually(Duration::from_secs(10), || !alive(pid)), "the agent outlived its close");
    #[cfg(unix)]
    assert!(eventually(Duration::from_secs(10), || !alive(started_child)), "its child outlived the close");
    assert!(listed(&mut client, id).is_none());
}

#[test]
fn an_agent_exit_is_reported_with_its_status_and_stderr() {
    let (mut dir, mut client) = agent_core("agent-crash", &[]);
    let (mut script, _) = started(&dir.path, "crash");
    script.step("expect session/prompt").step("stderr fatal: no model").step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();

    assert_eq!(exit_of(&mut client, id).code, Some(1));
    let states = agent_states(&client.events(id));
    match states.last() {
        Some(AgentState::Exited { code: Some(1), stderr }) => {
            assert!(stderr.trim_end().ends_with("fatal: no model"), "{stderr:?}");
        }
        other => panic!("the last agent state is {other:?}"),
    }
}
