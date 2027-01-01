//! Brindle's MCP server as an agent runs it (`brindle-remote mcp`, OpenSpec
//! change `agents-mcp-server`): [`Mcp`] starts one and is its client, and
//! [`Tool`] speaks the tool protocol to a core directly, saying whatever a
//! test wants it to.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use brindle_remote_protocol::serde_json::{self, Value, json};
use brindle_remote_protocol::tools::{CoreToTool, ToolHello, ToolSend, ToolToCore, ToolToken};
use brindle_remote_protocol::{Frame, client};
use brindle_transcript::{Entry, SentFile, SentFiles, Transcript};

use super::fake_agent::recorded;
use super::{BIN, TIMEOUT, client_agent, connect, eventually, limit, retry_busy_exec};

pub const ENDPOINT: &str = "BRINDLE_TOOLS_ENDPOINT";
pub const TOKEN: &str = "BRINDLE_TOOLS_TOKEN";

/// A token no core gave.
pub const NO_ONES: &str = "00112233445566778899aabbccddeeff";

/// A `SPAWN_AGENT` of `script` with Brindle's tools, in the script's folder.
pub fn with_tools(script: &Path) -> client::SpawnAgent {
    let cwd = script.parent().and_then(Path::to_str).map(str::to_owned);
    client::SpawnAgent { tools: true, cwd, ..client_agent(script) }
}

/// Brindle's MCP server as a core named it to an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub command: String,
    pub endpoint: PathBuf,
    pub token: String,
}

impl Server {
    /// It started as an agent starts it, and initialized.
    pub fn start(&self) -> Mcp {
        Mcp::begun_with(Path::new(&self.command), &self.endpoint, &self.token)
    }
}

/// The server that the `at`th `session/new`, `session/load` or
/// `session/resume` in the fake agent's `record` names: that and no other.
#[track_caller]
pub fn server_named(record: &Path, at: usize) -> Server {
    let opens = |message: &Value| matches!(message["method"].as_str(), Some("session/new" | "session/load" | "session/resume"));
    let open = recorded(record).into_iter().filter(opens).nth(at).expect("a conversation was opened");
    let servers = open["params"]["mcpServers"].as_array().unwrap_or_else(|| panic!("no servers: {open}"));
    let [server] = servers.as_slice() else {
        panic!("one server: {open}");
    };
    assert_eq!(server["args"], json!(["mcp"]), "the token isn't on its command line");
    let text = |value: &Value| value.as_str().unwrap_or_else(|| panic!("{server}")).to_owned();
    let env = server["env"].as_array().unwrap();
    let variable = |name: &str| text(&env.iter().find(|variable| variable["name"] == name).unwrap()["value"]);
    assert_eq!(env.len(), 2);
    let (name, command) = (text(&server["name"]), text(&server["command"]));
    assert!(Path::new(&command).is_absolute() && name.strip_prefix("brindle-").is_some_and(|digits| digits.len() == 8), "{server}");
    Server { name, command, endpoint: variable(ENDPOINT).into(), token: variable(TOKEN) }
}

/// The caption and the files of each entry of files the agent sent.
pub fn sent(log: &Transcript) -> Vec<(Option<String>, Vec<SentFile>)> {
    log.entries()
        .filter_map(|(_, entry)| match entry {
            Entry::Sent { caption, files: SentFiles::Looked { files } } => Some((caption.clone(), files.clone())),
            _ => None,
        })
        .collect()
}

/// Whether a log has `count` such entries.
pub fn sent_entries(count: usize) -> impl FnMut(&Transcript) -> bool {
    move |log| sent(log).len() == count
}

/// `brindle-remote mcp` with what a core would tell it, not started yet.
pub fn command(endpoint: &Path, token: &str) -> Command {
    command_of(Path::new(BIN), endpoint, token)
}

