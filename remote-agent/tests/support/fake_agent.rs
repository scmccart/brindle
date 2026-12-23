//! Scripts for the fake ACP agent ([`super::FAKE_AGENT`], OpenSpec change
//! `agents-sessions`, design decision 16): [`AgentScript`] writes one into a
//! test's directory, with its record file and the file gates ([`Gate`]) the
//! test opens to let the agent go on, so a test orders the agent's steps
//! against its own without a sleep.

use std::fs;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{self, Value, json};

/// A fake agent's script, built step by step and written with
/// [`AgentScript::write`]. Steps are the lines of `src/fake_acp/script.rs`.
pub struct AgentScript {
    dir: PathBuf,
    name: String,
    lines: Vec<String>,
    gates: usize,
    marks: usize,
    /// The file the last `record` step names.
    recording: Option<PathBuf>,
}

impl AgentScript {
    /// A script to be written as `<dir>/<name>.script`, its record and gates
    /// beside it.
    pub fn new(dir: &Path, name: &str) -> Self {
        Self {
            dir: dir.to_path_buf(),
            name: name.to_owned(),
            lines: Vec::new(),
            gates: 0,
            marks: 0,
            recording: None,
        }
    }

    /// Adds a step, written as is (`expect initialize`, `respond {…}`).
    pub fn step(&mut self, line: impl Into<String>) -> &mut Self {
        self.lines.push(line.into());
        self
    }

    /// Adds a `record` step and gives its file, which [`recorded`] reads.
    pub fn record(&mut self) -> PathBuf {
        let path = self.dir.join(format!("{}.received.jsonl", self.name));
        self.lines.push(format!("record {}", path.display()));
        self.recording = Some(path.clone());
        path
    }

    /// Adds a `record-prompts` step and gives its file, which
    /// [`prompt_summaries`] reads (OpenSpec change `agents-prompt-images`).
    pub fn record_prompts(&mut self) -> PathBuf {
        let path = self.dir.join(format!("{}.prompts.jsonl", self.name));
        self.lines.push(format!("record-prompts {}", path.display()));
        path
    }

    /// Adds steps that create a new file when the agent gets to them, and
    /// gives its path: everything the agent wrote before them is written
    /// (each step flushes), so a test waits for the file to know it. It is
    /// a `record` step on the file, then one back on the record, if any.
    pub fn reached(&mut self) -> PathBuf {
        self.marks += 1;
        let path = self.dir.join(format!("{}.reached-{}", self.name, self.marks));
        let _ = fs::remove_file(&path);
        self.lines.push(format!("record {}", path.display()));
        if let Some(record) = &self.recording {
            self.lines.push(format!("record {}", record.display()));
        }
        path
    }

    /// Adds a `wait-file` step on a new gate: the agent goes past it once
    /// the test calls [`Gate::open`].
    pub fn gate(&mut self) -> Gate {
        self.gates += 1;
        let path = self.dir.join(format!("{}.gate-{}", self.name, self.gates));
        // A gate left from an earlier run would be open already.
        let _ = fs::remove_file(&path);
        self.lines.push(format!("wait-file {}", path.display()));
        Gate { path }
    }

    /// Writes the script and gives its path, the agent's argument.
    pub fn write(&self) -> PathBuf {
        let path = self.dir.join(format!("{}.script", self.name));
        let mut text = self.lines.join("\n");
        text.push('\n');
        fs::write(&path, text).unwrap_or_else(|error| panic!("writing {}: {error}", path.display()));
        path
    }
}

/// A file the fake agent waits for; creating it lets the agent go on.
pub struct Gate {
    path: PathBuf,
}

impl Gate {
    pub fn open(&self) {
        fs::write(&self.path, b"").unwrap_or_else(|error| panic!("opening gate {}: {error}", self.path.display()));
    }
}

/// The messages a fake agent recorded so far, each as JSON; none before the
/// file exists. A line still being written is left out.
pub fn recorded(path: &Path) -> Vec<Value> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("recorded {line:?}: {error}")))
        .collect()
}

