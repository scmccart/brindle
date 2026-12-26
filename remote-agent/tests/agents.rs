//! Agent sessions (OpenSpec change `agents-sessions`), on Linux and
//! Windows: the fake ACP agent itself (task 6.2), `brindle-fake-acp-agent`
//! run on short scripts with its stdin, stdout and stderr piped to the
//! test; and agent sessions run through a real core and holder (tasks
//! 7.1–7.3), driven by the test client's agent helpers.
//!
//! Each area's tests are a module in `agents/`, one per OpenSpec change or
//! section; the helpers more than one module uses are here.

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
    LoginMethod, OptionControl, Output, PermissionOutcome, SendingHow, Slot, StopReason, ToolItem, ToolKind,
    ToolStatus, TurnState,
};

use support::fake_agent::{
    AgentScript, Gate, LISTS, captured, update_of, LOAD_ONLY, NEITHER, RESUME_AND_LOAD, RESUME_ONLY, TERMINAL_LOGIN, TITLES,
    TWO_LOGINS, ask, continuable, initialized, markdown_plan, methods, named_plan, offering_logins, plan,
    plan_removed, prompts, recorded, responses, said, started, stop, title, update, usage, user_said,
};
use support::*;

#[path = "agents/agent_turn.rs"]
mod agent_turn;
#[path = "agents/air_extensions.rs"]
mod air_extensions;
#[path = "agents/background_work.rs"]
mod background_work;
#[path = "agents/billing_plan.rs"]
mod billing_plan;
#[path = "agents/bounds.rs"]
mod bounds;
#[path = "agents/checkpoint_deltas.rs"]
mod checkpoint_deltas;
#[path = "agents/clear_rename.rs"]
mod clear_rename;
#[path = "agents/client_terminals.rs"]
mod client_terminals;
#[path = "agents/commands.rs"]
mod commands;
#[path = "agents/core_restarts.rs"]
mod core_restarts;
#[path = "agents/core_sessions.rs"]
mod core_sessions;
#[path = "agents/directory_normalization.rs"]
mod directory_normalization;
#[path = "agents/directory_picker.rs"]
mod directory_picker;
#[path = "agents/fake_acp.rs"]
mod fake_acp;
#[path = "agents/file_mentions.rs"]
mod file_mentions;
#[path = "agents/form_elicitation.rs"]
mod form_elicitation;
#[cfg(target_os = "linux")]
#[path = "agents/git_status.rs"]
mod git_status;
#[path = "agents/ignore_files.rs"]
mod ignore_files;
#[path = "agents/instructions.rs"]
mod instructions;
#[path = "agents/log_paging.rs"]
mod log_paging;
#[path = "agents/login.rs"]
mod login;
#[path = "agents/option_defaults.rs"]
mod option_defaults;
#[path = "agents/option_restore.rs"]
mod option_restore;
#[path = "agents/option_restore_fresh.rs"]
mod option_restore_fresh;
#[path = "agents/paced_transfers.rs"]
mod paced_transfers;
#[path = "agents/permission_rules.rs"]
mod permission_rules;
#[path = "agents/plans.rs"]
mod plans;
#[path = "agents/process_lifecycle.rs"]
mod process_lifecycle;
#[path = "agents/prompt_context.rs"]
mod prompt_context;
#[path = "agents/quota_status.rs"]
mod quota_status;
#[path = "agents/recovery.rs"]
mod recovery;
#[path = "agents/remote_control.rs"]
mod remote_control;
#[cfg(target_os = "linux")]
#[path = "agents/usage_antigravity.rs"]
mod usage_antigravity;
#[path = "agents/scenarios.rs"]
mod scenarios;
#[path = "agents/send_now.rs"]
mod send_now;
#[path = "agents/session_list.rs"]
mod session_list;
#[path = "agents/shared_process.rs"]
mod shared_process;
#[path = "agents/session_management.rs"]
mod session_management;
#[path = "agents/terminal_login.rs"]
mod terminal_login;
#[path = "agents/tool_content.rs"]
mod tool_content;
#[path = "agents/usage_claude.rs"]
mod usage_claude;
#[path = "agents/usage_codex.rs"]
mod usage_codex;
#[path = "agents/usage_copilot.rs"]
mod usage_copilot;
#[path = "agents/usage_ledger.rs"]
mod usage_ledger;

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

