//! Agent sessions (OpenSpec change `agents-sessions`), on Linux and
//! Windows: the fake ACP agent itself (task 6.2), `brindle-fake-acp-agent`
//! run on short scripts with its stdin, stdout and stderr piped to the
//! test; and agent sessions run through a real core and holder (tasks
//! 7.1–7.3), driven by the test client's agent helpers.

#![cfg(any(target_os = "linux", windows))]

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{self, AgentActivity, AgentInfo, ToClient};
use brindle_remote_protocol::serde_json::{self, Value, json};
use brindle_transcript::{
    AgentState, StartStage, Attachment, CompactionFacts, CompactionStatus, CompactionTrigger, Severity, AttachmentId, DiffLine, Entry, EntryId, Exit, FileChange, FileOp, HoldReason, ITEM_LIMIT, LoginKind,
    LoginMethod, OptionControl, Output, PermissionOutcome, Slot, StopReason, ToolItem, ToolKind,
    ToolStatus, TurnState,
};

use support::fake_agent::{
    AgentScript, Gate, LISTS, captured, update_of, LOAD_ONLY, NEITHER, RESUME_AND_LOAD, RESUME_ONLY, TERMINAL_LOGIN, TITLES,
    TWO_LOGINS, ask, continuable, initialized, markdown_plan, methods, named_plan, offering_logins, plan,
    plan_removed, prompts, recorded, responses, said, started, stop, title, update, usage, user_said,
};
use support::*;

/// A fake agent run on a script, its output read line by line.
struct Agent {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Receiver<String>,
    stderr: Receiver<String>,
}

/// The lines `reader` gives, sent as they come, without their line ends.
fn lines(reader: impl Read + Send + 'static) -> Receiver<String> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(reader).lines() {
            let Ok(line) = line else { break };
            let line = line.strip_suffix('\r').map(str::to_owned).unwrap_or(line);
            if send.send(line).is_err() {
                break;
            }
        }
    });
    receive
}

impl Agent {
    fn start(script: &Path) -> Self {
        Self::start_with(script, &[], &[])
    }

    /// Started with `args` after the script and `env` added to its
    /// environment.
    fn start_with(script: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(FAKE_AGENT)
            .arg(script)
            .args(args)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("starting {FAKE_AGENT}: {error}"));
        let stdin = child.stdin.take();
        let stdout = lines(child.stdout.take().expect("piped stdout"));
        let stderr = lines(child.stderr.take().expect("piped stderr"));
        Self {
            child,
            stdin,
            stdout,
            stderr,
        }
    }

    /// Writes `line` and its line end to the agent's stdin.
    fn send(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| stdin.flush())
            .expect("writing to the fake agent");
    }

    fn close_stdin(&mut self) {
        self.stdin = None;
    }

    /// The next line on stdout.
    fn out(&self) -> String {
        next(&self.stdout, "stdout")
    }

    /// The next line on stderr.
    fn err(&self) -> String {
        next(&self.stderr, "stderr")
    }

    /// Its exit status, once it has exited.
    fn status(&mut self) -> Option<i32> {
        let child = &mut self.child;
        until("the fake agent exits", TIMEOUT, || child.try_wait().ok().flatten()).code()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn next(lines: &Receiver<String>, name: &str) -> String {
    lines
        .recv_timeout(limit(TIMEOUT))
        .unwrap_or_else(|error| panic!("no line on the fake agent's {name}: {error}"))
}

fn parsed(line: &str) -> Value {
    serde_json::from_str(line).unwrap_or_else(|error| panic!("{line:?} isn't JSON: {error}"))
}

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

// 7.1–7.3: agent sessions through the core.

/// A fake agent that starts as `fake` 1.0, takes session `s1`, and answers
/// one prompt per entry of `answers` with that text and `end_turn`; then it
/// idles until its stdin closes. Gives the script and its record.
fn agent_script(dir: &TempDir, name: &str, answers: &[&str]) -> (PathBuf, PathBuf) {
    let (mut script, record) = started(&dir.path, name);
    for answer in answers {
        script.step("expect session/prompt").step(said(answer)).step(stop("end_turn"));
    }
    (script.write(), record)
}

/// A core in a fresh directory, with a connected protocol 4 client.
fn agent_core(tag: &str, env: &[(&str, &str)]) -> (TempDir, TestClient) {
    let mut dir = TempDir::new(tag);
    start_core(&dir.path, env).unwrap();
    let client = TestClient::hello(&dir.path, &format!("token-{tag}"));
    dir.track(client.core_pid());
    (dir, client)
}

/// The client capabilities `initialize` offers: terminal logins, boolean
/// session options and the newer plan forms (`agents-plans`), ACP's
/// compaction and prompt suggestions, and the AIR declaration
/// (`agents-air-extensions`, decision 1).
fn capabilities() -> Value {
    json!({
        "auth": {"terminal": true},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}},
        "plan": {},
        "_meta": {"jetbrains": {"air": {"version": 1,
            "capabilities": ["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta"]}}},
    })
}

fn ready(log: &Transcript) -> bool {
    matches!(log.agent(), AgentState::Ready { .. })
}

/// Whether `turns` turns ended with `end_turn` (counted by the agent's
/// answers, each its own entry).
fn ended(turns: usize) -> impl FnMut(&Transcript) -> bool {
    move |log| {
        matches!(log.turn(), TurnState::Ended { stop: StopReason::EndTurn })
            && says(log).iter().filter(|line| line.starts_with("agent: ")).count() == turns
    }
}

/// The log's user and agent entries, as `user: …` and `agent: …`.
fn says(log: &Transcript) -> Vec<String> {
    log.entries()
        .filter_map(|(_, entry)| match entry {
            Entry::User { text, .. } => Some(format!("user: {text}")),
            Entry::Agent { text, .. } => Some(format!("agent: {text}")),
            Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Compaction { .. } => None,
        })
        .collect()
}

/// The listed session `id`.
fn listed(client: &mut TestClient, id: SessionId) -> Option<client::SessionInfo> {
    client.list().into_iter().find(|info| info.session == id)
}

/// The next `ERROR` about `session` that answers no request (other
/// messages are skipped): its text.
fn unrequested_error(client: &mut TestClient, session: SessionId) -> String {
    loop {
        match client.recv() {
            ToClient::Error(error) if error.req.is_none() && error.session == Some(session) => {
                return error.message;
            }
            _ => {}
        }
    }
}

/// Every message already sent to `client`, read until it is quiet for a
/// moment. Only for checking that something didn't come after a request
/// whose reply did.
fn already_sent(client: &mut TestClient) -> Vec<ToClient> {
    let mut messages = Vec::new();
    while let Recv::Message(message) = client.next(Duration::ZERO) {
        messages.push(message);
    }
    messages
}

#[test]
fn an_agent_session_runs_a_turn_through_the_core() {
    let (mut dir, mut client) = agent_core("agent-turn", &[]);
    let (script, record) = agent_script(&dir, "turn", &["hello back"]);
    let (id, pid) = client.spawn_agent(client_agent(&script));
    dir.track(pid);

    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(
        *log.agent(),
        AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()) }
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
        report.contains(&format!("session {id}: agent Ready {{ name: Some(\"fake\"), version: Some(\"1.0\") }}")),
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

/// The conversation's title, when the log has one.
fn title_of(log: &Transcript) -> Option<&str> {
    log.conversation().and_then(|conversation| conversation.title.as_deref())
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
    let (broken, broken_pid) = client.spawn_agent(client_agent(&script));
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

// 7.4: a test per scenario of the `agent-sessions` spec.

/// Starts an agent session and tracks its agent's pid.
fn spawned(client: &mut TestClient, dir: &mut TempDir, spawn: client::SpawnAgent) -> (SessionId, u32) {
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    (id, pid)
}

/// A `SPAWN_AGENT` of `script` whose session outlives its client.
fn detached(script: &Path) -> client::SpawnAgent {
    client::SpawnAgent { policy: client::Policy::Detach, ..client_agent(script) }
}

fn turn_is(state: TurnState) -> impl FnMut(&Transcript) -> bool {
    move |log| *log.turn() == state
}

fn slot_is(slot: Slot) -> impl FnMut(&Transcript) -> bool {
    move |log| *log.slot() == slot
}

fn waiting(text: &str) -> Slot {
    Slot::waiting(text)
}

fn held(text: &str, reason: HoldReason) -> Slot {
    Slot::held(text, reason)
}

fn end(stop: StopReason) -> TurnState {
    TurnState::Ended { stop }
}

/// An event as a short line, for checking what came in which order.
fn shape(event: &Event) -> String {
    match event {
        Event::Added { entry, .. } => match entry {
            Entry::User { text, .. } => format!("user {text}"),
            Entry::Agent { text, .. } => format!("agent {text}"),
            Entry::Thought { text } => format!("thought {text}"),
            Entry::Relayed { text } => format!("relayed {text}"),
            Entry::Tool { call, .. } => format!("tool {call}"),
            Entry::Permission { title, .. } => format!("permission {title}"),
            Entry::Notice { text, .. } => format!("notice {text}"),
            Entry::Failure(failure) => format!("failure {}", failure.title),
            Entry::Compaction { compaction, .. } => format!("compaction {compaction}"),
        },
        Event::Appended { text, .. } => format!("appended {text}"),
        Event::Cited { citation, .. } => format!("cited {}", citation.uri),
        Event::ToolChanged { .. } => "tool changed".into(),
        Event::ToolItems { from, items, .. } => format!("tool items {from} {}", items.len()),
        Event::ToolOutput { text, .. } => format!("tool output {text}"),
        Event::Answered { outcome, .. } => format!("answered {outcome:?}"),
        Event::Queue { slot } => match slot {
            Slot::Empty => "queue empty".into(),
            Slot::Waiting { text, .. } => format!("queue waiting {text}"),
            Slot::Held { text, reason, .. } => format!("queue held {text} {reason:?}"),
        },
        Event::Turn { state } => format!("turn {state:?}"),
        Event::Agent { state } => format!("state {state:?}"),
        Event::Conversation { conversation } => format!("conversation {}", conversation.id),
        Event::Trimmed { dropped, .. } => format!("trimmed {dropped}"),
        Event::Cleared { through, listed } => format!("cleared {through}{}", if *listed { " listed" } else { "" }),
        Event::Window { from, earlier } => format!("window {from} {earlier}"),
        Event::Commands { commands } => format!(
            "commands {}",
            commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>().join(" ")
        ),
        Event::Options { options } => format!(
            "options {}",
            options.iter().map(|option| option.id.as_str()).collect::<Vec<_>>().join(" ")
        ),
        Event::Plan { plan } => format!("plan {:?} {}", plan.id, plan_progress(plan)),
        Event::PlanAppended { id, text, .. } => format!("plan appended {id:?} {text}"),
        Event::PlanRemoved { id } => format!("plan removed {id:?}"),
        Event::Revised { failure, .. } => format!("revised {} {}", failure.revision, failure.title),
        Event::Compacted { status, .. } => format!("compacted {status:?}"),
        Event::Suggested { text } => format!("suggested {text:?}"),
    }
}

/// A plan as `done/total` items completed, or `markdown` for a text.
fn plan_progress(plan: &brindle_transcript::Plan) -> String {
    match &plan.body {
        brindle_transcript::PlanBody::Items { items, .. } => {
            let done = items
                .iter()
                .filter(|item| item.status == brindle_transcript::ItemStatus::Completed)
                .count();
            format!("{done}/{}", items.len())
        }
        brindle_transcript::PlanBody::Markdown { .. } => "markdown".into(),
    }
}

/// Asserts that events starting as `wanted` come in `events` in that
/// order, others between them allowed.
fn assert_in_order(events: &[Event], wanted: &[&str]) {
    let shapes: Vec<String> = events.iter().map(shape).collect();
    let mut rest = shapes.iter();
    for want in wanted {
        assert!(
            rest.any(|shape| shape.starts_with(want)),
            "no {want:?} in order in {shapes:#?}"
        );
    }
}

/// The agent states among `events`.
fn agent_states(events: &[Event]) -> Vec<AgentState> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Agent { state } => Some(state.clone()),
            _ => None,
        })
        .collect()
}

/// The texts of the log's notices.
fn notices(log: &Transcript) -> Vec<String> {
    log.entries()
        .filter_map(|(_, entry)| match entry {
            Entry::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The log's permission requests: their ids and entries.
fn permissions(log: &Transcript) -> Vec<(u64, Entry)> {
    log.entries()
        .filter(|(_, entry)| matches!(entry, Entry::Permission { .. }))
        .map(|(id, entry)| (id.0, entry.clone()))
        .collect()
}

/// The session's `EXIT`, skipping other messages (each `TRANSCRIPT` is
/// folded as it is read).
fn exit_of(client: &mut TestClient, session: SessionId) -> client::Exit {
    loop {
        if let ToClient::Exit(exit) = client.recv()
            && exit.session == session
        {
            return exit;
        }
    }
}

fn activity_of(client: &mut TestClient, id: SessionId) -> Option<AgentActivity> {
    listed(client, id).and_then(|info| info.agent).map(|agent| agent.activity)
}

/// Waits until the agent has recorded as many prompts as `expected` has,
/// and asserts they are those. (An `OK` to a prompt can come before the
/// agent reads it.)
fn prompted(record: &Path, expected: &[&str]) {
    let got = until("the agent records its prompts", TIMEOUT, || {
        let got = prompts(record);
        (got.len() >= expected.len()).then_some(got)
    });
    assert_eq!(got, expected);
}

/// Waits until a fake agent got to a [`AgentScript::reached`] mark.
fn reaches(mark: &Path) {
    assert!(eventually(TIMEOUT, || mark.exists()), "the agent never got to {}", mark.display());
}

/// Waits until the agent has been sent `count` responses to its own
/// requests.
fn answered(record: &Path, count: usize) -> Vec<Value> {
    until("the agent is answered", TIMEOUT, || {
        let got = responses(record);
        (got.len() >= count).then_some(got)
    })
}

/// What the agent was answered for its permission request `id`.
fn outcome_sent(response: &Value, id: &str) -> Value {
    assert_eq!(response["id"], json!(id), "{response}");
    response["result"]["outcome"].clone()
}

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
    let TurnState::Failed { message } = log.turn() else { unreachable!() };
    assert!(message.contains("rate limited"), "{message}");
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
}

/// A script whose first turn waits at a gate before `ending` (its steps);
/// then it answers each later prompt with `end_turn`. Gives the script,
/// its record and the gate.
fn gated_turn(dir: &TempDir, name: &str, ending: &[String], later: usize) -> (PathBuf, PathBuf, Gate) {
    let (mut script, record) = started(&dir.path, name);
    script.step("expect session/prompt");
    let gate = script.gate();
    for step in ending {
        script.step(step.clone());
    }
    for n in 0..later {
        script.step("expect session/prompt").step(said(&format!("later {n}"))).step(stop("end_turn"));
    }
    (script.write(), record, gate)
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

/// A script whose first prompt asks permission `perm-1` and, once it is
/// answered, ends the turn with `end_turn`; later prompts as
/// [`gated_turn`]'s.
fn asks_permission(dir: &TempDir, name: &str) -> (PathBuf, PathBuf) {
    let (mut script, record) = started(&dir.path, name);
    script
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#)
        .step(said("done"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("later 0"))
        .step(stop("end_turn"));
    (script.write(), record)
}

fn blocked(log: &Transcript) -> bool {
    *log.turn() == TurnState::Blocked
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

// OpenSpec change `agents-login`, task 5.1: logging the agent in through
// the core.

/// [`TWO_LOGINS`] as the transcript carries them.
fn two_logins() -> Vec<LoginMethod> {
    vec![
        LoginMethod { id: "oauth-personal".into(), name: "Log in with Google".into(), description: None, kind: LoginKind::Agent },
        LoginMethod {
            id: "api-key".into(),
            name: "API Key".into(),
            description: Some("Use an API key".into()),
            kind: LoginKind::Agent,
        },
    ]
}

/// The agent needs a login with `message`, offering [`TWO_LOGINS`].
fn needs_login(message: &str) -> AgentState {
    AgentState::LoginRequired { message: message.into(), methods: two_logins() }
}

fn logging_in(method: &str, name: &str) -> AgentState {
    AgentState::LoggingIn { method: method.into(), name: name.into() }
}

/// The agent states from the first that needs a login on.
fn from_login(events: &[Event]) -> Vec<AgentState> {
    agent_states(events)
        .into_iter()
        .skip_while(|state| !matches!(state, AgentState::LoginRequired { .. }))
        .collect()
}

/// The `idx`th recorded message with `method`.
fn sent(record: &Path, method: &str, idx: usize) -> Value {
    recorded(record)
        .into_iter()
        .filter(|value| value["method"] == method)
        .nth(idx)
        .unwrap_or_else(|| panic!("no {method} #{idx} in {:?}", methods(record)))
}

/// A script whose agent offers [`TWO_LOGINS`] and answers `session/new`
/// with `-32000` "log in first"; the test adds the rest.
fn login_at_start(dir: &TempDir, name: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = offering_logins(&dir.path, name, NEITHER, TWO_LOGINS);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    (script, record)
}

/// Starts `script` and waits until its agent needs a login with `message`.
fn needing_login(client: &mut TestClient, dir: &mut TempDir, script: &Path, message: &str) -> (SessionId, u32) {
    let (id, pid) = spawned(client, dir, client_agent(script));
    let wanted = needs_login(message);
    client.transcript_until(id, "needs a login", |log| *log.agent() == wanted);
    (id, pid)
}

#[test]
fn login_required_by_session_new_refuses_prompts() {
    let (mut dir, mut client) = agent_core("agent-login-new", &[]);
    let (script, _) = login_at_start(&dir, "login-new");
    let (id, pid) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    let refusal = client.prompt(id, "hi").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
    assert!(alive(pid), "the session stays running");
}

#[test]
fn login_demanded_by_a_prompt_holds_the_waiting_one() {
    let (mut dir, mut client) = agent_core("agent-login-prompt", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-prompt", NEITHER, TWO_LOGINS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/prompt");
    let gate = script.gate();
    script.step(r#"respond-error -32000 "session expired""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();

    let wanted = needs_login("session expired");
    let log = client.transcript_until(id, "needs a login", |log| *log.agent() == wanted);
    assert!(matches!(log.turn(), TurnState::Failed { .. }), "{:?}", log.turn());
    assert_eq!(*log.slot(), held("two", HoldReason::LoginRequired));
    assert_in_order(&client.events(id), &["queue held two LoginRequired", "turn Failed", "state LoginRequired"]);
    let refusal = client.resend(id).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));
    client.unqueue(id).unwrap();
    assert_eq!(prompts(&record), ["one"]);
}

#[test]
fn a_login_at_the_start_sends_authenticate_then_session_new_and_takes_prompts() {
    let (mut dir, mut client) = agent_core("agent-login-start", &[]);
    let (mut script, record) = login_at_start(&dir, "login-start");
    script.step("expect authenticate");
    let gate = script.gate();
    script
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("logged in"))
        .step(stop("end_turn"));
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "oauth-personal").unwrap();
    let wanted = logging_in("oauth-personal", "Log in with Google");
    client.transcript_until(id, "is logging in", |log| *log.agent() == wanted);
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Working));
    let refusal = client.prompt(id, "too soon").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent is logging in"));
    let refusal = client.login(id, "api-key").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a login is already running"));
    gate.open();

    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("oauth-personal", "Log in with Google"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()) },
        ]
    );
    assert_in_order(&client.events(id), &["state LoggingIn", "state Starting", "conversation s1", "state Ready"]);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "session/new"]);
    let authenticate = sent(&record, "authenticate", 0);
    assert_eq!((authenticate["id"].clone(), authenticate["params"].clone()), (json!(3), json!({"methodId": "oauth-personal"})));
    assert_eq!(sent(&record, "session/new", 1)["id"], json!(4));

    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: logged in"]);
}

#[test]
fn a_failed_login_offers_the_methods_again() {
    let (mut dir, mut client) = agent_core("agent-login-failed", &[]);
    let (mut script, record) = login_at_start(&dir, "login-failed");
    script
        .step("expect authenticate")
        .step(r#"respond-error -32603 "browser login timed out""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "api-key").unwrap();
    let wanted = needs_login("browser login timed out");
    client.transcript_until(id, "needs a login again", |log| *log.agent() == wanted);
    assert_eq!(activity_of(&mut client, id), Some(AgentActivity::Error));

    client.login(id, "oauth-personal").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("api-key", "API Key"),
            needs_login("browser login timed out"),
            logging_in("oauth-personal", "Log in with Google"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()) },
        ]
    );
    let chosen: Vec<Value> = (0..2).map(|n| sent(&record, "authenticate", n)["params"]["methodId"].clone()).collect();
    assert_eq!(chosen, [json!("api-key"), json!("oauth-personal")]);
}

#[test]
fn a_cancelled_login_sends_cancel_request_and_ignores_the_late_answer() {
    let (mut dir, mut client) = agent_core("agent-login-cancel", &[]);
    let (mut script, record) = login_at_start(&dir, "login-cancel");
    // The late answer to the cancelled `authenticate` (id 3), then a
    // request of the agent's own: its answer, recorded, says the core has
    // read the late one.
    let ping = json!({"jsonrpc": "2.0", "id": "ping", "method": "_vendor/ping", "params": {}});
    script
        .step("expect authenticate")
        .step("expect $/cancel_request")
        .step("respond-to 3 {}")
        .step(format!("send {ping}"))
        .step(r#"expect-response "ping""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    client.login(id, "oauth-personal").unwrap();
    let wanted = logging_in("oauth-personal", "Log in with Google");
    client.transcript_until(id, "is logging in", |log| *log.agent() == wanted);
    client.cancel(id);
    let wanted = needs_login("log in first");
    client.transcript_until(id, "needs a login again", |log| *log.agent() == wanted);

    // The agent was told which request was cancelled, and its late `{}`
    // started nothing.
    answered(&record, 1);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "$/cancel_request"]);
    let authenticate = sent(&record, "authenticate", 0)["id"].clone();
    assert_eq!(sent(&record, "$/cancel_request", 0)["params"], json!({"requestId": authenticate}));
    assert!(sent(&record, "$/cancel_request", 0).get("id").is_none(), "a notification");
    assert_eq!(*client.transcript(id).agent(), needs_login("log in first"));

    // Choosing again is taken.
    client.login(id, "api-key").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(
        from_login(&client.events(id)),
        [
            needs_login("log in first"),
            logging_in("oauth-personal", "Log in with Google"),
            needs_login("log in first"),
            logging_in("api-key", "API Key"),
            AgentState::starting_in(StartStage::Opening),
            AgentState::Ready { name: Some("fake".into()), version: Some("1.0".into()) },
        ]
    );
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "authenticate", "$/cancel_request", "authenticate", "session/new"]
    );
}

#[test]
fn a_login_after_a_prompts_demand_carries_on_and_the_held_prompt_goes_by_a_resend() {
    let (mut dir, mut client) = agent_core("agent-login-resend", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-resend", NEITHER, TWO_LOGINS);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#).step("expect session/prompt");
    let gate = script.gate();
    script
        .step(r#"respond-error -32000 "session expired""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("sent again"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();
    let wanted = needs_login("session expired");
    client.transcript_until(id, "needs a login", |log| *log.agent() == wanted);

    client.login(id, "oauth-personal").unwrap();
    let log = client.transcript_until(id, "is ready again", ready);
    assert_in_order(&client.events(id), &["state LoginRequired", "state LoggingIn", "state Ready"]);
    // Neither prompt went again on its own, and no new session was made.
    assert_eq!(*log.slot(), held("two", HoldReason::LoginRequired));
    assert!(matches!(log.turn(), TurnState::Failed { .. }), "{:?}", log.turn());
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt", "authenticate"]);

    client.resend(id).unwrap();
    let log = client.transcript_until(id, "has the resent prompt's turn", |log| {
        says(log).contains(&"agent: sent again".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(*log.slot(), Slot::Empty);
    prompted(&record, &["one", "two"]);
    assert_eq!(sent(&record, "session/prompt", 1)["params"]["sessionId"], json!("s1"));
}

#[test]
fn a_login_for_an_unknown_method_or_while_ready_is_refused() {
    let (mut dir, mut client) = agent_core("agent-login-refused", &[]);
    let (mut script, record) = login_at_start(&dir, "login-refused");
    script.step("expect authenticate").step("respond {}").step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");

    let refusal = client.login(id, "no-such-method").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent offers no login method \"no-such-method\""));
    assert_eq!(*client.transcript(id).agent(), needs_login("log in first"));

    // The one login that went out is the next one's.
    client.login(id, "api-key").unwrap();
    client.transcript_until(id, "is ready", ready);
    assert_eq!(methods(&record), ["initialize", "session/new", "authenticate", "session/new"]);
    assert_eq!(sent(&record, "authenticate", 0)["params"]["methodId"], json!("api-key"));

    let refusal = client.login(id, "api-key").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't waiting for a login"));
    let terminal = client.list().into_iter().find(|info| info.session == id).expect("listed");
    assert_eq!(terminal.agent.map(|agent| agent.activity), Some(AgentActivity::Idle));
}

#[test]
fn the_session_list_shows_each_agents_activity() {
    let (mut dir, mut client) = agent_core("agent-activities", &[]);
    // Starting: initialize never answered.
    let mut starting = AgentScript::new(&dir.path, "starting");
    starting.step("expect initialize");
    let (starting, _) = spawned(&mut client, &mut dir, client_agent(&starting.write()));
    // A new session, ready.
    let (script, _) = agent_script(&dir, "new", &[]);
    let (new, _) = spawned(&mut client, &mut dir, client_agent(&script));
    // Waiting on a permission.
    let (script, _) = asks_permission(&dir, "blocked");
    let (blocked_id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    // A turn ended with each stop reason that tells.
    let stopped = |client: &mut TestClient, dir: &mut TempDir, reason: &str| {
        let (mut script, _) = started(&dir.path, reason);
        script.step("expect session/prompt");
        if reason == "cancelled" {
            script.step("expect session/cancel");
        }
        script.step(stop(reason));
        spawned(client, dir, client_agent(&script.write())).0
    };
    let done = stopped(&mut client, &mut dir, "end_turn");
    let refused = stopped(&mut client, &mut dir, "refusal");
    let cancelled = stopped(&mut client, &mut dir, "cancelled");

    client.transcript_until(new, "is ready", ready);
    for id in [blocked_id, done, refused, cancelled] {
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "go").unwrap();
    }
    client.transcript_until(blocked_id, "waits on the permission", blocked);
    client.transcript_until(done, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    client.transcript_until(refused, "has the turn's end", turn_is(end(StopReason::Refusal)));
    client.cancel(cancelled);
    client.transcript_until(cancelled, "has the turn's end", turn_is(end(StopReason::Cancelled)));

    for (id, activity) in [
        (starting, AgentActivity::Working),
        (new, AgentActivity::Idle),
        (blocked_id, AgentActivity::Blocked),
        (done, AgentActivity::Done),
        (refused, AgentActivity::Error),
        (cancelled, AgentActivity::Idle),
    ] {
        assert_eq!(activity_of(&mut client, id), Some(activity), "session {id}");
    }
}

#[test]
fn a_line_that_isnt_json_is_a_notice_and_the_session_carries_on() {
    let (mut dir, mut client) = agent_core("agent-not-json", &[]);
    let (mut script, _) = started(&dir.path, "not-json");
    script
        .step("expect session/prompt")
        .step("send-raw hello world")
        .step(said("still fine"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: still fine"]);
    let notices = notices(&log);
    assert!(
        notices.iter().any(|notice| notice.contains("wasn't an ACP message")),
        "{notices:?}"
    );
}

/// The name of an event's kind.
fn kind(event: &Event) -> &'static str {
    match event {
        Event::Added { .. } => "added",
        Event::Appended { .. } => "appended",
        Event::Cited { .. } => "cited",
        Event::ToolChanged { .. } => "tool_changed",
        Event::ToolItems { .. } => "tool_items",
        Event::ToolOutput { .. } => "tool_output",
        Event::Answered { .. } => "answered",
        Event::Queue { .. } => "queue",
        Event::Turn { .. } => "turn",
        Event::Agent { .. } => "agent",
        Event::Conversation { .. } => "conversation",
        Event::Trimmed { .. } => "trimmed",
        Event::Cleared { .. } => "cleared",
        Event::Window { .. } => "window",
        Event::Commands { .. } => "commands",
        Event::Options { .. } => "options",
        Event::Plan { .. } => "plan",
        Event::PlanAppended { .. } => "plan_appended",
        Event::PlanRemoved { .. } => "plan_removed",
        Event::Revised { .. } => "revised",
        Event::Compacted { .. } => "compacted",
        Event::Suggested { .. } => "suggested",
    }
}

/// Every event the client folds is decoded with `Event::from_value` and
/// must encode back to the very JSON it came as (the test client's
/// `fold`): so each is one of protocol 4's forms. This run has the
/// conversation, a turn, a queue, a permission, a cancel and an exit; the
/// trim's are in
/// [`a_log_past_16_mib_drops_its_oldest_entries`].
#[test]
fn every_event_of_a_session_decodes_as_protocol_4s() {
    let (mut dir, mut client) = agent_core("agent-decodes", &[]);
    let (mut script, _) = started(&dir.path, "decodes");
    script
        .step("expect session/prompt")
        .step(said("thinking"))
        .step(said(" aloud"))
        .step(ask("perm-1"))
        .step("expect session/cancel")
        .step(r#"expect-response "perm-1""#)
        .step(stop("cancelled"))
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_2",
                            "title": "Run tests", "kind": "execute", "status": "in_progress"})))
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call_2", "status": "failed"})))
        .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hmm"}})))
        .step("send-raw not json")
        .step("stderr fake: giving up")
        .step("exit 3");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    client.cancel(id);
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::Cancelled)));
    client.resend(id).unwrap();
    assert_eq!(exit_of(&mut client, id).code, Some(3));

    let events = client.events(id);
    let mut kinds: Vec<&str> = events.iter().map(kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(
        kinds,
        ["added", "agent", "answered", "appended", "conversation", "queue", "tool_changed", "turn"]
    );
}