/// Each prompt's parts as the agent summed them up so far (`record-prompts`:
/// each part's type and size, an image's MIME type and hash, a
/// resource's hash, a link's URI).
pub fn prompt_summaries(path: &Path) -> Vec<Vec<Value>> {
    recorded(path)
        .into_iter()
        .map(|value| value["parts"].as_array().cloned().unwrap_or_default())
        .collect()
}

/// The hash the fake agent names bytes by: FNV-1a's 64 bits, as 16 hex
/// digits (`src/fake_acp/script.rs`'s `hash`).
pub fn hash(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// `len` bytes that start as a PNG and then don't repeat soon, so a piece
/// lost, doubled or out of order changes the hash.
pub fn png_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut bytes: Vec<u8> = (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    let signature = b"\x89PNG\r\n\x1a\n";
    let head = signature.len().min(len);
    bytes[..head].copy_from_slice(&signature[..head]);
    bytes
}

/// The methods of the requests and notifications recorded so far.
pub fn methods(path: &Path) -> Vec<String> {
    recorded(path)
        .iter()
        .filter_map(|value| value["method"].as_str().map(str::to_owned))
        .collect()
}

/// The texts of the prompts recorded so far, in the order they came.
pub fn prompts(path: &Path) -> Vec<String> {
    recorded(path)
        .iter()
        .filter(|value| value["method"] == "session/prompt")
        .map(|value| value["params"]["prompt"][0]["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The responses to the agent's own requests recorded so far
/// (`expect-response`).
pub fn responses(path: &Path) -> Vec<Value> {
    recorded(path).into_iter().filter(|value| value.get("method").is_none()).collect()
}

/// A script that starts as `fake` 1.0 and takes ACP session `s1`, its
/// record kept; the test adds the rest. Gives it and the record's path.
pub fn started(dir: &Path, name: &str) -> (AgentScript, PathBuf) {
    let mut script = AgentScript::new(dir, name);
    let record = script.record();
    script
        .step("expect initialize")
        .step(r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#)
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#);
    (script, record)
}

/// What an agent's `initialize` may offer for continuing a conversation
/// (OpenSpec change `agents-session-recovery`), as its `agentCapabilities`.
pub const RESUME_AND_LOAD: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{}}}"#;
pub const LOAD_ONLY: &str = r#"{"loadSession":true}"#;
pub const RESUME_ONLY: &str = r#"{"sessionCapabilities":{"resume":{}}}"#;
pub const NEITHER: &str = r#"{}"#;
/// Both ways to continue, and a list of conversations (OpenSpec change
/// `agents-session-list`).
pub const LISTS: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{}}}"#;
/// Both ways to continue, and a title the client can give the conversation
/// (`session/set_title`, OpenSpec change `agents-session-info`), as Claude
/// 0.112 and Codex 2.12 offer.
pub const TITLES: &str = r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"title":{}}}"#;

/// A script whose agent answers `initialize` as `fake` 1.0 offering
/// `capabilities` (one of [`RESUME_AND_LOAD`] and the others), its record
/// kept; the test adds the rest (`session/new`, or a continue's
/// `session/resume` or `session/load`). Gives it and the record's path.
pub fn initialized(dir: &Path, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let mut script = AgentScript::new(dir, name);
    let record = script.record();
    script.step("expect initialize").step(format!(
        r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"fake","version":"1.0"}},"agentCapabilities":{capabilities}}}"#
    ));
    (script, record)
}

/// Login methods an agent advertises in `initialize` (OpenSpec change
/// `agents-login`), as its `authMethods`: two `agent` methods, the second
/// described.
pub const TWO_LOGINS: &str = r#"[{"id":"oauth-personal","name":"Log in with Google"},{"id":"api-key","name":"API Key","description":"Use an API key"}]"#;

/// An `agent` method and a `terminal` one, `cli-login`, with arguments and
/// an environment.
pub const TERMINAL_LOGIN: &str = r#"[{"id":"oauth-personal","name":"Log in with Google"},{"id":"cli-login","name":"Log in from the terminal","type":"terminal","args":["login"],"env":{"LOGIN_MODE":"device"}}]"#;

