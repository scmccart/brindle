// OpenSpec change `agents-clear-rename`: a clear opens a new conversation.

use super::*;

/// What a fake agent offers to clear on its own process: both ways to
/// continue, titles, and `session/close`.
const CLOSES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"title":{},"close":{}}}"#;

/// A `send` step of a `session/update` for `session` with `update`, for a
/// conversation other than `s1`.
fn update_in(session: &str, update: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}});
    format!("send {message}")
}

fn said_in(session: &str, text: &str) -> String {
    update_in(session, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
}

/// The conversation the log is in.
fn conversation_id(log: &Transcript) -> Option<String> {
    log.conversation().map(|conversation| conversation.id.clone())
}

/// Ready in conversation `id`.
fn ready_in(id: &'static str) -> impl FnMut(&Transcript) -> bool {
    move |log| ready(log) && conversation_id(log).as_deref() == Some(id)
}

#[test]
fn a_clear_opens_a_new_conversation_on_the_same_agent_with_its_options_and_closes_the_old() {
    let (mut dir, mut client) = agent_core("agent-clear", &[]);
    let (mut script, record) = with_options(&dir.path, "clear", CLOSES);
    script
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/prompt")
        .step(title(Some("First things")))
        .step(said("first"))
        .step(stop("end_turn"))
        // The clear: a second conversation on this connection, the
        // model set again, then the old one closed.
        .step("expect session/new")
        .step(format!("respond {}", json!({"sessionId": "s2", "modes": modes_in("default"), "configOptions": config_options("opus")})))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said_in("s2", "second"))
        .step(stop("end_turn"));
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.set_option(id, "model", choice("sonnet")).unwrap();
    client.transcript_until(id, "has the model set", |log| current(log, "model").as_deref() == Some("sonnet"));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    assert_eq!(listed(&mut client, id).and_then(|info| info.agent).and_then(|agent| agent.title).as_deref(), Some("First things"));

    client.clear(id, &script.write()).unwrap();
    let log = client.transcript_until(id, "is ready in the new conversation", |log| {
        ready_in("s2")(log) && current(log, "model").as_deref() == Some("sonnet")
    });
    assert!(says(&log).is_empty(), "{:?}", says(&log));
    assert_eq!(log.conversation().and_then(|conversation| conversation.title.clone()), None);
    let info = listed(&mut client, id).expect("listed");
    assert_eq!(info.pid, pid, "the same agent process");
    assert_eq!(info.agent.and_then(|agent| agent.title), None, "LIST shows the new, untitled conversation");
    assert_in_order(&client.events(id), &["cleared ", "conversation s2", "state Ready"]);

    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the new conversation's turn", ended(1));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/set_config_option", "session/prompt", "session/new",
         "session/set_config_option", "session/close", "session/prompt"]
    );
    assert_eq!(sent(&record, "session/new", 1)["params"]["cwd"], sent(&record, "session/new", 0)["params"]["cwd"]);
    assert_eq!(sent(&record, "session/set_config_option", 1)["params"]["sessionId"], json!("s2"));
    assert_eq!(sent(&record, "session/set_config_option", 1)["params"]["value"], json!("sonnet"));
    assert_eq!(sent(&record, "session/close", 0)["params"], json!({"sessionId": "s1"}));
    assert_eq!(sent(&record, "session/prompt", 1)["params"]["sessionId"], json!("s2"));
    // A client attaching later sees only the new conversation.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(says(&later.transcript(id)), ["user: two", "agent: second"]);
}

#[test]
fn a_clear_is_refused_by_name_while_the_agent_starts() {
    let (mut dir, mut client) = agent_core("agent-clear-refused", &[]);
    let (script, _, gate, at_new) = held_at_session_new(&dir, "clear-refused");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    reaches(&at_new);
    let refusal = client.clear(id, &script).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't ready to start a new conversation"));
    gate.open();
    client.transcript_until(id, "is ready", ready);
}

