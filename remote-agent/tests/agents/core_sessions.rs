// 7.1–7.3: agent sessions through the core.

use super::*;

#[test]
fn an_agent_session_runs_a_turn_through_the_core() {
    let (mut dir, mut client) = agent_core("agent-turn", &[]);
    let (script, record) = agent_script(&dir, "turn", &["hello back"]);
    let (id, pid) = client.spawn_agent(client_agent(&script));
    dir.track(pid);

    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(
        *log.agent(),
        AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()), steering: false }
    );
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: hello back"]);

    // Listed at 0×0, with its activity and agent's name, in the absolute
    // directory the agent was given.
    let info = listed(&mut client, id).expect("the agent session is listed");
    assert_eq!((info.cols, info.rows, info.pid), (0, 0, pid));
    assert_eq!(
        info.agent,
        Some(AgentInfo { activity: AgentActivity::Done, name: Some("fake".into()), title: None, updated_at: None })
    );
    assert!(info.command.contains("brindle-fake-acp-agent"), "{}", info.command);
    let cwd = info.cwd.expect("a listed directory");
    assert!(Path::new(&cwd).is_absolute(), "{cwd}");
    let sent = recorded(&record);
    let method = |value: &Value| value["method"].as_str().map(str::to_owned);
    assert_eq!(
        sent.iter().filter_map(method).collect::<Vec<_>>(),
        ["initialize", "session/new", "session/prompt"]
    );
    assert_eq!(sent[1]["params"]["cwd"], json!(cwd));
    assert_eq!(sent[2]["params"]["prompt"][0]["text"], json!("hi"));

    // It has no size, and takes no terminal input.
    client.send(client::ToCore::Resize(client::Resize { session: id, cols: 80, rows: 24, cell_w: 0, cell_h: 0 }));
    let refusal = unrequested_error(&mut client, id);
    assert_eq!(refusal, format!("session {id} is an agent session, which takes no size"));
    client.input(id, b"x");
    let refusal = unrequested_error(&mut client, id);
    assert_eq!(refusal, format!("session {id} is an agent session, which takes no input"));
    // A cancel with no turn running is taken, and answered with nothing.
    client.cancel(id);
    assert_eq!(listed(&mut client, id).and_then(|info| info.agent).map(|agent| agent.activity), Some(AgentActivity::Done));
}

/// What a wait that fails shows (`support::report`): its time against its
/// limit, the messages last read, the client's view of the session, how
/// far the fake agent's script got, and the server's logs. Built here
/// rather than waited for, which would take the whole limit.
#[test]
fn a_failed_wait_reports_the_session_the_agents_script_and_the_logs() {
    let (mut dir, mut client) = agent_core("agent-wait-report", &[]);
    let (script, _) = agent_script(&dir, "report", &[]);
    let began = Began::now();
    let (id, pid) = client.spawn_agent(client_agent(&script));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);

    let report = client.wait_failure("expected a message from the core, got TimedOut", began, Some(TIMEOUT));
    assert!(report.starts_with("expected a message from the core, got TimedOut\nwaited "), "{report}");
    assert!(report.contains(&format!(" of its {TIMEOUT:?} limit, from ")), "{report}");
    let messages = report.split("--- last messages received\n").nth(1).expect(&report);
    assert!(messages.contains(" Spawned(") && messages.contains(" Transcript("), "{report}");
    assert!(
        report.contains(&format!("session {id}: agent Ready {{ name: Some(\"fake\"), version: Some(\"1.0\"), steering: false }}")),
        "{report}"
    );
    assert!(report.contains("report.received.jsonl ("), "{report}");
    assert!(report.contains(" bytes): initialize, session/new\n"), "{report}");
    assert!(report.contains("--- core.log ("), "{report}");
    assert!(report.contains(&format!("session {id}: pid {pid}")), "the core's log: {report}");
}

