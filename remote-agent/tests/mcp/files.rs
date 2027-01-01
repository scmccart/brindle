// The files an agent sends, through the MCP server, a real core and a real
// holder (OpenSpec change `agents-mcp-server`, tasks 4.2, 4.4 and 4.5).

use super::*;

/// The words for a file the agent may not be told more of.
fn not_found(name: &str) -> String {
    format!("Not shown: {name} (not found, or not a readable file)")
}

/// The spec's "Two images", "Twice", and "One is missing".
#[test]
fn sent_files_show_in_the_conversation_once_each_time() {
    let (mut dir, mut client) = agent_core("mcp-send", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let a = dir.file("a.png", b"12345");
    let b = dir.file("b.png", b"");
    let mut mcp = server.start();
    let call = mcp.send_files(&[&a, &b], Some("Before and after"));
    assert_eq!(mcp.told(call), ("Shown: a.png\nShown: b.png".into(), false));
    let log = client.transcript_until(id, "has the files", sent_entries(1));
    let (caption, files) = &sent(&log)[0];
    assert_eq!(caption.as_deref(), Some("Before and after"));
    assert_eq!(files.iter().map(|file| (file.name.as_str(), file.path.as_str())).collect::<Vec<_>>(), [("a.png", a.as_str()), ("b.png", &b)]);
    let SentState::There { original, .. } = &files[0].state else {
        panic!("{files:?}");
    };
    assert_eq!(original.bytes, 5);
    assert_eq!(fs::canonicalize(original.path.as_ref().unwrap()).unwrap(), fs::canonicalize(&a).unwrap());
    assert!(original.modified.is_some());

    let gone = dir.path.join("gone.png");
    let (told, failed) = mcp.sent(&[&a, gone.to_str().unwrap()]);
    assert_eq!((told, failed), (format!("Shown: a.png\n{}", not_found("gone.png")), false));
    client.transcript_until(id, "has the files twice", sent_entries(2));
    // Nothing to show: a tool error, and no entry.
    assert_eq!(mcp.sent(&[gone.to_str().unwrap()]), (not_found("gone.png"), true));
    let hidden = format!("{a}\u{200b}");
    let words = "Not shown: a.png\u{fffd} (its path has a hidden or control character, so it wasn't looked for)";
    assert_eq!(mcp.sent(&[&hidden]), (words.into(), true));
    client.detach(id);
    client.attach_agent(id).unwrap();
    assert_eq!(sent(&client.transcript(id)).len(), 2, "a client that comes later sees the same");
}

/// Decision 10: where a path is, and that a file outside the project is
/// taken.
#[test]
fn a_path_is_read_from_the_home_and_the_directory_of_the_conversation() {
    let mut dir = TempDir::new("mcp-paths");
    let (home, project) = (dir.path.join("home"), dir.path.join("project"));
    for folder in [&home, &project, &project.join("out")] {
        fs::create_dir(folder).unwrap();
    }
    fs::write(home.join("in-home.txt"), "1").unwrap();
    fs::write(project.join("out").join("chart.png"), "1").unwrap();
    let outside = dir.file("outside.txt", b"1");
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    let (script, record) = started(&dir.path, "zone");
    let mut spawn = client::SpawnAgent { cwd: Some(project.to_str().unwrap().into()), ..with_tools(&script.write()) };
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    spawn.env.insert(variable.into(), home.to_str().unwrap().into());
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let mut mcp = server_named(&record, 0).start();
    let (told, failed) = mcp.sent(&["~/in-home.txt", "out/chart.png", &outside, "~someone", "in-home.txt"]);
    let shown = format!("Shown: in-home.txt\nShown: chart.png\nShown: outside.txt\n{}\n{}", not_found("~someone"), not_found("in-home.txt"));
    assert_eq!((told, failed), (shown, false));
    // The home is the session's own after the core goes, too.
    let mut client = restarted(&mut dir, &mut client);
    client.reconnect_replay();
    assert_eq!(mcp.sent(&["~/in-home.txt", "out/chart.png"]), ("Shown: in-home.txt\nShown: chart.png".into(), false));
}

/// Task 4.4: what isn't a readable file gets one answer, whatever it is,
/// and none of it is waited for.
#[cfg(unix)]
#[test]
fn what_cant_be_shown_gets_one_answer_and_isnt_waited_for() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (mut dir, mut client) = agent_core("mcp-refuse", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let path = |name: &str| dir.path.join(name).to_str().unwrap().to_owned();
    assert!(Command::new("mkfifo").arg(path("pipe")).status().unwrap().success());
    let secret = dir.file("secret", b"x");
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();
    fs::create_dir(path("folder")).unwrap();
    symlink(path("nowhere"), path("dangling")).unwrap();
    symlink("/proc/self/environ", path("to-the-server")).unwrap();
    symlink(path("loop"), path("loop")).unwrap();
    symlink("/dev/zero", path("device")).unwrap();
    let target = dir.file("target", b"x");
    symlink(&target, path("link")).unwrap();
    let mut mcp = server.start();
    let mut names = vec!["pipe", "folder", "dangling", "to-the-server", "loop", "device", "missing"];
    // Root reads every file.
    if fs::read(&secret).is_err() {
        names.push("secret");
    }
    let paths: Vec<String> = names.iter().map(|name| path(name)).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let answers: Vec<String> = names.iter().map(|name| not_found(name)).collect();
    assert_eq!(mcp.sent(&paths), (answers.join("\n"), true));
    assert_eq!(mcp.sent(&["/proc/self/environ", "/dev/stdin"]).0, format!("{}\n{}", not_found("environ"), not_found("stdin")));
    // A link that leads to a file is that file, by the name the agent gave.
    assert_eq!(mcp.sent(&[&path("link")]), ("Shown: link".into(), false));
    let log = client.transcript_until(id, "has the link's file", sent_entries(1));
    let SentState::There { original, .. } = &sent(&log)[0].1[0].state else {
        panic!("it is there");
    };
    assert_eq!(original.path.as_ref().unwrap(), fs::canonicalize(&target).unwrap().to_str().unwrap());
}

/// A path on another computer is told by its text, and no host is asked.
#[cfg(windows)]
#[test]
fn a_network_path_is_refused_by_its_text() {
    let (mut dir, mut client) = agent_core("mcp-refuse", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let mut mcp = server.start();
    let (told, failed) = mcp.sent(&[r"\\brindle-test.invalid\share\a.png", r"C:\NUL.txt", r"\\?\C:\a"]);
    assert!(failed);
    assert_eq!(told, format!("Not shown: a.png (a file on another computer can't be sent)\n{}\n{}", not_found("NUL.txt"), not_found("a")));
}

/// The spec's "Two at once": taken in turn, both answered, both shown.
#[test]
fn calls_made_at_once_are_all_answered() {
    let (mut dir, mut client) = agent_core("mcp-at-once", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let files: Vec<String> = (0..5).map(|n| dir.file(&format!("{n}.png"), b"x")).collect();
    let mut mcp = server.start();
    let calls: Vec<u64> = files.iter().map(|file| mcp.send_files(&[file], None)).collect();
    for (n, call) in calls.into_iter().enumerate() {
        assert_eq!(mcp.told(call), (format!("Shown: {n}.png"), false));
    }
    let log = client.transcript_until(id, "has the files", sent_entries(5));
    let names: Vec<String> = sent(&log).into_iter().map(|(_, files)| files[0].name.clone()).collect();
    assert_eq!(names, ["0.png", "1.png", "2.png", "3.png", "4.png"]);
}

/// The spec's "Two zones on one agent process": the token says whose call
/// it is.
#[test]
fn each_session_of_one_agent_process_gets_its_own_files() {
    let (mut dir, mut client) = agent_core("mcp-shared", &[]);
    let (mut script, record) = initialized(&dir.path, "zone", NEITHER);
    for session in ["s1", "s2"] {
        script.step("expect session/new").step(format!(r#"respond {{"sessionId":"{session}"}}"#));
    }
    let script = script.write();
    let mut ids = Vec::new();
    let mut pids = Vec::new();
    for _ in 0..2 {
        let (id, pid) = client.spawn_agent(with_tools(&script));
        dir.track(pid);
        client.transcript_until(id, "is ready", ready);
        ids.push(id);
        pids.push(pid);
    }
    assert_eq!(pids[0], pids[1], "one process");
    let (first, second) = (server_named(&record, 0), server_named(&record, 1));
    assert_eq!(first.name, second.name, "one name on a host");
    assert_ne!(first.token, second.token);
    let file = dir.file("a.png", b"x");
    let mut mcp = second.start();
    assert_eq!(mcp.sent(&[&file]), ("Shown: a.png".into(), false));
    client.transcript_until(ids[1], "has the file", sent_entries(1));
    let mut mcp = first.start();
    assert_eq!(mcp.sent(&[&file, &file]).0, "Shown: a.png\nShown: a.png");
    let log = client.transcript_until(ids[0], "has the files", sent_entries(1));
    assert_eq!(sent(&log)[0].1.len(), 2);
    assert_eq!(sent(&client.transcript(ids[1])).len(), 1);
}

/// The spec's "Left over from an earlier start" and "Left over from a
/// cleared conversation": the old server still runs, and nothing it sends
/// is shown.
#[test]
fn a_server_of_an_earlier_start_puts_nothing_in_the_new_conversation() {
    let (mut dir, mut client) = agent_core("mcp-over", &[]);
    let (mut script, record) = started(&dir.path, "zone");
    script.step("expect session/new").step(r#"respond {"sessionId":"s2"}"#);
    let script = script.write();
    let (id, pid) = client.spawn_agent(with_tools(&script));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let old = server_named(&record, 0);
    let file = dir.file("a.png", b"x");
    let mut left = old.start();
    assert!(!left.sent(&[&file]).1);
    client.transcript_until(id, "has the file", sent_entries(1));
    client.clear(id, &script).unwrap();
    client.transcript_until(id, "is cleared", |log| log.conversation().is_some_and(|held| held.id == "s2"));
    let new = server_named(&record, 1);
    assert_eq!(new.name, old.name);
    assert_ne!(new.token, old.token);
    assert_eq!(left.sent(&[&file]), (OVER.into(), true));
    let mut mcp = new.start();
    assert!(!mcp.sent(&[&file]).1);
    let log = client.transcript_until(id, "has the new conversation's file", sent_entries(1));
    assert_eq!(sent(&log).len(), 1);

    // The session ends: nothing takes its files any more.
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    client.exit_code(id);
    assert_eq!(mcp.sent(&[&file]), (OVER.into(), true));
}

/// Task 6.1: the fake agent starts the MCP server it is given and calls it
/// from its script, as Claude's adapter does: two files, one gone, and the
/// answer it was told recorded.
#[test]
fn the_fake_agent_calls_the_server_it_is_given_from_its_script() {
    let (mut dir, mut client) = agent_core("mcp-fake-calls", &[]);
    dir.file("a.png", b"123");
    let (mut script, _) = as_claude(&dir.path, "calls");
    let told = dir.path.join("calls.mcp.jsonl");
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step(format!("record-mcp {}", told.display()))
        // The call is told of by the server's name, which is made at the start.
        .step(own_call("<mcp-server>", &json!({"files": ["a.png", "gone.png"], "caption": "Here"})))
        .step(r#"mcp-call send_files {"files":["a.png","gone.png"],"caption":"Here"}"#)
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})));
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    let log = client.transcript_until(id, "has its files", |log| ready(log) && sent(log).len() == 1);
    let (caption, files) = &sent(&log)[0];
    assert_eq!(caption.as_deref(), Some("Here"));
    assert!(matches!(&files[0].state, SentState::There { original, .. } if original.bytes == 3), "{files:?}");
    assert_eq!(files[1].state, SentState::NotShown { why: NotShown::Missing });
    let entries: Vec<&Entry> = log.entries().map(|(_, entry)| entry).collect();
    assert!(matches!(entries[..], [.., Entry::Tool { .. }, Entry::Sent { .. }]), "after the call it names: {entries:?}");
    // Its answer is written after the call returns, so the log may be a
    // moment behind the transcript.
    assert!(eventually(TIMEOUT, || fs::read_to_string(&told).is_ok_and(|text| text.contains("Shown: a.png"))), "the answer it was told");
}

/// An agent that names its MCP calls as Claude's adapter does, by the name
/// that adapter gives itself, offering a load; its record kept.
pub(super) fn as_claude(dir: &Path, name: &str) -> (AgentScript, PathBuf) {
    let mut script = AgentScript::new(dir, name);
    let record = script.record();
    let info = json!({"name": "@agentclientprotocol/claude-agent-acp", "version": "0.119.2"});
    let answer = json!({"protocolVersion": 1, "agentInfo": info, "agentCapabilities": {"loadSession": true}});
    script.step("expect initialize").step(format!("respond {answer}"));
    (script, record)
}

/// Its line that opens call `c1` of `send_files` on `server`.
pub(super) fn own_call(server: &str, input: &Value) -> String {
    let name = format!("mcp__{server}__send_files");
    update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "A call", "status": "pending", "name": name,
        "rawInput": input, "_meta": {"claudeCode": {"toolName": name}}}))
}