/// A script whose agent answers `initialize` as `fake` 1.0 offering
/// `capabilities` (as [`initialized`]) and the login methods `methods` (a
/// JSON array such as [`TWO_LOGINS`]), its record kept; the test adds the
/// rest. Gives it and the record's path.
pub fn offering_logins(dir: &Path, name: &str, capabilities: &str, methods: &str) -> (AgentScript, PathBuf) {
    let mut script = AgentScript::new(dir, name);
    let record = script.record();
    script.step("expect initialize").step(format!(
        r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"fake","version":"1.0"}},"agentCapabilities":{capabilities},"authMethods":{methods}}}"#
    ));
    (script, record)
}

/// As [`started`], offering `capabilities` in `initialize`: an agent whose
/// conversation `s1` can be continued, unless it offers [`NEITHER`].
pub fn continuable(dir: &Path, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = initialized(dir, name, capabilities);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    (script, record)
}

/// A `send` step of a `session/update` for `s1` with `update`.
pub fn update(update: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}});
    format!("send {message}")
}

/// `send` steps of the lines a real agent wrote in capture `name`
/// (`tests/fixtures/acp/<name>.log`, its `a>c` lines) that `pick` takes, in
/// the order they came, each made one for session `s1` (a notification's
/// `params.sessionId`). How a script plays AIR records (OpenSpec change
/// `agents-air-extensions`, task 6.2): the captured line, sent whole.
pub fn captured(name: &str, pick: impl Fn(&Value) -> bool) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp").join(format!("{name}.log"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let steps: Vec<String> = text
        .lines()
        .filter_map(|line| line.strip_suffix('\r').unwrap_or(line).strip_prefix("a>c\t"))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| pick(line))
        .map(|mut line| {
            if line["params"].get("sessionId").is_some() {
                line["params"]["sessionId"] = json!("s1");
            }
            format!("send {line}")
        })
        .collect();
    assert!(!steps.is_empty(), "{name}: no line picked");
    steps
}

/// The update a `session/update` line carries, else `Null`.
pub fn update_of(line: &Value) -> &Value {
    &line["params"]["update"]
}

/// A `send` step of an agent message chunk.
pub fn said(text: &str) -> String {
    update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
}

/// A `send` step of a `session_info_update` naming the conversation
/// `title`, or clearing its title with `null` for `None` (OpenSpec change
/// `agents-session-title`).
pub fn title(title: Option<&str>) -> String {
    update(json!({"sessionUpdate": "session_info_update", "title": title}))
}

/// A `send` step of a `usage_update` saying `used` of `size` tokens, with
/// a cost the core doesn't read (OpenSpec change `agents-session-info`).
pub fn usage(used: u64, size: u64) -> String {
    update(json!({"sessionUpdate": "usage_update", "used": used, "size": size,
                  "cost": {"amount": 0.0052, "currency": "USD"}}))
}

/// A plan's entries, each `(content, status)` at priority `medium`.
fn plan_entries(entries: &[(&str, &str)]) -> Value {
    entries
        .iter()
        .map(|(content, status)| json!({"content": content, "status": status, "priority": "medium"}))
        .collect()
}

/// A `send` step of ACP v1's unnamed `plan` with `entries` (OpenSpec
/// change `agents-plans`); none removes it.
pub fn plan(entries: &[(&str, &str)]) -> String {
    update(json!({"sessionUpdate": "plan", "entries": plan_entries(entries)}))
}

/// A `send` step of a `plan_update` of checklist `id`.
pub fn named_plan(id: &str, entries: &[(&str, &str)]) -> String {
    update(json!({"sessionUpdate": "plan_update",
        "plan": {"type": "items", "planId": id, "entries": plan_entries(entries)}}))
}

/// A `send` step of a `plan_update` of Markdown plan `id`.
pub fn markdown_plan(id: &str, content: &str, path: &str) -> String {
    update(json!({"sessionUpdate": "plan_update",
        "plan": {"type": "markdown", "planId": id, "content": content, "path": path}}))
}