#[test]
fn an_agent_session_needs_a_command_and_its_commands_its_client() {
    let (_dir, mut client) = agent_core("agent-refusals", &[]);
    let refusal = client.spawn_agent_reply(client::SpawnAgent { command: " ".into(), ..client_agent(Path::new("x")) });
    match refusal {
        ToClient::Error(error) => assert_eq!(error.message, "an agent session needs a command"),
        other => panic!("expected ERROR, got {other:?}"),
    }
    let unknown = client.prompt(9, "hi").unwrap_err();
    assert_eq!(unknown.message, "no session 9");
    // A terminal session takes no agent commands.
    let (terminal, _) = client.spawn(programs::sleeps());
    let refusal = client.prompt(terminal, "hi").unwrap_err();
    assert_eq!(refusal.message, format!("session {terminal} isn't an agent session"));
}

#[test]
fn an_attach_replays_the_agent_sessions_log_and_another_client_takes_it_over() {
    let (mut dir, mut first) = agent_core("agent-replay", &[]);
    let (script, _) = agent_script(&dir, "replay", &["one", "two"]);
    let (id, pid) = first.spawn_agent(client_agent(&script));
    dir.track(pid);
    first.transcript_until(id, "is ready", ready);
    first.prompt(id, "first").unwrap();
    let live = first.transcript_until(id, "has the first turn's end", ended(1));
    first.detach(id);

    // The replay folds into the very log the live events built.
    let mut second = TestClient::hello(&dir.path, "someone-else");
    let start = second.attach_agent(id).unwrap();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(second.transcript(id), live);

    // Commands are its client's alone.
    let refusal = first.prompt(id, "mine").unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    second.prompt(id, "second").unwrap();
    let log = second.transcript_until(id, "has the second turn's end", ended(2));
    assert_eq!(says(&log), ["user: first", "agent: one", "user: second", "agent: two"]);
}