// Shared by several modules; first written for `agents/core_sessions.rs`.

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
/// (`agents-air-extensions`, decision 1), and form elicitation
/// (`agents-form-elicitation`, decision 2).
fn capabilities() -> Value {
    json!({
        "auth": {"terminal": true},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}, "cursors": {}, "notices": {}},
        "plan": {},
        "elicitation": {"form": {}},
        "_meta": {"jetbrains": {"air": {"version": 1,
            "capabilities": ["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta",
                "sessionIndex", "sessionRewind", "asyncTasks", "nativeSubagentSessions", "backgroundSubagents"]}}},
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
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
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

/// The conversation's title, when the log has one.
fn title_of(log: &Transcript) -> Option<&str> {
    log.conversation().and_then(|conversation| conversation.title.as_deref())
}

// Shared by several modules; first written for `agents/scenarios.rs`.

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
            Entry::Question { message, .. } => format!("question {message}"),
            Entry::Notice { text, .. } => format!("notice {text}"),
            Entry::Failure(failure) => format!("failure {}", failure.title),
            Entry::Compaction { compaction, .. } => format!("compaction {compaction}"),
            Entry::Sent { files, .. } => format!("sent {}", files.len()),
            Entry::Subagent { thread } => format!("subagent {}", thread.0),
            Entry::SubagentMessage { thread, .. } => format!("subagent message {}", thread.0),
        },
        Event::Appended { text, .. } => format!("appended {text}"),
        Event::Cited { citation, .. } => format!("cited {}", citation.uri),
        Event::ToolChanged { .. } => "tool changed".into(),
        Event::ToolItems { from, items, .. } => format!("tool items {from} {}", items.len()),
        Event::ToolOutput { text, .. } => format!("tool output {text}"),
        Event::Answered { outcome, .. } => format!("answered {outcome:?}"),
        Event::Replied { outcome, .. } => format!("replied {outcome:?}"),
        Event::Queue { slot } => match slot {
            Slot::Empty => "queue empty".into(),
            Slot::Waiting { text, .. } => format!("queue waiting {text}"),
            Slot::Held { text, reason, .. } => format!("queue held {text} {reason:?}"),
            Slot::Sending { text, how, .. } => format!("queue sending {text} {how:?}"),
        },
        Event::Turn { state } => format!("turn {state:?}"),
        Event::AgentTurn { state } => format!("agent turn {state:?}"),
        Event::Agent { state } => format!("state {state:?}"),
        Event::Conversation { conversation } => format!("conversation {}", conversation.id),
        Event::Trimmed { dropped, .. } => format!("trimmed {dropped}"),
        Event::Cleared { through, listed } => format!("cleared {through}{}", if *listed { " listed" } else { "" }),
        Event::Pointed { id, point } => match point {
            Some(point) => format!("pointed {id} {} {}", point.cursor, point.uses.name()),
            None => format!("pointed {id} none"),
        },
        Event::Rewound { from } => format!("rewound {from}"),
        Event::Asked(ask) => format!("asked {} {}", ask.thread, ask.entry),
        Event::AskSettled { thread, entry } => format!("ask settled {thread} {entry}"),
        Event::Cut { id, entry } => format!("cut {id} {}", entry.kind()),
        Event::SentLooked { id, files } => format!("sent looked {id} {}", files.len()),
        Event::Window { from, earlier } => format!("window {from} {earlier}"),
        Event::Commands { commands, .. } => format!(
            "commands {}",
            commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>().join(" ")
        ),
        Event::Options { options, .. } => format!(
            "options {}",
            options.iter().map(|option| option.id.as_str()).collect::<Vec<_>>().join(" ")
        ),
        Event::Plan { plan } => format!("plan {:?} {}", plan.id, plan_progress(plan)),
        Event::PlanAppended { id, text, .. } => format!("plan appended {id:?} {text}"),
        Event::PlanRemoved { id } => format!("plan removed {id:?}"),
        Event::Revised { failure, .. } => format!("revised {} {}", failure.revision, failure.title),
        Event::Compacted { status, .. } => format!("compacted {status:?}"),
        Event::Suggested { text } => format!("suggested {text:?}"),
        Event::Child { child } => format!("child {} {:?}", child.thread, child.state),
        Event::Task { task } => format!("task {} {}", task.id, task.state.name()),
        Event::TaskRemoved { id } => format!("task removed {id}"),
        Event::Goal { goal } => format!("goal {:?}", goal.as_ref().map(|goal| goal.status)),
        Event::RemoteControl { state } => format!("remote control {state:?}"),
        Event::Rules { state } => format!("rules {state:?}"),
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

// Shared by several modules; first written for `agents/login.rs`.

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
        Event::Replied { .. } => "replied",
        Event::Queue { .. } => "queue",
        Event::Turn { .. } => "turn",
        Event::AgentTurn { .. } => "agent_turn",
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
        Event::Pointed { .. } => "pointed",
        Event::Rewound { .. } => "rewound",
        Event::Child { .. } => "child",
        Event::Asked(_) => "asked",
        Event::AskSettled { .. } => "ask_settled",
        Event::Cut { .. } => "cut",
        Event::SentLooked { .. } => "sent_looked",
        Event::Task { .. } => "task",
        Event::TaskRemoved { .. } => "task_removed",
        Event::Goal { .. } => "goal",
        Event::RemoteControl { .. } => "remote_control",
        Event::Rules { .. } => "rules",
    }
}