fn command_of(program: &Path, endpoint: &Path, token: &str) -> Command {
    let mut command = Command::new(program);
    command.arg("mcp").env(ENDPOINT, endpoint).env(TOKEN, token);
    command
}

/// A running MCP server, whose client the test is.
pub struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: Arc<Mutex<String>>,
    next: u64,
}

impl Mcp {
    pub fn start(endpoint: &Path, token: &str) -> Self {
        Self::start_with(Path::new(BIN), endpoint, token)
    }

    fn start_with(program: &Path, endpoint: &Path, token: &str) -> Self {
        let mut command = command_of(program, endpoint, token);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = retry_busy_exec(|| command.spawn()).unwrap();
        let (send, lines) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let (kept, mut said) = (stderr.clone(), child.stderr.take().unwrap());
        thread::spawn(move || {
            let mut part = [0; 1024];
            while let Ok(read @ 1..) = said.read(&mut part) {
                kept.lock().unwrap().push_str(&String::from_utf8_lossy(&part[..read]));
            }
        });
        let stdin = child.stdin.take();
        Self { child, stdin, lines, stderr, next: 0 }
    }

    /// [`Mcp::start`], initialized as an agent does it.
    pub fn begun(endpoint: &Path, token: &str) -> Self {
        Self::begun_with(Path::new(BIN), endpoint, token)
    }