/// The client's log, and a fresh attach's, after an agent said 17
/// messages of 1 MiB each in one turn.
#[test]
fn a_log_past_16_mib_drops_its_oldest_entries() {
    const MESSAGES: usize = 17;
    let (mut dir, mut client) = agent_core("agent-trim", &[]);
    let (mut script, _) = started(&dir.path, "trim");
    // Each message exactly 1 MiB, the most one entry holds
    // (`agents-event-bounds` decision 2), so each stays one entry.
    let text = |n: usize| format!("{n:02}:{}", "x".repeat(1024 * 1024 - 3));
    script.step("expect session/prompt");
    for n in 0..MESSAGES {
        // A thought between two messages makes each its own entry.
        script
            .step(said(&text(n)))
            .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));

    assert!(live.dropped() > 0, "nothing was dropped");
    assert!(live.encoded_len() <= 16 * 1024 * 1024, "{}", live.encoded_len());
    let messages: Vec<String> = says(&live).into_iter().filter(|line| line.starts_with("agent: ")).collect();
    assert!(messages.len() < MESSAGES, "{} messages kept", messages.len());
    assert_eq!(messages.last(), Some(&format!("agent: {}", text(MESSAGES - 1))), "the latest is intact");
    assert!(says(&live).iter().all(|line| line != "user: talk"), "the oldest entry went first");
    let dropped = live.dropped();
    assert!(live.entries().next().is_some_and(|(first, _)| first.0 == dropped + 1));

    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let events = later.events(id);
    assert!(
        matches!(events.first(), Some(Event::Trimmed { dropped: replayed, .. }) if *replayed == dropped),
        "the replay starts with {:?}",
        events.first().map(shape)
    );
    // A fresh attach gets the newest page (agents-log-paging): the newest
    // entries as the live copy holds them, behind a window over the rest.
    let paged = later.transcript(id);
    let window = paged.window().expect("a 1 MiB entry passes a page");
    let held: Vec<_> = paged.entries().map(|(id, entry)| (id, entry.clone())).collect();
    let newest: Vec<_> = live
        .entries()
        .filter(|(id, _)| *id >= window.from)
        .map(|(id, entry)| (id, entry.clone()))
        .collect();
    assert_eq!(held, newest);
    assert_eq!(window.earlier as usize + held.len(), live.entries().count());
    assert_eq!(paged.dropped(), dropped);
}

// 7.5: core restarts.

/// Kills the client's core, and starts another that adopts the holders;
/// gives a client of it with `token`.
fn kill_and_restart_core(dir: &mut TempDir, client: &mut TestClient, token: &str, before_start: impl FnOnce()) -> TestClient {
    kill(client.core_pid());
    assert!(client.closes());
    before_start();
    start_core(&dir.path, &[]).unwrap();
    let client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client
}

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