/// A `send` step of a `plan_removed` of plan `id`.
pub fn plan_removed(id: &str) -> String {
    update(json!({"sessionUpdate": "plan_removed", "planId": id}))
}

/// A `send` step of a user message chunk, as an agent's `session/load`
/// replays one.
pub fn user_said(text: &str) -> String {
    update(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}}))
}

/// A `send` step of a permission request with the JSON-RPC id `id` about
/// tool call `call_1`, offering `allow-once` and `reject-once`.
pub fn ask(id: &str) -> String {
    let options = json!([
        {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
        {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"},
    ]);
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": "s1",
        "toolCall": {"toolCallId": "call_1", "title": "Write a file"},
        "options": options,
    }});
    format!("send {message}")
}

/// A `respond` step ending the prompt's turn with `stop`.
pub fn stop(stop: &str) -> String {
    format!(r#"respond {{"stopReason":"{stop}"}}"#)
}

/// A `send` step of an `elicitation/create` with the JSON-RPC id `id` and
/// `params` (OpenSpec change `agents-form-elicitation`).
pub fn elicit(id: &str, params: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params});
    format!("send {message}")
}

/// A session form's `params` for `s1`: the message `Pick a fruit`, one
/// required single-select `fruit` (`apple` or `pear`) and an optional
/// text field `note`.
pub fn fruit_form() -> Value {
    json!({"sessionId": "s1", "mode": "form", "message": "Pick a fruit", "requestedSchema": {
        "type": "object",
        "properties": {
            "fruit": {"type": "string", "title": "Fruit",
                      "oneOf": [{"const": "apple", "title": "Apple"}, {"const": "pear", "title": "Pear"}]},
            "note": {"type": "string", "title": "Note"},
        },
        "required": ["fruit"],
    }})
}

/// A `send` step of the agent's `$/cancel_request` for its request `id`.
pub fn cancel_request(id: &str) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": id}});
    format!("send {message}")
}

/// A `send` step of Codex's `session_info_update` saying its thread is
/// `status` (`active` or `idle`), as `codex-acp` 2.14 writes it: the
/// agent's own turn (`agents-form-elicitation`, decision 14).
pub fn thread_status(status: &str) -> String {
    update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": status}}}}))
}

/// What an agent that manages its conversations offers (OpenSpec change
/// `agents-air-session-management`), as the captured Claude and Codex
/// adapters do: both ways to continue, a list, `session/fork` and
/// `session/close` in `agentCapabilities`.
pub const MANAGES: &str =
    r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{},"fork":{},"close":{}}}"#;

/// The AIR capabilities of an agent that manages its conversations, in its
/// `initialize` answer's own `_meta` (decision 2).
pub const MANAGES_AIR: &str = r#"{"jetbrains":{"air":{"version":1,"capabilities":["sessionIndex","sessionArchive","sessionRename","sessionRewind"]}}}"#;

/// The declaration of an agent that takes a message into its running turn
/// (`_session/steering`, OpenSpec change
/// `agents-prompt-ghost-text-send-now`), in its `initialize` answer's own
/// `_meta`, as the Claude, Codex, and Copilot captures send it.
pub const STEERS: &str = r#"{"steering":{"supported":true}}"#;

/// A script whose agent answers `initialize` as `fake` 1.0 offering
/// `capabilities` (as [`initialized`]) with `air` as the answer's own
/// `_meta` (such as [`MANAGES_AIR`]), its record kept; the test adds the
/// rest. Gives it and the record's path.
pub fn declaring(dir: &Path, name: &str, capabilities: &str, air: &str) -> (AgentScript, PathBuf) {
    let mut script = AgentScript::new(dir, name);
    let record = script.record();
    script.step("expect initialize").step(format!(
        r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"fake","version":"1.0"}},"agentCapabilities":{capabilities},"_meta":{air}}}"#
    ));
    (script, record)
}

/// A `send` step of an agent message chunk carrying the agent's message id
/// `message`, as both adapters send each chunk (decision 3).
pub fn said_as(message: &str, text: &str) -> String {
    update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "messageId": message}))
}