#[test]
fn clients_below_protocol_4_never_see_agent_sessions() {
    let (mut dir, mut client) = agent_core("agent-hidden", &[]);
    let (script, _) = agent_script(&dir, "hidden", &[]);
    let token = "shared";
    let mut owner = TestClient::hello(&dir.path, token);
    let spawn = client::SpawnAgent { policy: client::Policy::Detach, ..client_agent(&script) };
    let (agent, pid) = owner.spawn_agent(spawn);
    dir.track(pid);
    let live = owner.transcript_until(agent, "is ready", ready);
    let (terminal, _) = owner.spawn(client::Spawn { policy: client::Policy::Detach, ..programs::sleeps() });
    drop(owner);
    assert!(eventually(TIMEOUT, || listed(&mut client, agent).is_some_and(|info| !info.attached)));

    let three = |hello: &mut client::Hello| hello.max = 3;
    // The owner coming back on protocol 3 gets its terminal back, not its
    // agent session.
    let mut old = TestClient::hello_with(&dir.path, token, three);
    let (start, _) = old.reconnect_replay();
    assert_eq!(start.session, terminal);
    let sessions = old.list();
    let ids: Vec<SessionId> = sessions.iter().map(|info| info.session).collect();
    assert_eq!(ids, [terminal], "only the terminal session: {sessions:?}");
    assert!(sessions.iter().all(|info| info.agent.is_none()), "{sessions:?}");
    let replays: Vec<_> = already_sent(&mut old)
        .into_iter()
        .filter(|message| matches!(message, ToClient::ReplayStart(_)))
        .collect();
    assert!(replays.is_empty(), "{replays:?}");
    let refusal = old.attach(agent, 80, 24).unwrap_err();
    assert_eq!(
        refusal.message,
        format!("session {agent} is an agent session, which needs client protocol 4")
    );
    match old.spawn_agent_reply(client_agent(&script)) {
        ToClient::Error(error) => assert_eq!(error.message, "SPAWN_AGENT needs client protocol 4"),
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert_eq!(old.prompt(agent, "hi").unwrap_err().message, "AGENT_PROMPT needs client protocol 4");

    // On protocol 4 it gets its agent session back, with its log.
    let mut new = TestClient::hello(&dir.path, token);
    let (start, _) = new.reconnect_replay();
    assert_eq!(start.session, agent);
    assert_eq!(new.transcript(agent), live);
    let info = listed(&mut new, agent).expect("listed on protocol 4");
    assert_eq!(info.agent.map(|agent| agent.activity), Some(AgentActivity::Idle));
}

#[test]
fn a_new_core_adopts_an_agent_session_with_its_conversation() {
    let (mut dir, mut client) = agent_core("agent-adopt", &[]);
    let (script, record) = agent_script(&dir, "adopt", &["before", "after"]);
    let token = "token-agent-adopt";
    let spawn = client::SpawnAgent { policy: client::Policy::Detach, ..client_agent(&script) };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let before = client.transcript_until(id, "has the first turn's end", ended(1));
    // A round trip: the turn's checkpoint is in the holder's connection.
    listed(&mut client, id);

    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(client.transcript(id), before);

    // The same conversation goes on: no second `initialize`.
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn's end", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: before", "user: two", "agent: after"]);
    let methods: Vec<_> = recorded(&record)
        .iter()
        .filter_map(|value| value["method"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(methods, ["initialize", "session/new", "session/prompt", "session/prompt"]);
}

/// OpenSpec change `agents-session-title`, task 2.6: the agent names its
/// conversation mid-turn, the core is killed, and a client of the next core
/// gets the title in the replay.
#[test]
fn a_conversations_title_survives_a_core_kill() {
    let token = "token-agent-titled";
    let (mut dir, mut client) = agent_core("agent-titled", &[]);
    let (mut script, _) = started(&dir.path, "titled");
    script
        .step("expect session/prompt")
        .step(title(Some("Hello.txt\nfile creation")))
        .step(said("named"))
        .step(stop("end_turn"));
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(title_of(&log), None, "untitled until the agent names it");
    client.prompt(id, "go").unwrap();
    let before = client.transcript_until(id, "has the titled turn's end", |log| {
        title_of(log).is_some() && ended(1)(log)
    });
    assert_eq!(title_of(&before), Some("Hello.txt file creation"), "made one line");
    // A round trip: the turn's checkpoint is in the holder's connection.
    listed(&mut client, id);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let after = client.transcript(id);
    assert_eq!(title_of(&after), Some("Hello.txt file creation"));
    assert_eq!(after, before);
}

/// The context's usage, when the agent said it.
fn usage_of(log: &Transcript) -> Option<(u64, u64)> {
    log.conversation().and_then(|conversation| conversation.usage).map(|usage| (usage.used, usage.size))
}

/// OpenSpec change `agents-session-info`, task 3.3: the agent says its
/// usage twice mid-turn, the core is killed, and a client of the next core
/// gets the last usage in the replay.
#[test]
fn a_conversations_usage_reaches_the_client_and_survives_a_core_kill() {
    let token = "token-agent-usage";
    let (mut dir, mut client) = agent_core("agent-usage", &[]);
    let (mut script, _) = started(&dir.path, "usage");
    script
        .step("expect session/prompt")
        .step(usage(29754, 400000))
        .step(said("counted"))
        .step(usage(31000, 400000))
        .step(stop("end_turn"));
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(usage_of(&log), None, "none until the agent says");
    client.prompt(id, "go").unwrap();
    let before = client.transcript_until(id, "has the turn's end and its last usage", |log| {
        usage_of(log) == Some((31000, 400000)) && ended(1)(log)
    });
    listed(&mut client, id);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let after = client.transcript(id);
    assert_eq!(usage_of(&after), Some((31000, 400000)));
    assert_eq!(after, before);
}

/// OpenSpec change `agents-session-info`, task 3.3: a rename reaches an
/// agent that takes a title as `session/set_title`, a second waits for the
/// first's answer, the answer's title names the conversation, and `LIST`
/// carries it; an agent that takes none is refused with nothing sent.
#[test]
fn a_rename_reaches_the_agent_and_its_answer_titles_the_conversation() {
    let (mut dir, mut client) = agent_core("agent-rename", &[]);
    let (mut script, record) = initialized(&dir.path, "rename", TITLES);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/set_title");
    let held = script.gate();
    script.step(r#"respond {"title":"Build (1)"}"#);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "is ready", ready);
    assert!(log.conversation().is_some_and(|conversation| conversation.retitle));
    assert_eq!(
        client.set_title(id, " \n ").unwrap_err().message,
        format!("session {id}: the title is blank")
    );
    client.set_title(id, "  Build ").unwrap();
    let busy = client.set_title(id, "Other").unwrap_err();
    assert_eq!(
        busy.message,
        format!("session {id}: an earlier rename of the conversation hasn't been answered yet")
    );
    held.open();
    client.transcript_until(id, "is named by the answer", |log| title_of(log) == Some("Build (1)"));
    let renames: Vec<Value> = recorded(&record)
        .into_iter()
        .filter(|value| value["method"] == "session/set_title")
        .map(|value| value["params"].clone())
        .collect();
    assert_eq!(renames, [json!({"sessionId": "s1", "title": "Build"})]);
    let info = listed(&mut client, id).expect("listed");
    assert_eq!(info.agent.and_then(|agent| agent.title).as_deref(), Some("Build (1)"));

    let (plain, plain_record) = started(&dir.path, "no-titles");
    let (plain_id, _) = spawned(&mut client, &mut dir, detached(&plain.write()));
    let log = client.transcript_until(plain_id, "is ready", ready);
    assert!(log.conversation().is_some_and(|conversation| !conversation.retitle));
    assert_eq!(
        client.set_title(plain_id, "Build").unwrap_err().message,
        format!("session {plain_id}: the agent can't take a title")
    );
    assert!(!methods(&plain_record).iter().any(|method| method == "session/set_title"));
}

#[test]
fn a_panic_in_acp_handling_fails_only_its_session() {
    const SWITCH: &str = "BRINDLE_TEST_ACP_PANIC";
    if skip_without_switch(SWITCH) {
        return;
    }
    let marker = "acp-panic-marker";
    let (mut dir, mut client) = agent_core("agent-panic", &[(SWITCH, marker)]);
    let (script, _) = agent_script(&dir, "panic", &[]);
    // Its own process, which its close ends rather than keeping warm
    // (OpenSpec change `agents-shared-process`, decision 7).
    let (broken, broken_pid) = client.spawn_agent(client::SpawnAgent { alone: true, ..client_agent(&script) });
    dir.track(broken_pid);
    client.transcript_until(broken, "is ready", ready);

    let refusal = client.prompt(broken, &format!("say {marker}")).unwrap_err();
    assert_eq!(refusal.message, format!("session {broken}: the terminal server's ACP handling failed"));
    let failed = |log: &Transcript| {
        matches!(log.agent(), AgentState::Failed { message } if message.contains(&format!("{SWITCH} matched")))
    };
    client.transcript_until(broken, "says its handling failed", failed);
    let info = listed(&mut client, broken).expect("still listed");
    assert_eq!(info.agent.map(|agent| agent.activity), Some(AgentActivity::Error));
    // Its prompts are refused from then on, and its agent runs on.
    let refusal = client.prompt(broken, "again").unwrap_err();
    assert!(refusal.message.contains("the agent can't take prompts"), "{}", refusal.message);
    assert!(alive(broken_pid), "the agent runs until the session is closed");

    // The core runs on, and so do its other agent sessions.
    let (script, _) = agent_script(&dir, "fine", &["fine"]);
    let (fine, pid) = client.spawn_agent(client_agent(&script));
    dir.track(pid);
    client.transcript_until(fine, "is ready", ready);
    client.prompt(fine, "hi").unwrap();
    client.transcript_until(fine, "has the turn's end", ended(1));
    assert!(dir.logs().contains("ACP handling panicked"), "{}", dir.logs());

    // Closing it ends its agent.
    client.send(client::ToCore::Close(client::SessionRef { session: broken }));
    exit_of(&mut client, broken);
    assert!(gone(broken_pid), "the broken session's agent outlived its close");
}