/// A script whose agent holds `session/new` until its gate opens, and then
/// answers one prompt: the record, the gate, and the mark the agent writes on
/// reaching `session/new`.
fn held_at_session_new(dir: &TempDir, name: &str) -> (PathBuf, PathBuf, Gate, PathBuf) {
    let mut script = AgentScript::new(&dir.path, name);
    let record = script.record();
    script
        .step("expect initialize")
        .step(r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#)
        .step("expect session/new");
    let at_new = script.reached();
    let gate = script.gate();
    script
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("Hello!"))
        .step(stop("end_turn"));
    (script.write(), record, gate, at_new)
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
    test_core.hello(7);
    gate.open();
    test_core.output_until(id, br#""n":39,"#);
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
    assert_eq!(sent(&record, "session/new", 1)["id"], json!(4), "the request ids go on");
}

// OpenSpec change `agents-session-recovery`, task 3.4: an agent that ended
// is kept for its conversation and continued (`AGENT_RESTART`, or a
// `SPAWN_AGENT` that names a conversation).

/// The notice a restart adds to the log.
const RESTARTED: &str = "the agent was started again to continue the conversation";

fn agent_exited(log: &Transcript) -> bool {
    matches!(log.agent(), AgentState::Exited { .. })
}

/// A session whose agent offers `capabilities`, answered prompt `one` with
/// `first`, and exits with status 1 once the gate opens. Gives the session
/// and the gate.
fn one_turn_then_exit(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> (SessionId, Gate) {
    let (mut script, _) = continuable(&dir.path, name, capabilities);
    script.step("expect session/prompt").step(said("first")).step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(client, dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    (id, gate)
}

/// Waits until the session's log says its agent `is` what `done` checks,
/// then asserts the session was kept: listed with activity `error` and no
/// program, and no `EXIT` came.
fn kept(client: &mut TestClient, id: SessionId, is: &str, done: impl FnMut(&Transcript) -> bool) -> Transcript {
    let log = client.transcript_until(id, is, done);
    let info = listed(client, id).expect("the ended session is still listed");
    assert_eq!(info.agent.map(|agent| agent.activity), Some(AgentActivity::Error));
    assert_eq!(info.pid, 0, "an ended session has no program");
    let exits: Vec<ToClient> = already_sent(client)
        .into_iter()
        .filter(|message| matches!(message, ToClient::Exit(exit) if exit.session == id))
        .collect();
    assert!(exits.is_empty(), "{exits:?}");
    log
}

/// A [`one_turn_then_exit`] session whose agent has exited and is kept.
fn ended_and_kept(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> SessionId {
    let (id, gate) = one_turn_then_exit(client, dir, name, capabilities);
    gate.open();
    let log = kept(client, id, "has the agent's exit", agent_exited);
    assert_eq!(log.conversation().map(|conversation| conversation.id.as_str()), Some("s1"));
    id
}

/// Waits for the continued agent to be ready, and tracks its process.
fn ready_again(client: &mut TestClient, dir: &mut TempDir, id: SessionId) -> Transcript {
    let log = client.transcript_until(id, "is ready again", ready);
    let pid = listed(client, id).expect("listed").pid;
    assert_ne!(pid, 0);
    dir.track(pid);
    log
}

#[test]
fn an_exit_is_kept_for_its_conversation_and_continued_by_resume() {
    let (mut dir, mut client) = agent_core("agent-continue-resume", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "resume", RESUME_AND_LOAD);
    let cwd = listed(&mut client, id).and_then(|info| info.cwd).expect("its directory");

    let (mut again, record) = initialized(&dir.path, "resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("second"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    // The continued agent is a child of one of the server's holders
    // (`windows-agent-continue`'s check, from the e2e case).
    let agent = listed(&mut client, id).expect("listed").pid;
    let holders = server_processes(&dir.path, "hold");
    assert!(parent(agent).is_some_and(|parent| holders.contains(&parent)), "the agent {agent}'s parent isn't a holder of {holders:?}");
    assert_in_order(&client.events(id), &[
        "state Exited",
        &format!("notice {RESTARTED}"),
        "state Starting",
        "conversation s1",
        "state Ready",
    ]);
    // The new agent was sent `initialize`, then `session/resume` for the
    // conversation in its directory, with no MCP servers; never
    // `session/new`.
    let sent = recorded(&record);
    assert_eq!(methods(&record), ["initialize", "session/resume"]);
    assert_eq!(sent[1]["params"], json!({"sessionId": "s1", "cwd": cwd, "mcpServers": []}));
    // Listed with the command it was continued with.
    let info = listed(&mut client, id).expect("listed");
    assert!(info.command.contains("resume-again.script"), "{}", info.command);
    assert_eq!(info.cwd.as_deref(), Some(cwd.as_str()));

    // Entry ids follow the log's last.
    let next = log.next_id();
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn", ended(2));
    assert_eq!(says(&log), ["user: one", "agent: first", "user: two", "agent: second"]);
    let two = log
        .entries()
        .find_map(|(entry, kept)| matches!(kept, Entry::User { text, .. } if text == "two").then_some(entry));
    assert_eq!(two, Some(next));
    assert_eq!(prompts(&record), ["two"]);
}

#[test]
fn a_load_only_agent_continues_with_its_replay_muted() {
    let (mut dir, mut client) = agent_core("agent-continue-load", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "load", LOAD_ONLY);

    let (mut again, record) = initialized(&dir.path, "load-again", LOAD_ONLY);
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(said("first"))
        .step(said(" again"))
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    // The turn once, and the notice.
    assert_eq!(says(&log), ["user: one", "agent: first"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 3 updates wasn't shown")
    );
}

/// `remote-login-environment` 4.5: a restarted agent runs with exactly the
/// environment its `AGENT_RESTART` carries; the core adds nothing, so the
/// endpoint's environment is the client's to merge. Linux, as remote
/// endpoints are (a Windows program needs more than two variables to start).
#[cfg(target_os = "linux")]
#[test]
fn a_restarted_agent_gets_exactly_the_restarts_environment() {
    let (mut dir, mut client) = agent_core("agent-continue-env", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "env", LOAD_ONLY);

    let env_file = dir.path.join("restart.env");
    let (mut again, _) = initialized(&dir.path, "env-again", LOAD_ONLY);
    again
        .step(format!("record-env {}", env_file.display()))
        .step("expect session/load")
        .step("respond {}");
    let script = again.write().display().to_string();
    let env = std::collections::BTreeMap::from([
        ("HOME".to_string(), "/x".to_string()),
        ("ONLY".to_string(), "1".to_string()),
    ]);
    client.restart_in(id, FAKE_AGENT, &[&script], env).unwrap();
    ready_again(&mut client, &mut dir, id);
    let recorded = std::fs::read_to_string(&env_file).expect("the restarted agent's environment");
    assert_eq!(recorded.lines().collect::<Vec<_>>(), ["HOME=/x", "ONLY=1"]);
}

#[test]
fn a_holder_killed_under_a_continuable_agent_leaves_it_to_continue() {
    let (mut dir, mut client) = agent_core("agent-continue-holder", &[]);
    let (script, _) = continuable(&dir.path, "holder", LOAD_ONLY);
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let holder = parent(pid).expect("the agent's holder");
    kill(holder);

    let log = kept(&mut client, id, "has lost the agent", |log| matches!(log.agent(), AgentState::Lost { .. }));
    assert_eq!(*log.agent(), AgentState::Lost { message: "its holder ended".into() });

    let (mut again, record) = initialized(&dir.path, "holder-again", LOAD_ONLY);
    again.step("expect session/load").step(said("hello")).step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 1 update wasn't shown")
    );
}

#[test]
fn a_continuing_spawn_folds_the_agents_replay_into_a_new_log() {
    let (mut dir, mut client) = agent_core("agent-continue-fresh", &[]);
    let (mut script, record) = initialized(&dir.path, "fresh", RESUME_AND_LOAD);
    script.step("expect session/load").step(user_said("hi")).step(said("hello")).step("respond {}");
    let cwd = dir.path.display().to_string();
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd: cwd.clone() }),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", ready);

    assert_eq!(
        notices(&log),
        ["this continues an earlier conversation; what follows is the agent's replay of it"]
    );
    assert_eq!(says(&log), ["user: hi", "agent: hello"]);
    let conversation = log.conversation().expect("the conversation");
    assert_eq!((conversation.id.as_str(), conversation.cwd.as_str()), ("s1", cwd.as_str()));
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(recorded(&record)[1]["params"], json!({"sessionId": "s1", "cwd": cwd, "mcpServers": []}));
    assert_eq!(listed(&mut client, id).and_then(|info| info.cwd), Some(cwd));
}

/// Continues an ended session with an agent whose script is `steps` after
/// `initialize` (offering `capabilities`): its start fails with a message
/// `failure` checks, and the session ends; the agent was sent the methods
/// `sent`, and nothing else.
fn continue_fails(tag: &str, capabilities: &str, steps: &[&str], sent: &[&str], failure: impl FnOnce(&str)) {
    let (mut dir, mut client) = agent_core(tag, &[]);
    let id = ended_and_kept(&mut client, &mut dir, tag, RESUME_AND_LOAD);
    let (mut again, record) = initialized(&dir.path, &format!("{tag}-again"), capabilities);
    for step in steps {
        again.step(*step);
    }
    client.restart(id, &again.write()).unwrap();
    exit_of(&mut client, id);
    match agent_states(&client.events(id)).last() {
        Some(AgentState::Failed { message }) => failure(message),
        other => panic!("the last agent state is {other:?}"),
    }
    assert!(listed(&mut client, id).is_none());
    assert_eq!(methods(&record), sent, "never session/new");
}

#[test]
fn a_continue_offered_neither_fails_and_ends_the_session() {
    continue_fails("agent-continue-neither", NEITHER, &[], &["initialize"], |message| {
        assert_eq!(
            message,
            "the agent can't continue conversations: it offers neither session/load nor session/resume"
        );
    });
}

#[test]
fn a_resume_error_fails_the_agent_and_ends_the_session() {
    let steps = ["expect session/resume", r#"respond-error -32603 "no such session""#];
    let sent = ["initialize", "session/resume"];
    continue_fails("agent-continue-unknown", RESUME_AND_LOAD, &steps, &sent, |message| {
        assert_eq!(message, "the agent couldn't continue the conversation: no such session");
    });
}

#[test]
fn a_turn_in_flight_is_never_sent_again_and_a_held_prompt_is_once_ready() {
    let (mut dir, mut client) = agent_core("agent-continue-held", &[]);
    let (mut script, first) = continuable(&dir.path, "held", RESUME_AND_LOAD);
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "fix it").unwrap();
    client.prompt(id, "next").unwrap();
    prompted(&first, &["fix it"]);
    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(*log.turn(), TurnState::Failed { message: "the agent exited".into() });
    assert_eq!(*log.slot(), held("next", HoldReason::AgentStopped));

    let (mut again, record) = initialized(&dir.path, "held-again", RESUME_AND_LOAD);
    again.step("expect session/resume");
    let resume = again.gate();
    again
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("done"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    // Not before the continued agent is ready.
    let refused = client.resend(id).unwrap_err();
    assert_eq!(refused.message, format!("session {id}: the agent isn't ready"));
    resume.open();
    ready_again(&mut client, &mut dir, id);
    client.resend(id).unwrap();
    let log = client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: done".to_owned()));
    assert_eq!(*log.slot(), Slot::Empty);
    prompted(&record, &["next"]);
    assert_eq!(prompts(&first), ["fix it"]);
}

#[test]
fn a_pending_permission_at_the_exit_stays_cancelled_after_a_continue() {
    let (mut dir, mut client) = agent_core("agent-continue-permission", &[]);
    let (mut script, first) = continuable(&dir.path, "permission", RESUME_AND_LOAD);
    script.step("expect session/prompt").step(ask("perm-1"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    gate.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);

    let (mut again, record) = initialized(&dir.path, "permission-again", RESUME_AND_LOAD);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    let asked = permissions(&log);
    let [(_, Entry::Permission { outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, Some(PermissionOutcome::Cancelled));
    assert!(responses(&first).is_empty() && responses(&record).is_empty());
}

#[test]
fn detaching_an_ended_session_ends_it() {
    let (mut dir, mut client) = agent_core("agent-continue-detach", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "detach", RESUME_AND_LOAD);
    client.detach(id);
    assert!(listed(&mut client, id).is_none());
}

#[test]
fn closing_an_ended_session_ends_it_with_its_exit() {
    let (mut dir, mut client) = agent_core("agent-continue-close", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "close", RESUME_AND_LOAD);
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    assert_eq!(exit_of(&mut client, id).code, Some(1));
    assert!(listed(&mut client, id).is_none());
}

#[test]
fn a_restart_is_refused_while_the_agent_runs_and_from_a_client_without_it() {
    let (mut dir, mut client) = agent_core("agent-continue-refused", &[]);
    let (mut script, _) = continuable(&dir.path, "refused", RESUME_AND_LOAD);
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    let (unused, record) = initialized(&dir.path, "refused-again", RESUME_AND_LOAD);
    let unused = unused.write();

    let refused = client.restart(id, &unused).unwrap_err();
    assert_eq!((refused.session, refused.message), (Some(id), format!("session {id}: the agent hasn't ended")));
    gate.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);
    let mut other = TestClient::hello(&dir.path, "other");
    let refused = other.restart(id, &unused).unwrap_err();
    assert_eq!((refused.session, refused.message), (Some(id), format!("session {id} isn't attached to this client")));
    let refused = client.restart_with(id, "  ", &[]).unwrap_err();
    assert_eq!(refused.message, format!("session {id}: AGENT_RESTART needs a command"));
    // Nothing was started.
    assert!(!record.exists());
    assert!(listed(&mut client, id).is_some());
}

#[test]
fn an_unrunnable_restart_returns_the_session_to_ended_for_another_try() {
    let (mut dir, mut client) = agent_core("agent-continue-unrunnable", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "unrunnable", RESUME_AND_LOAD);
    client.restart_with(id, "brindle-no-such-agent", &[]).unwrap();
    let log = kept(&mut client, id, "has the failed start", |log| {
        matches!(log.agent(), AgentState::Exited { code: None, stderr } if !stderr.is_empty())
    });
    assert_eq!(notices(&log).last().map(String::as_str), Some(RESTARTED));

    let (mut again, record) = initialized(&dir.path, "unrunnable-again", RESUME_AND_LOAD);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    assert_eq!(methods(&record), ["initialize", "session/resume"]);
}

// OpenSpec change `agents-login`, task 5.3: terminal login methods, and a
// restart while the agent needs a login (decision 8).

/// The notice a restart while a login is needed adds.
const RESTARTED_AFTER_LOGIN: &str = "the agent is started again after its login";

fn needs_any_login(log: &Transcript) -> bool {
    matches!(log.agent(), AgentState::LoginRequired { .. })
}

/// The `EXIT`s already sent for session `id`.
fn exits_of(client: &mut TestClient, id: SessionId) -> Vec<ToClient> {
    already_sent(client)
        .into_iter()
        .filter(|message| matches!(message, ToClient::Exit(exit) if exit.session == id))
        .collect()
}

#[test]
fn initialize_advertises_terminal_logins_and_a_terminal_method_is_the_clients_to_run() {
    let (mut dir, mut client) = agent_core("agent-login-terminal", &[]);
    let (mut script, record) = offering_logins(&dir.path, "login-terminal", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let log = client.transcript_until(id, "needs a login", needs_any_login);

    // `auth.terminal` and boolean options (`agents-commands`), and no `fs`
    // or `terminal` capability.
    assert_eq!(sent(&record, "initialize", 0)["params"]["clientCapabilities"], capabilities());
    let terminal = LoginMethod {
        id: "cli-login".into(),
        name: "Log in from the terminal".into(),
        description: None,
        kind: LoginKind::Terminal {
            args: vec!["login".into()],
            env: [("LOGIN_MODE".to_owned(), "device".to_owned())].into(),
        },
    };
    let AgentState::LoginRequired { methods: offered, .. } = log.agent() else {
        panic!("{:?}", log.agent());
    };
    assert_eq!(offered.iter().map(|method| method.id.as_str()).collect::<Vec<_>>(), ["oauth-personal", "cli-login"]);
    assert_eq!(offered[1], terminal);

    let refusal = client.login(id, "cli-login").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: login method \"cli-login\" runs in a terminal, which Brindle opens"));
    assert!(needs_any_login(&client.transcript(id)));
    assert_eq!(methods(&record), ["initialize", "session/new"]);
}

#[test]
fn a_restart_while_a_login_is_needed_at_the_start_runs_a_new_agent_with_session_new() {
    let (mut dir, mut client) = agent_core("agent-login-restart-new", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-new", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "needs a login", needs_any_login);

    let (mut again, record) = offering_logins(&dir.path, "restart-new-again", NEITHER, TERMINAL_LOGIN);
    again
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("logged in"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    let info = listed(&mut client, id).expect("listed");
    assert_ne!(info.pid, old, "a new agent process");
    assert!(info.command.contains("restart-new-again.script"), "{}", info.command);
    assert!(gone(old), "the old agent was hung up");

    // No exit in the log, and no `EXIT`: the session went on.
    let events = client.events(id);
    assert_in_order(&events, &[
        "state LoginRequired",
        &format!("notice {RESTARTED_AFTER_LOGIN}"),
        "state Starting",
        "conversation s1",
        "state Ready",
    ]);
    let states = agent_states(&events);
    assert!(!states.iter().any(|state| matches!(state, AgentState::Exited { .. })), "{states:?}");
    assert!(exits_of(&mut client, id).is_empty());
    // The new agent was sent `initialize` with `auth.terminal`, then
    // `session/new`; the old one nothing more.
    assert_eq!(methods(&first), ["initialize", "session/new"]);
    assert_eq!(methods(&record), ["initialize", "session/new"]);
    assert_eq!(sent(&record, "initialize", 0)["params"]["clientCapabilities"], capabilities());

    client.prompt(id, "hi").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(says(&log), ["user: hi", "agent: logged in"]);
}

#[test]
fn a_restart_after_a_prompts_login_demand_takes_up_the_same_session_keeping_the_log() {
    let (mut dir, mut client) = agent_core("agent-login-restart-resume", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-resume", RESUME_AND_LOAD, TERMINAL_LOGIN);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let gate = script.gate();
    script.step(r#"respond-error -32000 "session expired""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.prompt(id, "two").unwrap();
    client.prompt(id, "three").unwrap();
    gate.open();
    let before = client.transcript_until(id, "needs a login", needs_any_login);
    assert_eq!(*before.slot(), held("three", HoldReason::LoginRequired));

    let (mut again, record) = initialized(&dir.path, "restart-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("third"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert!(gone(old), "the old agent was hung up");
    assert!(exits_of(&mut client, id).is_empty());

    // The same ACP session is taken up, and the log and the held prompt
    // are kept.
    assert_eq!(methods(&record), ["initialize", "session/resume"]);
    assert_eq!(sent(&record, "session/resume", 0)["params"]["sessionId"], json!("s1"));
    assert_eq!(says(&log), says(&before));
    assert_eq!(*log.slot(), held("three", HoldReason::LoginRequired));
    assert_in_order(&client.events(id), &[
        "state LoginRequired",
        &format!("notice {RESTARTED_AFTER_LOGIN}"),
        "state Starting",
        "conversation s1",
        "state Ready",
    ]);

    client.resend(id).unwrap();
    client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: third".to_owned()));
    prompted(&record, &["three"]);
    assert_eq!(prompts(&first), ["one", "two"]);
}

#[test]
fn a_close_before_the_old_agent_exits_drops_the_restart() {
    let (mut dir, mut client) = agent_core("agent-login-restart-closed", &[]);
    let (mut script, _) = offering_logins(&dir.path, "restart-closed", NEITHER, TERMINAL_LOGIN);
    script.step("expect session/new").step(r#"respond-error -32000 "log in first""#);
    // Past the demand it waits here, reading nothing: the hang-up doesn't
    // end it until the gate opens.
    let gate = script.gate();
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "needs a login", needs_any_login);

    let (again, record) = offering_logins(&dir.path, "restart-closed-again", NEITHER, TERMINAL_LOGIN);
    client.restart(id, &again.write()).unwrap();
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    gate.open();
    exit_of(&mut client, id);
    assert!(gone(old));
    assert!(listed(&mut client, id).is_none());
    assert!(!record.exists(), "no new agent was started");
    assert!(matches!(agent_states(&client.events(id)).last(), Some(AgentState::Exited { .. })));
}

// OpenSpec change `agents-log-paging`, tasks 3.2–3.4: paged replays,
// fetches and appended checkpoints.

/// Adds `count` agent messages of `size` bytes to `script`'s turn, each its
/// own entry (a thought between them), numbered so their texts differ.
fn long_reply(script: &mut AgentScript, count: usize, size: usize) {
    for n in 0..count {
        script
            .step(said(&format!("{n:03}:{}", "x".repeat(size))))
            .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
    }
}

/// Whether the log holds `count` of [`long_reply`]'s messages.
fn said_all(count: usize) -> impl FnMut(&Transcript) -> bool {
    move |log| says(log).iter().filter(|line| line.starts_with("agent: ")).count() >= count
}

/// The log's entries with their ids, to compare two copies.
fn held_entries(log: &Transcript) -> Vec<(EntryId, Entry)> {
    log.entries().map(|(id, entry)| (id, entry.clone())).collect()
}

/// The ids run from 1 with no gap.
fn assert_contiguous_from_1(log: &Transcript) {
    let ids: Vec<u64> = log.entries().map(|(id, _)| id.0).collect();
    let expected: Vec<u64> = (1..=ids.len() as u64).collect();
    assert_eq!(ids, expected);
}

const MESSAGES: usize = 64;
const MESSAGE_BYTES: usize = 64 * 1024;

/// A titled session whose one turn said [`MESSAGES`] messages of 64 KiB
/// (4 MiB), still attached; gives the session and the log its client
/// folded.
fn long_session(client: &mut TestClient, dir: &mut TempDir, name: &str) -> (SessionId, Transcript) {
    long_session_then(client, dir, name, |_| {})
}

/// [`long_session`], with `then` adding the agent's steps after its turn.
fn long_session_then(
    client: &mut TestClient,
    dir: &mut TempDir,
    name: &str,
    then: impl FnOnce(&mut AgentScript),
) -> (SessionId, Transcript) {
    let (mut script, _) = started(&dir.path, name);
    script.step("expect session/prompt").step(title(Some("Long talk")));
    long_reply(&mut script, MESSAGES, MESSAGE_BYTES);
    script.step(stop("end_turn"));
    then(&mut script);
    let (id, _) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", |log| {
        said_all(MESSAGES)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    assert!(live.window().is_none(), "the live client holds every entry");
    assert!(live.encoded_len() > 4 * 1024 * 1024, "{}", live.encoded_len());
    (id, live)
}

#[test]
fn a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back() {
    let (mut dir, mut client) = agent_core("agent-page", &[]);
    let (id, live) = long_session(&mut client, &mut dir, "page");
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let events = later.events(id);
    let page = later.transcript(id);
    let window = page.window().expect("a 4 MiB log is paged");
    assert!(events.iter().any(|event| matches!(event, Event::Window { .. })));
    assert!(page.encoded_len() <= brindle_transcript::PAGE_BYTES, "{}", page.encoded_len());
    // The state events follow the entries (an empty slot has none).
    for wanted in ["conversation", "turn", "agent"] {
        assert!(events.iter().any(|event| kind(event) == wanted), "no {wanted} in the page");
    }
    assert_eq!(title_of(&page), Some("Long talk"), "the page carries the title");
    assert_eq!(*page.turn(), end(StopReason::EndTurn));
    let newest: Vec<_> = held_entries(&live).into_iter().filter(|(id, _)| *id >= window.from).collect();
    assert_eq!(held_entries(&page), newest);
    assert_eq!(window.earlier as usize + page.entries().count(), live.entries().count());

    // Fetched back to the start, a page at a time, it is the live log.
    let whole = later.fetch_to_start(id);
    assert!(whole.window().is_none());
    assert_eq!(held_entries(&whole), held_entries(&live));
    assert_contiguous_from_1(&whole);

    // Only the attached client may fetch, and only from an agent session.
    let refusal = client.fetch(id, 5, 1024).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    let (terminal, _) = later.spawn(client::Spawn { policy: client::Policy::Detach, ..programs::sleeps() });
    let refusal = later.fetch(terminal, 5, 1024).unwrap_err();
    assert_eq!(refusal.message, format!("session {terminal} isn't an agent session"));
    later.send(client::ToCore::Close(client::SessionRef { session: terminal }));

    // A smaller page when asked for one.
    later.detach(id);
    let mut small = TestClient::hello(&dir.path, "small");
    small.attach_agent_paged(id, Some(16_384)).unwrap();
    let small_page = small.transcript(id);
    assert!(small_page.encoded_len() <= 16_384, "{}", small_page.encoded_len());
    assert!(small_page.entries().count() < page.entries().count());
}

#[test]
fn a_short_sessions_replay_is_its_whole_log() {
    let (mut dir, mut client) = agent_core("agent-page-short", &[]);
    let (mut script, _) = started(&dir.path, "short");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let live = client.transcript_until(id, "has the turn", ended(1));
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert!(later.events(id).iter().all(|event| !matches!(event, Event::Window { .. })));
    assert_eq!(later.transcript(id), live);
    // A fetch before its first entry is answered with nothing more.
    assert_eq!(later.fetch(id, 1, 1024).unwrap(), (Vec::new(), false));
}

#[test]
fn a_pending_permission_behind_2_mib_is_in_the_page_and_answerable() {
    let (mut dir, mut client) = agent_core("agent-page-permission", &[]);
    let (mut script, _) = started(&dir.path, "page-permission");
    script.step("expect session/prompt").step(ask("perm-1"));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    script
        .step(r#"expect-response "perm-1""#)
        .step(said("done"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply, still blocked", |log| said_all(32)(log) && blocked(log));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let page = later.transcript(id);
    let window = page.window().expect("2 MiB passes a page");
    let pending = permissions(&page);
    assert_eq!(pending.len(), 1, "the pending permission is in the page");
    let entry = pending[0].0;
    // The request named a tool call the log didn't have, which was added
    // right before it (`agents-tool-content` decision 7): the page starts
    // at that tool entry.
    assert!(matches!(page.entry(EntryId(entry - 1)), Some(Entry::Tool { .. })));
    assert_eq!(window.from, EntryId(entry - 1), "the page starts at its tool entry");
    later.answer(id, entry, Some("allow-once")).unwrap();
    let log = later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(says(&log).last().map(String::as_str), Some("agent: done"));
}

#[test]
fn a_tool_call_finished_outside_the_page_is_fetched_as_it_stands_now() {
    let (mut dir, mut client) = agent_core("agent-page-tool", &[]);
    let (mut script, _) = started(&dir.path, "page-tool");
    script.step("expect session/prompt").step(update(json!({"sessionUpdate": "tool_call",
        "toolCallId": "c1", "title": "Run", "kind": "execute", "status": "in_progress"})));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    let gate = script.gate();
    script
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply", said_all(32));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let tool_in = |log: &Transcript| {
        log.entries().find_map(|(_, entry)| match entry {
            Entry::Tool { status, .. } => Some(*status),
            _ => None,
        })
    };
    assert_eq!(tool_in(&later.transcript(id)), None, "the tool call is before the page");
    gate.open();
    later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let whole = later.fetch_to_start(id);
    assert_eq!(tool_in(&whole), Some(ToolStatus::Completed));
    assert_contiguous_from_1(&whole);
}

#[test]
fn an_ended_agents_session_is_fetched_from_before_and_after_it_is_continued() {
    let (mut dir, mut client) = agent_core("agent-page-ended", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "page-ended", RESUME_AND_LOAD);
    let (events, more) = client.fetch(id, 2, 1024).unwrap();
    assert!(!more);
    assert!(matches!(events.as_slice(), [Event::Added { entry: Entry::User { text, .. }, .. }] if text == "one"));

    let (mut again, _) = initialized(&dir.path, "page-ended-again", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    let (events, more) = client.fetch(id, 2, 1024).unwrap();
    assert!(!more);
    assert_eq!(events.len(), 1);
}

#[test]
fn appended_checkpoints_survive_a_core_kill_and_fetch_back_to_the_same_log() {
    let token = "token-agent-page-kill";
    let (mut dir, mut client) = agent_core("agent-page-kill", &[]);
    let mut prompted = None;
    let (id, _) = long_session_then(&mut client, &mut dir, "page-kill", |script| {
        script.step("expect session/prompt");
        prompted = Some(script.reached());
    });
    // The turn's end reaching the client says nothing of the holder: the
    // core may still have megabytes of checkpoints queued for it, which a
    // SIGKILL loses (design decision 10). A prompt's checkpoint and then its
    // bytes are queued behind them, and the holder handles its messages in
    // order, so once the agent has the prompt the holder stores the whole log.
    client.prompt(id, "again").unwrap();
    reaches(&prompted.expect("the script was built"));
    let live = client.transcript_until(id, "has the prompt", |log| {
        says(log).last().map(String::as_str) == Some("user: again")
    });
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    // Its owner gets it back with the newest page.
    let (start, _) = client.reconnect_replay();
    assert_eq!(start.session, id);
    assert!(client.transcript(id).window().is_some());
    let whole = client.fetch_to_start(id);
    assert_eq!(held_entries(&whole), held_entries(&live), "the same entries with the same ids");
    assert_eq!(title_of(&whole), Some("Long talk"));
}

#[test]
fn a_continued_sessions_first_checkpoint_is_whole_and_keeps_its_earlier_entries() {
    let token = "token-agent-page-continued";
    let (mut dir, mut client) = agent_core("agent-page-continued", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "continued", RESUME_AND_LOAD);
    let (mut again, _) = initialized(&dir.path, "continued-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("second"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(2));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(says(&log), ["user: one", "agent: first", "user: two", "agent: second"]);
}

#[test]
fn a_fetch_read_with_its_attach_is_refused_until_the_replay_ends() {
    let (mut dir, mut client) = agent_core("agent-page-pending", &[]);
    let (mut script, _) = started(&dir.path, "page-pending");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    let live = client.transcript_until(id, "has the turn", ended(1));
    client.detach(id);

    // The attach makes this client the session's owner, so its replay
    // waits for the new meta to reach the holder's socket, which the core
    // writes only after it has read both messages.
    let mut later = TestClient::hello(&dir.path, "later");
    let (answer, _) = later.attach_agent_and_fetch(id, 1, 1024);
    let refusal = answer.expect_err("a fetch before the replay ends");
    assert_eq!(refusal.session, Some(id));
    assert_eq!(refusal.message, format!("session {id}'s replay hasn't ended"));
    assert_eq!(later.transcript(id), live);
    assert_eq!(later.fetch(id, 1, 1024).unwrap(), (Vec::new(), false), "answered once it has");
}

/// How many bytes of `AGENT_FETCH`es
/// [`a_client_that_asks_without_reading_has_its_requests_left_unread_until_it_reads`]
/// writes at most. A core that stops taking the requests of a client over
/// its high mark takes about 1.5 MiB of them: the requests whose answers
/// fill its 1 MiB queue and the client's socket, one turn's 1 MiB read
/// budget and what the socket buffers.
#[cfg(unix)]
const UNREAD_FETCHES_CAP: usize = 4 * 1024 * 1024;

/// OpenSpec change `agents-client-request-marks` (C-6). Linux only: the
/// Windows support client's pipe writes wait until they complete, so it
/// can't tell a core that stopped reading it from a slow one.
#[cfg(unix)]
#[test]
fn a_client_that_asks_without_reading_has_its_requests_left_unread_until_it_reads() {
    let (mut dir, mut client) = agent_core("agent-unread", &[]);
    let (mut script, _) = started(&dir.path, "unread");
    script.step("expect session/prompt").step(said("hello")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn", ended(1));
    let mut other = TestClient::hello(&dir.path, "other");

    // Fetches of the whole log, written in batches and none of their
    // answers read, until the core takes no more or the cap is reached.
    // Their ids are past the support client's own.
    const FIRST: brindle_remote_protocol::RequestId = 1 << 40;
    let fetch = |req| {
        let message = client::ToCore::AgentFetch(client::AgentFetch { req, session: id, before: u64::MAX, max_bytes: 1024 });
        let mut bytes = Vec::new();
        message.encode().unwrap().write_to(&mut bytes).unwrap();
        bytes
    };
    let mut pending = Vec::new();
    let mut asked = 0u64;
    let mut written = 0usize;
    let stalled = loop {
        if pending.is_empty() {
            if written >= UNREAD_FETCHES_CAP {
                break false;
            }
            for _ in 0..1024 {
                pending.extend(fetch(FIRST + asked));
                asked += 1;
            }
        }
        let mut took = client.write_without_waiting(&pending);
        if took == 0 {
            // The socket is full. The poll that finds the other client's
            // `LIST` comes after that, so a core still reading this client
            // reads from it in the same turn, before it answers the `LIST`.
            assert!(!other.list().is_empty(), "the other client's LIST lists the session");
            took = client.write_without_waiting(&pending);
            if took == 0 {
                break true;
            }
        }
        pending.drain(..took);
        written += took;
    };
    assert!(
        stalled,
        "the core took {written} bytes of fetches ({asked} of them) from a client that read none of its answers"
    );
    // Stalled, the client is left alone; another is answered.
    assert!(!other.list().is_empty(), "the other client's LIST lists the session");

    // Read, the client is answered every fetch, in the order sent, and its
    // writes are taken again.
    let mut answered = Vec::new();
    while answered.len() < asked as usize {
        if !pending.is_empty() {
            let took = client.write_without_waiting(&pending);
            pending.drain(..took);
        }
        match client.recv() {
            ToClient::AgentPage(page) => {
                assert_eq!(page.session, id);
                if page.last.is_some() {
                    answered.push(page.req);
                }
            }
            ToClient::Error(error) => panic!("a fetch was refused: {}", error.message),
            _ => {}
        }
    }
    let expected: Vec<_> = (0..asked).map(|n| FIRST + n).collect();
    assert!(answered == expected, "{} fetches answered out of the order sent", answered.len());
    assert!(pending.is_empty(), "every fetch was written");
}

/// The records of the checkpoint the session's holder stores, read by a
/// test core that adopts it once the client's core is killed.
fn stored_records(dir: &TempDir, client: &mut TestClient, id: SessionId) -> Vec<(char, u32)> {
    checkpoint_records(&stored_blob(dir, client, id))
}

/// The checkpoint the session's holder stores, read as [`stored_records`]
/// reads it.
fn stored_blob(dir: &TempDir, client: &mut TestClient, id: SessionId) -> Vec<u8> {
    kill(client.core_pid());
    assert!(client.closes());
    let mut core = TestCore::connect_to(dir);
    let adopted = core.hello(77);
    adopted.checkpoints.get(&id).expect("the session's checkpoint").clone()
}

/// Each record of a format 2 checkpoint: its kind, its state and the
/// partial line's bytes it carries.
fn checkpoint_parts(blob: &[u8]) -> Vec<(char, Vec<u8>, Vec<u8>)> {
    fn take(len: usize, rest: &mut &[u8]) -> Vec<u8> {
        let (taken, left) = rest.split_at(len);
        *rest = left;
        taken.to_vec()
    }
    fn length(rest: &mut &[u8]) -> usize {
        u32::from_be_bytes(take(4, rest).try_into().unwrap()) as usize
    }
    let mut rest = &blob[6..];
    let mut records = Vec::new();
    while !rest.is_empty() {
        let kind = take(1, &mut rest)[0] as char;
        take(4, &mut rest);
        let len = length(&mut rest);
        let state = take(len, &mut rest);
        let len = length(&mut rest);
        records.push((kind, state, take(len, &mut rest)));
    }
    records
}

#[test]
fn checkpoints_are_appended_to_the_holders_base_and_adopted_as_one_blob() {
    let token = "token-agent-page-append";
    let (mut dir, mut client) = agent_core("agent-page-append", &[]);
    let (mut script, _) = started(&dir.path, "page-append");
    script.step("expect session/prompt");
    long_reply(&mut script, 16, MESSAGE_BYTES);
    script.step(stop("end_turn")).step("expect session/prompt");
    let second = script.reached();
    let reply = script.gate();
    script
        .step(said("short"))
        .step(stop("end_turn"))
        .step("expect session/prompt");
    let third = script.reached();
    let gate = script.gate();
    script.step(said("third")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", |log| {
        said_all(16)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    // The agent read the second prompt, so the holder has every
    // checkpoint the core queued before its bytes, the first turn's end
    // among them; the client seeing the turn end says nothing of that.
    client.prompt(id, "two").unwrap();
    reaches(&second);

    // The next core knows nothing of what the holder stores, so its first
    // checkpoint is a base of the whole 1 MiB log; the second turn's are
    // far smaller, so they are appended to it.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    reply.open();
    client.transcript_until(id, "has the second turn", |log| {
        says(log).contains(&"agent: short".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    client.prompt(id, "three").unwrap();
    // The agent read the prompt, so the holder has every checkpoint the
    // core queued before its bytes.
    reaches(&third);
    let records = stored_records(&dir, &mut client, id);
    assert_eq!(records.first(), Some(&('B', 0)), "{records:?}");
    assert!(records.len() >= 2, "no segment was appended: {records:?}");
    for (at, record) in records.iter().enumerate().skip(1) {
        assert_eq!(*record, ('S', at as u32), "{records:?}");
    }

    // The base and its segments adopt as the log they were written from.
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    assert!(client.transcript(id).window().is_some(), "a 1 MiB log is paged");
    gate.open();
    client.transcript_until(id, "has the third turn", |log| {
        says(log).contains(&"agent: third".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    let whole = client.fetch_to_start(id);
    assert_contiguous_from_1(&whole);
    let said = says(&whole);
    assert_eq!(said.len(), 1 + 16 + 4, "{said:?}");
    assert_eq!(said[0], "user: one");
    assert!(said[1..17].iter().all(|line| line.starts_with("agent: 0")), "{said:?}");
    assert_eq!(said[17..], ["user: two", "agent: short", "user: three", "agent: third"]);
}

// --- Tool content (OpenSpec change `agents-tool-content`, task 4.1) -------

/// A `tool_call` for `call` editing `/w/notes.txt` from apple to banana.
fn edit_call(call: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit notes.txt",
        "kind": "edit", "status": "in_progress",
        "content": [{"type": "diff", "path": "/w/notes.txt",
            "oldText": "first\nan apple a day\nlast\n", "newText": "first\nan banana a day\nlast\n"}]}))
}

/// A `tool_call` for `call` running a command in terminal `t1`, as Codex
/// sends one: a `[terminal]` item and `_meta.terminal_info`.
fn run_call(call: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Run", "kind": "execute",
        "status": "in_progress", "content": [{"type": "terminal", "terminalId": "t1"}],
        "_meta": {"terminal_info": {"terminal_id": "t1", "cwd": "/w"}}}))
}

/// A piece of terminal `t1`'s output, in Codex's `_meta`.
fn output_piece(call: &str, data: &str) -> String {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
        "_meta": {"terminal_output_delta": {"terminal_id": "t1", "data": data}}}))
}

/// Terminal `t1`'s exit with `code`, and its call completed.
fn output_exit(call: &str, code: i32) -> String {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed",
        "_meta": {"terminal_exit": {"terminal_id": "t1", "exit_code": code, "signal": null}}}))
}

/// The content of the log's first tool entry.
fn tool_content(log: &Transcript) -> Vec<ToolItem> {
    log.entries()
        .find_map(|(_, entry)| match entry {
            Entry::Tool { content, .. } => Some(content.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The first tool entry's output: its text and exit.
fn output_of(log: &Transcript) -> Option<(String, Option<Exit>)> {
    tool_content(log).into_iter().find_map(|item| match item {
        ToolItem::Output(output) => Some((output.text.to_string(), output.exit)),
        ToolItem::Text { .. } | ToolItem::Diff(_) => None,
    })
}

const NOTES_EDIT: [&str; 4] = [" first", "-an apple a day", "+an banana a day", " last"];

fn diff_lines(content: &[ToolItem]) -> Vec<String> {
    content
        .iter()
        .flat_map(|item| match item {
            ToolItem::Diff(change) => change.hunks.iter().flat_map(|hunk| &hunk.lines).collect(),
            ToolItem::Text { .. } | ToolItem::Output(_) => Vec::new(),
        })
        .map(|line| match line {
            DiffLine::Context(text) => format!(" {text}"),
            DiffLine::Removed(text) => format!("-{text}"),
            DiffLine::Added(text) => format!("+{text}"),
        })
        .collect()
}

#[test]
fn a_diff_reaches_an_attached_client_as_tool_items_and_a_detached_ones_replay() {
    let (mut dir, mut client) = agent_core("agent-tool-diff", &[]);
    let (mut script, _) = started(&dir.path, "tool-diff");
    script.step("expect session/prompt").step(edit_call("c1")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "edit").unwrap();
    let live = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert!(client.events(id).iter().any(|event| matches!(event, Event::ToolItems { .. })));
    let content = tool_content(&live);
    assert!(
        matches!(&content[..], [ToolItem::Diff(FileChange { op: FileOp::Modify, path, .. })] if path == "/w/notes.txt"),
        "{content:?}"
    );
    assert_eq!(diff_lines(&content), NOTES_EDIT);
    // Detached, the session replays the same content on attach.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(held_entries(&later.transcript(id)), held_entries(&live));
}

#[test]
fn output_streamed_in_meta_pieces_arrives_piece_by_piece_and_ends_with_its_exit() {
    let (mut dir, mut client) = agent_core("agent-tool-output", &[]);
    let (mut script, _) = started(&dir.path, "tool-output");
    script
        .step("expect session/prompt")
        .step(run_call("c1"))
        .step(output_piece("c1", "one\n\u{1b}[3"));
    let gate = script.gate();
    script
        .step(output_piece("c1", "1mtwo\u{1b}[0m\n"))
        .step(output_exit("c1", 0))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "run").unwrap();
    let first = client.transcript_until(id, "has the first piece", |log| {
        output_of(log).is_some_and(|(text, _)| text == "one\n")
    });
    assert_eq!(output_of(&first), Some(("one\n".into(), None)), "the escape is held back");
    gate.open();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(
        tool_content(&log),
        [ToolItem::Output(Output {
            cwd: Some("/w".into()),
            text: "one\ntwo\n".into(),
            exit: Some(Exit::Code { code: 0 }),
            ..Output::default()
        })]
    );
    let outputs = client
        .events(id)
        .iter()
        .filter(|event| matches!(event, Event::ToolOutput { .. }))
        .count();
    assert!(outputs >= 2, "{outputs}");
}

#[test]
fn output_of_200_kib_leaves_the_clients_fold_and_the_servers_log_equal() {
    let (mut dir, mut client) = agent_core("agent-tool-200k", &[]);
    let (mut script, _) = started(&dir.path, "tool-200k");
    script.step("expect session/prompt").step(run_call("c1"));
    let line = format!("{}\n", "o".repeat(1023));
    for _ in 0..200 {
        script.step(output_piece("c1", &line));
    }
    script.step(output_exit("c1", 3)).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "flood").unwrap();
    let live = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let Some(ToolItem::Output(output)) = tool_content(&live).pop() else {
        panic!("no output");
    };
    assert_eq!(output.exit, Some(Exit::Code { code: 3 }));
    assert!(output.text.len() <= ITEM_LIMIT, "{}", output.text.len());
    assert!(output.omitted > 0, "the rest is counted");
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(held_entries(&later.fetch_to_start(id)), held_entries(&live));
}

#[test]
fn a_paged_attach_waiting_on_a_permission_holds_its_tool_call_from_pages_back() {
    let (mut dir, mut client) = agent_core("agent-tool-page-permission", &[]);
    let (mut script, _) = started(&dir.path, "tool-page-permission");
    script.step("expect session/prompt").step(edit_call("call_1"));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    script
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#)
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply, blocked", |log| said_all(32)(log) && blocked(log));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let page = later.transcript(id);
    let window = page.window().expect("2 MiB passes a page");
    // The tool entry is the log's second, before the 2 MiB reply.
    assert_eq!(window.from, EntryId(2), "the page starts at the tool entry");
    assert_eq!(diff_lines(&tool_content(&page)), NOTES_EDIT);
    let (entry, _) = permissions(&page)[0];
    later.answer(id, entry, Some("allow-once")).unwrap();
    later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
}

#[test]
fn a_fetch_returns_a_tool_entry_with_output_appended_after_the_page_was_sent() {
    let (mut dir, mut client) = agent_core("agent-tool-page-output", &[]);
    let (mut script, _) = started(&dir.path, "tool-page-output");
    script
        .step("expect session/prompt")
        .step(run_call("c1"))
        .step(output_piece("c1", "before\n"));
    long_reply(&mut script, 32, MESSAGE_BYTES);
    let gate = script.gate();
    script
        .step(output_piece("c1", "after\n"))
        .step(output_exit("c1", 0))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "has the reply", said_all(32));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(output_of(&later.transcript(id)), None, "the tool call is before the page");
    gate.open();
    later.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let whole = later.fetch_to_start(id);
    assert_eq!(output_of(&whole), Some(("before\nafter\n".into(), Some(Exit::Code { code: 0 }))));
    assert_contiguous_from_1(&whole);
}

// --- Restarts (task 4.2) --------------------------------------------------

#[test]
fn output_streamed_across_a_core_kill_ends_as_an_uninterrupted_runs() {
    let token = "token-agent-tool-kill";
    let (mut dir, mut client) = agent_core("agent-tool-kill", &[]);
    let (mut script, _) = started(&dir.path, "tool-kill");
    script.step("expect session/prompt").step(run_call("call_1"));
    let mut expected = String::new();
    for n in 0..40 {
        script.step(output_piece("call_1", &format!("line {n}\n")));
        expected.push_str(&format!("line {n}\n"));
    }
    // The last piece before the kill ends inside an escape sequence and a
    // line, which the checkpoint's filter state carries over.
    script
        .step(output_piece("call_1", "half \u{1b}[3"))
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#);
    let answered = script.reached();
    let gate = script.gate();
    script.step(output_piece("call_1", "1mred\u{1b}[0m\n"));
    expected.push_str("half red\n");
    for n in 40..60 {
        script.step(output_piece("call_1", &format!("line {n}\n")));
        expected.push_str(&format!("line {n}\n"));
    }
    script.step(output_exit("call_1", 0)).step(stop("end_turn"));
    let finished = script.reached();
    let (id, pid) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    let (entry, _) = permissions(&log)[0];
    // The core queues a checkpoint before the answer's bytes, so once the
    // agent has the answer the holder has the output so far.
    client.answer(id, entry, Some("allow-once")).unwrap();
    reaches(&answered);
    // The core is killed (in `stored_records`) with the output so far in
    // a base and appended segments.
    let records = stored_records(&dir, &mut client, id);
    assert_eq!(records.first(), Some(&('B', 0)), "{records:?}");
    assert!(records.len() >= 2, "no segment was appended: {records:?}");

    // The agent finishes while no core runs; the next one adopts it.
    gate.open();
    reaches(&finished);
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(output_of(&log), Some((expected, Some(Exit::Code { code: 0 }))));
}

// --- choosing and listing (OpenSpec change `agents-session-list`, 3.1) ---

fn choosing(log: &Transcript) -> bool {
    matches!(log.agent(), AgentState::Choosing { .. })
}

/// A `SPAWN_AGENT` of `script` that chooses, working in `cwd`.
fn chooser(script: &Path, cwd: &str) -> client::SpawnAgent {
    client::SpawnAgent {
        cwd: Some(cwd.to_owned()),
        start: Some(client::SpawnStart::Choose),
        ..client_agent(script)
    }
}

/// A `respond` step answering `session/list` with `sessions` and `next`.
fn list_answer(sessions: Value, next: Option<&str>) -> String {
    let mut result = json!({ "sessions": sessions });
    if let Some(next) = next {
        result["nextCursor"] = json!(next);
    }
    format!("respond {result}")
}

fn conversation_ids(listed: &client::AgentConversations) -> Vec<&str> {
    listed.conversations.iter().map(|conversation| conversation.id.as_str()).collect()
}

#[test]
fn a_chooser_lists_pages_and_continues_a_conversation_in_the_same_agent() {
    let (mut dir, mut client) = agent_core("agent-choose-list", &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = initialized(&dir.path, "chooser", LISTS);
    script
        .step("expect session/list")
        .step(list_answer(
            json!([
                {"sessionId": "c1", "cwd": cwd, "title": "First", "updatedAt": "2026-11-26T18:05:00Z"},
                {"sessionId": "elsewhere", "cwd": "/not/here"}
            ]),
            Some("p2"),
        ))
        .step("expect session/list")
        .step(list_answer(json!([{"sessionId": "c2", "cwd": cwd}]), None))
        .step("expect session/load")
        .step(said("welcome back"))
        .step("respond {}");
    let (id, pid) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    let log = client.transcript_until(id, "is choosing", choosing);
    assert_eq!(*log.agent(), AgentState::Choosing { message: None });
    assert!(log.conversation().is_none());

    let first = client.list_conversations(id, None).unwrap();
    assert_eq!(conversation_ids(&first), ["c1"]);
    assert_eq!(first.conversations[0].title.as_deref(), Some("First"));
    assert_eq!(first.conversations[0].updated.as_deref(), Some("2026-11-26T18:05:00Z"));
    assert_eq!(first.next.as_deref(), Some("p2"));
    let second = client.list_conversations(id, first.next.as_deref()).unwrap();
    assert_eq!(conversation_ids(&second), ["c2"]);
    assert_eq!(second.next, None);

    client.choose(id, Some("c1")).unwrap();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(log.conversation().map(|conversation| conversation.id.as_str()), Some("c1"));
    let sent = recorded(&record);
    assert_eq!(methods(&record), ["initialize", "session/list", "session/list", "session/load"]);
    assert_eq!(sent[1]["params"], json!({"cwd": cwd}));
    assert_eq!(sent[2]["params"], json!({"cwd": cwd, "cursor": "p2"}));
    assert_eq!(sent[3]["params"], json!({"sessionId": "c1", "cwd": cwd, "mcpServers": []}));
    // One agent, listed as the session's, all along.
    assert_eq!(listed(&mut client, id).map(|info| info.pid), Some(pid));
}

#[test]
fn a_choice_of_none_starts_a_new_conversation_and_a_ready_agent_lists_too() {
    let (mut dir, mut client) = agent_core("agent-choose-new", &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = initialized(&dir.path, "new", LISTS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/list")
        .step(list_answer(json!([{"sessionId": "s1", "cwd": cwd}]), None));
    let (id, _) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    client.transcript_until(id, "is choosing", choosing);
    client.choose(id, None).unwrap();
    client.transcript_until(id, "is ready", ready);
    let listed = client.list_conversations(id, None).unwrap();
    assert_eq!(conversation_ids(&listed), ["s1"]);
    assert_eq!(methods(&record), ["initialize", "session/new", "session/list"]);
    let refusal = client.choose(id, Some("s1")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't choosing"));
}

#[test]
fn a_list_is_refused_with_its_reason() {
    let (mut dir, mut client) = agent_core("agent-list-refused", &[]);
    let cwd = dir.path.display().to_string();
    // An agent that offers no list.
    let (script, _) = initialized(&dir.path, "unlisted", RESUME_AND_LOAD);
    let (id, _) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    client.transcript_until(id, "is choosing", choosing);
    let refusal = client.list_conversations(id, None).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent can't list conversations"));

    // A second list while one is out, then the agent's own error.
    let (mut script, _) = initialized(&dir.path, "busy", LISTS);
    script.step("expect session/list");
    let gate = script.gate();
    script.step(r#"respond-error -32603 "index unavailable""#);
    let (busy, _) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    client.transcript_until(busy, "is choosing", choosing);
    let req = 9_000;
    client.send(client::ToCore::AgentList(client::AgentList { req, session: busy, cursor: None }));
    let refusal = client.list_conversations(busy, None).unwrap_err();
    assert_eq!(refusal.message, format!("session {busy}: a list of conversations is already being answered"));
    gate.open();
    match client.reply(req) {
        ToClient::Error(error) => assert_eq!(
            error.message,
            format!("session {busy}: the agent couldn't list its conversations: index unavailable")
        ),
        other => panic!("expected the list's ERROR, got {other:?}"),
    }
    // A choosing agent is still choosing.
    assert!(choosing(&client.transcript_until(busy, "is choosing", choosing)));
}

#[test]
fn a_chooser_closed_without_a_choice_leaves_no_session() {
    let (mut dir, mut client) = agent_core("agent-choose-close", &[]);
    let cwd = dir.path.display().to_string();
    let (script, record) = initialized(&dir.path, "closed", LISTS);
    let (id, pid) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    client.transcript_until(id, "is choosing", choosing);
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(eventually(Duration::from_secs(10), || !alive(pid)), "the agent outlived its close");
    assert!(listed(&mut client, id).is_none());
    assert_eq!(methods(&record), ["initialize"]);
}

/// Task 3.2: the core is killed while a chooser's list is out; the next
/// core adopts it still choosing, ignores the agent's late answer (the
/// list isn't checkpointed, flag 4), lists again and carries out a choice.
#[test]
fn a_choosing_session_keeps_choosing_across_a_core_restart_and_then_chooses() {
    let tag = "agent-choose-killed";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = initialized(&dir.path, "killed", LISTS);
    script.step("expect session/list");
    let gate = script.gate();
    script
        .step(list_answer(json!([{"sessionId": "late", "cwd": cwd}]), None))
        .step("expect session/list")
        .step(list_answer(json!([{"sessionId": "c1", "cwd": cwd}]), None))
        .step("expect session/load")
        .step("respond {}");
    let spawn = client::SpawnAgent { policy: client::Policy::Detach, ..chooser(&script.write(), &cwd) };
    let (id, pid) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is choosing", choosing);
    client.send(client::ToCore::AgentList(client::AgentList { req: 9_000, session: id, cursor: None }));
    // The agent has the list, so the holder has the checkpoint before it.
    until("the agent gets session/list", TIMEOUT, || methods(&record).contains(&"session/list".to_owned()).then_some(()));

    let mut client = kill_and_restart_core(&mut dir, &mut client, &format!("token-{tag}"), || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(*client.transcript(id).agent(), AgentState::Choosing { message: None });
    gate.open();
    let listed = client.list_conversations(id, None).unwrap();
    assert_eq!(conversation_ids(&listed), ["c1"], "the late answer answered nothing");
    let sent = recorded(&record);
    assert_ne!(sent[1]["id"], sent[2]["id"], "the restored session took a new id");
    client.choose(id, Some("c1")).unwrap();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(log.conversation().map(|conversation| conversation.id.as_str()), Some("c1"));
    assert_eq!(methods(&record), ["initialize", "session/list", "session/list", "session/load"]);
}

#[test]
fn a_login_a_list_needs_returns_the_agent_to_choosing() {
    let (mut dir, mut client) = agent_core("agent-list-login", &[]);
    let cwd = dir.path.display().to_string();
    let (mut script, record) = offering_logins(&dir.path, "login", LISTS, TWO_LOGINS);
    script
        .step("expect session/list")
        .step(r#"respond-error -32000 "log in first""#)
        .step("expect authenticate")
        .step("respond {}")
        .step("expect session/list")
        .step(list_answer(json!([]), None));
    let (id, _) = spawned(&mut client, &mut dir, chooser(&script.write(), &cwd));
    client.transcript_until(id, "is choosing", choosing);
    let refusal = client.list_conversations(id, None).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    let log = client.transcript_until(id, "needs a login", |log| {
        matches!(log.agent(), AgentState::LoginRequired { .. })
    });
    assert!(matches!(log.agent(), AgentState::LoginRequired { message, .. } if message == "log in first"));
    client.login(id, "oauth-personal").unwrap();
    client.transcript_until(id, "is choosing again", choosing);
    let listed = client.list_conversations(id, None).unwrap();
    assert!(listed.conversations.is_empty());
    assert_eq!(methods(&record), ["initialize", "session/list", "authenticate", "session/list"]);
}

// OpenSpec change `agents-commands`: commands and session options.

/// v1's `modes`, in mode `current`.
fn modes_in(current: &str) -> Value {
    json!({"currentModeId": current, "availableModes": [
        {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
}

/// The config options: a model select at `model` and a `fast` toggle.
fn config_options(model: &str) -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
         "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
        {"id": "fast", "name": "Fast", "category": "speed", "type": "boolean", "currentValue": false}])
}

/// A `respond` step answering a start with the options in mode `mode`; a
/// `session/new`'s names `s1`.
fn options_answer(mode: &str, new: bool) -> String {
    let mut answer = json!({"modes": modes_in(mode), "configOptions": config_options("opus")});
    if new {
        answer["sessionId"] = json!("s1");
    }
    format!("respond {answer}")
}

/// A `send` step of the agent's commands.
fn commands_step(names: &[&str]) -> String {
    let commands: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "description": format!("Runs {name}"), "input": {"hint": "what"}}))
        .collect();
    update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}))
}

/// A script whose agent offers `capabilities`, answers `session/new` with
/// the options in mode `default`, and sends the commands `compact` and
/// `review`; the test adds the rest.
fn with_options(dir: &Path, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = initialized(dir, name, capabilities);
    script
        .step("expect session/new")
        .step(options_answer("default", true))
        .step(commands_step(&["compact", "review"]));
    (script, record)
}

fn choice(value: &str) -> client::OptionValue {
    client::OptionValue::Choice { value: value.into() }
}

/// The current value of option `id`, as text.
fn current(log: &Transcript, id: &str) -> Option<String> {
    log.options().iter().find(|option| option.id == id).map(|option| match &option.kind {
        OptionControl::Select { current, .. } => current.clone(),
        OptionControl::Toggle { on } => on.to_string(),
    })
}

fn offers(log: &Transcript) -> bool {
    ready(log) && log.options().len() == 3 && log.commands().len() == 2
}

fn noticed(text: &'static str) -> impl FnMut(&Transcript) -> bool {
    move |log| notices(log).iter().any(|notice| notice == text)
}

#[test]
fn a_set_reaches_the_agent_and_its_answer_every_client_that_attaches() {
    let (mut dir, mut client) = agent_core("agent-set-option", &[]);
    let (mut script, record) = with_options(&dir.path, "set-option", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let held = script.gate();
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/set_config_option")
        .step(r#"respond-error -32602 "model unavailable""#)
        .step("expect session/prompt")
        .step(said("working"));
    let mid_turn = script.gate();
    // The prompt is the core's request 6 (`initialize`, `session/new` and
    // the three sets before it; a refused set takes no id).
    script
        .step("expect session/set_mode")
        .step("respond {}")
        .step(r#"respond-to 6 {"stopReason":"end_turn"}"#);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let log = client.transcript_until(id, "offers its options and commands", offers);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert_eq!(log.commands()[0].hint.as_deref(), Some("what"));

    // Each refusal names the session and why, and sends nothing.
    let refusals = [
        ("speed", choice("x"), format!("session {id}: the agent offers no option \"speed\"")),
        ("model", choice("gpt-5"), format!("session {id}: option \"model\" offers no choice \"gpt-5\"")),
        ("fast", choice("on"), format!("session {id}: option \"fast\" offers no choice \"on\"")),
    ];
    for (option, value, text) in refusals {
        assert_eq!(client.set_option(id, option, value).unwrap_err().message, text);
    }
    // The current value is OK with nothing sent.
    client.set_option(id, "model", choice("opus")).unwrap();

    // A set goes out with its key; another waits for its answer.
    client.set_option(id, "model", choice("sonnet")).unwrap();
    let busy = client.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(busy.message, format!("session {id}: an earlier change of an option hasn't been answered yet"));
    held.open();
    client.transcript_until(id, "has the model set", |log| current(log, "model").as_deref() == Some("sonnet"));
    client.set_option(id, "mode", choice("plan")).unwrap();
    let log = client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    // The agent's refusal is a notice; the options stay.
    client.set_option(id, "model", choice("opus")).unwrap();
    let log = client.transcript_until(
        id,
        "says the agent refused",
        noticed("the agent didn't change Model to Opus: model unavailable"),
    );
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));

    // During a turn, too.
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "is working", |log| says(log).contains(&"agent: working".to_owned()));
    mid_turn.open();
    client.set_option(id, "mode", choice("default")).unwrap();
    let live = client.transcript_until(id, "has the turn's end and the mode", |log| {
        ended(1)(log) && current(log, "mode").as_deref() == Some("default")
    });
    let sent = recorded(&record);
    let sets: Vec<(String, Value)> = sent
        .iter()
        .filter(|line| line["method"].as_str().is_some_and(|method| method.starts_with("session/set_")))
        .map(|line| (line["method"].as_str().unwrap_or_default().to_owned(), line["params"].clone()))
        .collect();
    assert_eq!(
        sets,
        [
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "sonnet"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "plan"})),
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "opus"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "default"})),
        ]
    );

    // A client that attaches later gets both lists in the replay.
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let replayed = later.transcript(id);
    assert_eq!(replayed, live);
    assert_eq!(replayed.options(), live.options());
    assert_eq!(replayed.commands(), live.commands());
}

#[test]
fn a_set_needs_protocol_4_and_an_attached_ready_agent() {
    let (mut dir, mut client) = agent_core("agent-set-refused", &[]);
    let (mut script, _) = initialized(&dir.path, "set-refused", RESUME_AND_LOAD);
    script.step("expect session/new");
    let answer = script.gate();
    script.step(options_answer("default", true));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    // Before the start's answer the agent isn't ready.
    let refusal = client.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't ready"));
    answer.open();
    client.transcript_until(id, "is ready", |log| ready(log) && log.options().len() == 3);
    // Only the attached client sets, and a terminal session has none.
    let mut other = TestClient::hello(&dir.path, "other");
    let refusal = other.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id} isn't attached to this client"));
    // Below protocol 4 the message is refused by name.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    let refusal = old.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, "AGENT_SET_OPTION needs client protocol 4");
}

#[test]
fn both_lists_survive_a_core_kill_and_a_set_in_flight_is_dropped() {
    let token = "token-agent-options-kill";
    let (mut dir, mut client) = agent_core("agent-options-kill", &[]);
    let (mut script, record) = with_options(&dir.path, "options-kill", RESUME_AND_LOAD);
    script.step("expect session/set_mode");
    let late = script.gate();
    script.step("respond {}").step("expect session/set_mode").step("respond {}");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    let before = client.transcript_until(id, "offers its options and commands", offers);
    client.set_option(id, "mode", choice("plan")).unwrap();

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript(id);
    assert_eq!(log.options(), before.options());
    assert_eq!(log.commands(), before.commands());
    assert_eq!(current(&log, "mode").as_deref(), Some("default"), "the old value until the agent says");
    // The late answer answers nothing the new core sent; a new set goes.
    late.open();
    client.set_option(id, "mode", choice("plan")).unwrap();
    let log = client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/new", "session/set_mode", "session/set_mode"]);
}

/// An agent with the options, one turn, then an exit once the gate opens.
fn options_then_exit(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> SessionId {
    let (mut script, _) = with_options(&dir.path, name, capabilities);
    script.step("expect session/prompt").step(said("first")).step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    let log = client.transcript_until(id, "has the agent's exit", agent_exited);
    assert!(log.options().is_empty() && log.commands().is_empty());
    id
}

/// OpenSpec change `agents-option-restore`: a resume in another mode
/// fills both lists again and gets the conversation's mode set back, with
/// no `Mode:` notice.
#[test]
fn an_exit_empties_both_lists_and_a_resume_in_another_mode_gets_it_set_back() {
    let (mut dir, mut client) = agent_core("agent-options-resume", &[]);
    let id = options_then_exit(&mut client, &mut dir, "options-resume", RESUME_AND_LOAD);
    // Both lists were emptied by an event each, with the exit's state.
    let shapes: Vec<String> = client.events(id).iter().map(shape).collect();
    let at = |wanted: &str| shapes.iter().rposition(|shape| shape == wanted);
    let (commands, options) = (at("commands "), at("options "));
    let exited = shapes.iter().rposition(|shape| shape.starts_with("state Exited"));
    assert!(commands.is_some() && options.is_some() && exited.is_some(), "{shapes:#?}");
    assert!(commands < options && options < exited, "{shapes:#?}");
    let mut later = client;
    let refusal = later.set_option(id, "mode", choice("plan")).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent isn't ready"));

    let (mut again, record) = initialized(&dir.path, "options-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("plan", false))
        .step(commands_step(&["compact"]))
        .step("expect session/set_mode")
        .step("respond {}");
    later.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut later, &mut dir, id);
    let log = if log.commands().is_empty() {
        later.transcript_until(id, "has its commands", |log| log.commands().len() == 1)
    } else {
        log
    };
    assert_eq!(log.options().len(), 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert!(notices(&log).iter().all(|text| !text.starts_with("Mode")), "{:?}", notices(&log));
    assert!(notices(&log).contains(&SET_BACK_MODE_DEFAULT.to_owned()), "{:?}", notices(&log));
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_mode"]);
}

// OpenSpec change `agents-option-restore`: a continue sets back the
// conversation's values the agent didn't keep.

const SET_BACK_MODE_DEFAULT: &str = "the agent didn't keep the conversation's Mode; it was set back to Default";
const SET_BACK_MODEL: &str = "the agent didn't keep the conversation's Model; it was set back to Sonnet";
const SET_BACK_MODE: &str = "the agent didn't keep the conversation's Mode; it was set back to Plan";

/// An agent with the options whose client sets the model to Sonnet and
/// the mode to Plan, one turn, then an exit once the gate opens.
fn sonnet_plan_then_exit(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> SessionId {
    let (id, gate) = sonnet_plan(client, dir, name, capabilities);
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    id
}

/// [`sonnet_plan_then_exit`] up to the exit, which the gate given opens.
fn sonnet_plan(client: &mut TestClient, dir: &mut TempDir, name: &str, capabilities: &str) -> (SessionId, Gate) {
    let (mut script, _) = with_options(&dir.path, name, capabilities);
    script
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.set_option(id, "model", choice("sonnet")).unwrap();
    client.transcript_until(id, "has the model set", |log| current(log, "model").as_deref() == Some("sonnet"));
    client.set_option(id, "mode", choice("plan")).unwrap();
    client.transcript_until(id, "says the mode changed", noticed("Mode: Plan"));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    (id, gate)
}

/// The sets the agent was sent, as `(configId or "mode", value)`.
fn sets_sent(record: &Path) -> Vec<(String, Value)> {
    recorded(record)
        .iter()
        .filter_map(|line| match line["method"].as_str()? {
            "session/set_config_option" => {
                Some((line["params"]["configId"].as_str()?.to_owned(), line["params"]["value"].clone()))
            }
            "session/set_mode" => Some(("mode".to_owned(), line["params"]["modeId"].clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_resume_that_forgets_the_model_and_mode_gets_both_set_back_before_it_is_ready() {
    let (mut dir, mut client) = agent_core("agent-restore-resume", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-resume", RESUME_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("default", false))
        .step("expect session/set_config_option");
    let held = again.gate();
    again
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    // The model's set is out: the agent isn't ready, and a prompt is queued
    // (`agents-fast-start`), which this case takes back to send its own.
    client.transcript_until(id, "has the resume's options", |log| current(log, "model").as_deref() == Some("opus"));
    client.prompt(id, "two").unwrap();
    client.unqueue(id).unwrap();
    assert!(!ready(&client.transcript(id)));
    held.open();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]);
    let said = notices(&log);
    assert_eq!(said.iter().filter(|text| text.starts_with("Mode")).count(), 1, "the user's alone: {said:?}");
    assert!(said.contains(&SET_BACK_MODEL.to_owned()) && said.contains(&SET_BACK_MODE.to_owned()), "{said:?}");
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_config_option", "session/set_mode"]);
}

#[test]
fn a_load_that_keeps_the_mode_and_forgets_the_model_gets_only_the_model_set() {
    let (mut dir, mut client) = agent_core("agent-restore-load", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-load", LOAD_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-load-again", LOAD_ONLY);
    // The replay's empty mode, as Copilot sends one, changes nothing kept.
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": ""})))
        .step(said("first"))
        .step(options_answer("plan", false))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet"))]);
    let said = notices(&log);
    assert!(said.contains(&SET_BACK_MODEL.to_owned()), "{said:?}");
    assert!(!said.iter().any(|text| text.contains("no longer offers")), "{said:?}");
    assert_eq!(said.iter().filter(|text| text.starts_with("Mode")).count(), 1, "{said:?}");
}

#[test]
fn a_load_that_keeps_both_gets_no_set() {
    let (mut dir, mut client) = agent_core("agent-restore-kept", &[]);
    let id = sonnet_plan_then_exit(&mut client, &mut dir, "restore-kept", LOAD_ONLY);
    let (mut again, record) = initialized(&dir.path, "restore-kept-again", LOAD_ONLY);
    let answer = json!({"modes": modes_in("plan"), "configOptions": config_options("sonnet")});
    again.step("expect session/load").step(user_said("one")).step(said("first")).step(format!("respond {answer}"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert!(!notices(&log).iter().any(|text| text.contains("set back")), "{:?}", notices(&log));
}

#[test]
fn values_kept_across_a_core_kill_are_set_back_after_the_agent_exits() {
    let token = "token-agent-restore-kill";
    let (mut dir, mut client) = agent_core("agent-restore-kill", &[]);
    let (id, gate) = sonnet_plan(&mut client, &mut dir, "restore-kill", RESUME_ONLY);
    // The kept values are the checkpoint's: a new core adopts them.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.transcript_until(id, "is ready", ready);
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    let (mut again, record) = initialized(&dir.path, "restore-kill-again", RESUME_ONLY);
    let answer = json!({"modes": modes_in("plan"), "configOptions": config_options("opus")});
    again
        .step("expect session/resume")
        .step(format!("respond {answer}"))
        .step("expect session/set_config_option")
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(sets_sent(&record), [("model".to_owned(), json!("sonnet"))]);
}

#[test]
fn a_load_in_the_same_mode_fills_the_lists_from_its_answer_with_no_mode_notice() {
    let (mut dir, mut client) = agent_core("agent-options-load", &[]);
    let id = options_then_exit(&mut client, &mut dir, "options-load", LOAD_ONLY);
    let (mut again, _) = initialized(&dir.path, "options-load-again", LOAD_ONLY);
    // The replay's mode update counts for nothing; the answer stands.
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})))
        .step(said("first"))
        .step(options_answer("default", false));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(log.options().len(), 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert!(notices(&log).iter().all(|text| !text.starts_with("Mode")), "{:?}", notices(&log));
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}

#[test]
fn an_attach_to_a_conversation_longer_than_a_page_gets_both_lists() {
    let (mut dir, mut client) = agent_core("agent-options-paged", &[]);
    let (mut script, _) = with_options(&dir.path, "options-paged", RESUME_AND_LOAD);
    script.step("expect session/prompt");
    for n in 0..40 {
        script.step(user_said(&format!("{n} {}", "u".repeat(1000))));
        script.step(said(&format!("{n} {}", "a".repeat(1000))));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "offers its options and commands", offers);
    client.prompt(id, "go").unwrap();
    let live = client.transcript_until(id, "has the turn", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.entries().count() > 60
    });
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent_paged(id, Some(16_384)).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "a page, not the whole log");
    assert!(page.entries().count() < live.entries().count());
    assert_eq!(page.options(), live.options());
    assert_eq!(page.commands(), live.commands());
}

// OpenSpec change `agents-process-lifecycle`: what a process left open is
// closed, and what the core wrote is what it kept.

/// C-3: a panic after the reducer applied a step's events leaves them in
/// the server's log only. The client is given that log again by an
/// unrequested replay, and the checkpoint written after the fault is whole,
/// so a core killed afterwards adopts the same log.
#[test]
fn a_late_panic_in_acp_handling_replays_the_log_and_survives_a_core_kill() {
    const SWITCH: &str = "BRINDLE_TEST_ACP_PANIC_LATE";
    if skip_without_switch(SWITCH) {
        return;
    }
    let marker = "acp-late-panic-marker";
    let token = "token-agent-late-panic";
    let (mut dir, mut client) = agent_core("agent-late-panic", &[(SWITCH, marker)]);
    let (mut script, _) = continuable(&dir.path, "late-panic", RESUME_AND_LOAD);
    let gate = script.gate();
    script.step("stderr fatal: late").step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);

    let text = format!("say {marker}");
    let refusal = client.prompt(id, &text).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the terminal server's ACP handling failed"));
    let failed = |log: &Transcript| {
        matches!(log.agent(), AgentState::Failed { message } if message.contains(&format!("{SWITCH} matched")))
    };
    let before = client.transcript_until(id, "says its handling failed", failed);
    // The prompt's entry, applied before the panic, reached the client.
    assert_eq!(says(&before), [format!("user: {text}")]);

    // The agent runs on in its holder; a new core adopts the log the
    // checkpoint after the fault holds.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!(start.session, id);
    let adopted = client.transcript(id);
    assert_eq!(says(&adopted), says(&before));
    assert_eq!(adopted.agent(), before.agent());

    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(says(&log), [format!("user: {text}")]);
    match log.agent() {
        AgentState::Exited { code: Some(1), stderr } => assert!(stderr.contains("fatal: late"), "{stderr:?}"),
        other => panic!("the agent is {other:?}"),
    }
}

/// A-3: a handling fault leaves the agent running, and no client can answer
/// what it asked; the permission waiting then is answered `cancelled` to
/// the agent, as the log records it.
#[test]
fn a_permission_waiting_at_a_handling_fault_is_answered_cancelled() {
    const SWITCH: &str = "BRINDLE_TEST_ACP_PANIC";
    if skip_without_switch(SWITCH) {
        return;
    }
    let marker = "acp-fault-permission-marker";
    let (mut dir, mut client) = agent_core("agent-fault-perm", &[(SWITCH, marker)]);
    let (mut script, record) = started(&dir.path, "fault-permission");
    script
        .step("expect session/prompt")
        .step(ask("perm-1"));
    // The marker comes in a read of its own: the request is stepped first.
    let gate = script.gate();
    script.step(said(marker)).step(r#"expect-response "perm-1""#);
    let answered_then = script.reached();
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    client.transcript_until(id, "waits on the permission", blocked);
    gate.open();

    let failed = |log: &Transcript| {
        matches!(log.agent(), AgentState::Failed { message } if message.contains(&format!("{SWITCH} matched")))
    };
    let log = client.transcript_until(id, "says its handling failed", failed);
    let asked = permissions(&log);
    let [(entry, Entry::Permission { outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, Some(PermissionOutcome::Cancelled));
    assert!(eventually(TIMEOUT, || answered_then.exists()), "the agent was never answered");
    let answers = answered(&record, 1);
    assert_eq!(outcome_sent(&answers[0], "perm-1"), json!({"outcome": "cancelled"}));
    // A failed session takes no command, a late choice included.
    let late = client.answer(id, *entry, Some("allow-once")).unwrap_err();
    assert!(late.message.contains("ACP handling failed"), "{}", late.message);
    assert_eq!(answered(&record, 1).len(), 1, "one answer, the cancel");
    assert!(alive(pid), "the agent runs on");
}

/// Reads until the session's `EXIT`, and says whether an unrequested
/// replay of it started before it.
fn replayed_before_exit(client: &mut TestClient, id: SessionId) -> (bool, client::Exit) {
    let mut replayed = false;
    loop {
        match client.recv() {
            ToClient::ReplayStart(start) if start.session == id && start.req.is_none() => replayed = true,
            ToClient::Exit(exit) if exit.session == id => return (replayed, exit),
            _ => {}
        }
    }
}

/// A script that takes a prompt, waits on its gate, then ends the turn,
/// writes `fatal: gone` to its standard error and exits with status 1. It
/// offers no continue, so its session ends with its agent.
fn finishes_after_the_gate(dir: &TempDir, name: &str) -> (PathBuf, Gate) {
    let (mut script, _) = started(&dir.path, name);
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step(said("finished")).step(stop("end_turn")).step("stderr fatal: gone").step("exit 1");
    (script.write(), gate)
}

/// What a returning owner is replayed of an agent that exited without it:
/// the turn's end, then the exit with its status and standard error.
fn replays_the_exit(client: &mut TestClient, id: SessionId) {
    let (replayed, exit) = replayed_before_exit(client, id);
    assert!(replayed, "only EXIT came");
    assert_eq!(exit.code, Some(1));
    let log = client.transcript(id);
    assert_eq!(says(&log), ["user: go", "agent: finished"]);
    assert_eq!(*log.turn(), end(StopReason::EndTurn));
    match log.agent() {
        AgentState::Exited { code: Some(1), stderr } => assert!(stderr.contains("fatal: gone"), "{stderr:?}"),
        other => panic!("the agent is {other:?}"),
    }
}

/// C-4: a `kill` session's owner left, lingering; its agent ended the turn
/// and exited while it was away. The owner comes back to the exit's replay
/// before the session's `EXIT`.
#[test]
fn an_owner_returning_to_an_exited_agent_is_replayed_its_exit_before_the_session_exit() {
    let token = "token-agent-owner-back";
    let mut dir = TempDir::new("agent-owner-back");
    start_core(&dir.path, &[]).unwrap();
    // Long enough that a loaded machine comes back within it.
    const LINGER: u32 = 30;
    let lingering = |hello: &mut client::Hello| hello.linger_secs = LINGER;
    let mut client = TestClient::hello_with(&dir.path, token, lingering);
    dir.track(client.core_pid());
    let (script, gate) = finishes_after_the_gate(&dir, "owner-back");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    drop(client);
    core_logged(&dir, id, Decision::Lingers(LINGER));

    gate.open();
    let exited = format!("session {id}: exited (Some(1))");
    assert!(
        eventually(TIMEOUT, || core_messages(&dir).contains(&exited)),
        "the core never logged {exited:?}; its log:\n{}",
        core_messages(&dir).join("\n")
    );
    let mut client = TestClient::hello_with(&dir.path, token, lingering);
    replays_the_exit(&mut client, id);
}

/// C-4: the agent exits while no core runs; the new core adopts the exit,
/// and the returning owner is replayed it before the session's `EXIT`.
#[test]
fn an_owner_returning_after_a_core_kill_is_replayed_the_adopted_exit() {
    let token = "token-agent-exit-adopted";
    let (mut dir, mut client) = agent_core("agent-exit-adopted", &[]);
    let (script, gate) = finishes_after_the_gate(&dir, "exit-adopted");
    let (id, pid) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "is working", turn_is(TurnState::Working));
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        assert!(gone(pid), "the agent didn't exit");
    });
    replays_the_exit(&mut client, id);
}

/// C-5: the core answers an agent's unoffered request itself. The line is
/// checkpointed as read before the answer is written, so a new core
/// doesn't read it again from the holder's tail and answer it twice.
#[test]
fn a_refused_request_is_answered_once_across_a_core_kill() {
    let token = "token-agent-refused-once";
    let (mut dir, mut client) = agent_core("agent-refused-once", &[]);
    let (mut script, _) = started(&dir.path, "refused-once");
    let all = dir.path.join("refused-once.all.jsonl");
    let read = |id: u64| {
        json!({"jsonrpc": "2.0", "id": id, "method": "fs/read_text_file",
               "params": {"sessionId": "s1", "path": "/etc/hostname"}})
    };
    script
        .step(format!("record-all {}", all.display()))
        .step("expect session/prompt")
        .step(format!("send {}", read(7)))
        .step("expect-response 7");
    let gate = script.gate();
    // A second request after the kill: its answer comes after any second
    // answer to the first, which `record-all` keeps.
    script.step(format!("send {}", read(8))).step("expect-response 8");
    let finished = script.reached();
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "read it").unwrap();
    let answers_to = |n: u64| responses(&all).into_iter().filter(|answer| answer["id"] == json!(n)).count();
    assert!(eventually(TIMEOUT, || answers_to(7) == 1), "{:?}", responses(&all));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!(start.session, id);
    gate.open();
    assert!(eventually(TIMEOUT, || finished.exists()), "the agent never got its second answer");
    let answers = responses(&all);
    assert_eq!((answers_to(7), answers_to(8)), (1, 1), "{answers:?}");
    for answer in &answers {
        assert_eq!(answer["error"]["code"], json!(-32601), "{answer}");
    }
}

// OpenSpec change `agents-process-lifecycle`, task 4.2: the spec's
// remaining scenarios against real processes.

/// Whether the core has seen a holder go (`holder … left (…)` or
/// `… closed its connection with no sessions (…)`).
fn a_holder_went(dir: &TempDir) -> bool {
    core_messages(dir)
        .iter()
        .any(|message| message.starts_with("holder ") && (message.contains(" left (") || message.contains("closed its connection")))
}

/// C-1: a `detach` client continues an ended agent and leaves before a
/// holder takes the restart: the agent's holder exited with it, so the
/// core starts another, and the client's departure is read meanwhile. The
/// restart is placed all the same, runs with no client, and its owner
/// coming back is given it, ready.
#[test]
fn a_detached_continue_whose_client_drops_before_placement_runs_and_is_attached_ready() {
    let tag = "agent-continue-detached";
    let (mut dir, mut client) = agent_core(tag, &[]);
    let (mut script, _) = continuable(&dir.path, "detached", RESUME_AND_LOAD);
    script.step("expect session/prompt").step(said("first")).step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);
    // No holder is left for the restart to go to at once.
    assert!(eventually(TIMEOUT, || a_holder_went(&dir)), "{}", core_messages(&dir).join("\n"));

    let (mut again, record) = initialized(&dir.path, "detached-again", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    drop(client);
    left(&dir, 1);

    let continued = || methods(&record) == ["initialize", "session/resume"];
    assert!(eventually(TIMEOUT, continued), "the continue never ran: {:?}", methods(&record));
    let mut client = TestClient::hello(&dir.path, &format!("token-{tag}"));
    let (start, _) = client.reconnect_replay();
    assert_eq!(start.session, id);
    dir.track(start.pid);
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(says(&log), ["user: one", "agent: first"]);
}

/// A-3: a permission the agent asked for when a prompt's login demand came
/// is recorded cancelled at the login restart, before the new agent
/// starts; the old agent is sent no answer, and a late choice is refused.
#[test]
fn a_permission_waiting_at_a_login_restart_is_cancelled_and_refused_afterwards() {
    // A short tag: the holders' socket paths are under the directory.
    let (mut dir, mut client) = agent_core("agent-login-perm", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-permission", RESUME_AND_LOAD, TERMINAL_LOGIN);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step(r#"respond-error -32000 "session expired""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "write").unwrap();
    let before = client.transcript_until(id, "needs a login", needs_any_login);
    let asked = permissions(&before);
    let [(entry, Entry::Permission { outcome: None, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    let entry = *entry;

    let (mut again, record) = initialized(&dir.path, "restart-permission-again", RESUME_ONLY);
    again.step("expect session/resume").step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert!(gone(old), "the old agent was hung up");
    let asked = permissions(&log);
    let [(_, Entry::Permission { outcome, .. })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*outcome, Some(PermissionOutcome::Cancelled));
    assert_in_order(&client.events(id), &[
        "state LoginRequired",
        "answered Cancelled",
        &format!("notice {RESTARTED_AFTER_LOGIN}"),
        "state Starting",
        "state Ready",
    ]);

    let late = client.answer(id, entry, Some("allow-once")).unwrap_err();
    assert_eq!(late.message, format!("session {id}: permission request {entry} was already answered"));
    assert!(responses(&first).is_empty(), "{:?}", responses(&first));
    assert!(responses(&record).is_empty(), "{:?}", responses(&record));
}

/// A-3: a list of conversations out to the agent hung up for its login
/// restart is refused saying so, and the next goes to the new agent.
#[test]
fn a_list_out_at_a_login_restart_is_refused_and_the_next_goes_to_the_new_agent() {
    let (mut dir, mut client) = agent_core("agent-login-restart-list", &[]);
    let (mut script, first) = offering_logins(&dir.path, "restart-list", LISTS, TERMINAL_LOGIN);
    // The list is never answered; the prompt after it is, with the login
    // demand.
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/list")
        .step("expect session/prompt")
        .step(r#"respond-error -32000 "session expired""#);
    let (id, old) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    // A list shows the conversations in the session's own directory.
    let cwd = listed(&mut client, id).and_then(|info| info.cwd).expect("its directory");
    let req = 9_000;
    client.send(client::ToCore::AgentList(client::AgentList { req, session: id, cursor: None }));
    until("the agent gets session/list", TIMEOUT, || methods(&first).contains(&"session/list".to_owned()).then_some(()));
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "needs a login", needs_any_login);

    let (mut again, record) = initialized(&dir.path, "restart-list-again", LISTS);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/list")
        .step(list_answer(json!([{"sessionId": "s1", "cwd": cwd}]), None));
    client.restart(id, &again.write()).unwrap();
    match client.reply(req) {
        ToClient::Error(error) => assert_eq!(error.message, format!("session {id}: {RESTARTED_AFTER_LOGIN}")),
        other => panic!("expected the list's ERROR, got {other:?}"),
    }
    ready_again(&mut client, &mut dir, id);
    assert!(gone(old), "the old agent was hung up");
    let listed = client.list_conversations(id, None).unwrap();
    assert_eq!(conversation_ids(&listed), ["s1"]);
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/list"]);
    assert_eq!(methods(&first), ["initialize", "session/new", "session/list", "session/prompt"]);
}

// OpenSpec change `agents-checkpoint-deltas`, task 6.1: checkpoints in the
// delta shape across core kills and agent restarts.

/// A 64 KiB piece of a long line's text, numbered so no two are alike.
fn line_piece(n: usize) -> String {
    format!("{n:05}{}", "z".repeat(64 * 1024 - 5))
}

/// How many checkpoints the cores' logs say held more than 512 KiB of a
/// line.
fn held_line_checkpoints(dir: &TempDir, id: SessionId) -> usize {
    let said = format!("session {id}: checkpointed with ");
    dir.logs()
        .lines()
        .filter_map(|line| line.split_once(&said))
        .filter_map(|(_, rest)| rest.split(' ').next()?.parse::<usize>().ok())
        .filter(|&held| held > 512 * 1024)
        .count()
}

/// A `tool_call` for `call`, pending.
fn tool_call(call: &str, title: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "edit", "status": "pending"}))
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
    // so the line's checkpoints are appended to it.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    reply.open();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    let entry = permissions(&log)[0].0;
    // The core checkpoints past each 512 KiB of the line; then the answer
    // is queued after those checkpoints and one of its own, so the agent
    // reading it says the holder has them all.
    until("the core checkpoints the line twice", TIMEOUT, || {
        (held_line_checkpoints(&dir, id) >= 2).then_some(())
    });
    client.answer(id, entry, Some("allow-once")).unwrap();
    reaches(&answered);

    // The records carry the line's bytes once each, in order: each
    // segment only those that came since the record before it.
    let blob = stored_blob(&dir, &mut client, id);
    let records = checkpoint_parts(&blob);
    let kinds: Vec<char> = records.iter().map(|(kind, _, _)| *kind).collect();
    assert_eq!(kinds[0], 'B', "{kinds:?}");
    let pieced = records.iter().filter(|(kind, _, partial)| *kind == 'S' && !partial.is_empty()).count();
    assert!(pieced >= 2, "{pieced} segments hold part of the line: {kinds:?}");
    let held: Vec<u8> = records.into_iter().flat_map(|(_, _, partial)| partial).collect();
    let whole_line = format!("{head}{}{tail}", pieces.concat());
    assert!(held.len() > 1024 * 1024, "the records hold {} bytes of the line", held.len());
    assert!(
        whole_line.as_bytes().starts_with(&held),
        "the records' {} bytes aren't the line's first bytes",
        held.len()
    );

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

// OpenSpec change `agents-prompt-context`, tasks 3.1–3.3: a prompt's
// attachments through the core.

/// An agent that takes embedded context in prompts.
const EMBEDS: &str = r#"{"promptCapabilities":{"embeddedContext":true}}"#;

/// A fake agent offering `capabilities` that takes session `s1` and
/// answers one prompt per entry of `answers`, as [`agent_script`]'s.
fn attaching_agent(dir: &TempDir, name: &str, capabilities: &str, answers: &[&str]) -> (PathBuf, PathBuf) {
    let (mut script, record) = initialized(&dir.path, name, capabilities);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    for answer in answers {
        script.step("expect session/prompt").step(said(answer)).step(stop("end_turn"));
    }
    (script.write(), record)
}

/// The parts of each prompt the agent was sent.
fn prompt_parts(record: &Path) -> Vec<Vec<Value>> {
    recorded(record)
        .into_iter()
        .filter(|value| value["method"] == "session/prompt")
        .map(|value| value["params"]["prompt"].as_array().cloned().unwrap_or_default())
        .collect()
}

/// The core's attachments directory, in its `BRINDLE_CACHE_DIR`.
fn attachments_root(dir: &TempDir) -> PathBuf {
    dir.path.join("cache").join("attachments")
}

/// The store directories in `root`, sorted.
fn stores_in(root: &Path) -> Vec<PathBuf> {
    let mut stores: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|entries| entries.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.is_dir()).collect())
        .unwrap_or_default();
    stores.sort();
    stores
}

/// The one store the core made.
fn the_store(dir: &TempDir) -> PathBuf {
    match &stores_in(&attachments_root(dir))[..] {
        [store] => store.clone(),
        other => panic!("expected one store, found {other:?}"),
    }
}

/// The names of the files in `store`, sorted, its marker included.
fn files_in(store: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(store)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// The attachments of the log's `n`th user entry.
fn user_attachments(log: &Transcript, n: usize) -> Vec<Attachment> {
    log.entries()
        .filter(|(_, entry)| matches!(entry, Entry::User { .. }))
        .nth(n)
        .map(|(_, entry)| entry.attachments().to_vec())
        .unwrap_or_default()
}

fn text(upload: u64) -> client::PromptAttachment {
    client::PromptAttachment::Upload { upload }
}

fn link(path: &str) -> client::PromptAttachment {
    client::PromptAttachment::Link { path: path.into(), name: path.into() }
}

fn kept_text(id: u64, name: &str, text: &str) -> Attachment {
    Attachment::Text { id: AttachmentId(id), name: name.into(), bytes: text.len() as u64 }
}

/// A part's URI ends in the store's file for `id`.
fn names_kept(part: &Value, store: &Path, id: u64) -> bool {
    let name = store.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    part["uri"].as_str().or(part["resource"]["uri"].as_str()).is_some_and(|uri| {
        uri.starts_with("file:///") && uri.ends_with(&format!("/{name}/{id}"))
    })
}

#[test]
fn an_attached_text_is_embedded_when_small_and_linked_to_its_kept_file_when_large() {
    let (mut dir, mut client) = agent_core("attach-embed", &[]);
    let (script, record) = attaching_agent(&dir, "embed", EMBEDS, &["read them"]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    let small = "fn main() {}\n";
    // One byte over what is embedded (64 KiB).
    let large = format!("{}\n", "x".repeat(64 * 1024));
    client.attach_text(id, 1, "main.rs", small).unwrap();
    client.attach_text(id, 2, "cargo test", &large).unwrap();
    client.prompt_with(id, "look", vec![text(1), text(2), link("notes.md")]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(
        user_attachments(&log, 0),
        [
            kept_text(1, "main.rs", small),
            kept_text(2, "cargo test", &large),
            Attachment::Link { path: "notes.md".into(), name: "notes.md".into() },
        ]
    );

    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1", "2"]);
    assert_eq!(std::fs::read_to_string(store.join("2")).unwrap(), large);
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts.len(), 4, "{parts:?}");
    assert_eq!(parts[0], json!({"type": "text", "text": "look"}));
    assert_eq!(parts[1]["type"], "resource");
    assert_eq!(parts[1]["resource"]["mimeType"], "text/plain");
    assert_eq!(parts[1]["resource"]["text"], small);
    assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
    assert_eq!(parts[2]["type"], "resource_link");
    assert_eq!(parts[2]["name"], "cargo test");
    assert!(names_kept(&parts[2], &store, 2), "{}", parts[2]);
    // A link's relative path is the agent's directory's.
    assert_eq!(parts[3]["type"], "resource_link");
    assert!(parts[3]["uri"].as_str().is_some_and(|uri| uri.starts_with("file:///") && uri.ends_with("/notes.md")), "{}", parts[3]);

    // Each reads back, from its attacher and after another attach.
    assert_eq!(client.read_attachment(id, 1).unwrap(), small);
    client.detach(id);
    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(user_attachments(&later.transcript(id), 0).len(), 3);
    assert_eq!(later.read_attachment(id, 2).unwrap(), large);
    assert_eq!(later.read_attachment(id, 1).unwrap(), small);
}

#[test]
fn an_agent_without_embedded_context_is_sent_a_link_to_the_kept_text() {
    let (mut dir, mut client) = agent_core("attach-no-embed", &[]);
    let (script, record) = agent_script(&dir, "no-embed", &["ok"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "output", "hello\n").unwrap();
    client.prompt_with(id, "see", vec![text(1)]).unwrap();
    client.transcript_until(id, "has the turn's end", ended(1));
    let store = the_store(&dir);
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert_eq!(parts[1]["type"], "resource_link");
    assert_eq!(parts[1]["name"], "output");
    assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
}

#[test]
fn each_attachment_refusal_says_why_and_a_refused_prompt_leaves_no_file() {
    let (mut dir, mut client) = agent_core("attach-refusals", &[]);
    // The agent isn't ready until the test opens the gate.
    let (mut script, record) = initialized(&dir.path, "refusals", "{}");
    script.step("expect session/new");
    let gate = script.gate();
    script
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(said("ok"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    let refusal = |result: Result<(), client::ErrorMessage>| result.unwrap_err().message;

    client.attach_text(id, 1, "a", "one\n").unwrap();
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    assert_eq!(
        refusal(client.attach_text(id, 1, "b", "two\n")),
        format!("session {id}: upload 1 is already on this connection")
    );
    let nine = (0..9).map(|n| link(&format!("f{n}"))).collect();
    assert_eq!(
        refusal(client.prompt_with(id, "hi", nine)),
        format!("session {id}: a prompt takes at most 8 attachments, not 9")
    );
    // Refused at its begin, before any byte is sent (`agents-prompt-images`).
    assert_eq!(
        refusal(client.upload_begin(id, 2, client::UploadKind::Text, "big", 5 * 1024 * 1024 + 1)),
        format!("session {id}: the attached text is 5242881 bytes, over the limit of 5242880 (5 MiB)")
    );
    assert_eq!(
        client.read_attachment(id, 3).unwrap_err().message,
        format!("session {id}: the session keeps no attachment 3")
    );
    assert_eq!(files_in(&store), ["1"], "nothing refused was kept");

    // The agent isn't ready, so a first prompt is queued with its upload
    // (`agents-fast-start`); a refused prompt's uploads go, files and all,
    // whatever refused it.
    client.prompt_with(id, "hi", vec![text(1)]).unwrap();
    assert_eq!(files_in(&store), ["1"]);
    client.attach_text(id, 2, "b", "two\n").unwrap();
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(2)])),
        format!("session {id}: a prompt is already queued")
    );
    assert_eq!(files_in(&store), ["1"], "the refused prompt's upload went");
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(2)])),
        format!("session {id}: this connection holds no upload 2")
    );
    client.attach_text(id, 3, "c", "three\n").unwrap();
    assert_eq!(
        refusal(client.prompt_with(id, "again", vec![text(3), text(7)])),
        format!("session {id}: this connection holds no upload 7")
    );
    assert_eq!(files_in(&store), ["1"]);

    gate.open();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    // Ids are never reused: the refused prompts' 2 and 3 stay taken.
    assert_eq!(user_attachments(&log, 0), [kept_text(1, "a", "one\n")]);
    assert_eq!(files_in(&store), ["1"]);
    assert_eq!(prompts(&record), ["hi"]);
}

/// Waits until `store` holds exactly `files`.
fn holds(store: &Path, files: &[&str]) {
    let held = eventually(TIMEOUT, || files_in(store) == files);
    assert!(held, "{} holds {:?}, not {files:?}", store.display(), files_in(store));
}

/// Removes a kept text behind the core's back (read-only on Windows).
fn remove_behind(file: &Path) {
    #[cfg(windows)]
    {
        let mut permissions = std::fs::metadata(file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(file, permissions).unwrap();
    }
    std::fs::remove_file(file).unwrap();
}

/// The marker's keep time in `store`, in seconds since the epoch.
fn marker_of(store: &Path) -> u64 {
    let text = std::fs::read_to_string(store.join("expires")).expect("a marker");
    text.trim().parse().unwrap_or_else(|_| panic!("a marker of {text:?}"))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Task 3.2: a discarded prompt's text goes.
#[test]
fn a_discarded_prompt_leaves_no_kept_text() {
    let (mut dir, mut client) = agent_core("attach-discard", &[]);
    let (script, _, gate) = gated_turn(&dir, "attach-discard", &[stop("end_turn")], 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.attach_text(id, 1, "notes", "queued\n").unwrap();
    client.prompt_with(id, "two", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the prompt waiting", |log| *log.slot() != Slot::Empty);
    assert_eq!(log.slot().attachments(), [kept_text(1, "notes", "queued\n")]);
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    client.unqueue(id).unwrap();
    holds(&store, &[]);
    gate.open();
}

/// Task 3.2: an entry the log drops past its 16 MiB takes its text.
#[test]
fn a_trimmed_entry_leaves_no_kept_text() {
    const MESSAGES: usize = 17;
    let (mut dir, mut client) = agent_core("attach-trim", &[]);
    let (mut script, _) = started(&dir.path, "attach-trim");
    let text_of = |n: usize| format!("{n:02}:{}", "x".repeat(1024 * 1024 - 3));
    script.step("expect session/prompt");
    for n in 0..MESSAGES {
        script
            .step(said(&text_of(n)))
            .step(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "next"}})));
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "notes", "trimmed\n").unwrap();
    client.prompt_with(id, "talk", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert!(says(&log).iter().all(|line| line != "user: talk"), "the user entry was trimmed");
    holds(&the_store(&dir), &[]);
}

/// Task 3.2: what a connection attached and no prompt took goes when it
/// detaches the session or closes.
#[test]
fn untaken_uploads_go_when_their_connection_detaches_or_closes() {
    let (mut dir, mut client) = agent_core("attach-untaken", &[]);
    let (script, _) = agent_script(&dir, "untaken", &[]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "one\n").unwrap();
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1"]);
    client.detach(id);
    holds(&store, &[]);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    later.attach_text(id, 1, "b", "two\n").unwrap();
    assert_eq!(files_in(&store), ["2"]);
    drop(later);
    holds(&store, &[]);
}

/// Task 3.2: a text the store lost is left out of the prompt, with a
/// notice naming it.
#[test]
fn a_text_gone_from_its_store_is_left_out_with_a_notice() {
    let (mut dir, mut client) = agent_core("attach-gone", &[]);
    let (script, record) = attaching_agent(&dir, "gone", EMBEDS, &["without it"]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "build log", "lost\n").unwrap();
    remove_behind(&the_store(&dir).join("1"));
    client.prompt_with(id, "look", vec![text(1)]).unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(user_attachments(&log, 0), [kept_text(1, "build log", "lost\n")]);
    let notices = notices(&log);
    assert!(
        notices.iter().any(|notice| notice == "the attached text \"build log\" is no longer kept, so the prompt went without it"),
        "{notices:?}"
    );
    assert_eq!(prompt_parts(&record)[0], [json!({"type": "text", "text": "look"})]);
    let refusal = client.read_attachment(id, 1).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: attachment 1 is no longer kept"));
}

/// Task 3.2: a closed session's store stays with its marker for its keep
/// time; with 0 days it goes with the session.
#[test]
fn a_closed_sessions_store_keeps_its_marker_and_with_0_days_goes() {
    let (mut dir, mut client) = agent_core("attach-close", &[]);
    let (script, _) = agent_script(&dir, "close", &["kept", "gone"]);
    let (kept_id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    let zero = client::SpawnAgent { attachments_keep_days: Some(0), ..client_agent(&script) };
    let (gone_id, _) = spawned(&mut client, &mut dir, zero);
    for id in [kept_id, gone_id] {
        client.transcript_until(id, "is ready", ready);
    }
    client.attach_text(kept_id, 1, "a", "kept\n").unwrap();
    let kept_store = the_store(&dir);
    // Upload numbers are the connection's, whichever session they're for.
    client.attach_text(gone_id, 2, "b", "gone\n").unwrap();
    let gone_store = stores_in(&attachments_root(&dir))
        .into_iter()
        .find(|store| *store != kept_store)
        .expect("the second session's store");
    for (id, upload) in [(kept_id, 1), (gone_id, 2)] {
        client.prompt_with(id, "hi", vec![text(upload)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
    }

    let before = unix_now();
    for id in [kept_id, gone_id] {
        client.send(client::ToCore::Close(client::SessionRef { session: id }));
        exit_of(&mut client, id);
    }
    holds(&kept_store, &["1", "expires"]);
    let until = marker_of(&kept_store);
    assert!(
        (before + 14 * 86_400..=unix_now() + 14 * 86_400).contains(&until),
        "kept until {until}, closed at {before}"
    );
    assert!(eventually(TIMEOUT, || !gone_store.exists()), "the 0-day store outlived its session");
}

/// Task 3.2: a core's start sweeps its attachments directory: a store
/// whose marker's time has passed goes, one before it stays, and so does
/// a directory that isn't a store.
#[test]
fn a_core_start_removes_a_store_whose_time_has_passed() {
    let mut dir = TempDir::new("attach-sweep");
    let root = attachments_root(&dir);
    let past = root.join("20200101-0123456789abcdef");
    let future = root.join("20200101-fedcba9876543210");
    let other = root.join("mine");
    for (store, marker) in [(&past, "1000\n"), (&future, "99999999999\n")] {
        std::fs::create_dir_all(store).unwrap();
        std::fs::write(store.join("1"), "text\n").unwrap();
        std::fs::write(store.join("expires"), marker).unwrap();
    }
    std::fs::create_dir_all(&other).unwrap();
    start_core(&dir.path, &[]).unwrap();
    let client = TestClient::hello(&dir.path, "token-attach-sweep");
    dir.track(client.core_pid());
    assert!(eventually(TIMEOUT, || !past.exists()), "the passed store is still there");
    assert_eq!(files_in(&future), ["1", "expires"]);
    assert!(other.exists());
}

/// Task 3.2: a session whose spawn names its attachments directory keeps
/// its text there, not in the cache.
#[test]
fn a_session_with_its_own_attachments_directory_keeps_its_text_there() {
    let (mut dir, mut client) = agent_core("attach-own-dir", &[]);
    let (script, _) = agent_script(&dir, "own-dir", &[]);
    let own = dir.path.join("own");
    let spawn = client::SpawnAgent { attachments_dir: Some(own.display().to_string()), ..client_agent(&script) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "here\n").unwrap();
    let [store] = &stores_in(&own)[..] else {
        panic!("one store in {}: {:?}", own.display(), stores_in(&own));
    };
    assert_eq!(std::fs::read_to_string(store.join("1")).unwrap(), "here\n");
    assert!(stores_in(&attachments_root(&dir)).is_empty());
}

/// Task 3.2: a waiting prompt's text survives a core's kill, and is read
/// again for the prompt the next core sends.
#[test]
fn a_waiting_prompt_keeps_its_attachment_across_a_core_restart() {
    let token = "token-attach-killed";
    let (mut dir, mut client) = agent_core("attach-killed", &[]);
    let (mut script, record) = initialized(&dir.path, "attach-killed", EMBEDS);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(ask("perm-1"))
        .step(r#"expect-response "perm-1""#);
    let gate = script.gate();
    script.step(said("first turn")).step(stop("end_turn"));
    let finished = script.reached();
    script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "waits on the permission", blocked);
    client.attach_text(id, 1, "notes", "across the kill\n").unwrap();
    client.prompt_with(id, "two", vec![text(1)]).unwrap();
    // The answer's bytes follow the waiting prompt's checkpoint.
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(&record, 1);

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        gate.open();
        reaches(&finished);
    });
    client.reconnect_replay();
    let log = client.transcript_until(id, "has the second turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(user_attachments(&log, 1), [kept_text(1, "notes", "across the kill\n")]);
    let parts = &prompt_parts(&record)[1];
    assert_eq!(parts[1]["resource"]["text"], "across the kill\n", "{parts:?}");
    assert_eq!(files_in(&the_store(&dir)), ["1"]);
    assert_eq!(client.read_attachment(id, 1).unwrap(), "across the kill\n");
}

/// Task 3.2a: an agent's exit leaves its session's texts in place and
/// readable, with 0 days too; a held prompt's text reaches the agent a
/// continue starts; and closing the session then ends its store.
#[test]
fn an_agents_exit_keeps_its_texts_and_a_continue_sends_the_held_one() {
    const CAPABILITIES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{}},"promptCapabilities":{"embeddedContext":true}}"#;
    let (mut dir, mut client) = agent_core("attach-continue", &[]);
    let (mut script, first) = continuable(&dir.path, "attach-continue", CAPABILITIES);
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step("exit 1");
    let spawn = client::SpawnAgent { attachments_keep_days: Some(0), ..client_agent(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "sent\n").unwrap();
    client.prompt_with(id, "fix it", vec![text(1)]).unwrap();
    client.attach_text(id, 2, "b", "held\n").unwrap();
    client.prompt_with(id, "next", vec![text(2)]).unwrap();
    prompted(&first, &["fix it"]);
    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(*log.slot(), Slot::Held {
        text: "next".into(),
        reason: HoldReason::AgentStopped,
        attachments: vec![kept_text(2, "b", "held\n")],
    });
    let store = the_store(&dir);
    assert_eq!(files_in(&store), ["1", "2"], "an exit removes nothing");
    assert_eq!(client.read_attachment(id, 1).unwrap(), "sent\n");
    assert_eq!(client.read_attachment(id, 2).unwrap(), "held\n");

    let (mut again, record) = initialized(&dir.path, "attach-continue-again", CAPABILITIES);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(said("done"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    ready_again(&mut client, &mut dir, id);
    client.resend(id).unwrap();
    client.transcript_until(id, "has the resent prompt's turn", |log| says(log).contains(&"agent: done".to_owned()));
    let parts = &prompt_parts(&record)[0];
    assert_eq!(parts[0]["text"], "next");
    assert_eq!(parts[1]["resource"]["text"], "held\n", "{parts:?}");

    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    exit_of(&mut client, id);
    assert!(eventually(TIMEOUT, || !store.exists()), "the 0-day store outlived its session");
}

/// Task 3.2a: a prompt refused because the agent needs a login leaves no
/// upload or file behind.
#[test]
fn a_prompt_refused_for_a_login_leaves_no_upload() {
    let (mut dir, mut client) = agent_core("attach-login", &[]);
    let (script, _) = login_at_start(&dir, "attach-login");
    let (id, _) = needing_login(&mut client, &mut dir, &script.write(), "log in first");
    client.attach_text(id, 1, "a", "for later\n").unwrap();
    let store = the_store(&dir);
    let refusal = client.prompt_with(id, "hi", vec![text(1)]).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: the agent needs a login"));
    assert_eq!(files_in(&store), Vec::<String>::new());
    let refusal = client.prompt_with(id, "hi", vec![text(1)]).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: this connection holds no upload 1"));
}

/// Task 3.2a: a text on an entry an attach left out of its page, and a
/// fetch brought in, can be read.
#[test]
fn a_kept_text_on_a_fetched_entry_can_be_read() {
    let (mut dir, mut client) = agent_core("attach-fetch", &[]);
    let (script, _) = agent_script(&dir, "attach-fetch", &["first", "second"]);
    let (id, _) = spawned(&mut client, &mut dir, detached(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "early\n").unwrap();
    client.prompt_with(id, "one", vec![text(1)]).unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "has the second turn", ended(2));
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent_paged(id, Some(64)).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "the first entries are left out of a 64-byte page");
    assert!(says(&page).iter().all(|line| line != "user: one"), "{:?}", says(&page));
    let whole = later.fetch_to_start(id);
    assert_eq!(user_attachments(&whole, 0), [kept_text(1, "a", "early\n")]);
    assert_eq!(later.read_attachment(id, 1).unwrap(), "early\n");
}

/// Task 3.3: the store's directories are the user's alone, and a kept
/// text can't be written.
#[test]
fn a_kept_text_is_the_users_alone_and_read_only() {
    let (mut dir, mut client) = agent_core("attach-private", &[]);
    let (script, _) = agent_script(&dir, "attach-private", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.attach_text(id, 1, "a", "secret\n").unwrap();
    let store = the_store(&dir);
    let file = store.join("1");
    assert!(std::fs::metadata(&file).unwrap().permissions().readonly());
    assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err(), "a kept text opens for writing");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&attachments_root(&dir)), 0o700);
        assert_eq!(mode(&store), 0o700);
        assert_eq!(mode(&file), 0o400);
    }
    #[cfg(windows)]
    {
        use brindle_remote_protocol::win::{Dacl, SYSTEM_SID, own_sid};
        let private = |path: &Path| Dacl::of_path(path).unwrap().allows_only(&[&own_sid().unwrap(), SYSTEM_SID]);
        assert!(private(&attachments_root(&dir)));
        assert!(private(&store));
        // A file takes its DACL from its directory by inheritance, and an
        // inherited DACL is never protected: it holds exactly the two
        // entries it inherits, and no other kind.
        let dacl = Dacl::of_path(&file).unwrap();
        let mut found: Vec<&str> = dacl.allowed.iter().map(|ace| ace.sid.as_str()).collect();
        found.sort_unstable();
        let own = own_sid().unwrap();
        let mut wanted = [own.as_str(), SYSTEM_SID];
        wanted.sort_unstable();
        assert!(dacl.others == 0 && found == wanted, "{dacl:?}");
    }
}

/// OpenSpec change `agents-prompt-images`, tasks 3.1 and 3.2: images and
/// large texts uploaded in pieces, sent to the agent, kept and read back.
mod images {
    use super::*;
    use support::fake_agent::{hash, png_bytes, prompt_summaries};

    /// What an agent that takes images offers, embedded texts too.
    const SEES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;
    const MIB: usize = 1024 * 1024;

    /// A fake agent offering `capabilities`, its prompts summed up, that
    /// answers `answers` prompts; gives the script, the summaries' file.
    fn summing_agent(dir: &TempDir, name: &str, capabilities: &str, answers: &[&str]) -> (PathBuf, PathBuf) {
        let (mut script, _) = initialized(&dir.path, name, capabilities);
        let summaries = script.record_prompts();
        script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
        for answer in answers {
            script.step("expect session/prompt").step(said(answer)).step(stop("end_turn"));
        }
        (script.write(), summaries)
    }

    fn upload(upload: u64) -> client::PromptAttachment {
        client::PromptAttachment::Upload { upload }
    }

    fn kept_image(id: u64, name: &str, bytes: usize) -> Attachment {
        Attachment::Image {
            id: AttachmentId(id),
            name: name.into(),
            kind: brindle_transcript::ImageType::Png,
            bytes: bytes as u64,
        }
    }

    /// Task 3.1: a 5 MiB image (the most there may be) goes to an agent
    /// that takes images as image content whose bytes have the same hash,
    /// is kept exactly as sent, and reads back the same a piece at a time.
    #[test]
    fn a_5_mib_image_reaches_the_agent_with_the_same_hash_and_reads_back_in_pieces() {
        let (mut dir, mut client) = agent_core("image-5mib", &[]);
        let (script, summaries) = summing_agent(&dir, "image-5mib", SEES, &["a cat"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let image = png_bytes(5 * MIB, 1);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "what is this?", vec![upload(1)]).unwrap();
        let log = client.transcript_until(id, "has the turn's end", ended(1));
        assert_eq!(user_attachments(&log, 0), [kept_image(1, "shot.png", image.len())]);
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[0], json!({"type": "text", "bytes": 13}));
        assert_eq!(
            parts[1],
            json!({"type": "image", "mimeType": "image/png", "bytes": image.len(), "hash": hash(&image)})
        );
        let store = the_store(&dir);
        assert_eq!(std::fs::read(store.join("1")).unwrap(), image, "kept as sent");
        assert!(std::fs::metadata(store.join("1")).unwrap().permissions().readonly());
        let read = client.read_bytes(id, 1).unwrap();
        assert_eq!((read.len(), hash(&read)), (image.len(), hash(&image)));
        // A read from past the end is empty, with the whole length.
        assert_eq!(client.read_piece(id, 1, image.len() as u64).unwrap(), (Vec::new(), image.len() as u64));
    }

    /// Task 3.1: an agent that doesn't take images gets a link to the kept
    /// file, which has the image's hash.
    #[test]
    fn an_agent_without_images_gets_a_link_to_the_kept_image() {
        let (mut dir, mut client) = agent_core("image-link", &[]);
        let (script, summaries) = summing_agent(&dir, "image-link", EMBEDS, &["can't see it"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let image = png_bytes(300 * 1024, 2);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "look", vec![upload(1)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
        let store = the_store(&dir);
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[1]["type"], "resource_link", "{parts:?}");
        assert_eq!(parts[1]["name"], "shot.png");
        assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
        assert_eq!(hash(&std::fs::read(store.join("1")).unwrap()), hash(&image));
    }

    /// Task 3.1: 8 MiB of images in one prompt (a line of about 11 MiB)
    /// reaches an agent that reads its stdin only later, whole.
    #[test]
    fn eight_mib_of_images_reach_a_slow_reading_agent_whole() {
        let (mut dir, mut client) = agent_core("image-8mib", &[]);
        let (mut script, _) = initialized(&dir.path, "image-8mib", SEES);
        let summaries = script.record_prompts();
        script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
        // It reads nothing more until the prompt has gone to its holder.
        let gate = script.gate();
        script.step("expect session/prompt").step(said("two pictures")).step(stop("end_turn"));
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
        client.transcript_until(id, "is ready", ready);
        let (one, two) = (png_bytes(4 * MIB, 3), png_bytes(4 * MIB, 4));
        client.upload(id, 1, client::UploadKind::Png, "one.png", &one).unwrap();
        client.upload(id, 2, client::UploadKind::Png, "two.png", &two).unwrap();
        client.prompt_with(id, "compare", vec![upload(1), upload(2)]).unwrap();
        gate.open();
        client.transcript_until(id, "has the turn's end", ended(1));
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert_eq!((parts[1]["bytes"].clone(), parts[1]["hash"].clone()), (json!(one.len()), json!(hash(&one))));
        assert_eq!((parts[2]["bytes"].clone(), parts[2]["hash"].clone()), (json!(two.len()), json!(hash(&two))));
    }

    /// Task 3.1 (design decision 3): a 3 MiB text, controls and all, is
    /// kept exactly as sent and linked, since it is past what is embedded;
    /// it reads back as sent.
    #[test]
    fn a_3_mib_text_is_kept_exactly_as_sent_and_linked() {
        let (mut dir, mut client) = agent_core("text-3mib", &[]);
        let (script, summaries) = summing_agent(&dir, "text-3mib", EMBEDS, &["read it"]);
        let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
        client.transcript_until(id, "is ready", ready);
        let line = "\u{1b}[31merror\u{1b}[0m: é\u{7}\n";
        let text = line.repeat(3 * MIB / line.len());
        client.attach_text(id, 1, "cargo test", &text).unwrap();
        client.prompt_with(id, "why?", vec![upload(1)]).unwrap();
        client.transcript_until(id, "has the turn's end", ended(1));
        let store = the_store(&dir);
        assert_eq!(std::fs::read(store.join("1")).unwrap(), text.as_bytes(), "kept as sent, not cleaned");
        let parts = &prompt_summaries(&summaries)[0];
        assert_eq!(parts[1]["type"], "resource_link", "{parts:?}");
        assert!(names_kept(&parts[1], &store, 1), "{}", parts[1]);
        assert_eq!(client.read_attachment(id, 1).unwrap(), text);
    }

    /// Task 3.2: a wrong type, an incomplete upload, a second upload on
    /// one connection and a connection closed mid-upload each leave no
    /// file, and the refusals say why.
    #[test]
    fn a_failed_or_abandoned_upload_leaves_no_file() {
        let (mut dir, mut client) = agent_core("image-failures", &[]);
        let (script, _) = agent_script(&dir, "image-failures", &[]);
        let (id, _) = spawned(&mut client, &mut dir, detached(&script));
        client.transcript_until(id, "is ready", ready);
        let refusal = |result: Result<(), client::ErrorMessage>| result.unwrap_err().message;

        let jpeg = b"\xff\xd8\xff\xe0 not a png at all";
        assert_eq!(
            refusal(client.upload(id, 1, client::UploadKind::Png, "a.png", jpeg)),
            format!("session {id}: upload 1's bytes are a JPEG image, not a PNG")
        );
        let store = the_store(&dir);
        assert_eq!(files_in(&store), Vec::<String>::new());

        client.upload_begin(id, 2, client::UploadKind::Png, "b.png", 64).unwrap();
        client.upload_pieces(id, 2, &png_bytes(20, 5));
        assert_eq!(
            refusal(client.upload_end(id, 2)),
            format!("session {id}: upload 2 is incomplete: 20 of its 64 bytes arrived")
        );
        assert_eq!(files_in(&store), Vec::<String>::new());

        client.upload_begin(id, 3, client::UploadKind::Png, "c.png", 8).unwrap();
        assert_eq!(
            refusal(client.upload_begin(id, 4, client::UploadKind::Png, "d.png", 8)),
            format!("session {id}: upload 3 is still being sent on this connection; one upload goes at a time")
        );
        client.upload_pieces(id, 3, &png_bytes(8, 6));
        client.upload_end(id, 3).unwrap();
        assert_eq!(files_in(&store), ["3"], "ids stay taken: 1 and 2 were refused");

        let text = b"not \xff utf-8";
        assert_eq!(
            refusal(client.upload(id, 5, client::UploadKind::Text, "e.txt", text)),
            format!("session {id}: upload 5 isn't text: its bytes aren't UTF-8")
        );
        assert_eq!(files_in(&store), ["3"]);

        // A connection that goes mid-upload abandons it, and its untaken
        // upload goes with it.
        client.upload_begin(id, 6, client::UploadKind::Png, "f.png", 4 * MIB).unwrap();
        client.upload_pieces(id, 6, &png_bytes(MIB, 7));
        holds(&store, &["3", "5"]);
        drop(client);
        holds(&store, &[]);
    }

    /// Task 3.2 (design decision 10): a waiting prompt keeps its image
    /// across a core's kill, and the next core sends it read again.
    #[test]
    fn a_waiting_prompt_keeps_its_image_across_a_core_restart() {
        let token = "token-image-killed";
        let (mut dir, mut client) = agent_core("image-killed", &[]);
        let (mut script, record) = initialized(&dir.path, "image-killed", SEES);
        let summaries = script.record_prompts();
        script
            .step("expect session/new")
            .step(r#"respond {"sessionId":"s1"}"#)
            .step("expect session/prompt")
            .step(ask("perm-1"))
            .step(r#"expect-response "perm-1""#);
        let gate = script.gate();
        script.step(said("first turn")).step(stop("end_turn"));
        let finished = script.reached();
        script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
        let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
        client.transcript_until(id, "is ready", ready);
        client.prompt(id, "one").unwrap();
        let log = client.transcript_until(id, "waits on the permission", blocked);
        let image = png_bytes(MIB + 7, 8);
        client.upload(id, 1, client::UploadKind::Png, "shot.png", &image).unwrap();
        client.prompt_with(id, "two", vec![upload(1)]).unwrap();
        client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
        answered(&record, 1);

        let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
            gate.open();
            reaches(&finished);
        });
        client.reconnect_replay();
        let log = client.transcript_until(id, "has the second turn's end", |log| {
            says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
        });
        assert_eq!(user_attachments(&log, 1), [kept_image(1, "shot.png", image.len())]);
        let parts = &prompt_summaries(&summaries)[1];
        assert_eq!(parts[1]["hash"], json!(hash(&image)), "{parts:?}");
        assert_eq!(files_in(&the_store(&dir)), ["1"]);
    }

    /// Task 3.2 (design decision 10): an upload in flight when the core is
    /// killed leaves nothing once the next core has adopted the session.
    #[test]
    fn an_upload_in_flight_at_a_core_restart_leaves_nothing_after_adoption() {
        let token = "token-image-in-flight";
        let (mut dir, mut client) = agent_core("image-in-flight", &[]);
        let (script, _) = agent_script(&dir, "image-in-flight", &[]);
        let (id, _) = spawned(&mut client, &mut dir, detached(&script));
        client.transcript_until(id, "is ready", ready);
        client.upload_begin(id, 1, client::UploadKind::Png, "shot.png", 2 * MIB).unwrap();
        client.upload_pieces(id, 1, &png_bytes(MIB, 9));
        let store = the_store(&dir);
        holds(&store, &["1"]);
        let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
        client.reconnect_replay();
        holds(&store, &[]);
        // The connection that returned uploads again.
        client.attach_text(id, 1, "notes", "after\n").unwrap();
        assert_eq!(files_in(&store).len(), 1, "{:?}", files_in(&store));
    }
}

// OpenSpec change `agents-option-defaults`: a profile's starting values.

fn starting(option: &str, text: &str) -> client::StartingOption {
    client::StartingOption { option: option.into(), value: client::StartingValue::Text { text: text.into() } }
}

/// The `session/set_*` requests the agent was sent, with their params.
fn sets(record: &Path) -> Vec<(String, Value)> {
    recorded(record)
        .iter()
        .filter(|line| line["method"].as_str().is_some_and(|method| method.starts_with("session/set_")))
        .map(|line| (line["method"].as_str().unwrap_or_default().to_owned(), line["params"].clone()))
        .collect()
}

#[test]
fn starting_values_are_set_in_order_before_the_agent_is_ready_and_then_the_prompt_goes() {
    let (mut dir, mut client) = agent_core("agent-starting", &[]);
    let (mut script, record) = with_options(&dir.path, "starting", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let held = script.gate();
    // The model first, then the mode: request 4; the one the agent
    // doesn't offer is a notice, then the toggle it refuses.
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}")
        .step("expect session/set_config_option")
        .step(r#"respond-error -32602 "not on this plan""#)
        .step("expect session/prompt")
        .step(said("planned"))
        .step(stop("end_turn"));
    let spawn = client::SpawnAgent {
        options: vec![
            starting("mode", "Plan"),
            starting("speed", "fast"),
            starting("model", "Sonnet"),
            client::StartingOption { option: "Fast".into(), value: client::StartingValue::Flag { on: true } },
        ],
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    until("the agent gets the model's set", TIMEOUT, || {
        methods(&record).contains(&"session/set_config_option".to_owned()).then_some(())
    });
    // Not ready while a value is set: a prompt is queued (`agents-fast-start`),
    // which this case takes back to send its own once the agent is ready.
    client.prompt(id, "early").unwrap();
    client.unqueue(id).unwrap();
    let log = client.transcript(id);
    assert_eq!(*log.agent(), AgentState::starting_in(StartStage::Applying));
    assert_eq!(log.options().len(), 3);

    held.open();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(current(&log, "fast").as_deref(), Some("false"));
    assert_eq!(
        notices(&log),
        [
            "Mode: Plan",
            "the profile's starting option \"speed\" isn't one the agent offers",
            "the agent didn't change Fast to on: not on this plan",
        ]
    );
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has the turn", ended(1));
    assert_eq!(
        sets(&record),
        [
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "model", "value": "sonnet"})),
            ("session/set_mode".to_owned(), json!({"sessionId": "s1", "modeId": "plan"})),
            ("session/set_config_option".to_owned(), json!({"sessionId": "s1", "configId": "fast", "type": "boolean", "value": true})),
        ]
    );
    assert_eq!(methods(&record).last().map(String::as_str), Some("session/prompt"));
}

#[test]
fn a_continuing_spawn_sends_no_set_and_a_continue_sets_the_kept_value_back() {
    let (mut dir, mut client) = agent_core("agent-starting-continue", &[]);
    // A spawn continuing a conversation.
    let (mut script, record) = initialized(&dir.path, "starting-continuing", RESUME_ONLY);
    script.step("expect session/resume").step(options_answer("default", false));
    let cwd = dir.path.display().to_string();
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd }),
        options: vec![starting("mode", "plan")],
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", |log| ready(log) && log.options().len() == 3);
    assert_eq!(current(&log, "mode").as_deref(), Some("default"));
    assert_eq!(methods(&record), ["initialize", "session/resume"]);

    // A new conversation whose values were set, its agent exited, then
    // continued: the profile's value isn't set again, but the
    // conversation's, which the agent forgot, is set back
    // (agents-option-restore).
    let (mut script, _) = with_options(&dir.path, "starting-set", RESUME_ONLY);
    script.step("expect session/set_mode").step("respond {}");
    let gate = script.gate();
    script.step("exit 1");
    let spawn = client::SpawnAgent { options: vec![starting("mode", "plan")], ..detached(&script.write()) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready in plan", |log| ready(log) && current(log, "mode").as_deref() == Some("plan"));
    gate.open();
    client.transcript_until(id, "has the agent's exit", agent_exited);
    let (mut again, record) = initialized(&dir.path, "starting-set-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step(options_answer("default", false))
        .step("expect session/set_mode")
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(methods(&record), ["initialize", "session/resume", "session/set_mode"]);
    assert_eq!(notices(&log).last().map(String::as_str), Some(SET_BACK_MODE));
}

#[test]
fn a_spawn_past_the_starting_values_bounds_is_refused_and_nothing_starts() {
    let (_dir, mut client) = agent_core("agent-starting-bounds", &[]);
    let options = (0..=client::MAX_STARTING_OPTIONS).map(|n| starting(&format!("o{n}"), "x")).collect();
    let refusal = client.spawn_agent_reply(client::SpawnAgent { options, ..client_agent(Path::new("x")) });
    match refusal {
        ToClient::Error(error) => assert_eq!(error.message, "a session takes at most 32 starting values"),
        other => panic!("expected ERROR, got {other:?}"),
    }
    let refusal = client.spawn_agent_reply(client::SpawnAgent {
        options: vec![starting("mode", "pl\u{1b}an")],
        ..client_agent(Path::new("x"))
    });
    match refusal {
        ToClient::Error(error) => {
            assert_eq!(error.message, "a starting value's option or text holds a control character");
        }
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty());
}

#[test]
fn a_set_out_at_a_core_kill_is_answered_to_the_new_core_and_the_rest_are_set() {
    let token = "token-agent-starting-kill";
    let (mut dir, mut client) = agent_core("agent-starting-kill", &[]);
    let (mut script, record) = with_options(&dir.path, "starting-kill", RESUME_AND_LOAD);
    script.step("expect session/set_config_option");
    let late = script.gate();
    script
        .step(format!("respond {}", json!({"configOptions": config_options("sonnet")})))
        .step("expect session/set_mode")
        .step("respond {}");
    let spawn = client::SpawnAgent {
        options: vec![starting("mode", "plan"), starting("model", "sonnet")],
        ..detached(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    until("the agent gets the model's set", TIMEOUT, || {
        methods(&record).contains(&"session/set_config_option".to_owned()).then_some(())
    });

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let log = client.transcript(id);
    assert_eq!(*log.agent(), AgentState::starting_in(StartStage::Applying));
    assert_eq!(current(&log, "model").as_deref(), Some("opus"), "the old value until the agent says");
    late.open();
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(current(&log, "model").as_deref(), Some("sonnet"));
    assert_eq!(current(&log, "mode").as_deref(), Some("plan"));
    assert_eq!(
        methods(&record),
        ["initialize", "session/new", "session/set_config_option", "session/set_mode"]
    );
}

// --- the agent's commands (OpenSpec change `agents-client-terminals`) ----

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

#[cfg(target_os = "linux")]
fn gone(pid: u32) -> bool {
    eventually(limit(Duration::from_secs(10)), || !Path::new(&format!("/proc/{pid}")).exists())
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

// --- File searches (OpenSpec change `agents-file-mentions`, task 3.2) ----

/// A working directory for searches: files at two depths, hidden ones, and
/// ones under directories a search never descends.
fn search_tree(dir: &TempDir) -> PathBuf {
    let work = dir.path.join("work");
    for file in [
        "README.md",
        "src/main.rs",
        "src/agent/mail.rs",
        "docs/main.md",
        ".env",
        ".config/main.toml",
        ".git/main.rs",
        "target/debug/main.rs",
        "node_modules/x/main.js",
    ] {
        let path = work.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
    }
    work
}

#[test]
fn a_client_searches_its_agent_sessions_directory_through_the_core() {
    let (mut dir, mut client) = agent_core("agent-find-files", &[]);
    assert!(client.welcome.as_ref().unwrap().find_files, "protocol 4 offers file searches");
    let work = search_tree(&dir);
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);

    // Best first, relative with `/`, the skipped directories and hidden
    // entries left out.
    let found = client.find_files(id, "main").unwrap();
    assert_eq!(found.query, "main");
    assert_eq!(found.paths, ["src/main.rs", "docs/main.md"]);
    assert!(!found.partial);
    let found = client.find_files(id, "ma").unwrap();
    assert_eq!(found.paths, ["src/main.rs", "docs/main.md", "src/agent/mail.rs"]);
    // `\` reads as `/`, and a leading dot shows hidden entries.
    assert_eq!(client.find_files(id, "src\\ma").unwrap().paths, ["src/main.rs", "src/agent/mail.rs"]);
    assert_eq!(client.find_files(id, ".").unwrap().paths.len(), 6, "every file but the skipped ones");
    assert_eq!(client.find_files(id, ".con").unwrap().paths, [".config/main.toml"]);
    assert!(client.find_files(id, "zzz").unwrap().paths.is_empty());

    // Refused: a query past its bound, a session that isn't there, one that
    // isn't attached to this client, and a terminal session.
    let refusal = client.find_files(id, &"a".repeat(257)).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a file search takes a query of at most 256 bytes, not 257"));
    assert_eq!(client.find_files(999, "ma").unwrap_err().message, "no session 999");
    let mut other = TestClient::hello(&dir.path, "token-other");
    assert_eq!(other.find_files(id, "ma").unwrap_err().message, format!("session {id} isn't attached to this client"));
    #[cfg(unix)]
    let shell = client_shell("read x");
    #[cfg(windows)]
    let shell = client_shell("set /p x=");
    let (terminal, shell_pid) = client.spawn(shell);
    dir.track(shell_pid);
    assert_eq!(
        client.find_files(terminal, "ma").unwrap_err().message,
        format!("session {terminal} is not an agent session")
    );

    // A protocol 3 client is offered none, and refused one.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    assert!(!old.welcome.as_ref().unwrap().find_files);
    assert_eq!(old.find_files(id, "ma").unwrap_err().message, "AGENT_FIND_FILES needs client protocol 4");

    // A directory gone under the session: the search says so, and the
    // session runs on. (Windows keeps the agent's working directory.)
    #[cfg(unix)]
    {
        std::fs::remove_dir_all(&work).unwrap();
        let refusal = client.find_files(id, "ma").unwrap_err().message;
        assert!(
            refusal.starts_with(&format!("session {id}: can't read the session's directory {}: ", work.display())),
            "{refusal}"
        );
        assert!(listed(&mut client, id).is_some());
    }
}

#[test]
fn a_file_search_never_leaves_the_sessions_directory() {
    let (mut dir, mut client) = agent_core("agent-find-inside", &[]);
    let work = search_tree(&dir);
    std::fs::write(dir.path.join("outside-main.rs"), "x").unwrap();
    std::fs::create_dir_all(dir.path.join("elsewhere")).unwrap();
    std::fs::write(dir.path.join("elsewhere/main.rs"), "x").unwrap();
    // A link to a directory outside is never followed; a link to a file is
    // listed by its own path. (Windows links need a privilege; the
    // platform reader's own test covers junctions there.)
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path.join("elsewhere"), work.join("away")).unwrap();
        std::os::unix::fs::symlink(dir.path.join("outside-main.rs"), work.join("linked-main.rs")).unwrap();
    }
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    let found = client.find_files(id, "main").unwrap().paths;
    assert!(found.iter().all(|path| !path.contains("..") && !path.starts_with('/')), "{found:?}");
    assert!(!found.iter().any(|path| path.starts_with("away/")), "{found:?}");
    #[cfg(unix)]
    assert!(found.iter().any(|path| path == "linked-main.rs"), "{found:?}");
    // A query naming a way out is only matched against what is inside.
    assert!(client.find_files(id, "../elsewhere").unwrap().paths.is_empty());
}

/// OpenSpec change `agents-file-mentions-ignore-files`, task 3.2: a
/// session in a repository's subdirectory leaves out what the repository's
/// ignore files leave out, above and below it, as git and `rg` would.
#[test]
fn a_file_search_leaves_out_what_the_repositorys_ignore_files_do() {
    let (mut dir, mut client) = agent_core("agent-find-ignored", &[]);
    let repo = dir.path.join("repo");
    let work = repo.join("crates").join("core");
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(&repo.join(".git").join("info").join("exclude"), "*.local\n");
    write(&repo.join(".gitignore"), "*.gen.rs\ndist/\n");
    write(&repo.join("top.rs"), "x");
    write(&work.join(".ignore"), "*.bak\n");
    write(&work.join("src").join(".gitignore"), "!keep.gen.rs\n");
    // A nested repository reads only its own `.gitignore`.
    std::fs::create_dir_all(work.join("vendor").join("lib").join(".git")).unwrap();
    // Past its bound, a `.gitignore` is passed over.
    write(&work.join("big").join(".gitignore"), &format!("*.rs\n{}", "#\n".repeat(128 * 1024)));
    for file in [
        "lib.rs",
        "lib.gen.rs",
        "dist/main.js",
        "src/keep.gen.rs",
        "src/drop.gen.rs",
        "a.bak",
        "a.local",
        "vendor/lib/a.gen.rs",
        "big/x.rs",
    ] {
        write(&work.join(file), "x");
    }
    // A linked `.gitignore` isn't read. (Windows links need a privilege.)
    #[cfg(unix)]
    {
        write(&dir.path.join("elsewhere.gitignore"), "*.rs\n");
        write(&work.join("linked").join("y.rs"), "x");
        std::os::unix::fs::symlink(dir.path.join("elsewhere.gitignore"), work.join("linked").join(".gitignore"))
            .unwrap();
    }
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    let found = client.find_files(id, "").unwrap();
    #[cfg(unix)]
    let expected = ["lib.rs", "big/x.rs", "linked/y.rs", "src/keep.gen.rs", "vendor/lib/a.gen.rs"];
    #[cfg(windows)]
    let expected = ["lib.rs", "big/x.rs", "src/keep.gen.rs", "vendor/lib/a.gen.rs"];
    assert_eq!(found.paths, expected);
    assert!(!found.partial);
}

/// `process R8`'s exception is bounded: a core runs at most four searches
/// at once. With four held at `BRINDLE_TEST_SEARCH_GATE`, a fifth is
/// refused and the session runs on; once the gate opens the four are
/// answered, and the next search is taken again.
#[test]
fn a_fifth_file_search_at_once_is_refused_until_one_ends() {
    const SWITCH: &str = "BRINDLE_TEST_SEARCH_GATE";
    if skip_without_switch(SWITCH) {
        return;
    }
    let mut dir = TempDir::new("agent-find-busy");
    let gate = dir.path.join("search-gate");
    let named = gate.display().to_string();
    start_core(&dir.path, &[(SWITCH, named.as_str())]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-agent-find-busy");
    dir.track(client.core_pid());
    let work = search_tree(&dir);
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);

    // The core takes each request in turn, so the four are running when
    // the fifth arrives, and none can end before the gate opens.
    let held: Vec<_> = (0..4).map(|_| client.start_find_files(id, "main")).collect();
    let refusal = client.find_files(id, "main").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: too many file searches are running"));
    assert!(listed(&mut client, id).is_some());

    std::fs::write(&gate, "open").unwrap();
    for req in held {
        assert_eq!(client.files_reply(id, req).unwrap().paths, ["src/main.rs", "docs/main.md"]);
    }
    // Their places are free again.
    assert_eq!(client.find_files(id, "ma").unwrap().paths.len(), 3);
}

// --- Directory lookups (OpenSpec change `agents-directory-picker`, task 3.2) ----

/// The text of `path` as a lookup answers it: the core's own spelling of an
/// absolute directory (a temporary directory may sit behind a link).
fn spelled(path: &Path) -> String {
    path.display().to_string()
}

#[test]
fn a_client_checks_paths_and_completes_a_typed_one_through_the_core() {
    let (dir, mut client) = agent_core("find-dirs", &[]);
    assert!(client.welcome.as_ref().unwrap().find_dirs, "protocol 4 offers directory lookups");
    let work = dir.path.join("work");
    for folder in ["api", "web", "Apps", ".hidden", "docs/guide"] {
        std::fs::create_dir_all(work.join(folder)).unwrap();
    }
    std::fs::write(work.join("a.txt"), "x").unwrap();
    let work_text = spelled(&work);
    let sep = std::path::MAIN_SEPARATOR;

    // Checks answer in order: a directory, a file, a missing path.
    let file = spelled(&work.join("a.txt"));
    let gone = spelled(&work.join("gone"));
    let found = client.find_dirs(&[&work_text, &file, &gone], None).unwrap();
    assert_eq!(found.checked, [Some(work_text.clone()), None, None]);
    assert!(found.complete.is_none());

    // A path ending in a separator lists the folders of that directory, a
    // folder and not a file, no hidden ones, sorted without regard to case.
    let found = client.find_dirs(&[], Some(&format!("{work_text}{sep}"))).unwrap();
    let completion = found.complete.unwrap();
    assert_eq!(completion.dir.as_deref(), Some(work_text.as_str()));
    assert_eq!(completion.names, ["api", "Apps", "docs", "web"]);
    assert!(!completion.partial);

    // A start narrows them; a dot shows the hidden ones.
    let typed = format!("{work_text}{sep}a");
    let completion = client.find_dirs(&[], Some(&typed)).unwrap().complete.unwrap();
    // Windows names match without regard to case, so `a` also starts `Apps`.
    let starting_a: &[&str] = if cfg!(windows) { &["api", "Apps"] } else { &["api"] };
    assert_eq!((completion.dir, completion.names), (None, starting_a.iter().map(|name| name.to_string()).collect::<Vec<_>>()));
    let typed = format!("{work_text}{sep}.");
    let completion = client.find_dirs(&[], Some(&typed)).unwrap().complete.unwrap();
    assert_eq!(completion.names, [".hidden"]);

    // Refused: nothing asked, a relative path, too many checks, a folder
    // that can't be read.
    assert_eq!(
        client.find_dirs(&[], None).unwrap_err().message,
        "a directory lookup needs a path to check or complete"
    );
    assert_eq!(client.find_dirs(&[], Some("src/api")).unwrap_err().message, "src/api isn't an absolute path");
    let many = vec![work_text.as_str(); 33];
    assert_eq!(
        client.find_dirs(&many, None).unwrap_err().message,
        "a directory lookup checks at most 32 paths, not 33"
    );
    let typed = format!("{gone}{sep}x");
    let refusal = client.find_dirs(&[], Some(&typed)).unwrap_err().message;
    assert!(refusal.starts_with(&format!("can't read {gone}")), "{refusal}");

    // A protocol 3 client is offered none, and refused one.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    assert!(!old.welcome.as_ref().unwrap().find_dirs);
    assert_eq!(old.find_dirs(&[&work_text], None).unwrap_err().message, "FIND_DIRS needs client protocol 4");
}

#[test]
fn a_home_relative_path_is_the_cores_users_home() {
    let (_dir, mut client) = agent_core("find-dirs-home", &[]);
    // The core's own home, as an agent's `~` is: the environment it was
    // started with, so only the shape is checked here.
    let found = client.find_dirs(&["~"], Some("~/")).unwrap();
    let home_dir = found.checked[0].clone().expect("the core has a home directory");
    assert!(Path::new(&home_dir).is_absolute(), "{home_dir}");
    assert_eq!(found.complete.unwrap().dir, Some(home_dir));
}

/// `process R8`'s exception is bounded and shared: with four lookups held at
/// `BRINDLE_TEST_SEARCH_GATE`, a fifth is refused and the core runs on;
/// once the gate opens the four are answered.
#[test]
fn a_fifth_directory_lookup_at_once_is_refused_until_one_ends() {
    const SWITCH: &str = "BRINDLE_TEST_SEARCH_GATE";
    if skip_without_switch(SWITCH) {
        return;
    }
    let mut dir = TempDir::new("find-dirs-busy");
    let gate = dir.path.join("search-gate");
    let named = gate.display().to_string();
    start_core(&dir.path, &[(SWITCH, named.as_str())]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-find-dirs-busy");
    dir.track(client.core_pid());
    let here = spelled(&dir.path);
    let held: Vec<_> = (0..4).map(|_| client.start_find_dirs(&[&here], None)).collect();
    assert_eq!(client.find_dirs(&[&here], None).unwrap_err().message, "too many directory lookups are running");

    std::fs::write(&gate, "open").unwrap();
    for req in held {
        assert_eq!(client.dirs_reply(req).unwrap().checked, [Some(here.clone())]);
    }
    assert_eq!(client.find_dirs(&[&here], None).unwrap().checked, [Some(here.clone())]);
}

/// `SPAWN_AGENT`'s `cwd_required`: a directory that isn't there is refused
/// naming it and nothing starts; one that is is the agent's; without the
/// field the home directory still stands in.
#[test]
fn a_required_directory_that_is_missing_is_refused_and_one_that_is_there_is_used() {
    let (mut dir, mut client) = agent_core("agent-required-cwd", &[]);
    let work = dir.path.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let gone = dir.path.join("gone");
    let (script, record) = agent_script(&dir, "required", &[]);

    let refused = client::SpawnAgent {
        cwd: Some(spelled(&gone)),
        cwd_required: true,
        ..client_agent(&script)
    };
    match client.spawn_agent_reply(refused) {
        ToClient::Error(error) => assert_eq!(error.message, format!("{} isn't a directory here", gone.display())),
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty(), "nothing was started");
    assert!(!record.exists() || recorded(&record).is_empty(), "the agent never ran");

    // Relative or none is as much a refusal as a missing one.
    for cwd in [Some("src".to_string()), None] {
        let spawn = client::SpawnAgent { cwd, cwd_required: true, ..client_agent(&script) };
        assert!(matches!(client.spawn_agent_reply(spawn), ToClient::Error(_)));
    }

    let given = client::SpawnAgent {
        cwd: Some(spelled(&work)),
        cwd_required: true,
        ..client_agent(&script)
    };
    let (id, _) = spawned(&mut client, &mut dir, given);
    client.transcript_until(id, "is ready", ready);
    let sent = recorded(&record);
    assert_eq!(Path::new(sent[1]["params"]["cwd"].as_str().unwrap()), work);

    // Not required, a missing directory still starts the agent at home.
    let (script, record) = agent_script(&dir, "unrequired", &[]);
    let spawn = client::SpawnAgent { cwd: Some(spelled(&gone)), ..client_agent(&script) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    let given = recorded(&record)[1]["params"]["cwd"].as_str().unwrap().to_owned();
    assert!(Path::new(&given).is_absolute() && Path::new(&given) != gone, "{given}");
}

// OpenSpec change `agents-plans`, tasks 3.1–3.3: the agent's plans through
// a real core and holder.

/// The log's plans as `id done/total` (or `id markdown`), in order.
fn plans_of(log: &Transcript) -> Vec<String> {
    log.plans().iter().map(|plan| format!("{} {}", plan.id, plan_progress(plan))).collect()
}

fn plans_are(wanted: &'static [&'static str]) -> impl FnMut(&Transcript) -> bool {
    move |log| plans_of(log) == wanted
}

/// Task 3.1: each update replaces the plan the client holds, a named plan
/// is removed by its id, a finished plan stays through a new prompt, and a
/// client that attaches later is replayed the plans.
#[test]
fn a_plan_reaches_the_client_each_update_replacing_it_and_a_later_attach_gets_it() {
    let (mut dir, mut client) = agent_core("agent-plans", &[]);
    let (mut script, _) = started(&dir.path, "plans");
    script
        .step("expect session/prompt")
        .step(plan(&[("Read the test", "in_progress"), ("Fix it", "pending")]))
        .step(named_plan("design", &[("Sketch", "pending")]))
        .step(plan(&[("Read the test", "completed"), ("Fix it", "in_progress")]))
        .step(plan_removed("design"))
        .step(plan(&[("Read the test", "completed"), ("Fix it", "completed")]))
        .step(said("done"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(said("again"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "has the turn's end", ended(1));
    assert_eq!(plans_of(&log), [" 2/2"]);
    assert_in_order(&client.events(id), &[
        r#"plan "" 0/2"#,
        r#"plan "design" 0/1"#,
        r#"plan "" 1/2"#,
        r#"plan removed "design""#,
        r#"plan "" 2/2"#,
    ]);
    // Finished, it stays through the next prompt and its turn.
    client.prompt(id, "two").unwrap();
    let live = client.transcript_until(id, "has the second turn's end", ended(2));
    assert_eq!(plans_of(&live), [" 2/2"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(later.transcript(id), live);
    assert_eq!(later.events(id).iter().filter(|event| kind(event) == "plan").count(), 1);
}

/// Task 3.1: a dismissal reaches the attached client and a later one's
/// replay, the agent isn't told, the plan stays away when the agent sends
/// it unchanged and comes back when the agent changes it; dismissing all,
/// and a plan the session doesn't hold.
#[test]
fn a_dismissed_plan_stays_away_until_the_agent_changes_it() {
    let (mut dir, mut client) = agent_core("agent-plans-dismiss", &[]);
    let (mut script, record) = started(&dir.path, "dismiss");
    script
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "in_progress")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "in_progress")]))
        .step(said("same"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Fix it", "completed")]))
        .step(said("changed"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    let log = client.transcript_until(id, "has the first turn's end", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.plans().len() == 2
    });
    assert_eq!(plans_of(&log), ["steps 0/1", "design markdown"]);

    client.dismiss_plan(id, Some("steps")).unwrap();
    client.transcript_until(id, "has put the checklist away", plans_are(&["design markdown"]));
    assert!(client.events(id).iter().any(|event| shape(event) == r#"plan removed "steps""#));
    assert_eq!(
        client.dismiss_plan(id, Some("steps")).unwrap_err().message,
        format!("session {id}: the session has no plan \"steps\"")
    );
    // The agent isn't told.
    assert_eq!(methods(&record), ["initialize", "session/new", "session/prompt"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    assert_eq!(plans_of(&later.transcript(id)), ["design markdown"]);
    // Sent unchanged, it stays away.
    later.prompt(id, "two").unwrap();
    // (The first turn said nothing, so this is the agent's first message.)
    let log = later.transcript_until(id, "has the second turn's end", ended(1));
    assert_eq!(plans_of(&log), ["design markdown"]);
    // Every plan put away, then none left to put away.
    later.dismiss_plan(id, None).unwrap();
    later.transcript_until(id, "holds no plan", plans_are(&[]));
    assert_eq!(
        later.dismiss_plan(id, None).unwrap_err().message,
        format!("session {id}: the session has no plan")
    );
    // Changed, it is back.
    later.prompt(id, "three").unwrap();
    let log = later.transcript_until(id, "has the third turn's end", ended(2));
    assert_eq!(plans_of(&log), ["steps 1/1"]);
    assert_eq!(prompts(&record), ["one", "two", "three"]);
}

/// A detached session whose agent sent an unnamed plan and checklist
/// `steps` in its first turn, `steps` then dismissed, and that sends
/// `steps` unchanged in its second turn. Gives the session, its agent's
/// pid and the log.
fn with_a_dismissed_plan(client: &mut TestClient, dir: &mut TempDir, name: &str) -> (SessionId, u32, Transcript) {
    let (mut script, _) = started(&dir.path, name);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("same"))
        .step(stop("end_turn"));
    let (id, pid) = spawned(client, dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's plans", |log| {
        matches!(log.turn(), TurnState::Ended { .. }) && log.plans().len() == 2
    });
    client.dismiss_plan(id, Some("steps")).unwrap();
    let log = client.transcript_until(id, "has put the checklist away", plans_are(&[" 0/1"]));
    listed(client, id);
    (id, pid, log)
}

/// Task 3.2: the plans and the dismissed record survive a core kill.
#[test]
fn plans_and_a_dismissal_survive_a_core_kill() {
    let token = "token-agent-plans-kill";
    let (mut dir, mut client) = agent_core("agent-plans-kill", &[]);
    let (id, pid, before) = with_a_dismissed_plan(&mut client, &mut dir, "plans-kill");

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(client.transcript(id), before);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn's end", ended(1));
    assert_eq!(plans_of(&log), [" 0/1"], "the dismissed checklist stays away");
}

/// Task 3.3: the plans stay through the agent's exit, a stopped agent's
/// plan can be dismissed, and a Continue by resume keeps them.
#[test]
fn plans_stay_through_an_exit_and_a_continue_by_resume() {
    let (mut dir, mut client) = agent_core("agent-plans-resume", &[]);
    let (mut script, _) = continuable(&dir.path, "plans-resume", RESUME_AND_LOAD);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "completed")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    let log = kept(&mut client, id, "has the agent's exit", agent_exited);
    assert_eq!(plans_of(&log), [" 1/1", "design markdown"]);
    client.dismiss_plan(id, Some("design")).unwrap();
    client.transcript_until(id, "has put the text away", plans_are(&[" 1/1"]));

    let (mut again, _) = initialized(&dir.path, "plans-resume-again", RESUME_ONLY);
    again
        .step("expect session/resume")
        .step("respond {}")
        .step("expect session/prompt")
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("second"))
        .step(stop("end_turn"));
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(plans_of(&log), [" 1/1"]);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "has the second turn", ended(2));
    assert_eq!(plans_of(&log), [" 1/1"], "the dismissed text sent unchanged stays away");
}

/// Task 3.3: a muted `session/load` replay leaves one copy of each plan,
/// brings back no dismissed one, and isn't counted among the updates it
/// left out.
#[test]
fn a_muted_loads_replayed_plans_apply_once_uncounted() {
    let (mut dir, mut client) = agent_core("agent-plans-load", &[]);
    let (mut script, _) = continuable(&dir.path, "plans-load", LOAD_ONLY);
    script
        .step("expect session/prompt")
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("first"))
        .step(stop("end_turn"));
    let gate = script.gate();
    script.step("exit 1");
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn", ended(1));
    gate.open();
    kept(&mut client, id, "has the agent's exit", agent_exited);
    client.dismiss_plan(id, Some("steps")).unwrap();
    client.transcript_until(id, "has put the checklist away", plans_are(&[" 0/1"]));

    let (mut again, _) = initialized(&dir.path, "plans-load-again", LOAD_ONLY);
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(plan(&[("Fix it", "in_progress")]))
        .step(named_plan("steps", &[("Test it", "pending")]))
        .step(said("first"))
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(plans_of(&log), [" 0/1"]);
    assert_eq!(says(&log), ["user: one", "agent: first"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}

/// Task 3.3: a load into a fresh log (a conversation continued by a new
/// session) rebuilds the plans from its replay.
#[test]
fn a_load_into_a_fresh_log_rebuilds_the_plans() {
    let (mut dir, mut client) = agent_core("agent-plans-fresh", &[]);
    let (mut script, _) = initialized(&dir.path, "plans-fresh", RESUME_AND_LOAD);
    script
        .step("expect session/load")
        .step(user_said("hi"))
        .step(plan(&[("Fix it", "completed"), ("Ship it", "pending")]))
        .step(markdown_plan("design", "# Migration", "/p/PLAN.md"))
        .step(said("hello"))
        .step("respond {}");
    let cwd = dir.path.display().to_string();
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd }),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(plans_of(&log), [" 1/2", "design markdown"]);
    let design = log.plan("design").expect("the text");
    assert!(matches!(&design.body, brindle_transcript::PlanBody::Markdown { text, path: Some(path), cut: false }
        if text == "# Migration" && path == "/p/PLAN.md"));
}

/// Task 3.3: a client attaching to a conversation longer than a page gets
/// the newest page of entries and the plans whole.
#[test]
fn an_attach_to_a_long_conversation_gets_the_plans_whole() {
    let (mut dir, mut client) = agent_core("agent-plans-page", &[]);
    let (mut script, _) = started(&dir.path, "plans-page");
    script.step("expect session/prompt").step(plan(&[("Fix it", "in_progress")]));
    long_reply(&mut script, MESSAGES, MESSAGE_BYTES);
    script.step(markdown_plan("design", "# Migration", "/p/PLAN.md")).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, detached(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "talk").unwrap();
    let live = client.transcript_until(id, "has the turn's end", |log| {
        said_all(MESSAGES)(log) && *log.turn() == end(StopReason::EndTurn)
    });
    assert_eq!(plans_of(&live), [" 0/1", "design markdown"]);
    client.detach(id);

    let mut later = TestClient::hello(&dir.path, "later");
    later.attach_agent(id).unwrap();
    let page = later.transcript(id);
    assert!(page.window().is_some(), "a 4 MiB log is paged");
    assert_eq!(page.plans(), live.plans());
    let whole = later.fetch_to_start(id);
    assert_eq!(whole.plans(), live.plans(), "a fetch brings no plan twice");
}

// `agents-air-extensions` task 6.2: AIR's records through the core. The
// captures hold no failure and no load, so those records are built from
// the AIR doc's shapes (design decisions 7 and 10); the compaction is
// claude-agent-acp 0.115.1's own lines.

/// An AIR `_meta` holding a `sessionFailure` record of incident `id`.
fn air_failure(id: &str, revision: u64, severity: &str, title: &str) -> Value {
    json!({"jetbrains": {"air": {"version": 1, "sessionFailure": {
        "id": id, "revision": revision, "category": "service", "severity": severity,
        "title": title, "details": "Try again in a moment", "actions": ["retry", "new_session"]}}}})
}

/// The log's failure entries: their incidents, revisions, severities and
/// titles.
fn failures_of(log: &Transcript) -> Vec<(String, u64, Severity, String)> {
    log.entries()
        .filter_map(|(_, entry)| {
            let Entry::Failure(failure) = entry else { return None };
            Some((failure.incident.clone(), failure.revision, failure.severity, failure.title.clone()))
        })
        .collect()
}

/// The user entry whose text is `text`.
fn user_entry(log: &Transcript, text: &str) -> EntryId {
    log.entries()
        .find_map(|(entry, kept)| matches!(kept, Entry::User { text: said, .. } if said == text).then_some(entry))
        .unwrap_or_else(|| panic!("no user entry {text:?}"))
}

#[test]
fn air_initialize_carries_the_declaration() {
    let (mut dir, mut client) = agent_core("agent-air-initialize", &[]);
    let (script, record) = agent_script(&dir, "air-initialize", &[]);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    let initialize = &recorded(&record)[0];
    assert_eq!(initialize["method"], "initialize");
    let offered = &initialize["params"]["clientCapabilities"];
    assert_eq!(*offered, capabilities());
    assert_eq!(
        offered["_meta"]["jetbrains"]["air"]["capabilities"],
        json!(["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta"])
    );
}

/// An error record on a prompt's answer (`end_turn`) fails the turn as a
/// JSON-RPC error does, so the waiting prompt is held, never sent to the
/// failed agent.
#[test]
fn air_an_error_record_on_a_prompts_answer_holds_the_waiting_prompt() {
    let (mut dir, mut client) = agent_core("agent-air-hold", &[]);
    let answer = json!({"stopReason": "end_turn", "_meta": air_failure("down-1", 1, "error", "The service is down")});
    let (script, record, gate) = gated_turn(&dir, "air-hold", &[format!("respond {answer}")], 1);
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.prompt(id, "two").unwrap();
    gate.open();

    let hold = held("two", HoldReason::Failed);
    let log = client.transcript_until(id, "holds the prompt", |log| {
        *log.slot() == hold && matches!(log.turn(), TurnState::Failed { .. })
    });
    assert_eq!(*log.turn(), TurnState::Failed { message: "The service is down".into() });
    assert_eq!(failures_of(&log), [("down-1".into(), 1, Severity::Error, "The service is down".into())]);
    assert_in_order(&client.events(id), &["failure The service is down", "queue held two Failed", "turn Failed"]);
    assert_eq!(prompts(&record), ["one"]);
}

/// A warning record during the turn, then a higher revision of the same
/// incident on the prompt's answer: one entry, revised in place. Retry
/// (`AGENT_RETRY`) then sends the turn's prompt again, and the agent
/// receives it.
#[test]
fn air_a_revised_failure_is_one_entry_and_its_retry_reaches_the_agent() {
    let (mut dir, mut client) = agent_core("agent-air-retry", &[]);
    let (mut script, record) = started(&dir.path, "air-retry");
    let answer = json!({"stopReason": "end_turn", "_meta": air_failure("busy-1", 2, "error", "Overloaded")});
    script
        .step("expect session/prompt")
        .step(update(json!({"sessionUpdate": "session_info_update",
            "_meta": air_failure("busy-1", 1, "warning", "Retrying")})))
        .step(format!("respond {answer}"))
        .step("expect session/prompt")
        .step(said("retried"))
        .step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();

    let log = client.transcript_until(id, "has the failed turn", |log| matches!(log.turn(), TurnState::Failed { .. }));
    assert_eq!(failures_of(&log), [("busy-1".into(), 2, Severity::Error, "Overloaded".into())]);
    assert_in_order(&client.events(id), &["failure Retrying", "revised 2 Overloaded", "turn Failed"]);

    client.retry(id, user_entry(&log, "one").0).unwrap();
    let log = client.transcript_until(id, "has the retried turn", ended(1));
    assert_eq!(says(&log), ["user: one", "user: one", "agent: retried"]);
    assert_eq!(prompts(&record), ["one", "one"]);
}

/// The example `docs/reference/e2e.md` ("The fake ACP agent") gives of a
/// script sending a captured AIR line: keep the two the same.
const DOCUMENTED_AIR_STEP: &str = r#"send {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"compaction_update","compactionId":"cec64e63-1169-4a48-b348-44a2c1576c36","status":"in_progress","_meta":{"jetbrains":{"air":{"version":1,"contextCompaction":{"version":1}}}}}}}"#;

/// claude-agent-acp's `/compact` (`compaction_update` in progress, its
/// summary, then AIR's facts) is one compaction entry.
#[test]
fn air_a_captured_compaction_is_one_entry_with_its_facts() {
    let (mut dir, mut client) = agent_core("agent-air-compact", &[]);
    let (mut script, _) = started(&dir.path, "air-compact");
    script.step("expect session/prompt");
    let lines = captured("claude-agent-acp-0.115.1-air-compact", |line| {
        update_of(line)["sessionUpdate"] == "compaction_update"
    });
    // `docs/reference/e2e.md`'s example of a captured AIR line sent.
    assert_eq!(lines[0], DOCUMENTED_AIR_STEP);
    for line in lines {
        script.step(line);
    }
    script.step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, client_agent(&script.write()));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "/compact").unwrap();
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));

    let compactions: Vec<&Entry> =
        log.entries().map(|(_, entry)| entry).filter(|entry| matches!(entry, Entry::Compaction { .. })).collect();
    let [Entry::Compaction { status, facts, error, summary, .. }] = compactions[..] else {
        panic!("{compactions:?}");
    };
    assert_eq!(*status, CompactionStatus::Completed);
    assert_eq!(
        *facts,
        CompactionFacts { trigger: Some(CompactionTrigger::Manual), before: Some(46657), after: Some(15585), took_ms: Some(5432) }
    );
    assert_eq!(*error, None);
    assert!(summary.starts_with("1. Primary Request and Intent:"), "{summary}");
    assert_in_order(&client.events(id), &["compaction ", "compacted Completed", "compacted Completed"]);
}

/// AIR's `loadReplayEnd` before the load's answer: what the agent sends
/// after it is live, shown and not counted in the muted replay.
#[test]
fn air_updates_after_a_loads_replay_end_are_live() {
    let (mut dir, mut client) = agent_core("agent-air-replay-end", &[]);
    let id = ended_and_kept(&mut client, &mut dir, "air-replay-end", LOAD_ONLY);

    let (mut again, record) = initialized(&dir.path, "air-replay-end-again", LOAD_ONLY);
    again
        .step("expect session/load")
        .step(user_said("one"))
        .step(said("first"))
        .step(update(json!({"sessionUpdate": "session_info_update",
            "_meta": {"jetbrains": {"air": {"version": 1, "loadReplayEnd": true}}}})))
        .step(said("live"))
        .step("respond {}");
    client.restart(id, &again.write()).unwrap();
    let log = ready_again(&mut client, &mut dir, id);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(says(&log), ["user: one", "agent: first", "agent: live"]);
    assert_eq!(
        notices(&log).last().map(String::as_str),
        Some("conversation continued; the agent's replay of 2 updates wasn't shown")
    );
}

// OpenSpec change `agents-clear-rename`: a clear opens a new conversation.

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

// --- One way to write a directory (OpenSpec change `directory-normalization`,
// tasks 2.2 and 2.3) ----------------------------------------------------------

/// `dir` as a client might send it, which the host's normal form undoes
/// (`testing R17`, each platform its own): on Linux with `/./` and a
/// trailing `/`; on Windows with `/` separators and a lower-case drive.
fn sent_spelling(dir: &Path) -> String {
    let text = spelled(dir);
    if cfg!(windows) {
        let mut text = text.replace('\\', "/");
        text[..1].make_ascii_lowercase();
        text
    } else {
        format!("{text}/./")
    }
}

/// `dir` as an agent might list it, another spelling of the same
/// directory: on Linux with a trailing `/`; on Windows as a URL's path,
/// `/C:/…` (Antigravity's).
fn listed_spelling(dir: &Path) -> String {
    let text = spelled(dir);
    if cfg!(windows) { format!("/{}", text.replace('\\', "/")) } else { format!("{text}/") }
}

/// A continue sent with the conversation's directory in another spelling
/// gives the agent, the log and the listing the host's normal form.
#[test]
fn a_continued_conversations_directory_is_given_in_the_hosts_form() {
    let (mut dir, mut client) = agent_core("agent-continue-normal", &[]);
    let (mut script, record) = initialized(&dir.path, "normal", RESUME_AND_LOAD);
    script.step("expect session/load").step(said("hello")).step("respond {}");
    let normal = spelled(&dir.path);
    let spawn = client::SpawnAgent {
        conversation: Some(client::AgentConversation { id: "s1".into(), cwd: sent_spelling(&dir.path) }),
        ..client_agent(&script.write())
    };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    let log = client.transcript_until(id, "is ready", ready);

    let conversation = log.conversation().expect("the conversation");
    assert_eq!(conversation.cwd, normal);
    assert_eq!(methods(&record), ["initialize", "session/load"]);
    assert_eq!(recorded(&record)[1]["params"], json!({"sessionId": "s1", "cwd": normal, "mcpServers": []}));
    assert_eq!(listed(&mut client, id).and_then(|info| info.cwd), Some(normal));
}

/// A spawn in another spelling of a directory, required or not, gives the
/// agent the host's normal form in `session/new` and `session/list`, and a
/// list keeps the conversations the agent spells another way still.
#[test]
fn a_spawns_directory_is_given_in_the_hosts_form_and_lists_however_the_agent_spells_it() {
    let (mut dir, mut client) = agent_core("agent-spawn-normal", &[]);
    let normal = spelled(&dir.path);
    for required in [false, true] {
        let name = if required { "required" } else { "asked" };
        let (mut script, record) = initialized(&dir.path, name, LISTS);
        script
            .step("expect session/new")
            .step(r#"respond {"sessionId":"s1"}"#)
            .step("expect session/list")
            .step(list_answer(
                json!([
                    {"sessionId": "s1", "cwd": listed_spelling(&dir.path)},
                    {"sessionId": "s0", "cwd": normal},
                    {"sessionId": "elsewhere", "cwd": spelled(&dir.path.join("elsewhere"))}
                ]),
                None,
            ));
        let spawn = client::SpawnAgent {
            cwd: Some(sent_spelling(&dir.path)),
            cwd_required: required,
            ..client_agent(&script.write())
        };
        let (id, _) = spawned(&mut client, &mut dir, spawn);
        client.transcript_until(id, "is ready", ready);
        let listed_now = client.list_conversations(id, None).unwrap();
        assert_eq!(conversation_ids(&listed_now), ["s1", "s0"], "{name}");

        let sent = recorded(&record);
        assert_eq!(methods(&record), ["initialize", "session/new", "session/list"], "{name}");
        assert_eq!(sent[1]["params"]["cwd"], json!(normal), "{name}");
        assert_eq!(sent[2]["params"], json!({"cwd": normal}), "{name}");
        assert_eq!(listed(&mut client, id).and_then(|info| info.cwd), Some(normal.clone()), "{name}");
    }
}

// OpenSpec change `agents-usage-codex`, task 3.4: Codex's limits read from
// its rollout beside the agent.

/// A UUIDv7 ACP session id (2026-11-28 UTC), as codex-acp gives.
const CODEX_SESSION: &str = "01a2238d-b7e9-7032-a977-e0b568f07971";

/// A script whose agent answers `initialize` named `name` (codex-acp's own
/// is `@agentclientprotocol/codex-acp`) and takes ACP session `session`,
/// then answers `turns` prompts with `end_turn`.
fn named_agent(dir: &TempDir, script: &str, name: &str, session: &str, turns: usize) -> PathBuf {
    let mut script = AgentScript::new(&dir.path, script);
    script
        .step("expect initialize")
        .step(format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"{name}","title":"Codex","version":"2.13.0"}}}}"#
        ))
        .step("expect session/new")
        .step(format!(r#"respond {{"sessionId":"{session}"}}"#));
    for turn in 0..turns {
        let said = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("turn {}", turn + 1)}}}});
        script.step("expect session/prompt").step(format!("send {said}")).step(stop("end_turn"));
    }
    script.write()
}

