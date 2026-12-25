//! Brindle's MCP server, `brindle-remote mcp` (OpenSpec change
//! `agents-mcp-server`), as an agent runs it: over real pipes, with no core,
//! with a core that misbehaves, and with the real one.

#![cfg(any(target_os = "linux", windows))]

mod support;

#[path = "mcp/connections.rs"]
mod connections;
#[path = "mcp/copies.rs"]
mod copies;
#[cfg(unix)]
#[path = "mcp/ends.rs"]
mod ends;
#[path = "mcp/files.rs"]
mod files;
#[cfg(unix)]
#[path = "mcp/small_picture.rs"]
mod small_picture;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use brindle_remote_protocol::client::{self, ToClient};
use brindle_remote_protocol::serde_json::{Value, json};
use brindle_remote_protocol::tools::{BUSY, CoreToTool, OVER, ToolSend, ToolToCore};
use brindle_remote_protocol::{Frame, SessionId};
use brindle_transcript::{AgentState, Entry, NotShown, PermissionOutcome, SentState, TurnState};

use support::fake_agent::{
    AgentScript, NEITHER, RESUME_ONLY, ask, continuable, initialized, methods, recorded, responses, said, started, stop,
    update, user_said,
};
use support::mcp::{ENDPOINT, Mcp, NO_ONES, Server, TOKEN, Tool, sent, sent_entries, server_named, with_tools};
use support::*;

/// The words for a core that can't be asked.
const NOT_NOW: &str = "Brindle can't show files right now";

/// A core in a fresh directory and a client `a` of it.
fn agent_core(tag: &str, env: &[(&str, &str)]) -> (TempDir, TestClient) {
    let mut dir = TempDir::new(tag);
    start_core(&dir.path, env).unwrap();
    let client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    (dir, client)
}

fn ready(log: &Transcript) -> bool {
    matches!(log.agent(), AgentState::Ready { .. })
}

/// A ready agent session with Brindle's tools, and the MCP server its agent
/// was told of.
fn zone(dir: &mut TempDir, client: &mut TestClient) -> (SessionId, Server) {
    zone_named(dir, client, "zone")
}

fn zone_named(dir: &mut TempDir, client: &mut TestClient, name: &str) -> (SessionId, Server) {
    let (script, record) = started(&dir.path, name);
    let (id, pid) = client.spawn_agent(client::SpawnAgent { alone: true, ..with_tools(&script.write()) });
    dir.track(pid);
    client.transcript_until(id, "is ready", ready);
    let server = server_named(&record, news(&record).len() - 1);
    (id, server)
}

/// The requests that opened a conversation, in the record of a fake agent.
fn news(record: &Path) -> Vec<Value> {
    let opens = |message: &Value| matches!(message["method"].as_str(), Some("session/new" | "session/load" | "session/resume"));
    recorded(record).into_iter().filter(opens).collect()
}

/// Kills the client's core, and gives client `a` of the next one.
fn restarted(dir: &mut TempDir, client: &mut TestClient) -> TestClient {
    kill(client.core_pid());
    assert!(client.closes());
    start_core(&dir.path, &[]).unwrap();
    let client = TestClient::hello(&dir.path, "a");
    dir.track(client.core_pid());
    client
}

/// Where a core would listen, with none there.
fn no_core(tag: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new(tag);
    let endpoint = core_endpoint(&dir.path);
    (dir, endpoint)
}

/// Task 4.2: both kinds of client, and a stdout that holds messages alone.
#[test]
fn both_kinds_of_client_are_served_and_it_ends_with_its_stdin() {
    let (_dir, endpoint) = no_core("mcp-serve");
    let mut mcp = Mcp::begun(&endpoint, NO_ONES);
    let list = mcp.request("tools/list", json!({}));
    assert_eq!(mcp.answer_to(list)["result"]["tools"][0]["name"], "send_files");
    let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}});
    let discover = mcp.request("server/discover", json!({"_meta": meta}));
    assert_eq!(mcp.answer_to(discover)["result"]["supportedVersions"][0], "2026-07-28");
    mcp.close_stdin();
    assert_eq!(mcp.ends(), Some(0));
    assert_eq!(mcp.next_within(Duration::ZERO), None);
    assert!(!mcp.stderr().contains(NO_ONES), "{}", mcp.stderr());
}