/// A script whose first run is ready in `s1` and answers one prompt
/// `first`, then refuses a second session; its later runs play `again`
/// (after `initialize`, answered as the first run's). Gives the script
/// and its record, which both runs append to.
fn one_session_per_process(dir: &Path, name: &str, again: &[String]) -> (PathBuf, PathBuf) {
    let (mut script, record) = initialized(dir, name, RESUME_AND_LOAD);
    let ran = dir.join(format!("{name}.ran"));
    let _ = std::fs::remove_file(&ran);
    // `initialized`'s first steps answer `initialize` on every run, so a
    // later run's `again` steps start after it; a restart that refuses
    // `initialize` writes its own script.
    script
        .step(format!("once {}", ran.display()))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/new")
        .step(r#"respond-error -32603 "only one session per process""#)
        .step("again");
    for step in again {
        script.step(step.clone());
    }
    (script.write(), record)
}

#[test]
fn an_agent_refusing_a_second_conversation_is_started_again_for_it() {
    let (mut dir, mut client) = agent_core("agent-clear-restart", &[]);
    let again = [
        "expect session/new".to_owned(),
        r#"respond {"sessionId":"s2"}"#.to_owned(),
        "expect session/prompt".to_owned(),
        said_in("s2", "second"),
        stop("end_turn"),
    ];
    let (script, record) = one_session_per_process(&dir.path, "clear-restart", &again);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));

    client.clear(id, &script).unwrap();
    client.transcript_until(id, "is ready in the new conversation", ready_in("s2"));
    let log = ready_again(&mut client, &mut dir, id);
    assert!(gone(old), "the old agent was hung up");
    assert_ne!(listed(&mut client, id).expect("listed").pid, old, "a new agent process");
    assert_eq!(
        notices(&log),
        ["fake couldn't start a second conversation (only one session per process), so Brindle restarted it"]
    );
    assert!(says(&log).is_empty(), "{:?}", says(&log));
    // No `EXIT` and no exit in the log: the session went on.
    let states = agent_states(&client.events(id));
    assert!(!states.iter().any(|state| matches!(state, AgentState::Exited { .. })), "{states:?}");
    assert!(exits_of(&mut client, id).is_empty());
    // Nothing is closed: the old conversation went with its process, and
    // the agent keeps it to continue.
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/prompt", "session/new", "initialize", "session/new"]
    );

    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the new conversation's turn", ended(1));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
}

#[test]
fn a_failed_restart_for_a_clear_leaves_the_old_conversation_to_continue() {
    let (mut dir, mut client) = agent_core("agent-clear-restart-fails", &[]);
    let ran = dir.path.join("clear-fails.ran");
    let mut script = AgentScript::new(&dir.path, "clear-fails");
    let record = script.record();
    script
        .step(format!("once {}", ran.display()))
        .step("expect initialize")
        .step(format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"fake","version":"1.0"}},"agentCapabilities":{RESUME_AND_LOAD}}}"#
        ))
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/new")
        .step(r#"respond-error -32603 "only one session per process""#)
        .step("again")
        .step("expect initialize")
        .step(r#"respond-error -32603 "broken install""#)
        .step("exit 1");
    let script = script.write();
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));

    client.clear(id, &script).unwrap();
    let log = client.transcript_until(id, "has exited", |log| matches!(log.agent(), AgentState::Exited { .. }));
    assert_eq!(says(&log), ["user: one", "agent: first"], "the log isn't cut");
    assert_eq!(conversation_id(&log).as_deref(), Some("s1"));
    assert!(
        notices(&log).iter().any(|notice| notice.ends_with("; the conversation wasn't cleared, and can be continued")),
        "{:?}",
        notices(&log)
    );
    assert!(!client.events(id).iter().any(|event| matches!(event, Event::Cleared { .. })));

    // Continue takes up the old conversation, the log kept.
    let (mut again, continued) = initialized(&dir.path, "clear-fails-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("still here"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    assert_eq!(sent(&continued, "session/resume", 0)["params"]["sessionId"], json!("s1"));
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the continued turn", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: first", "user: two", "agent: still here"]);
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/prompt", "session/new", "initialize"]
    );
}

#[test]
fn a_clear_under_way_when_the_core_is_killed_is_finished_by_the_next_core() {
    let token = "token-agent-clear-killed";
    let (mut dir, mut client) = agent_core("agent-clear-killed", &[]);
    let (mut script, record) = continuable(&dir.path, "clear-killed", CLOSES);
    script
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/new");
    let at_new = script.reached();
    let gate = script.gate();
    script
        .step(r#"respond {"sessionId":"s2"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said_in("s2", "second"))
        .step(stop("end_turn"));
    let script = script.write();
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.clear(id, &script).unwrap();
    reaches(&at_new);

    // The agent answers while no core runs; the next core reads the
    // answer from the holder and finishes the clear.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || gate.open());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "is ready in the new conversation", ready_in("s2"));
    assert!(says(&log).is_empty(), "{:?}", says(&log));
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the new conversation's turn", ended(1));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    assert_eq!(sent(&record, "session/close", 0)["params"], json!({"sessionId": "s1"}));
}