/// A detached `SPAWN_AGENT` of `script` with `CODEX_HOME` set to `home`.
fn with_codex_home(script: &Path, home: &Path) -> client::SpawnAgent {
    let mut spawn = detached(script);
    spawn.env.insert("CODEX_HOME".into(), home.display().to_string());
    spawn
}

/// A rollout `token_count` line whose `primary` window is at `primary`
/// percent, its `rate_limits` padded by `pad` bytes, as capture C1's.
fn token_count(primary: u64, pad: usize) -> String {
    format!(
        r#"{{"timestamp":"2026-12-11T14:22:{primary:02}.000Z","ordinal":{primary},"type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":14274}}}},"rate_limits":{{"limit_id":"codex","limit_name":null,"primary":{{"used_percent":{primary}.0,"window_minutes":300,"resets_at":1798167105}},"secondary":{{"used_percent":12.0,"window_minutes":10080,"resets_at":1798567105}},"credits":{{"has_credits":false,"unlimited":false,"balance":null}},"plan_type":"plus","pad":"{}"}}}}}}"#,
        "x".repeat(pad)
    )
}

/// Appends `text` to session `session`'s rollout under Codex's home
/// `home`, in its day folder, and gives the file.
fn append_rollout(home: &Path, session: &str, text: &str) -> PathBuf {
    let day = home.join("sessions").join("2026").join("11").join("28");
    std::fs::create_dir_all(&day).expect("the day folder");
    let path = day.join(format!("rollout-2026-11-28T14-06-59-{session}.jsonl"));
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).expect("the rollout");
    file.write_all(text.as_bytes()).expect("the rollout's lines");
    path
}