    /// [`Mcp::begun`] of `program`, a helper of any build.
    pub fn begun_with(program: &Path, endpoint: &Path, token: &str) -> Self {
        let mut mcp = Self::start_with(program, endpoint, token);
        let hello = mcp.request("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {}}));
        assert_eq!(mcp.answer_to(hello)["result"]["protocolVersion"], "2025-06-18");
        mcp.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
        mcp
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Writes `line` and its end.
    pub fn write(&mut self, line: &str) {
        self.write_bytes(line.as_bytes());
        self.write_bytes(b"\n");
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        let stdin = self.stdin.as_mut().expect("its stdin is open");
        if let Err(error) = stdin.write_all(bytes).and_then(|()| stdin.flush()) {
            panic!("writing to the MCP server: {error}; {}", self.state());
        }
    }

    /// Sends a request, and gives its id.
    pub fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}).to_string());
        self.next
    }

    /// Calls `send_files`, and gives the call's id.
    pub fn send_files(&mut self, files: &[&str], caption: Option<&str>) -> u64 {
        let mut arguments = json!({"files": files});
        if let Some(caption) = caption {
            arguments["caption"] = json!(caption);
        }
        self.request("tools/call", json!({"name": "send_files", "arguments": arguments}))
    }

    /// The next message it writes.
    #[track_caller]
    pub fn next(&mut self) -> Value {
        self.next_within(TIMEOUT).unwrap_or_else(|| panic!("the MCP server wrote nothing; {}", self.state()))
    }

    /// The next message it writes within `wait`, if it writes one. Every line
    /// must be a message.
    #[track_caller]
    pub fn next_within(&mut self, wait: Duration) -> Option<Value> {
        match self.lines.recv_timeout(limit(wait)) {
            Ok(line) => {
                let message: Value = serde_json::from_str(&line).unwrap_or_else(|error| panic!("stdout holds {line:?}: {error}"));
                assert_eq!(message["jsonrpc"], "2.0", "{line}");
                Some(message)
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => None,
        }
    }

    /// The next message, which must answer request `id`.
    #[track_caller]
    pub fn answer_to(&mut self, id: u64) -> Value {
        let answer = self.next();
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    /// What call `id` was answered: its text, and whether it failed.
    #[track_caller]
    pub fn told(&mut self, id: u64) -> (String, bool) {
        let answer = self.answer_to(id);
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("not a tool's result: {answer}"));
        (text.to_owned(), result["isError"].as_bool().unwrap())
    }

    /// Calls `send_files` and gives what it was told.
    #[track_caller]
    pub fn sent(&mut self, files: &[&str]) -> (String, bool) {
        let id = self.send_files(files, None);
        self.told(id)
    }

    /// Its pid, how it exited, if it did, and its stderr, for a failure.
    fn state(&mut self) -> String {
        let pid = self.child.id();
        // A process that closed its pipes may not have exited yet.
        let child = &mut self.child;
        eventually(Duration::from_secs(1), || !matches!(child.try_wait(), Ok(None)));
        let exit = match self.child.try_wait() {
            Ok(Some(status)) => status.to_string(),
            Ok(None) => "still running".to_owned(),
            Err(error) => error.to_string(),
        };
        format!("pid {pid}, {exit}; its stderr: {}", self.stderr())
    }

    /// Everything it wrote to stderr so far.
    pub fn stderr(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    pub fn close_stdin(&mut self) {
        self.stdin = None;
    }

    pub fn is_running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Waits until the process has ended, and gives its exit code.
    #[track_caller]
    pub fn ends(&mut self) -> Option<i32> {
        assert!(eventually(TIMEOUT, || !self.is_running()), "the MCP server didn't end");
        self.child.wait().unwrap().code()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        // What it said of a call it gave up, for the test that failed.
        if thread::panicking() {
            let state = self.state();
            eprintln!("an MCP server of the failed test: {state}");
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A connection to a core that speaks the tool protocol, or anything else.
pub struct Tool {
    stream: super::Stream,
}

impl Tool {
    pub fn connect(endpoint: &Path) -> Self {
        let stream = connect(endpoint).unwrap();
        stream.set_read_timeout(Some(limit(TIMEOUT))).unwrap();
        Self { stream }
    }

    /// A connection that said `TOOL_HELLO` with `token`.
    pub fn hello(endpoint: &Path, token: &str) -> Self {
        let mut tool = Self::connect(endpoint);
        tool.send(&hello(token, 1, 1));
        tool
    }

    /// [`Tool::hello`], taken.
    #[track_caller]
    pub fn welcomed(endpoint: &Path, token: &str) -> Self {
        let mut tool = Self::hello(endpoint, token);
        let answer = tool.recv();
        assert!(matches!(answer, Some(CoreToTool::Welcome(_))), "{answer:?}");
        tool
    }

    pub fn send(&mut self, message: &ToolToCore) {
        self.send_frame(&message.encode().unwrap());
    }

    pub fn send_call(&mut self, call: u64, files: &[&str]) {
        let files = files.iter().map(|file| file.to_string()).collect();
        self.send(&ToolToCore::Send(ToolSend::new(call, files, None).unwrap()));
    }

    pub fn send_frame(&mut self, frame: &Frame) {
        frame.write_to(&mut self.stream).unwrap();
    }

    /// Writes bytes that needn't be a frame; whether the core still took
    /// them.
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        self.stream.write_all(bytes).is_ok()
    }

    /// The core's next message; `None` once it has closed the connection.
    #[track_caller]
    pub fn recv(&mut self) -> Option<CoreToTool> {
        let frame = Frame::read_from_or_eof(&mut self.stream).unwrap_or_else(|error| panic!("reading from the core: {error}"))?;
        Some(CoreToTool::decode(&frame).unwrap_or_else(|error| panic!("frame {:#x}: {error}", frame.msg_type)))
    }

    /// The words the core refuses with, after which it closes the
    /// connection.
    #[track_caller]
    pub fn refused(&mut self) -> String {
        match self.recv() {
            Some(CoreToTool::Error(error)) => {
                assert_eq!((error.req, error.session), (None, None));
                assert_eq!(self.recv(), None, "nothing follows");
                error.message
            }
            other => panic!("not refused: {other:?}"),
        }
    }
}

pub fn hello(token: &str, min: u32, max: u32) -> ToolToCore {
    let token = ToolToken::parse(token).unwrap();
    ToolToCore::Hello(ToolHello { min, max, token, build: "test".into() })
}