/// A `send` step of a `cursor_update` announcing cursor `id`, anchored
/// after agent message `message`, allowing fork, and rewind when `rewind`:
/// what both adapters send for a prompt (`rewind`) and at a turn's end.
pub fn cursor_after(id: &str, message: &str, rewind: bool) -> String {
    let capabilities = if rewind { json!({"fork": {}, "rewind": {}}) } else { json!({"fork": {}}) };
    update(json!({"sessionUpdate": "cursor_update", "cursorId": id, "capabilities": capabilities,
                  "anchor": {"type": "agent_message", "messageId": message, "position": "after"}}))
}

/// The AIR declarations of an agent with background work (OpenSpec change
/// `agents-air-background-work`), in its `initialize` answer's own
/// `_meta`: async tasks, native and background subagents, and a goal
/// control taking every action, as codex-acp 2.14 advertises it (B12).
pub const BACKGROUND_AIR: &str = r#"{"jetbrains":{"air":{"version":1,"capabilities":["asyncTasks","nativeSubagentSessions","backgroundSubagents"],"goal":{"version":1,"controlMethod":"_session/goal","actions":["set","pause","resume","clear"]}}}}"#;

/// A `send` step of a `session/update` for ACP session `session` with
/// `update`: a subagent's own traffic comes on its session (B3).
pub fn update_on(session: &str, update: Value) -> String {
    let message = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}});
    format!("send {message}")
}

/// A `send` step of `subagent_spawned` on `s1` announcing child session
/// `child` named `name`, its `task` the prompt it relays, as Claude sends
/// one (B3).
pub fn subagent(child: &str, name: &str, prompt: &str) -> String {
    update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child, "name": name,
                  "task": prompt, "prompt": prompt, "capabilities": {}}))
}

/// A `send` step of an agent message chunk on child session `child`.
pub fn child_said(child: &str, text: &str) -> String {
    update_on(child, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
}

/// A `send` step of a permission request with the JSON-RPC id `id` on child
/// session `child` about its tool call `call`, offering `allow-once` and
/// `reject`, as Claude's subagent asks (B3).
pub fn child_ask(child: &str, id: &str, call: &str) -> String {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "toolCall": {"toolCallId": call, "title": "echo child"},
        "options": [
            {"optionId": "allow-once", "name": "Yes", "kind": "allow_once"},
            {"optionId": "reject", "name": "No", "kind": "reject_once"},
        ],
        "sessionId": child,
    }});
    format!("send {message}")
}

/// A `send` step of `subagent_state_update` on `s1` ending child session
/// `child` with `state`.
pub fn subagent_ended(child: &str, state: &str) -> String {
    update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child, "state": state}))
}

/// A `send` step of `async_task_spawned` on `s1`: shell task `id` named
/// `name`, stoppable, as Claude's background Bash publishes one (B1).
pub fn task_spawned(id: &str, name: &str) -> String {
    update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": id, "name": name, "taskType": "shell",
                  "description": name, "showInTranscript": false, "canStop": true}))
}

/// A `send` step of `async_task_state_update` on `s1` setting task `id`
/// to `state`.
pub fn task_state(id: &str, state: &str) -> String {
    update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": id, "state": state}))
}

/// A `send` step of Codex's goal snapshot on `s1` (B12): `objective` with
/// `status`, updated at `updated` (milliseconds since the epoch); or the
/// goal cleared, `null`, with no objective.
pub fn goal(snapshot: Option<(&str, &str, u64)>) -> String {
    let goal = snapshot.map_or(Value::Null, |(objective, status, updated)| {
        json!({"objective": objective, "status": status, "tokenBudget": null, "tokensUsed": 6149,
               "timeUsedSeconds": 17, "createdAt": 1_797_033_871_000_u64, "updatedAt": updated,
               "controlMethod": "_session/goal"})
    });
    update(json!({"sessionUpdate": "session_info_update", "_meta": {"jetbrains": {"air": {"version": 1, "goal": goal}}}}))
}