/// What the conversation holds under `files.codex`, when anything.
fn codex_files(log: &Transcript) -> Option<Value> {
    log.conversation().and_then(|conversation| conversation.details.files.get("codex").cloned())
}

/// The `primary` share the conversation holds from Codex's rollout.
fn codex_primary(log: &Transcript) -> Option<f64> {
    codex_files(log).and_then(|codex| codex["rate_limits"]["primary"]["used_percent"].as_f64())
}

fn omitted(log: &Transcript) -> u64 {
    log.conversation().map_or(0, |conversation| conversation.details.omitted)
}

#[test]
fn codexs_limits_are_read_at_each_turns_end_and_survive_a_core_kill() {
    let token = "token-agent-codex";
    let (mut dir, mut client) = agent_core("agent-codex", &[]);
    let home = dir.path.join("codex-home");
    let script = named_agent(&dir, "codex", "@agentclientprotocol/codex-acp", CODEX_SESSION, 5);
    let (id, pid) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    client.transcript_until(id, "is ready", ready);

    // No file yet: the session goes on, and the next turn's end reads the
    // file once it appears, its last line still being written skipped.
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    append_rollout(&home, CODEX_SESSION, &format!("{}\n{}", token_count(42, 0), token_count(57, 0)));
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "holds the complete record's limits", |log| {
        ended(2)(log) && codex_primary(log) == Some(42.0)
    });
    let codex = codex_files(&log).expect("Codex's entry");
    assert_eq!(codex["timestamp"], json!("2026-12-11T14:22:42.000Z"));
    assert_eq!(codex["rate_limits"]["plan_type"], json!("plus"));
    assert_eq!(codex["rate_limits"]["credits"]["has_credits"], json!(false));
    // Only the limits and their time: nothing of the record's `info`.
    assert_eq!(codex.as_object().map(|entry| entry.len()), Some(2));

    // The record's line ends: a newer one replaces it.
    append_rollout(&home, CODEX_SESSION, "\n");
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "holds the newer limits", |log| ended(3)(log) && codex_primary(log) == Some(57.0));

    // One past 4 KiB is left out and counted; the kept one stays.
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(63, 5 * 1024)));
    client.prompt(id, "four").unwrap();
    let before = client.transcript_until(id, "counts the record left out", |log| ended(4)(log) && omitted(log) == 1);
    assert_eq!(codex_primary(&before), Some(57.0));
    // A round trip: the read's checkpoint is in the holder's connection.
    listed(&mut client, id);

    // A new core adopts the limits, and reads the same Codex home.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(codex_primary(&client.transcript(id)), Some(57.0));
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(71, 0)));
    client.prompt(id, "five").unwrap();
    client.transcript_until(id, "holds the limits the new core read", |log| {
        ended(5)(log) && codex_primary(log) == Some(71.0)
    });
}