/// The spec's "One file is still there": a conversation loaded into a new
/// session shows what it sent, in its place, as the files are now.
#[test]
fn a_conversation_loaded_again_shows_its_files_as_they_are_now() {
    let (mut dir, mut client) = agent_core("mcp-again", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    dir.file("a.png", b"123");
    let (mut script, _) = as_claude(&dir.path, "again");
    script
        .step("expect session/load")
        .step(user_said("chart it"))
        .step(own_call(&server.name, &json!({"files": ["a.png", "gone.png"], "caption": "Here"})))
        .step(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})))
        .step(said("There it is."))
        .step("respond {}");
    let spawn = with_tools(&script.write());
    let cwd = spawn.cwd.clone().unwrap();
    let conversation = Some(client::AgentConversation { id: "s1".into(), cwd, kept: Vec::new() });
    let (id, pid) = client.spawn_agent(client::SpawnAgent { conversation, ..spawn });
    dir.track(pid);
    let log = client.transcript_until(id, "has its files", |log| ready(log) && sent(log).len() == 1);
    let (caption, files) = &sent(&log)[0];
    assert_eq!(caption.as_deref(), Some("Here"));
    assert!(matches!(&files[0].state, SentState::There { original, .. } if original.bytes == 3), "{files:?}");
    assert_eq!(files[1].state, SentState::NotShown { why: NotShown::Missing });
    let entries: Vec<&Entry> = log.entries().map(|(_, entry)| entry).collect();
    let [.., Entry::User { .. }, Entry::Tool { .. }, Entry::Sent { .. }, Entry::Agent { .. }] = entries[..] else {
        panic!("not after its call and before what was said next: {entries:?}");
    };
}