// Shared by several modules; first written for `agents/core_restarts.rs`.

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

// Shared by several modules; first written for `agents/recovery.rs`.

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

// Shared by several modules; first written for `agents/terminal_login.rs`.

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

// Shared by several modules; first written for `agents/log_paging.rs`.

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

// Shared by several modules; first written for `agents/tool_content.rs`.

/// The content of the log's first tool entry.
fn tool_content(log: &Transcript) -> Vec<ToolItem> {
    log.entries()
        .find_map(|(_, entry)| match entry {
            Entry::Tool { content, .. } => Some(content.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

// Shared by several modules; first written for `agents/session_list.rs`.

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

// Shared by several modules; first written for `agents/commands.rs`.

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

/// `agents-bounds-no-silent-loss` task 4.7: a script whose agent answers
/// `session/new` with a model option of 300 choices at `m280`, each with a
/// 1 KiB description of quotes (which escape to past the 512 KiB budget at
/// 256 choices), and then sends 200 commands with 1 KiB descriptions; the
/// test adds the rest.
fn with_long_lists(dir: &Path, name: &str, capabilities: &str) -> (AgentScript, PathBuf) {
    let (mut script, record) = initialized(dir, name, capabilities);
    let choices: Vec<Value> = (0..300)
        .map(|n| json!({"value": format!("m{n}"), "name": format!("M{n}"), "description": "\"".repeat(1024)}))
        .collect();
    let options = json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": "m280", "options": choices}]);
    let commands: Vec<Value> = (0..200)
        .map(|n| json!({"name": format!("c{n:03}"), "description": "d".repeat(1024)}))
        .collect();
    script
        .step("expect session/new")
        .step(format!("respond {}", json!({"sessionId": "s1", "configOptions": options})))
        .step(update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands})));
    (script, record)
}

/// The warning [`with_long_lists`]' model option gives.
const LONG_MODEL_WARNING: &str = "Model: the last 44 of its choices aren't listed";

/// Whether `log` holds [`with_long_lists`]' lists as the client should:
/// every command whole, and 256 choices with `m280` the current among
/// them, their descriptions shortened.
fn holds_long_lists(log: &Transcript) -> bool {
    let commands_whole = log.commands().len() == 200
        && log.commands().iter().all(|command| command.description.len() == 1024);
    let model = log.options().iter().find(|option| option.id == "model");
    let choices_kept = model.is_some_and(|option| match &option.kind {
        OptionControl::Select { current, choices } => {
            choices.len() == 256
                && current == "m280"
                && choices.iter().any(|choice| &choice.value == current)
                && choices.iter().all(|choice| choice.description.as_ref().is_some_and(|text| text.ends_with('…')))
        }
        OptionControl::Toggle { .. } => false,
    });
    commands_whole && choices_kept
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

// Shared by several modules; first written for `agents/option_restore.rs`.

const SET_BACK_MODE_DEFAULT: &str = "the agent didn't keep the conversation's Mode; it was set back to Default";
const SET_BACK_MODE: &str = "the agent didn't keep the conversation's Mode; it was set back to Plan";

// Shared by several modules; first written for `agents/checkpoint_deltas.rs`.

/// A `tool_call` for `call`, pending.
fn tool_call(call: &str, title: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "edit", "status": "pending"}))
}

// Shared by several modules; first written for `agents/prompt_context.rs`.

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

fn text(upload: u64) -> client::PromptAttachment {
    client::PromptAttachment::Upload { upload, at: None }
}

fn link(path: &str) -> client::PromptAttachment {
    client::PromptAttachment::Link { path: path.into(), name: path.into(), at: None }
}

/// Waits until `store` holds exactly `files`.
fn holds(store: &Path, files: &[&str]) {
    let held = eventually(TIMEOUT, || files_in(store) == files);
    assert!(held, "{} holds {:?}, not {files:?}", store.display(), files_in(store));
}

// Shared by several modules; first written for `agents/option_defaults.rs`.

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

// Shared by several modules; first written for `agents/client_terminals.rs`.

#[cfg(target_os = "linux")]
fn gone(pid: u32) -> bool {
    eventually(limit(Duration::from_secs(10)), || !Path::new(&format!("/proc/{pid}")).exists())
}

// Shared by several modules; first written for `agents/directory_picker.rs`.

/// The text of `path` as a lookup answers it: the core's own spelling of an
/// absolute directory (a temporary directory may sit behind a link).
fn spelled(path: &Path) -> String {
    path.display().to_string()
}

// Shared by several modules; first written for `agents/usage_codex.rs`.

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

fn omitted(log: &Transcript) -> u64 {
    log.conversation().map_or(0, |conversation| conversation.details.omitted)
}
