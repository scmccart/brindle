// --- the agent's commands (OpenSpec change `agents-client-terminals`) ----

use super::*;

/// A `send` step of the agent's terminal request `id`.
fn terminal_request(id: &str, method: &str, params: Value) -> String {
    let mut params = params;
    params["sessionId"] = json!("s1");
    format!("send {}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
}

/// The response the agent recorded to its request `id`.
fn response_to(record: &Path, id: &str) -> Value {
    recorded(record)
        .into_iter()
        .find(|value| value["id"] == id && value.get("method").is_none())
        .unwrap_or_else(|| panic!("no response to {id} was recorded"))
}

/// Task 3.2: an agent offered terminals runs a command on its host, as its
/// user, with its environment and the request's, in the directory asked;
/// waits for it, reads its output back and sees it in its tool call; the
/// command is never one of the server's sessions.
#[cfg(target_os = "linux")]
#[test]
fn an_agent_runs_a_command_on_its_host_and_reads_it_back() {
    let (mut dir, mut client) = agent_core("agent-terminal", &[]);
    let work = dir.path.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let (mut script, record) = initialized(&dir.path, "terminal", "{}");
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(terminal_request(
            "t1",
            "terminal/create",
            json!({"command": "sh", "args": ["-c", "printf '%s\\n' \"$GREETING\" \"$PWD\"; exit 3"],
                "env": [{"name": "GREETING", "value": "hi"}], "cwd": work.display().to_string()}),
        ))
        .step(r#"expect-response "t1""#)
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "greet",
            "kind": "execute", "status": "in_progress",
            "content": [{"type": "terminal", "terminalId": "brindle-1"}]})))
        .step(terminal_request("t2", "terminal/wait_for_exit", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "t2""#)
        .step(terminal_request("t3", "terminal/output", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "t3""#)
        .step(terminal_request("t4", "terminal/release", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "t4""#)
        .step(terminal_request("t5", "terminal/output", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "t5""#)
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent { terminals: true, ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    let offered = recorded(&record);
    assert_eq!(offered[0]["params"]["clientCapabilities"]["terminal"], json!(true));
    client.prompt(id, "greet").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(0));

    assert_eq!(response_to(&record, "t1")["result"], json!({"terminalId": "brindle-1"}));
    assert_eq!(response_to(&record, "t2")["result"], json!({"exitCode": 3, "signal": null}));
    let read = response_to(&record, "t3")["result"].clone();
    assert_eq!(read["output"], json!(format!("hi\n{}\n", work.display())));
    assert_eq!((read["truncated"].clone(), read["exitStatus"]["exitCode"].clone()), (json!(false), json!(3)));
    assert_eq!(response_to(&record, "t4")["result"], json!({}));
    assert_eq!(response_to(&record, "t5")["error"]["code"], json!(-32602), "released");

    // Its tool call shows the command, its directory, its output and exit.
    let output = log
        .entries()
        .find_map(|(_, entry)| match entry {
            Entry::Tool { content, .. } => match content.as_slice() {
                [ToolItem::Output(output)] => Some(output.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("the tool call's output");
    assert!(output.command.as_deref().is_some_and(|command| command.starts_with("sh -c ")), "{output:?}");
    assert_eq!(output.cwd.as_deref(), Some(work.display().to_string().as_str()));
    assert_eq!(&*output.text, format!("hi\n{}\n", work.display()));
    assert_eq!(output.exit, Some(Exit::Code { code: 3 }));
    // Only the agent's session is listed.
    let sessions: Vec<SessionId> = client.list().iter().map(|info| info.session).collect();
    assert_eq!(sessions, [id]);
}

/// Task 3.2: an agent not offered terminals has `terminal/create` refused,
/// and nothing runs.
#[test]
fn an_agent_not_offered_terminals_is_refused_them() {
    let (mut dir, mut client) = agent_core("agent-no-terminal", &[]);
    let (mut script, record) = started(&dir.path, "no-terminal");
    script
        .step("expect session/prompt")
        .step(terminal_request("t1", "terminal/create", json!({"command": "true"})))
        .step(r#"expect-response "t1""#)
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    assert_eq!(recorded(&record)[0]["params"]["clientCapabilities"].get("terminal"), None);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the turn's end", ended(0));
    assert_eq!(response_to(&record, "t1")["error"]["code"], json!(-32601));
}

/// The pid a command wrote to `file`, once it has.
#[cfg(target_os = "linux")]
fn written_pid(file: &Path) -> u32 {
    until("the command's pid", limit(Duration::from_secs(10)), || {
        std::fs::read_to_string(file).ok()?.trim().parse().ok()
    })
}

/// Task 3.2, decision 5: the agent's exit ends its running command.
#[cfg(target_os = "linux")]
#[test]
fn an_agents_exit_ends_its_command() {
    let (mut dir, mut client) = agent_core("agent-terminal-exit", &[]);
    let pid_file = dir.path.join("command.pid");
    let (mut script, _) = started(&dir.path, "terminal-exit");
    script
        .step("expect session/prompt")
        .step(terminal_request(
            "t1",
            "terminal/create",
            json!({"command": "sh", "args": ["-c", format!("echo $$ > {}; exec sleep 600", pid_file.display())]}),
        ))
        .step(r#"expect-response "t1""#)
        .step(format!("wait-file {}", pid_file.display()))
        .step("exit 0");
    let spawn = client::SpawnAgent { terminals: true, ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let pid = written_pid(&pid_file);
    dir.track(pid);
    client.transcript_until(id, "has exited", |log| matches!(log.agent(), AgentState::Exited { .. }));
    assert!(gone(pid), "the command {pid} outlived its agent");
}

/// Task 3.2, decisions 5 and 6: `terminal/kill` ends a running command,
/// which the agent still holds; a ninth terminal is refused until one is
/// released.
#[cfg(target_os = "linux")]
#[test]
fn an_agent_kills_a_command_and_holds_at_most_eight() {
    let (mut dir, mut client) = agent_core("agent-terminal-kill", &[]);
    let pid_file = dir.path.join("command.pid");
    let (mut script, record) = started(&dir.path, "terminal-kill");
    script.step("expect session/prompt").step(terminal_request(
        "k1",
        "terminal/create",
        json!({"command": "sh", "args": ["-c", format!("echo $$ > {}; exec sleep 600", pid_file.display())]}),
    ));
    script
        .step(r#"expect-response "k1""#)
        .step(format!("wait-file {}", pid_file.display()))
        .step(terminal_request("k2", "terminal/kill", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "k2""#)
        .step(terminal_request("k3", "terminal/wait_for_exit", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "k3""#);
    for n in 2..=9 {
        let id = format!("c{n}");
        script
            .step(terminal_request(&id, "terminal/create", json!({"command": "true"})))
            .step(format!(r#"expect-response "{id}""#));
    }
    script
        .step(terminal_request("r1", "terminal/release", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "r1""#)
        .step(terminal_request("c10", "terminal/create", json!({"command": "true"})))
        .step(r#"expect-response "c10""#)
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent { terminals: true, ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let pid = written_pid(&pid_file);
    dir.track(pid);
    client.transcript_until(id, "has the turn's end", ended(0));

    assert_eq!(response_to(&record, "k2")["result"], json!({}));
    assert_eq!(response_to(&record, "k3")["result"], json!({"exitCode": null, "signal": null}), "killed");
    assert!(gone(pid), "the killed command {pid} still runs");
    for n in 2..=8 {
        assert_eq!(response_to(&record, &format!("c{n}"))["result"], json!({"terminalId": format!("brindle-{n}")}));
    }
    let refused = response_to(&record, "c9")["error"].clone();
    assert_eq!(refused["message"], json!("an agent holds at most 8 terminals; release one first"));
    assert_eq!(response_to(&record, "r1")["result"], json!({}));
    assert_eq!(response_to(&record, "c10")["result"], json!({"terminalId": "brindle-9"}));
}

/// Task 3.2, decision 5: a new core hangs up the command the last one ran
/// for an agent, and answers the agent's wait on it once.
#[cfg(target_os = "linux")]
#[test]
fn a_core_restart_ends_an_agents_command_and_answers_its_wait() {
    let token = "token-agent-terminal-adopt";
    let (mut dir, mut client) = agent_core("agent-terminal-adopt", &[]);
    let pid_file = dir.path.join("command.pid");
    let (mut script, record) = started(&dir.path, "terminal-adopt");
    script
        .step("expect session/prompt")
        .step(terminal_request(
            "t1",
            "terminal/create",
            json!({"command": "sh", "args": ["-c", format!("echo $$ > {}; exec sleep 600", pid_file.display())]}),
        ))
        .step(r#"expect-response "t1""#)
        .step(terminal_request("t2", "terminal/wait_for_exit", json!({"terminalId": "brindle-1"})))
        // Shown once the core has read the wait before it.
        .step(said("waiting"))
        .step(r#"expect-response "t2""#)
        .step(terminal_request("t3", "terminal/output", json!({"terminalId": "brindle-1"})))
        .step(r#"expect-response "t3""#)
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent { terminals: true, ..detached(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let pid = written_pid(&pid_file);
    dir.track(pid);
    client.transcript_until(id, "has read the wait", |log| says(log).contains(&"agent: waiting".to_owned()));
    // A round trip: the wait's checkpoint is in the holder's connection.
    listed(&mut client, id);

    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert!(gone(pid), "the command {pid} outlived the core that ran it");
    let error = response_to(&record, "t2")["error"].clone();
    assert_eq!(error["message"], json!("the terminal server restarted and ended the command"));
    assert_eq!(response_to(&record, "t3")["error"]["code"], json!(-32602));
    assert!(
        log.entries().any(|(_, entry)| matches!(entry, Entry::Notice { text, .. }
            if text == "the terminal server restarted and ended a command it ran for the agent")),
        "{:?}",
        says(&log)
    );
    let sessions: Vec<SessionId> = client.list().iter().map(|info| info.session).collect();
    assert_eq!(sessions, [id]);
}