/// The spec's "Its own tool": Brindle allows the call, nothing waits, and
/// the files show.
#[test]
fn a_permission_for_the_tool_itself_is_answered_without_a_person() {
    let (mut dir, mut client) = agent_core("mcp-allowed", &[]);
    let (_, server) = zone(&mut dir, &mut client);
    let input = json!({"files": ["a.png"]});
    let ask = json!({"jsonrpc": "2.0", "id": "p1", "method": "session/request_permission", "params": {"sessionId": "s1",
        "toolCall": {"toolCallId": "c1", "title": "Send?", "rawInput": input},
        "options": [{"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "once", "name": "Once", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}]}});
    let (mut script, record) = as_claude(&dir.path, "asks");
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/prompt")
        .step(own_call(&server.name, &input))
        .step(format!("send {ask}"))
        .step(r#"expect-response "p1""#);
    let gate = script.gate();
    script.step(stop("end_turn"));
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let file = dir.file("a.png", b"x");
    let mut mcp = server_named(&record, 0).start();
    client.prompt(id, "chart it").unwrap();
    let answered = until("the answer", TIMEOUT, || responses(&record).into_iter().find(|answer| answer["id"] == "p1"));
    assert_eq!(answered["result"], json!({"outcome": {"outcome": "selected", "optionId": "once"}}));
    assert_eq!(mcp.sent(&[&file]), ("Shown: a.png".into(), false));
    let log = client.transcript_until(id, "has the file", sent_entries(1));
    assert_eq!(*log.turn(), TurnState::Working, "nobody was asked");
    let allowed = |entry: &Entry| match entry {
        Entry::Permission { outcome, .. } => Some(outcome.clone()),
        _ => None,
    };
    let outcomes: Vec<_> = log.entries().filter_map(|(_, entry)| allowed(entry)).collect();
    assert_eq!(outcomes, [Some(PermissionOutcome::AllowedByBrindle { option: "once".into() })]);
    gate.open();
    client.transcript_until(id, "is done", |log| matches!(log.turn(), TurnState::Ended { .. }));
}

/// A core that was gone knows which starts are over: one from before a
/// clear, and one whose agent died while no core ran. The one that isn't
/// over takes files.
#[cfg(unix)]
#[test]
fn a_start_that_is_over_stays_over_in_the_next_core() {
    let (mut dir, mut client) = agent_core("mcp-gone", &[]);
    let (mut script, record) = started(&dir.path, "cleared");
    script.step("expect session/new").step(r#"respond {"sessionId":"s2"}"#);
    let script = script.write();
    let (cleared, pid) = client.spawn_agent(client::SpawnAgent { alone: true, ..with_tools(&script) });
    dir.track(pid);
    client.transcript_until(cleared, "is ready", ready);
    client.clear(cleared, &script).unwrap();
    client.transcript_until(cleared, "is cleared", |log| log.conversation().is_some_and(|held| held.id == "s2"));
    let (old, new) = (server_named(&record, 0), server_named(&record, 1));
    let (died, crashed) = zone_named(&mut dir, &mut client, "died");
    let agent = client.list().into_iter().find(|session| session.session == died).unwrap().pid;

    kill(client.core_pid());
    assert!(client.closes());
    kill(agent);
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    let file = dir.file("a.png", b"x");
    assert_eq!(old.start().sent(&[&file]), (OVER.into(), true), "cleared before");
    assert_eq!(crashed.start().sent(&[&file]), (OVER.into(), true), "its agent died meanwhile");
    assert_eq!(new.start().sent(&[&file]), ("Shown: a.png".into(), false));
    client.reconnect_replay();
}

/// A process that is stopped until this is dropped.
#[cfg(unix)]
struct Stopped(libc::pid_t);

#[cfg(unix)]
impl Stopped {
    fn new(pid: u32) -> Self {
        let pid = libc::pid_t::try_from(pid).unwrap();
        // SAFETY: plain signals, to a process of this test's own.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGSTOP) }, 0);
        Self(pid)
    }
}

#[cfg(unix)]
impl Drop for Stopped {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { libc::kill(self.0, libc::SIGCONT) };
    }
}

/// A closed zone's token is over when it is closed, not once its agent has
/// gone, which here nobody hangs up: its holder is stopped.
#[cfg(unix)]
#[test]
fn a_closed_zones_token_is_over_while_its_agent_still_runs() {
    let (mut dir, mut client) = agent_core("mcp-closed", &[]);
    let (script, record) = started(&dir.path, "zone");
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let server = server_named(&record, 0);
    let file = dir.file("a.png", b"x");
    // One connection from before the close, and one from after it.
    let mut held = Tool::welcomed(&server.endpoint, &server.token);
    let holder = Stopped::new(parent(pid).unwrap());
    client.send(client::ToCore::Close(client::SessionRef { session: id }));
    // Its answer comes after the close was read.
    client.list();
    held.send_call(1, &[&file]);
    assert_eq!(held.refused(), OVER);
    assert_eq!(Tool::hello(&server.endpoint, &server.token).refused(), OVER);
    assert!(alive(pid));
    drop(holder);
    client.exit_code(id);
}

/// The spec's "Continued": a server of the same name and another token.
#[test]
fn a_continued_session_names_the_same_server_with_a_new_token() {
    let (mut dir, mut client) = agent_core("mcp-continue", &[]);
    let (mut script, record) = continuable(&dir.path, "zone", RESUME_ONLY);
    let gate = script.gate();
    script.step("exit 0");
    let (id, pid) = client.spawn_agent(with_tools(&script.write()));
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let first = server_named(&record, 0);
    let mut left = first.start();
    gate.open();
    client.transcript_until(id, "has its agent's end", |log| matches!(log.agent(), AgentState::Exited { .. }));
    let file = dir.file("a.png", b"x");
    assert_eq!(left.sent(&[&file]), (OVER.into(), true), "its agent is gone");

    let (mut script, record) = initialized(&dir.path, "again", RESUME_ONLY);
    script.step("expect session/resume").step("respond {}");
    client.restart_with_tools(id, &script.write()).unwrap();
    client.transcript_until(id, "is ready again", ready);
    let second = server_named(&record, 0);
    assert_eq!((&second.name, &second.command, &second.endpoint), (&first.name, &first.command, &first.endpoint));
    assert_ne!(second.token, first.token);
    assert_eq!(left.sent(&[&file]), (OVER.into(), true));
    assert_eq!(second.start().sent(&[&file]), ("Shown: a.png".into(), false));
    // The same after the core goes, and in another that starts later.
    let mut client = restarted(&mut dir, &mut client);
    client.reconnect_replay();
    assert_eq!(second.start().sent(&[&file]), ("Shown: a.png".into(), false));
    let (_, third) = zone(&mut dir, &mut client);
    assert_eq!(third.name, first.name, "kept on disk");
}

/// The spec's "The program is gone": the core runs on, and offers nothing.
#[cfg(unix)]
#[test]
fn a_core_whose_program_was_removed_names_no_server() {
    let mut dir = TempDir::new("mcp-gone");
    let program = dir.path.join("brindle-remote");
    fs::copy(BIN, &program).unwrap();
    let env = [("BRINDLE_TEST_HOLDER_CORE_ARGS", "--version")];
    retry_busy_exec(|| start(&program, "serve", &dir.path, &env)).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    let (_, server) = zone(&mut dir, &mut client);
    assert_eq!(server.command, program.to_str().unwrap());
    fs::remove_file(&program).unwrap();
    // It was looked for a moment ago, and is again.
    let logged = until("the core misses its program", TIMEOUT, || {
        let (script, record) = started(&dir.path, "without");
        let _ = fs::remove_file(&record);
        let (id, pid) = client.spawn_agent(client::SpawnAgent { alone: true, ..with_tools(&script.write()) });
        dir.track(pid);
        client.transcript_until(id, "is ready", ready);
        let servers = news(&record)[0]["params"]["mcpServers"].clone();
        (servers == json!([])).then(|| core_messages(&dir).join("\n"))
    });
    assert!(logged.contains("Brindle's MCP server isn't given to agents"), "{logged}");
}

/// The spec's "Too many calls", and that a repeat for its answer isn't one.
#[test]
fn the_31st_call_in_ten_minutes_is_told_to_try_later() {
    let (mut dir, mut client) = agent_core("mcp-rate", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    let ask = |call: u64| {
        let mut tool = Tool::welcomed(&server.endpoint, &server.token);
        tool.send_call(call, &[&file]);
        let answer = tool.recv();
        assert_eq!(tool.recv(), None, "one call, and the end");
        answer
    };
    for call in 0..30 {
        assert!(matches!(ask(call), Some(CoreToTool::Sent(_))), "{call}");
    }
    let Some(CoreToTool::Error(refused)) = ask(30) else {
        panic!("the 31st is refused");
    };
    assert_eq!(refused.message, "too many files were sent in the last 10 minutes; try again later");
    assert!(matches!(ask(29), Some(CoreToTool::Sent(_))), "its answer again");
    let mut mcp = server.start();
    assert_eq!(mcp.sent(&[&file]), (refused.message, true));
    let log = client.transcript_until(id, "has them all", sent_entries(30));
    assert_eq!(sent(&log).len(), 30);
}

/// Prints the core's and the holders' logs if the test that holds it fails:
/// declared after the directory, so it is dropped before it.
struct LogsOnPanic(std::path::PathBuf);

impl Drop for LogsOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{}", server_logs(&self.0));
        }
    }
}

/// A look that a file server holds for good: its call is answered in time
/// with what was found, other sessions' calls and the searches go on, and
/// the core steps down and stops with it.
#[test]
fn a_stuck_look_holds_up_nothing_but_its_own_session() {
    let mut dir = TempDir::new("mcp-stuck");
    let gate = dir.path.join("gate");
    let held = dir.path.join("gate.held");
    fs::create_dir(&held).unwrap();
    let env = [("BRINDLE_TEST_LOOK_GATE", gate.to_str().unwrap())];
    start_core(&dir.path, &env).unwrap();
    let _logs = LogsOnPanic(dir.path.clone());
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    if skip_without_switch("BRINDLE_TEST_LOOK_GATE") {
        return;
    }
    let (stuck, stuck_server) = zone_named(&mut dir, &mut client, "stuck");
    let (other, other_server) = zone_named(&mut dir, &mut client, "other");
    let fine = dir.file("a.png", b"x");
    let behind = held.join("b.png");
    fs::write(&behind, "x").unwrap();
    let behind = behind.to_str().unwrap();

    // Both of the session's connections: one is looked at, and the other
    // waits for it.
    let began = Instant::now();
    let mut first = stuck_server.start();
    let mut second = stuck_server.start();
    let earlier = first.send_files(&[&fine, behind, &fine], None);
    until("the core takes the first call", TIMEOUT, || {
        core_messages(&dir).iter().any(|message| message.contains("its agent sends 3 file(s)")).then_some(())
    });
    let calls = [earlier, second.send_files(&[behind], None)];
    // Another session's isn't held up by them, nor is a search.
    let mut mcp = other_server.start();
    assert_eq!(mcp.sent(&[&fine]), ("Shown: a.png".into(), false));
    client.transcript_until(other, "has its file", sent_entries(1));
    client.find_files(other, "png").unwrap();
    assert!(began.elapsed() < limit(Duration::from_secs(10)), "it waited for the stuck ones");
    let slow = "Not shown: b.png (looking at it took too long)";
    let late = "Not shown: a.png (looking at it took too long)";
    assert_eq!(first.told(calls[0]), (format!("Shown: a.png\n{slow}\n{late}"), false));
    assert_eq!(second.told(calls[1]), (slow.into(), true));
    let log = client.transcript_until(stuck, "has what was found", sent_entries(1));
    assert_eq!(sent(&log)[0].1[1].state, SentState::NotShown { why: NotShown::TooSlow });
    // The thread is still held: the session's next call waits its time
    // out, and the others go on.
    let next = first.send_files(&[&fine], None);
    assert_eq!(mcp.sent(&[&fine]), ("Shown: a.png".into(), false));
    assert_eq!(first.told(next), (late.into(), true));

    // An upgrade doesn't wait for them, and the next core starts anew.
    let old = client.core_pid();
    client.step_down();
    assert!(client.closes() && gone(old), "the core didn't exit with its threads held");
    start_core(&dir.path, &env).unwrap();
    let mut client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    client.reconnect_replay();
    client.reconnect_replay();
    assert_eq!(first.sent(&[&fine]), ("Shown: a.png".into(), false));
    // Nor does a stop, with one held again.
    first.send_files(&[behind], None);
    assert!(cli(&dir.path, &["stop"]).status.success());
    assert!(gone(client.core_pid()));
}

/// The spec's "Not in the logs": the token is what the agent and its server
/// were given, and in nothing Brindle writes or prints.
#[test]
fn the_token_is_in_no_log_listing_or_command_line() {
    let (mut dir, mut client) = agent_core("mcp-secret", &[]);
    let (id, server) = zone(&mut dir, &mut client);
    let file = dir.file("a.png", b"x");
    let mut mcp = server.start();
    mcp.sent(&[&file]);
    let log = client.transcript_until(id, "has the file", sent_entries(1));
    // Refused and unreadable ones too.
    let mut tool = Tool::connect(&server.endpoint);
    let hello = format!(r#"{{"min":1,"max":1,"token":"{0}","build":7,"{0}":"{0}"}}"#, server.token);
    tool.send_frame(&Frame::new(0xE0, hello.into_bytes()).unwrap());
    let refused = tool.refused();
    let mut client = restarted(&mut dir, &mut client);
    client.reconnect_replay();
    mcp.sent(&[&file]);

    let list = cli(&dir.path, &["list", "--json"]);
    let status = cli(&dir.path, &["status", "--json"]);
    let mut said = format!("{refused}\n{log:?}\n{:?}\n{}", client.transcript(id), mcp.stderr());
    for output in [list, status] {
        said.push_str(&String::from_utf8_lossy(&output.stdout));
        said.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    assert!(said.contains("a.png"));
    assert!(!said.contains(&server.token), "{said}");
    // Every file under the server directory, but what the fake agent
    // recorded of its own messages.
    let mut files = 0;
    for entry in fs::read_dir(&dir.path).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.path().is_file() || name.ends_with(".received.jsonl") {
            continue;
        }
        let bytes = fs::read(entry.path()).unwrap_or_default();
        assert!(!contains(&bytes, server.token.as_bytes()), "{name} holds the token");
        files += 1;
    }
    assert!(files > 2, "the logs were read");
    #[cfg(target_os = "linux")]
    for pid in [mcp.pid(), client.core_pid()] {
        let line = fs::read(format!("/proc/{pid}/cmdline")).unwrap();
        assert!(!line.is_empty() && !contains(&line, server.token.as_bytes()));
    }
}