#[test]
fn a_continued_codex_conversation_shows_its_limits_once_ready() {
    let (mut dir, mut client) = agent_core("agent-codex-ready", &[]);
    let home = dir.path.join("codex-home");
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(42, 0)));
    let script = named_agent(&dir, "codex-ready", "codex-acp", CODEX_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    let log = client.transcript_until(id, "holds the limits before any prompt", |log| {
        ready(log) && codex_primary(log) == Some(42.0)
    });
    assert!(says(&log).is_empty());
}

#[test]
fn another_sessions_rollout_and_another_agents_read_nothing() {
    let (mut dir, mut client) = agent_core("agent-codex-other", &[]);
    let home = dir.path.join("codex-home");
    // Another session's rollout, in the same folder, with other limits.
    append_rollout(&home, "01a2238d-b7e9-7032-a977-000000000002", &format!("{}\n", token_count(99, 0)));
    // An agent that isn't Codex, whose session id names a rollout.
    append_rollout(&home, "s-fake", &format!("{}\n", token_count(88, 0)));
    let fake = named_agent(&dir, "not-codex", "Fake Agent", "s-fake", 1);
    let (other, _) = spawned(&mut client, &mut dir, with_codex_home(&fake, &home));
    client.transcript_until(other, "is ready", ready);
    client.prompt(other, "hi").unwrap();
    client.transcript_until(other, "has its turn's end", ended(1));

    let script = named_agent(&dir, "codex-other", "@agentclientprotocol/codex-acp", CODEX_SESSION, 2);
    let (id, _) = spawned(&mut client, &mut dir, with_codex_home(&script, &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    // Its own file, at last: what it reads is its own, never the other's.
    append_rollout(&home, CODEX_SESSION, &format!("{}\n", token_count(42, 0)));
    client.prompt(id, "two").unwrap();
    client.transcript_until(id, "holds its own limits", |log| ended(2)(log) && codex_primary(log) == Some(42.0));
    let read: Vec<Option<f64>> = client
        .events(id)
        .iter()
        .filter_map(|event| {
            let Event::Conversation { conversation } = event else {
                return None;
            };
            Some(conversation.details.files.get("codex").and_then(|codex| codex["rate_limits"]["primary"]["used_percent"].as_f64()))
        })
        .collect();
    assert!(!read.contains(&Some(99.0)), "another session's limits: {read:?}");
    // The other agent's turn ended before this session started, and its
    // log holds nothing read.
    assert_eq!(codex_files(&client.transcript(other)), None);
}

// OpenSpec change `agents-usage-copilot`, task 3.4: Copilot's credits
// summed from its event log beside the agent.

/// A UUIDv4 ACP session id, as Copilot gives.
const COPILOT_SESSION: &str = "00000000-0000-4000-8000-000000000001";

/// A detached `SPAWN_AGENT` of `script` whose home (`HOME`, and
/// `USERPROFILE` on Windows) is `home`, so Copilot's is `home/.copilot`.
fn with_home(script: &Path, home: &Path) -> client::SpawnAgent {
    let mut spawn = detached(script);
    spawn.env.insert("HOME".into(), home.display().to_string());
    spawn.env.insert("USERPROFILE".into(), home.display().to_string());
    spawn
}

/// A `session.usage_record` line as capture P1's, with `nano` AI credits
/// (`totalNanoAiu`) and `cost`.
fn usage_record(nano: u64, cost: f64) -> String {
    format!(
        r#"{{"type":"session.usage_record","data":{{"apiCallIdFromUsageId":true,"usage":{{"model":"mai-code-2-flash","aiCreditsStatus":"complete","copilotUsage":{{"tokenDetails":[],"totalNanoAiu":{nano}}},"cost":{cost},"inputTokens":17960,"outputTokens":5}}}},"id":"<redacted>","timestamp":"2026-12-11T14:40:04.786Z","parentId":"<redacted>"}}"#
    ) + "\n"
}

/// Session `session`'s `events.jsonl` in Copilot's home under `home`.
fn copilot_log(home: &Path, session: &str) -> PathBuf {
    let dir = home.join(".copilot").join("session-state").join(session);
    std::fs::create_dir_all(&dir).expect("the session's folder");
    dir.join("events.jsonl")
}

fn append_to(path: &Path, text: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("the log");
    file.write_all(text.as_bytes()).expect("the log's lines");
}

/// What the conversation holds under `files.copilot`, when anything.
fn copilot_files(log: &Transcript) -> Option<Value> {
    log.conversation().and_then(|conversation| conversation.details.files.get("copilot").cloned())
}

/// The credits and records the conversation holds from Copilot's log.
fn copilot_sums(log: &Transcript) -> Option<(u64, u64)> {
    copilot_files(log).and_then(|copilot| Some((copilot["credits_nano"].as_u64()?, copilot["records"].as_u64()?)))
}

/// Every `copilot` entry the session's conversation events held, in order.
fn copilot_entries(client: &TestClient, id: SessionId) -> Vec<Value> {
    client
        .events(id)
        .iter()
        .filter_map(|event| {
            let Event::Conversation { conversation } = event else {
                return None;
            };
            conversation.details.files.get("copilot").cloned()
        })
        .collect()
}

#[test]
fn copilots_credits_are_summed_at_each_turns_end_and_survive_a_core_kill() {
    let token = "token-agent-copilot";
    let (mut dir, mut client) = agent_core("agent-copilot", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    let script = named_agent(&dir, "copilot", "Copilot", COPILOT_SESSION, 5);
    let (id, pid) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(id, "is ready", ready);

    // No file yet: the session goes on, and the next turn's end reads the
    // file once it appears, a record still being written left for later.
    client.prompt(id, "one").unwrap();
    client.transcript_until(id, "has the first turn's end", ended(1));
    let third = usage_record(250_000_000, 1.0);
    let (head, tail) = third.split_at(80);
    append_to(&log_file, "{\"type\":\"session.start\",\"data\":{}}\n");
    append_to(&log_file, &usage_record(500_000_000, 1.0));
    append_to(&log_file, "{\"type\":\"user.message\",\"data\":{\"content\":\"hi\"}}\n");
    append_to(&log_file, &usage_record(750_000_000, 0.33));
    append_to(&log_file, head);
    client.prompt(id, "two").unwrap();
    let log = client.transcript_until(id, "holds the two complete records' sums", |log| {
        ended(2)(log) && copilot_sums(log) == Some((1_250_000_000, 2))
    });
    let copilot = copilot_files(&log).expect("Copilot's entry");
    assert_eq!(copilot["cost"].as_f64(), Some(1.33));
    assert_eq!(copilot["status"], json!("complete"));
    // Only the sums: nothing of the messages or the records' tokens.
    let mut keys: Vec<&str> = copilot.as_object().map(|entry| entry.keys().map(String::as_str).collect()).unwrap_or_default();
    keys.sort_unstable();
    assert_eq!(keys, ["cost", "credits_nano", "records", "status", "timestamp"]);
    // A round trip: the read's checkpoint is in the holder's connection.
    listed(&mut client, id);

    // A new core adopts the sums, and reads the log from its start again:
    // the finished record is counted once.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(copilot_sums(&client.transcript(id)), Some((1_250_000_000, 2)));
    append_to(&log_file, tail);
    client.prompt(id, "three").unwrap();
    client.transcript_until(id, "holds the third record once", |log| {
        ended(3)(log) && copilot_sums(log) == Some((1_500_000_000, 3))
    });

    // Replaced by a shorter file: summed from its start.
    std::fs::write(&log_file, usage_record(100_000_000, 1.0)).expect("replaced");
    client.prompt(id, "four").unwrap();
    client.transcript_until(id, "holds the new file's sums", |log| {
        ended(4)(log) && copilot_sums(log) == Some((100_000_000, 1))
    });
    let seen: Vec<Option<u64>> = copilot_entries(&client, id).iter().map(|entry| entry["records"].as_u64()).collect();
    assert!(!seen.contains(&Some(4)), "a record counted twice: {seen:?}");
}

#[test]
fn a_continued_copilot_conversation_shows_its_credits_once_ready() {
    let (mut dir, mut client) = agent_core("agent-copilot-ready", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    append_to(&log_file, &(usage_record(500_000_000, 1.0) + &usage_record(750_000_000, 1.0)));
    let script = named_agent(&dir, "copilot-ready", "Copilot", COPILOT_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    let log = client.transcript_until(id, "holds the sums before any prompt", |log| {
        ready(log) && copilot_sums(log) == Some((1_250_000_000, 2))
    });
    assert!(says(&log).is_empty());
}

#[test]
fn a_copilot_log_past_one_read_is_summed_whole_and_sent_once() {
    let (mut dir, mut client) = agent_core("agent-copilot-long", &[]);
    let home = dir.path.join("home");
    let log_file = copilot_log(&home, COPILOT_SESSION);
    // A record, 65 MiB of tool output, then another: past `MAX_READ`.
    let mut file = std::fs::File::create(&log_file).expect("the log");
    file.write_all(usage_record(500_000_000, 1.0).as_bytes()).expect("the first record");
    let filler = format!("{{\"type\":\"tool.execution_complete\",\"data\":{{\"output\":\"{}\"}}}}\n", "x".repeat(64 * 1024 - 80));
    let lines = 65 * 1024 * 1024 / filler.len() + 1;
    for _ in 0..lines {
        file.write_all(filler.as_bytes()).expect("the filler");
    }
    file.write_all(usage_record(750_000_000, 1.0).as_bytes()).expect("the last record");
    drop(file);
    let script = named_agent(&dir, "copilot-long", "Copilot", COPILOT_SESSION, 0);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(id, "holds both records' sums", |log| copilot_sums(log) == Some((1_250_000_000, 2)));
    let seen: Vec<Option<u64>> = copilot_entries(&client, id).iter().map(|entry| entry["records"].as_u64()).collect();
    assert_eq!(seen, [Some(2)], "never a sum of part of the file");
}

#[test]
fn another_agent_and_an_id_naming_another_folder_read_no_copilot_log() {
    let (mut dir, mut client) = agent_core("agent-copilot-other", &[]);
    let home = dir.path.join("home");
    // An agent that isn't Copilot, whose session id names a log.
    append_to(&copilot_log(&home, "s-fake"), &usage_record(500_000_000, 1.0));
    let fake = named_agent(&dir, "not-copilot", "Fake Agent", "s-fake", 1);
    let (other, _) = spawned(&mut client, &mut dir, with_home(&fake, &home));
    client.transcript_until(other, "is ready", ready);
    client.prompt(other, "hi").unwrap();
    client.transcript_until(other, "has its turn's end", ended(1));
    // A Copilot whose session id climbs out of `session-state`, to a
    // folder that holds a log.
    let outside = home.join(".copilot").join("x");
    std::fs::create_dir_all(&outside).expect("the folder");
    append_to(&outside.join("events.jsonl"), &usage_record(900_000_000, 1.0));
    let climbing = named_agent(&dir, "copilot-climbing", "Copilot", "../x", 1);
    let (id, _) = spawned(&mut client, &mut dir, with_home(&climbing, &home));
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "hi").unwrap();
    client.transcript_until(id, "has its turn's end", ended(1));

    // A Copilot of its own, read after both: the reads ran.
    append_to(&copilot_log(&home, COPILOT_SESSION), &usage_record(250_000_000, 1.0));
    let script = named_agent(&dir, "copilot-own", "Copilot", COPILOT_SESSION, 1);
    let (own, _) = spawned(&mut client, &mut dir, with_home(&script, &home));
    client.transcript_until(own, "holds its own sums", |log| ready(log) && copilot_sums(log) == Some((250_000_000, 1)));
    assert_eq!(copilot_files(&client.transcript(other)), None);
    assert_eq!(copilot_files(&client.transcript(id)), None);
}
