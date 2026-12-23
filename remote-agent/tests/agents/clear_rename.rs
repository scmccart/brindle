// OpenSpec change `agents-clear-rename`: a clear opens a new conversation.

use brindle_remote_protocol::holder::ToHolder;

use super::support::fake_agent::{elicit, fruit_form};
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

// --- requests open at the cut (`process R2`, `R19`) ---------------------------

/// What the agent is answered for its permission request `p1` and its form
/// `q1` when nobody will answer them.
fn both_cancelled() -> [Value; 2] {
    [
        json!({"jsonrpc": "2.0", "id": "p1", "result": {"outcome": {"outcome": "cancelled"}}}),
        json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "cancel"}}),
    ]
}

/// Adds a first turn that leaves `p1` and `q1` open.
fn asks_past_its_turn(script: &mut AgentScript) {
    script
        .step("expect session/prompt")
        .step(said("first"))
        .step(ask("p1"))
        .step(elicit("q1", fruit_form()))
        .step(stop("end_turn"));
}

/// Two requests outlive their turn, a clear cuts them, and the core is
/// killed: the agent was answered once for each, before its old session was
/// closed, and the next core has the new conversation.
#[test]
fn a_clear_answers_the_requests_it_cuts_and_the_new_conversation_outlives_the_core() {
    let token = "token-agent-clear-open-requests";
    let (mut dir, mut client) = agent_core("agent-clear-open-requests", &[]);
    let (mut script, record) = continuable(&dir.path, "clear-open-requests", CLOSES);
    asks_past_its_turn(&mut script);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s2"}"#)
        .step(r#"expect-response "p1""#)
        .step(r#"expect-response "q1""#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said_in("s2", "second"))
        .step(stop("end_turn"));
    let script = script.write();
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.clear(id, &script).unwrap();
    client.transcript_until(id, "is ready in the new conversation", ready_in("s2"));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the new conversation's turn", ended(1));
    assert_eq!(responses(&record), both_cancelled());

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the new conversation", ready_in("s2"));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    assert_eq!(notices(&log), Vec::<String>::new());
    assert_eq!(responses(&record), both_cancelled(), "answered once");
}

/// Requests the agent makes of the old conversation once the clear's
/// `session/new` is out, which no log can show any more: the core keeps the
/// lines until the answer names the new session, then answers them.
#[test]
fn requests_made_while_the_new_conversation_opens_are_answered_cancelled() {
    let token = "token-agent-clear-late-requests";
    let (mut dir, mut client) = agent_core("agent-clear-late-requests", &[]);
    let (mut script, record) = continuable(&dir.path, "clear-late-requests", RESUME_AND_LOAD);
    script
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/new")
        .step(ask("p1"))
        .step(elicit("q1", fruit_form()))
        .step(r#"respond {"sessionId":"s2"}"#)
        .step(r#"expect-response "p1""#)
        .step(r#"expect-response "q1""#)
        // Asked of the conversation it left after the cut, too.
        .step(ask("p2"))
        .step(r#"expect-response "p2""#);
    let answered = script.reached();
    script.step("expect session/prompt").step(said_in("s2", "second")).step(stop("end_turn"));
    let script = script.write();
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.clear(id, &script).unwrap();
    client.transcript_until(id, "is ready in the new conversation", ready_in("s2"));
    reaches(&answered);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the new conversation's turn", ended(1));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    assert!(permissions(&log).is_empty(), "nothing of the old conversation is shown");
    let mut answers = both_cancelled().to_vec();
    answers.push(json!({"jsonrpc": "2.0", "id": "p2", "result": {"outcome": {"outcome": "cancelled"}}}));
    assert_eq!(responses(&record), answers);

    // The next core reads the holder's tail without answering them again.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the new conversation", ready_in("s2"));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    let again = "for a session no member holds cancelled";
    assert_eq!(dir.logs().lines().filter(|line| line.contains(again)).count(), 2, "{}", dir.logs());
}

/// The same while the clear waits for a login, whose session the old
/// conversation isn't either.
#[test]
fn a_request_made_while_a_clear_waits_for_a_login_is_answered_cancelled() {
    let (mut dir, mut client) = agent_core("agent-clear-login-request", &[]);
    let (mut script, record) = offering_logins(&dir.path, "clear-login-request", RESUME_AND_LOAD, TWO_LOGINS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/new")
        .step(r#"respond-error -32000 "sign in""#)
        .step(ask("p1"))
        .step(r#"expect-response "p1""#);
    let answered = script.reached();
    let script = script.write();
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.clear(id, &script).unwrap();
    let log = client.transcript_until(id, "needs a login", |log| matches!(log.agent(), AgentState::LoginRequired { .. }));
    assert_eq!(says(&log), ["user: one", "agent: first"], "nothing is cut yet");
    reaches(&answered);
    assert_eq!(responses(&record), both_cancelled()[..1]);
}

/// The checkpoint a core at 9e0b0e06 left after a clear cut `p1` and `q1`
/// unanswered (`acp/checkpoint/adopt.rs`, `CLEARED`).
const CLEARED: &[u8] = include_bytes!("../fixtures/checkpoint/cleared-with-open-requests.bacp");

/// [`CLEARED`] for the session whose own checkpoint is `live`: this run's
/// directory, store, and place in its agent process's output.
fn cleared_like(live: &[u8]) -> Vec<u8> {
    let state = |blob: &[u8]| -> Value {
        let (_, state, _) = checkpoint_parts(blob).pop().expect("a record");
        serde_json::from_slice(&state).expect("a JSON state")
    };
    let live = state(live);
    let mut old = state(CLEARED);
    for field in ["cwd", "store", "slot", "stream", "lines", "files_home"] {
        old[field] = live[field].clone();
    }
    let old = old.to_string();
    let mut blob = b"BACP\x00\x02B\x00\x00\x00\x00".to_vec();
    blob.extend_from_slice(&(old.len() as u32).to_be_bytes());
    blob.extend_from_slice(old.as_bytes());
    blob.extend_from_slice(&[0; 4]);
    blob
}

/// An earlier core cleared a conversation with two requests open and left
/// a checkpoint that still awaited them. This core shows the new
/// conversation, not that it couldn't be restored, and answers the agent.
#[test]
fn a_conversation_an_older_core_cleared_with_requests_open_is_restored() {
    let token = "token-agent-clear-old-fault";
    let (mut dir, mut client) = agent_core("agent-clear-old-fault", &[]);
    let (mut script, record) = continuable(&dir.path, "clear-old-fault", CLOSES);
    asks_past_its_turn(&mut script);
    script.step(r#"expect-response "p1""#).step(r#"expect-response "q1""#);
    let answered = script.reached();
    script.step("expect session/prompt").step(said_in("s2", "third")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));

    // The test's core stands in for the older one, whose clear the agent
    // isn't told of.
    kill(client.core_pid());
    assert!(client.closes());
    let mut older = TestCore::connect_to(&dir);
    let live = older.hello(77).checkpoints.remove(&id).expect("the session's checkpoint");
    for message in ToHolder::checkpoint(id, &cleared_like(&live), 0) {
        older.send(message);
    }
    drop(older);
    assert_eq!(responses(&record), Vec::<Value>::new());

    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the new conversation", ready_in("s2"));
    assert_eq!(says(&log), ["user: two", "agent: second"]);
    assert_eq!(notices(&log), Vec::<String>::new());
    reaches(&answered);
    assert_eq!(responses(&record), both_cancelled());
    let logs = dir.logs();
    assert!(logs.contains("still awaited requests that a clear or a rewind had cut from its log (entries 4, 5)"), "{logs}");

    // The conversation goes on, and a further core finds nothing to repair.
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "has the next turn", ended(2));
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the whole conversation", ended(2));
    assert_eq!(says(&log), ["user: two", "agent: second", "user: three", "agent: third"]);
    assert_eq!(responses(&record), both_cancelled(), "answered once");
    assert_eq!(dir.logs().matches("still awaited requests").count(), 1);
}