/// The spec's "A broken line", and worse: each is answered or ignored, and
/// the next one is read.
#[test]
fn what_an_agent_writes_wrong_ends_nothing() {
    let (_dir, endpoint) = no_core("mcp-wrong");
    let mut mcp = Mcp::begun(&endpoint, NO_ONES);
    mcp.write("this isn't JSON");
    assert_eq!(mcp.next()["error"]["code"], -32700);
    mcp.write_bytes(&vec![b'x'; 3 * 1024 * 1024]);
    mcp.write("");
    assert_eq!(mcp.next()["error"]["code"], -32600, "over a megabyte");
    mcp.write(&"[".repeat(200_000));
    assert_eq!(mcp.next()["error"]["code"], -32700, "nested past what is read");
    mcp.write(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    assert_eq!(mcp.next()["error"]["code"], -32600, "a batch");
    mcp.write_bytes(b"\xff\xfe{}\n");
    assert_eq!(mcp.next()["error"]["code"], -32700, "not UTF-8");
    mcp.write("\r");
    mcp.write(r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"send_files","arguments":{"files":["a"]}}}"#);
    let unknown = mcp.request("resources/list", json!({}));
    assert_eq!(mcp.answer_to(unknown)["error"]["code"], -32601);
    let wrong = mcp.send_files(&[], None);
    assert_eq!(mcp.told(wrong), ("1 to 20 paths are taken, not 0".into(), true));
    let list = mcp.request("tools/list", json!({}));
    assert_eq!(mcp.answer_to(list)["result"]["tools"][0]["name"], "send_files");
    // Half a line, and the end.
    mcp.write_bytes(br#"{"jsonrpc":"2.0","id":9,"#);
    mcp.close_stdin();
    assert_eq!(mcp.ends(), Some(0));
}

#[test]
fn it_runs_only_as_an_agent_starts_it() {
    let (_dir, endpoint) = no_core("mcp-alone");
    let run = |command: &mut Command| {
        let output = command.stdin(Stdio::null()).output().unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        String::from_utf8(output.stderr).unwrap()
    };
    let error = run(mcp::command(&endpoint, NO_ONES).env_remove(ENDPOINT));
    assert!(error.contains(ENDPOINT) && !error.contains(NO_ONES), "{error}");
    let error = run(mcp::command(&endpoint, NO_ONES).env_remove(TOKEN));
    assert!(error.contains(TOKEN), "{error}");
    let error = run(&mut mcp::command(&endpoint, &format!("{NO_ONES}0")));
    assert!(error.contains(TOKEN) && !error.contains(NO_ONES), "{error}");
    // The token is never taken from a command line, which others see.
    let error = run(mcp::command(&endpoint, NO_ONES).arg(NO_ONES));
    assert!(error.contains("no arguments") && !error.contains(NO_ONES), "{error}");
}

/// The spec's "The core doesn't come back". Meanwhile the server answers
/// what needs no core, a cancelled call is never answered, and no core is
/// started.
#[test]
fn a_call_with_no_core_fails_after_its_wait_and_starts_none() {
    let (dir, endpoint) = no_core("mcp-away");
    let mut mcp = Mcp::begun(&endpoint, NO_ONES);
    let began = Instant::now();
    let call = mcp.send_files(&["/p/a.png"], Some("Done"));
    let cancelled = mcp.send_files(&["/p/b.png"], None);
    let ping = mcp.request("ping", json!({}));
    assert!(mcp.answer_to(ping)["result"].is_object());
    mcp.write(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": cancelled}}).to_string());
    assert_eq!(mcp.told(call), (NOT_NOW.into(), true));
    assert!(began.elapsed() >= Duration::from_secs(15), "given up after {:?}", began.elapsed());
    // The one that was cancelled has no answer before the next.
    let ping = mcp.request("ping", json!({}));
    assert!(mcp.answer_to(ping)["result"].is_object());
    assert!(core_endpoint_gone(&dir.path) && server_processes(&dir.path, "serve").is_empty());
    assert_eq!(fs::read_dir(&dir.path).unwrap().count(), 0, "it makes no files");
    let stderr = mcp.stderr();
    assert!(!stderr.contains(NO_ONES) && !stderr.contains("a.png") && !stderr.contains("Done"), "{stderr}");
}

/// The agent goes during a call: the server doesn't wait the call out.
#[test]
fn it_ends_with_its_stdin_during_a_call() {
    let (_dir, endpoint) = no_core("mcp-end");
    let mut mcp = Mcp::begun(&endpoint, NO_ONES);
    let began = Instant::now();
    mcp.send_files(&["/p/a.png"], None);
    mcp.close_stdin();
    assert_eq!(mcp.ends(), Some(0));
    assert!(began.elapsed() < Duration::from_secs(15), "it waited for the core");
}

/// The spec's "The agent ends", with no chance for the agent to say so: a
/// process that holds the other ends of the server's pipes is killed.
#[test]
fn it_ends_when_its_agent_is_killed() {
    let (dir, endpoint) = no_core("mcp-killed");
    // An agent that waits for a message and writes nothing.
    let mut script = AgentScript::new(&dir.path, "agent");
    script.step("expect initialize");
    let script = script.write();
    let (server_reads, agent_writes) = std::io::pipe().unwrap();
    let mut agent = Command::new(FAKE_AGENT)
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(agent_writes)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut server = mcp::command(&endpoint, NO_ONES)
        .stdin(server_reads)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(server.try_wait().unwrap().is_none() && agent.try_wait().unwrap().is_none());
    agent.kill().unwrap();
    agent.wait().unwrap();
    let ended = eventually(TIMEOUT, || server.try_wait().unwrap().is_some());
    let _ = server.kill();
    let _ = server.wait();
    assert!(ended, "the MCP server outlived its agent");
}

/// What stands in for a core that misbehaves: a socket the test answers on.
/// Linux only, as a pipe's listener is the helper's own; what the server
/// does with each answer is the same code on both.
#[cfg(unix)]
mod a_core_that_misbehaves {
    use std::os::unix::net::{UnixListener, UnixStream};

    use brindle_remote_protocol::tools::{FileAnswer, ToolSent, ToolWelcome};

    use super::*;

    const UNSURE: &str = "Brindle didn't answer, so the files may or may not be shown";

    struct Core {
        _dir: TempDir,
        listener: UnixListener,
        mcp: Mcp,
    }

    impl Core {
        /// One whose MCP server has said it is there.
        fn new(tag: &str) -> Self {
            let (dir, endpoint) = no_core(tag);
            let listener = UnixListener::bind(&endpoint).unwrap();
            let mcp = Mcp::start(&endpoint, NO_ONES);
            let mut core = Self { _dir: dir, listener, mcp };
            let mut first = core.greeted();
            assert!(Frame::read_from_or_eof(&mut first).unwrap().is_none(), "it asks nothing more");
            let hello = core.mcp.request("initialize", json!({"protocolVersion": "2025-11-25"}));
            core.mcp.answer_to(hello);
            core
        }

        fn accept(&self) -> UnixStream {
            let (stream, _) = self.listener.accept().unwrap();
            stream.set_read_timeout(Some(TIMEOUT)).unwrap();
            stream
        }

        fn read(stream: &mut UnixStream) -> ToolToCore {
            ToolToCore::decode(&Frame::read_from(stream).unwrap()).unwrap()
        }

        fn say(stream: &mut UnixStream, message: &CoreToTool) {
            message.encode().unwrap().write_to(stream).unwrap();
        }

        /// A connection whose hello was read.
        fn hello(&self) -> UnixStream {
            let mut stream = self.accept();
            let ToolToCore::Hello(hello) = Self::read(&mut stream) else {
                panic!("no hello");
            };
            assert_eq!(hello.token.reveal(), NO_ONES);
            stream
        }

        fn greeted(&self) -> UnixStream {
            let mut stream = self.hello();
            Self::say(&mut stream, &CoreToTool::Welcome(ToolWelcome { version: 1 }));
            stream
        }

        /// A connection that was given a call.
        fn called(&self) -> (UnixStream, ToolSend) {
            let mut stream = self.greeted();
            match Self::read(&mut stream) {
                ToolToCore::Send(send) => (stream, send),
                ToolToCore::Hello(_) => panic!("a second hello"),
            }
        }
    }

    /// Decision 5: the core goes after it was given the files. The same call
    /// is made once more, and its answer is the call's one answer.
    #[test]
    fn a_call_whose_answer_was_lost_is_made_again_once() {
        let mut core = Core::new("mcp-lost");
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let (first, sent) = core.called();
        drop(first);
        // The core that comes next goes before it answers the hello.
        drop(core.hello());
        let (mut second, again) = core.called();
        assert_eq!(again, sent, "the same number, and the same files");
        Core::say(&mut second, &CoreToTool::Sent(ToolSent::new(vec![FileAnswer::Shown]).unwrap()));
        assert_eq!(core.mcp.told(id), ("Shown: a.png".into(), false));

        // Lost twice: nobody can say.
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let (_, third) = core.called();
        assert_ne!(third.call(), sent.call(), "another call has another number");
        let (_, fourth) = core.called();
        assert_eq!(fourth, third);
        assert_eq!(core.mcp.told(id), (UNSURE.into(), true));
    }

    /// A core from before the tool protocol, one with no version in common,
    /// and one that answers something else.
    #[test]
    fn a_core_of_another_build_gives_the_agent_words_it_understands() {
        let mut core = Core::new("mcp-builds");
        let refusals = [
            ("the first message must be HELLO", NOT_NOW),
            ("no common protocol version: offered 1, supported 2–3", NOT_NOW),
            ("Brindle no longer has this conversation", "Brindle no longer has this conversation"),
        ];
        for (words, told) in refusals {
            let id = core.mcp.send_files(&["/p/a.png"], None);
            Core::say(&mut core.hello(), &CoreToTool::error(words));
            assert_eq!(core.mcp.told(id), (told.into(), true));
        }
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let mut hello = core.hello();
        Frame::new(0x7f, vec![1, 2, 3]).unwrap().write_to(&mut hello).unwrap();
        assert_eq!(core.mcp.told(id), (NOT_NOW.into(), true));
        // Answers for other files than were sent, and one that doesn't read.
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let (mut call, _) = core.called();
        Core::say(&mut call, &CoreToTool::Sent(ToolSent::new(vec![FileAnswer::Shown; 2]).unwrap()));
        assert_eq!(core.mcp.told(id), (UNSURE.into(), true));
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let (mut call, _) = core.called();
        Core::say(&mut call, &CoreToTool::error("too many files were sent in the last 10 minutes; try again later"));
        assert_eq!(core.mcp.told(id), ("too many files were sent in the last 10 minutes; try again later".into(), true));
    }

    /// While the core looks, the server still hears its agent.
    #[test]
    fn a_call_cancelled_while_the_core_has_it_isnt_answered() {
        let mut core = Core::new("mcp-cancel");
        let id = core.mcp.send_files(&["/p/a.png"], None);
        let (mut call, _) = core.called();
        core.mcp.write(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}}).to_string());
        assert!(Frame::read_from_or_eof(&mut call).unwrap().is_none(), "the connection is let go");
        let ping = core.mcp.request("ping", json!({}));
        assert!(core.mcp.answer_to(ping)["result"].is_object());
        // And its end, with the core still silent.
        core.mcp.send_files(&["/p/a.png"], None);
        let _held = core.called();
        core.mcp.close_stdin();
        assert_eq!(core.mcp.ends(), Some(0));
    }
}
