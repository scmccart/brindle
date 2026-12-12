// The fake ACP agent itself (task 6.2): `brindle-fake-acp-agent` run on
// short scripts with its stdin, stdout and stderr piped to the test.

use super::*;

#[test]
fn fake_agent_plays_its_script_and_records_what_it_matched() {
    let dir = TempDir::new("fake-agent");
    let mut script = AgentScript::new(&dir.path, "play");
    let record = script.record();
    script
        .step("expect initialize")
        .step(r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#)
        .step("stderr fake: initialized");
    let gate = script.gate();
    let update = r#"{"jsonrpc":"2.0", "method":"session/update","params":{"sessionId":"s1"}}"#;
    script
        .step(format!("send {update}"))
        .step("send-raw not json {")
        .step("expect session/new")
        .step(r#"respond-error -32022 "Unsupported protocol version" {"requested":1,"supported":[2]}"#)
        .step("exit 4");
    let mut agent = Agent::start(&script.write());

    let initialize = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":1}}"#;
    agent.send(initialize);
    assert_eq!(
        parsed(&agent.out()),
        json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"}}})
    );
    assert_eq!(agent.err(), "fake: initialized");
    // The stderr step is written, so the agent is at the gate: it has sent
    // nothing more, and recorded only what it matched.
    assert_eq!(agent.stdout.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(recorded(&record), vec![parsed(initialize)]);

    // Lines before the expected method are skipped, and not recorded; the
    // agent reads them only once the gate opens.
    agent.send("not json either");
    agent.send(r#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"s1"}}"#);
    let new = r#"{"jsonrpc":"2.0","id":"n1","method":"session/new","params":{"cwd":"/tmp","mcpServers":[]}}"#;
    agent.send(new);
    gate.open();

    assert_eq!(agent.out(), update, "send writes its JSON as written");
    assert_eq!(agent.out(), "not json {");
    assert_eq!(
        parsed(&agent.out()),
        json!({"jsonrpc": "2.0", "id": "n1", "error": {
            "code": -32022,
            "message": "Unsupported protocol version",
            "data": {"requested": 1, "supported": [2]},
        }})
    );
    assert_eq!(agent.status(), Some(4));
    assert_eq!(recorded(&record), vec![parsed(initialize), parsed(new)]);
    // Recorded as the lines came in.
    let text = std::fs::read_to_string(&record).expect("the record");
    assert_eq!(text, format!("{initialize}\n{new}\n"));
}

#[test]
fn fake_agent_idles_until_stdin_closes_once_its_script_runs_out() {
    let dir = TempDir::new("fake-agent-idle");
    let mut script = AgentScript::new(&dir.path, "idle");
    script.step("expect initialize").step(r#"respond {"protocolVersion":1}"#);
    let mut agent = Agent::start(&script.write());

    agent.send(r#"{"jsonrpc":"2.0","id":7,"method":"initialize","params":{}}"#);
    assert_eq!(
        parsed(&agent.out()),
        json!({"jsonrpc": "2.0", "id": 7, "result": {"protocolVersion": 1}})
    );
    // Still running, reading what comes, until its stdin closes.
    agent.send(r#"{"jsonrpc":"2.0","id":8,"method":"session/new","params":{}}"#);
    agent.close_stdin();
    assert_eq!(agent.status(), Some(0));
    assert_eq!(agent.stdout.recv_timeout(limit(TIMEOUT)), Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
fn fake_agent_fails_when_stdin_closes_before_the_expected_method() {
    let dir = TempDir::new("fake-agent-closed");
    let mut script = AgentScript::new(&dir.path, "closed");
    script.step("expect session/prompt").step("respond {}");
    let mut agent = Agent::start(&script.write());

    agent.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
    agent.close_stdin();
    assert_eq!(agent.status(), Some(3));
    assert_eq!(agent.err(), "brindle-fake-acp-agent: stdin closed before session/prompt came");
}

#[test]
fn fake_agent_refuses_a_bad_script_naming_its_line() {
    let dir = TempDir::new("fake-agent-bad");
    let mut script = AgentScript::new(&dir.path, "bad");
    script.step("expect initialize").step("sleep 5");
    let path = script.write();
    let mut agent = Agent::start(&path);

    assert_eq!(agent.status(), Some(2));
    assert_eq!(
        agent.err(),
        format!("brindle-fake-acp-agent: {}: line 2: \"sleep\" isn't a step", path.display())
    );
}

/// OpenSpec change `agents-login`, tasks 4.1 and 4.2: the arguments after
/// the script choose its `args` section, `record-env` writes the agent's
/// environment, and `respond-to` answers a request by its id.
#[test]
fn fake_agent_plays_the_section_its_arguments_name() {
    let dir = TempDir::new("fake-agent-args");
    let env_file = dir.path.join("env.txt");
    let mut script = AgentScript::new(&dir.path, "args");
    script
        .step("exit 5")
        .step("args login --device")
        .step(format!("record-env {}", env_file.display()))
        .step(r#"respond-to 3 {"loggedIn":true}"#)
        .step(r#"respond-error-to "a" -32000 "not yet""#)
        .step("exit 0");
    let path = script.write();

    let mut login = Agent::start_with(&path, &["login", "--device"], &[("LOGIN_MODE", "device")]);
    assert_eq!(parsed(&login.out()), json!({"jsonrpc": "2.0", "id": 3, "result": {"loggedIn": true}}));
    assert_eq!(
        parsed(&login.out()),
        json!({"jsonrpc": "2.0", "id": "a", "error": {"code": -32000, "message": "not yet"}})
    );
    assert_eq!(login.status(), Some(0));
    let text = std::fs::read_to_string(&env_file).expect("the recorded environment");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"LOGIN_MODE=device"), "{text}");
    // Sorted by name, not by whole line: `=` sorts after `(`, so
    // `ProgramFiles=…` comes before `ProgramFiles(x86)=…` on Windows.
    let names: Vec<&str> = lines
        .iter()
        .map(|line| line.split_once('=').map_or(*line, |(name, _)| name))
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);

    // With no arguments, the steps before the first section.
    assert_eq!(Agent::start(&path).status(), Some(5));
    // Arguments no section is for are a usage error.
    let mut other = Agent::start_with(&path, &["logout"], &[]);
    assert_eq!(other.status(), Some(2));
    assert_eq!(
        other.err(),
        format!("brindle-fake-acp-agent: {} has no args section for \"logout\"", path.display())
    );
}
