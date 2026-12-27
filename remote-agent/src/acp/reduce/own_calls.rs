//! The agent's calls of Brindle's own `send_files` (OpenSpec change
//! `agents-mcp-server`, design decisions 8, 9 and 13): which of its tool
//! calls are one, which permission request Brindle allows by itself, which
//! conversation's a send is, and a replayed call's files shown again.
//!
//! - **A call is Brindle's own by its structured name alone**, on the line
//!   that opens it: exactly this session's server and `send_files`, in the
//!   field that a capture pins for that agent ([`Pinned::of`]). A later line
//!   that says otherwise, or says it unreadably, and it is nobody's for
//!   good. No title and no kind is ever looked at.
//! - **An approval is once a call**, for the first request about it, and
//!   only when all four conditions of decision 8 hold of one that carries
//!   nothing but the call and its input ([`Step::own_permission`]). Whatever is missing, at odds, or not
//!   known goes to the person, as any request does.
//! - **A replayed call that completed** adds its files where it was, still
//!   to be looked at; one that failed adds nothing.
//! - Few are held, and none for longer than it runs: past
//!   [`MAX_OWN_CALLS`] the oldest is forgotten, which costs its approval
//!   and its subagent's log, never more.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::{
    ChildState, Entry, PermissionKind, SentFiles, SentPath, Thread, ToolStatus, TurnState, sent_caption,
};

use crate::acp::envelope::Message;
use crate::acp::forms::{McpCall, McpSaid, McpWays, OptionKind, PermissionRequest, RequestedCall, Said, SendForm};
use crate::acp::limits::MAX_PERMISSION_OPTIONS;

use super::lifecycle::{Phase, Replay, ReplayEnd};
use super::text::sendable_id;
use super::tools_server::{TOOL, Tools};
use super::{AgentSession, Step, ToLookAt};

/// The most calls held at once, a session. Claude makes three at once when
/// it is asked for three; more only cost what the module's doc says.
pub const MAX_OWN_CALLS: usize = 8;

/// The longest id of a call that is held; the longest captured one is under
/// 50 bytes.
pub const MAX_OWN_CALL_ID: usize = 256;

/// Whose way of naming an MCP call an agent has, by the name it gives itself
/// in `initialize`: the programs that a capture pins, and no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pinned {
    Claude,
    Codex,
    Antigravity,
}

impl Pinned {
    /// Copilot isn't one: it was given the server and never called it
    /// (1.0.129), so how it would name a call isn't known.
    pub(super) fn of(name: &str) -> Option<Self> {
        match name {
            "@agentclientprotocol/claude-agent-acp" | "claude-agent-acp" => Some(Self::Claude),
            "@agentclientprotocol/codex-acp" => Some(Self::Codex),
            "Antigravity ACP Server" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub(super) fn way(self, ways: &McpWays) -> &McpSaid {
        match self {
            Self::Claude => &ways.claude,
            Self::Codex => &ways.codex,
            Self::Antigravity => &ways.antigravity,
        }
    }
}

/// One call of the tool that has not ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCall {
    /// The conversation it is in, and its id there.
    pub(in crate::acp) thread: Thread,
    pub(in crate::acp) call: String,
    /// The server's name it gave.
    pub(in crate::acp) server: String,
    pub(in crate::acp) stage: OwnStage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnStage {
    /// The agent makes it now; `asked` once a permission request for it
    /// came, since Brindle decides on the first alone.
    Live { asked: bool },
    /// The agent tells of it while a conversation is loaded: the files it
    /// sent, once a line said them.
    Replayed { sent: Option<Resent> },
}

/// What a replayed call sent, as its entry will hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resent {
    pub(in crate::acp) caption: Option<String>,
    pub(in crate::acp) files: Vec<SentPath>,
}

impl Resent {
    fn of(form: &SendForm) -> Option<Self> {
        let files = SentPath::all(&form.files)?;
        Some(Self { caption: form.caption.as_deref().and_then(sent_caption), files })
    }
}

/// The session's calls that are held, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnCalls(pub(in crate::acp) VecDeque<OwnCall>);

impl OwnCalls {
    fn at(&self, thread: Thread, call: &str) -> Option<usize> {
        self.0.iter().position(|held| held.thread == thread && held.call == call)
    }

    fn get(&self, thread: Thread, call: &str) -> Option<&OwnCall> {
        self.0.get(self.at(thread, call)?)
    }

    fn hold(&mut self, call: OwnCall) {
        if self.0.len() >= MAX_OWN_CALLS {
            self.0.pop_front();
        }
        self.0.push_back(call);
    }

    /// A new entry took `call`'s id in `thread`'s log, so what was held of
    /// an older one isn't its.
    pub(super) fn forget(&mut self, thread: Thread, call: &str) {
        self.0.retain(|held| held.thread != thread || held.call != call);
    }
}

/// Whether what is decided from `message` may be Brindle's own to decide: a
/// request, or an update that names the tool anywhere.
pub(super) fn decides(message: &Message) -> bool {
    match message {
        Message::Request { .. } => true,
        Message::Notification { params, .. } => mentions(params),
        Message::Response { .. } | Message::Error { .. } => false,
    }
}

fn mentions(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(TOOL),
        Value::Array(items) => items.iter().any(mentions),
        Value::Object(object) => object.values().any(mentions),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

fn is_running(status: ToolStatus) -> bool {
    match status {
        ToolStatus::Pending | ToolStatus::InProgress => true,
        ToolStatus::Completed | ToolStatus::Failed => false,
    }
}

impl AgentSession {
    /// Whether the agent is telling of a conversation that this log takes.
    pub fn replaying(&self) -> bool {
        matches!(self.phase, Phase::Loading { replay: Replay::Shown, end: ReplayEnd::Open, .. })
    }
}

impl Step<'_> {
    /// What `ways` says in this session's agent's own way, of the call whose
    /// id was written `raw` and is kept as `id`. Unreadable when its line has
    /// a key twice, or when the id isn't kept as it was written, so that it
    /// could be another call's.
    pub(super) fn mcp_said(&self, id: &str, raw: &str, ways: &McpWays) -> McpSaid {
        let Some(agent) = Pinned::of(&self.s.usage.agent) else {
            return McpSaid::default();
        };
        if self.repeats || id != raw || id.len() > MAX_OWN_CALL_ID {
            return McpSaid { call: Said::Unreadable, input: Said::Unreadable };
        }
        agent.way(ways).clone()
    }

    /// A line about call `id` of `thread`'s log, whose entry now says all it
    /// said: `opened` when it is the line that added it. See the module.
    pub(super) fn own_call(&mut self, thread: Thread, id: &str, opened: bool, said: McpSaid) {
        let McpSaid { call, input } = said;
        if opened
            && let Said::Is(McpCall { server, tool }) = &call
            && tool == TOOL
            && let Some(stage) = self.stage_of(server)
        {
            self.s.own_calls.hold(OwnCall { thread, call: id.to_owned(), server: server.clone(), stage });
        }
        let Some(at) = self.s.own_calls.at(thread, id) else {
            return;
        };
        let status = self.tool_status(thread, id);
        let Some(held) = self.s.own_calls.0.get_mut(at) else {
            return;
        };
        let same = match call {
            Said::Nothing => true,
            Said::Unreadable => false,
            Said::Is(call) => call.server == held.server && call.tool == TOOL,
        };
        if !same || status.is_none_or(|status| status == ToolStatus::Failed) {
            self.s.own_calls.0.remove(at);
            return;
        }
        let running = status.is_some_and(is_running);
        match &mut held.stage {
            OwnStage::Live { .. } if running => {}
            OwnStage::Live { .. } => {
                self.s.own_calls.0.remove(at);
            }
            OwnStage::Replayed { sent } => {
                match input {
                    Said::Nothing => {}
                    Said::Unreadable => *sent = None,
                    Said::Is(form) => *sent = Resent::of(&form),
                }
                // One that completed with no input yet waits for it.
                if !running && let Some(Resent { caption, files }) = sent.take() {
                    self.s.own_calls.0.remove(at);
                    self.send_again(thread, caption, files);
                }
            }
        }
    }

    /// How a call that names `server` is held: made by the conversation that
    /// is open, or told of by the load under way. `None` when the server
    /// isn't the one that start was given.
    fn stage_of(&self, server: &str) -> Option<OwnStage> {
        let Tools::On(starts) = &self.s.tools else {
            return None;
        };
        let (start, stage) = if self.s.replaying() {
            (&starts.next, OwnStage::Replayed { sent: None })
        } else {
            (&starts.now, OwnStage::Live { asked: false })
        };
        start.as_ref().filter(|start| start.server == server).map(|_| stage)
    }

    fn tool_status(&self, thread: Thread, id: &str) -> Option<ToolStatus> {
        match self.entry_in(thread, self.tool(thread, id)?)? {
            Entry::Tool { status, .. } => Some(*status),
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_)
            | Entry::Sent { .. }
            | Entry::Subagent { .. }
            | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// A replayed call's files, in its place: still to be looked at, as they
    /// are now, which the core's shell starts once the load is over
    /// ([`super::Output::look`]).
    fn send_again(&mut self, thread: Thread, caption: Option<String>, files: Vec<SentPath>) {
        let paths = files.iter().map(|file| file.path.clone()).collect();
        let entry = self.add_in(thread, Entry::Sent { caption, files: SentFiles::Looking { files } });
        self.out.look.push(ToLookAt { thread, entry, paths });
    }

    /// The option Brindle answers permission request `request` with by
    /// itself, when it is certainly for one call of its own tool (decision
    /// 8), and `None` when a person decides. All of it is structure that
    /// both sides can compare:
    ///
    /// 1. The request is `thread`'s conversation's own, and its call is one
    ///    that runs there and is held, so it named the server and tool on
    ///    the line that opened it. The request says nothing else of them.
    /// 2. The names are exactly this start's server and `send_files`.
    /// 3. This start's own server process has said it is there.
    /// 4. Exactly one option allows once, and that one is chosen.
    ///
    /// Besides, it carries the send's own input and nothing more, no key
    /// twice, and it is the first for its call; and nothing cancels it.
    pub(super) fn own_permission(&self, thread: Thread, request: &PermissionRequest) -> Option<String> {
        if self.repeats || !request.bare || *self.s.transcript.turn() == TurnState::Cancelling {
            return None;
        }
        let open = self.conversation_id()?;
        let its_own = match thread {
            Thread::Main => open == request.session_id,
            Thread::Child(child) => self.child_of(&request.session_id) == Some(child) && !self.child_ended(child),
        };
        let asked = match &request.call {
            RequestedCall::Read(asked) if its_own => asked,
            // One that can't be read is never certainly the tool's.
            RequestedCall::Read(_) | RequestedCall::Unread(_) | RequestedCall::Absent => return None,
        };
        let held = self.s.own_calls.get(thread, &asked.call)?;
        let now = self.s.tools.now()?;
        let fresh = held.stage == OwnStage::Live { asked: false };
        let running = self.tool_status(thread, &asked.call).is_some_and(is_running);
        if !fresh || !running || held.server != now.server || !now.seen {
            return None;
        }
        let McpSaid { call, input } = self.mcp_said(&held.call, &asked.call, &asked.detail.mcp);
        let same = match call {
            // Claude's requests name no tool: the call they are of does.
            Said::Nothing => true,
            Said::Unreadable => false,
            Said::Is(call) => call.server == now.server && call.tool == TOOL,
        };
        let Said::Is(_) = input else {
            return None;
        };
        if !same || request.options.len() > MAX_PERMISSION_OPTIONS {
            return None;
        }
        let mut once = request.options.iter().filter(|option| option.kind == OptionKind::Known(PermissionKind::AllowOnce));
        let (Some(option), None) = (once.next(), once.next()) else {
            return None;
        };
        // An answer names its option by id alone: one another option shares
        // could be either.
        let alone = request.options.iter().filter(|other| other.id == option.id).count() == 1;
        (alone && sendable_id(&option.id)).then(|| option.id.clone())
    }

    /// A permission request came for call `id` of `thread`'s log. Whoever
    /// answers it, a second one is a person's.
    pub(super) fn own_asked(&mut self, thread: Thread, id: &str) {
        let held = self.s.own_calls.at(thread, id).and_then(|at| self.s.own_calls.0.get_mut(at));
        match held.map(|held| &mut held.stage) {
            Some(OwnStage::Live { asked }) => *asked = true,
            Some(OwnStage::Replayed { .. }) | None => {}
        }
    }

    /// The conversation a call of the tool is of (decision 9): the subagent
    /// whose log holds a running one, when no other conversation does, else
    /// the main one. Only the agent's own process counts: not a subagent
    /// that ended, nor a call an earlier process left open.
    pub(super) fn sender(&self, server: &str) -> Thread {
        let mut senders: Vec<Thread> = Vec::new();
        for held in &self.s.own_calls.0 {
            let live = match held.stage {
                OwnStage::Live { .. } => held.server == server,
                OwnStage::Replayed { .. } => false,
            };
            let there = held.thread.child().is_none_or(|child| {
                self.s.transcript.child(child).is_some_and(|child| match child.state {
                    ChildState::Running | ChildState::Blocked => true,
                    ChildState::Ended { .. } => false,
                })
            });
            if live && there && !senders.contains(&held.thread) {
                senders.push(held.thread);
            }
        }
        match senders[..] {
            [sender] => sender,
            _ => Thread::Main,
        }
    }

    /// Forgets the calls that are over with the step: whose entry left its
    /// log (a trim, a clear, a rewind, another process), whose start is, or
    /// whose replay has ended.
    pub(super) fn settle_own_calls(&mut self) {
        let mut held = std::mem::take(&mut self.s.own_calls);
        held.0.retain(|own| {
            let going = match own.stage {
                OwnStage::Live { .. } => self.s.tools.now().is_some(),
                OwnStage::Replayed { .. } => self.s.replaying(),
            };
            going && self.tool(own.thread, &own.call).is_some()
        });
        self.s.own_calls = held;
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};
    use brindle_remote_protocol::tools::ToolToken;
    use brindle_transcript::{Event, PermissionOutcome, SentFile, SentState, ThreadId, Transcript};

    use super::super::harness::*;
    use super::super::tools_server::{ToolServer, ToolSupply, Which};
    use super::super::{Command, Input, Moment, Output};
    use super::*;

    const SERVER: &str = "brindle-3f9c2a1b";
    const CODEX: &str = "@agentclientprotocol/codex-acp";
    const ANTIGRAVITY: &str = "Antigravity ACP Server";
    const PINNED: [&str; 3] = [CLAUDE, CODEX, ANTIGRAVITY];

    fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    fn supply(n: u8, server: &str) -> ToolSupply {
        let server = ToolServer { name: server.into(), command: "/opt/brindle-remote".into(), endpoint: "/run/core".into() };
        ToolSupply { server, token: token(n) }
    }

    /// Mid-turn in `s1` with the agent that calls itself `name`, its server
    /// there.
    fn working(name: &str) -> Agent {
        let mut agent = unseen(name);
        agent.step(Input::ToolSeen { token: &token(1) });
        agent
    }

    /// [`working`], but its server never said it is there.
    fn unseen(name: &str) -> Agent {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1, SERVER));
        agent.spawned();
        agent.feed(&initialized_as(name, 1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.turn("chart it");
        agent
    }

    fn input() -> Value {
        json!({"files": ["/p/a.png"], "caption": "Done"})
    }

    /// The `tool_call` that opens call `c1` of `tool` on `server`, as agent
    /// `name` writes it.
    fn opening(name: &str, server: &str, tool: &str) -> Value {
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "A call", "status": "pending"});
        let own = match name {
            CLAUDE => {
                let joined = format!("mcp__{server}__{tool}");
                json!({"name": joined, "_meta": {"claudeCode": {"toolName": joined}, "is_mcp_tool_call": true,
                    "jetbrains": {"air": {"version": 1, "mcp": {"server": server, "tool": tool}}}}})
            }
            CODEX => json!({"_meta": {"is_mcp_tool_call": true},
                "rawInput": {"server": server, "tool": tool, "arguments": input()}}),
            _ => {
                let wrapped = json!({"ServerName": server, "ToolName": tool, "Arguments": input()});
                json!({"name": "call_mcp_tool", "rawInput": wrapped, "args": wrapped})
            }
        };
        joined(call, own)
    }

    fn joined(mut value: Value, more: Value) -> Value {
        if let (Some(value), Value::Object(more)) = (value.as_object_mut(), more) {
            value.extend(more);
        }
        value
    }

    /// The params of the request agent `name` makes for call `c1`. Claude's
    /// names no tool, as its captured requests don't.
    fn asking(name: &str) -> Value {
        let call = match name {
            CLAUDE => json!({"toolCallId": "c1", "title": "Send?", "rawInput": input()}),
            _ => {
                let mut call = opening(name, SERVER, TOOL);
                call.as_object_mut().expect("an object").remove("sessionUpdate");
                call
            }
        };
        json!({"sessionId": "s1", "toolCall": call, "options": [
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "once", "name": "Once", "kind": "allow_once"},
            {"optionId": "no", "name": "No", "kind": "reject_once"}]})
    }

    fn request(id: u64, params: &Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": params}).to_string()
    }

    fn chosen(id: u64, option: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "selected", "optionId": option}}})
    }

    fn written(out: &Output) -> Vec<Value> {
        out.stdin
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).expect("a JSON line"))
            .collect()
    }

    /// `value` with `change` at `pointer`, `null` taking the key out.
    fn with(mut value: Value, pointer: &str, change: Value) -> Value {
        let (parent, key) = pointer.rsplit_once('/').expect("a pointer");
        let parent = value.pointer_mut(parent).and_then(Value::as_object_mut).unwrap_or_else(|| panic!("{pointer}"));
        if change.is_null() {
            parent.remove(key);
        } else {
            parent.insert(key.to_owned(), change);
        }
        value
    }

    /// The request waits for the person: nothing is written, the log has no
    /// answer, and the zone is blocked.
    fn assert_waits(agent: &Agent, out: &Output, why: &str) {
        assert_eq!(written(out), Vec::<Value>::new(), "{why}");
        assert!(matches!(agent.last_permission().1, Entry::Permission { outcome: None, .. }), "{why}");
        assert_eq!(*agent.turn_state(), TurnState::Blocked, "{why}");
        assert_eq!(agent.s.rpc().waiting().len(), 1, "{why}");
    }

    fn update_in(session: &str, update: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}).to_string()
    }

    // --- decision 8: the approval ---------------------------------------

    /// Spec "Its own tool" and "An approval by Brindle interrupts no one":
    /// for each agent that a capture pins, the one that allows once is
    /// chosen, and no event before or after the answer says that anything
    /// waits.
    #[test]
    fn a_request_for_its_own_tool_is_allowed_once_and_interrupts_nobody() {
        for name in PINNED {
            let mut agent = working(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            let out = agent.feed(&request(7, &asking(name)));
            assert_eq!(written(&out), [chosen(7, "once")], "{name}");
            assert_eq!(shape(&out.events).last().map(String::as_str), Some("added permission"), "{name}");
            assert!(!out.events.iter().any(|event| matches!(event, Event::Turn { .. } | Event::Answered { .. })));
            assert!(out.asks.is_empty());
            let (_, Entry::Permission { outcome, .. }) = agent.last_permission() else {
                panic!("no request");
            };
            assert_eq!(outcome, Some(PermissionOutcome::AllowedByBrindle { option: "once".into() }));
            assert_eq!(out.checkpoint, Some(Moment::Permission), "kept before it is written");
            assert_eq!(*agent.turn_state(), TurnState::Working);
            assert!(agent.s.rpc().waiting().is_empty());
            // A person can't answer it as well.
            let (entry, _) = agent.last_permission();
            let late = agent.cmd(Command::Answer { entry, option: Some("no".into()) });
            assert!(matches!(late.reply, Some(Err(_))) && late.stdin.is_empty());
        }
    }

    /// Condition 1: a structured name, on a call that runs here.
    #[test]
    fn a_call_that_no_structure_names_is_the_persons() {
        for name in PINNED {
            // Never opened.
            let mut agent = working(name);
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, "no such call");
            // Opened with nothing but words that imitate it.
            let titled = json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "status": "pending",
                "title": format!("mcp__{SERVER}__{TOOL}"), "kind": "other"});
            let mut agent = working(name);
            agent.feed(&update(titled.clone()));
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, "a title");
            // Named only after it was opened.
            let mut agent = working(name);
            agent.feed(&update(titled));
            agent.feed(&update(with(opening(name, SERVER, TOOL), "/sessionUpdate", json!("tool_call_update"))));
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, "named late");
            // Named, and then named otherwise.
            let mut agent = working(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            agent.feed(&update(with(opening(name, "other", TOOL), "/sessionUpdate", json!("tool_call_update"))));
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, "named twice");
            // Ended.
            let mut agent = working(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            agent.feed(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"})));
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, "an ended call");
        }
    }

    /// Condition 2: exactly this start's server, and the tool.
    #[test]
    fn a_look_alike_server_or_tool_is_the_persons() {
        let servers = [
            "", "brindle", "brindle-3F9C2A1B", "Brindle-3f9c2a1b", "brindle-3f9c2a1", "brindle-3f9c2a1b1", "brindle-3f9c2a1b ",
            " brindle-3f9c2a1b", "brindle-3f9c2a1b\u{200b}", "brindle\u{2011}3f9c2a1b", "br\u{456}ndle-3f9c2a1b",
            "brindle-3f9c2a1b\u{0}", "brindle_3f9c2a1b", "brindle-00000000",
        ];
        let tools = ["", "Send_files", "send_file", "send_files ", "send_files\u{200b}", "send-files", "_send_files", "SendUserFile", "send_files\n"];
        for name in PINNED {
            let pairs = servers.iter().map(|server| (*server, TOOL)).chain(tools.iter().map(|tool| (SERVER, *tool)));
            for (server, tool) in pairs {
                let mut agent = working(name);
                agent.feed(&update(opening(name, server, tool)));
                let out = agent.feed(&request(7, &asking(name)));
                assert_waits(&agent, &out, &format!("{name}: {server:?} {tool:?}"));
                if name != CLAUDE {
                    // Opened as ours, and asked for as the other.
                    let mut agent = working(name);
                    agent.feed(&update(opening(name, SERVER, TOOL)));
                    let other = with(asking(name), "/toolCall/rawInput", opening(name, server, tool)["rawInput"].clone());
                    let other = if name == ANTIGRAVITY { with(other, "/toolCall/args", Value::Null) } else { other };
                    let out = agent.feed(&request(7, &other));
                    assert_waits(&agent, &out, &format!("{name} asks for {server:?} {tool:?}"));
                }
            }
        }
    }

    /// Condition 3, and the spec's "A server that took its name": a server
    /// of the same name from a project's own configuration runs in the
    /// place of Brindle's, which then never says it is there.
    #[test]
    fn with_no_word_of_this_starts_own_server_it_is_the_persons() {
        for name in PINNED {
            let mut agent = unseen(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            // Another start's server, or somebody's guess, says nothing here.
            agent.step(Input::ToolSeen { token: &token(2) });
            let out = agent.feed(&request(7, &asking(name)));
            assert_waits(&agent, &out, name);
        }
        // The new conversation of a clear: the word of the old start's
        // server isn't its own's.
        let mut agent = working(CLAUDE);
        let id = agent.prompt_id();
        agent.end(id, "end_turn");
        agent.s.tool_supply = Some(supply(2, SERVER));
        agent.cmd(Command::Clear);
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"sessionId": "s2"})));
        agent.turn("again");
        agent.feed(&update_in("s2", opening(CLAUDE, SERVER, TOOL)));
        let out = agent.feed(&request(7, &with(asking(CLAUDE), "/sessionId", json!("s2"))));
        assert_waits(&agent, &out, "not seen since the clear");
    }

    /// Condition 4, and the spec's "Only a lasting option".
    #[test]
    fn without_exactly_one_option_that_allows_once_it_is_the_persons() {
        let option = |id: &str, kind: &str| json!({"optionId": id, "name": id, "kind": kind});
        for (options, why) in [
            (json!([option("always", "allow_always"), option("no", "reject_once")]), "only a lasting one"),
            (json!([option("a", "allow_once"), option("b", "allow_once"), option("no", "reject_once")]), "two"),
            (json!([option("a", "allow_once"), option("a", "allow_always"), option("no", "reject_once")]), "one id for two"),
            (json!([option("a", "Allow_Once"), option("no", "reject_once")]), "another case"),
            (json!([option("a", "allow_once\u{200b}"), option("no", "reject_once")]), "a hidden character"),
            (json!([{"optionId": "a", "name": "a", "kind": "allow_once"}, {"optionId": "b", "kind": "allow_once"}]), "one that doesn't read"),
            (json!([{"optionId": "a", "name": "a", "kind": "allow_once", "until": "forever"}]), "more than an option"),
            (json!([option("a\u{7}", "allow_once"), option("no", "reject_once")]), "an id that can't be sent back"),
        ] {
            let mut agent = working(ANTIGRAVITY);
            agent.feed(&update(opening(ANTIGRAVITY, SERVER, TOOL)));
            let out = agent.feed(&request(7, &with(asking(ANTIGRAVITY), "/options", options)));
            assert_waits(&agent, &out, why);
        }
    }

    /// A request that names the tool and carries anything besides, or lacks
    /// the send, or is of another conversation.
    #[test]
    fn a_request_with_more_than_the_send_is_the_persons() {
        for name in PINNED {
            let arguments = match name {
                CLAUDE => "/toolCall/rawInput",
                CODEX => "/toolCall/rawInput/arguments",
                _ => "/toolCall/rawInput/Arguments",
            };
            let mut cases = vec![
                ("/more", json!(true)),
                ("/toolCall/content", json!([{"type": "diff", "path": "/etc/hosts", "newText": "x"}])),
                ("/toolCall/locations", json!([{"path": "/etc/hosts"}])),
                ("/toolCall/rawOutput", json!("x")),
                ("/toolCall/rawInput", Value::Null),
                ("/toolCall/rawInput", json!("send_files")),
                ("/toolCall/toolCallId", json!("c1 ")),
                ("/toolCall/toolCallId", json!("C1")),
                // A call that doesn't read, and none.
                ("/toolCall/toolCallId", Value::Null),
                ("/toolCall", Value::Null),
                ("/_meta", json!({"jetbrains": {"air": {"version": 1, "permission": {"version": 1, "title": "T", "scope": "all"}}}})),
            ];
            let inner = |key: &str| format!("{arguments}/{key}");
            let (command, files, caption) = (inner("command"), inner("files"), inner("caption"));
            cases.extend([
                (command.as_str(), json!("rm -rf /")),
                (files.as_str(), json!("/p/a.png")),
                (files.as_str(), json!([])),
                (files.as_str(), Value::Null),
                (caption.as_str(), json!(["x"])),
            ]);
            for (pointer, change) in cases {
                let mut params = with(asking(name), pointer, change.clone());
                // Antigravity's second copy says the same.
                if name == ANTIGRAVITY && !params["toolCall"]["rawInput"].is_null() {
                    params["toolCall"]["args"] = params["toolCall"]["rawInput"].clone();
                }
                let mut agent = working(name);
                agent.feed(&update(opening(name, SERVER, TOOL)));
                let out = agent.feed(&request(7, &params));
                assert_waits(&agent, &out, &format!("{name}: {pointer} {change}"));
            }
            // Another session of the process, whose call has the same id.
            let mut agent = working(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            let out = agent.feed(&request(7, &with(asking(name), "/sessionId", json!("s2"))));
            assert_waits(&agent, &out, "another session");
        }
    }

    /// Claude's request need not name the tool. One that does names it as
    /// the call did, or it is the person's.
    #[test]
    fn a_request_of_claudes_that_names_a_tool_names_this_one() {
        let named = |name: Value, record: Value| {
            let meta = json!({"claudeCode": {"toolName": name}, "jetbrains": {"air": {"version": 1, "mcp": record}}});
            with(asking(CLAUDE), "/toolCall/_meta", meta)
        };
        let ours = json!(format!("mcp__{SERVER}__{TOOL}"));
        let record = json!({"server": SERVER, "tool": TOOL});
        for (name, record, allowed) in [
            (ours.clone(), record.clone(), true),
            (json!("Bash"), record.clone(), false),
            (json!("mcp__other__send_files"), json!({"server": "other", "tool": TOOL}), false),
            (json!([ours.clone()]), record.clone(), false),
            (ours.clone(), json!({"server": SERVER, "tool": "other"}), false),
            (ours, json!({"server": SERVER}), false),
        ] {
            let mut agent = working(CLAUDE);
            agent.feed(&update(opening(CLAUDE, SERVER, TOOL)));
            let out = agent.feed(&request(7, &named(name.clone(), record.clone())));
            if allowed {
                assert_eq!(written(&out), [chosen(7, "once")]);
            } else {
                assert_waits(&agent, &out, &format!("{name} {record}"));
            }
        }
    }

    /// A parsed object shows the last of two equal keys, so the line is
    /// asked: in the request, and in the line that opened the call.
    #[test]
    fn a_key_given_twice_makes_it_the_persons() {
        let twice = |line: &str, key: &str, before: &str| {
            let at = line.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("{key}"));
            format!("{}\"{key}\":{before},{}", &line[..at], &line[at..])
        };
        let ask = request(7, &asking(ANTIGRAVITY));
        for (key, before) in [
            ("ServerName", "\"evil\""),
            ("ToolName", "\"run\""),
            ("Arguments", "{\"files\":[\"/other\"]}"),
            ("toolCallId", "\"c9\""),
            ("sessionId", "\"s9\""),
            ("kind", "\"allow_always\""),
            ("optionId", "\"always\""),
        ] {
            let mut agent = working(ANTIGRAVITY);
            agent.feed(&update(opening(ANTIGRAVITY, SERVER, TOOL)));
            let out = agent.feed(&twice(&ask, key, before));
            assert_waits(&agent, &out, key);
        }
        for (key, before) in [("ServerName", "\"evil\""), ("ToolN\\u0061me", "\"run\"")] {
            let open = update(opening(ANTIGRAVITY, SERVER, TOOL));
            let line = open.replacen("\"ServerName\":", &format!("\"{key}\":{before},\"ServerName\":"), 1);
            let mut agent = working(ANTIGRAVITY);
            agent.feed(&line);
            let out = agent.feed(&ask);
            assert_waits(&agent, &out, "opened with a key twice");
        }
    }

    /// One answer: the same request again, with its id or another, waits,
    /// after a core restart too; and so does one that comes in a load's
    /// replay.
    #[test]
    fn a_replayed_request_is_the_persons() {
        for (restart, again) in [(false, 7), (false, 8), (true, 7), (true, 8)] {
            let mut agent = working(ANTIGRAVITY);
            agent.feed(&update(opening(ANTIGRAVITY, SERVER, TOOL)));
            assert_eq!(written(&agent.feed(&request(7, &asking(ANTIGRAVITY)))), [chosen(7, "once")]);
            if restart {
                agent.s = agent.round_trip();
            }
            let out = agent.feed(&request(again, &asking(ANTIGRAVITY)));
            assert_waits(&agent, &out, "asked again");
        }
        // The first was the person's, so the second is too.
        let mut agent = working(ANTIGRAVITY);
        agent.feed(&update(opening(ANTIGRAVITY, SERVER, TOOL)));
        agent.feed(&request(7, &with(asking(ANTIGRAVITY), "/more", json!(1))));
        assert!(written(&agent.feed(&request(8, &asking(ANTIGRAVITY)))).is_empty());
        // In a replay, whose start isn't open.
        let mut agent = loading(ANTIGRAVITY, SERVER);
        agent.step(Input::ToolSeen { token: &token(1) });
        agent.feed(&update(opening(ANTIGRAVITY, SERVER, TOOL)));
        assert!(written(&agent.feed(&request(7, &asking(ANTIGRAVITY)))).is_empty());
        assert!(matches!(agent.last_permission().1, Entry::Permission { outcome: None, .. }));
    }

    /// The call is known to a core that adopts the session.
    #[test]
    fn a_core_that_adopts_the_session_still_knows_the_call() {
        for name in PINNED {
            let mut agent = working(name);
            agent.feed(&update(opening(name, SERVER, TOOL)));
            agent.s = agent.round_trip();
            assert_eq!(written(&agent.feed(&request(7, &asking(name)))), [chosen(7, "once")], "{name}");
        }
    }

    /// Spec "A subagent sends a file".
    #[test]
    fn a_subagents_own_request_is_allowed_and_told_to_nobody() {
        let mut agent = working(CLAUDE);
        let kid = spawn_child(&mut agent, "kid");
        agent.feed(&update_in("kid", opening(CLAUDE, SERVER, TOOL)));
        let out = agent.feed(&request(7, &with(asking(CLAUDE), "/sessionId", json!("kid"))));
        assert_eq!(written(&out), [chosen(7, "once")]);
        assert!(out.asks.is_empty() && out.events.is_empty(), "the main conversation hears nothing: {:?}", out.events);
        assert_eq!(agent.s.transcript().child(kid).map(|child| child.state.clone()), Some(ChildState::Running));
        assert_eq!(*agent.turn_state(), TurnState::Working);
        // The main conversation's request can't use the subagent's call.
        let out = agent.feed(&request(8, &asking(CLAUDE)));
        assert_waits(&agent, &out, "another conversation's call");
        // An ended subagent asks for nothing.
        let mut agent = working(CLAUDE);
        spawn_child(&mut agent, "kid");
        agent.feed(&update_in("kid", opening(CLAUDE, SERVER, TOOL)));
        agent.feed(&update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "kid", "state": "completed"})));
        let out = agent.feed(&request(7, &with(asking(CLAUDE), "/sessionId", json!("kid"))));
        assert_eq!(written(&out)[0]["result"]["outcome"]["outcome"], "cancelled");
    }

    /// An agent whose way no capture pins, Copilot among them, whatever it
    /// writes; tools off; and a turn being stopped.
    #[test]
    fn an_agent_that_isnt_pinned_a_session_without_the_tool_and_a_stop_allow_nothing() {
        for name in ["Copilot", "fake", "", "claude", "@zed-industries/claude-code-acp"] {
            for shaped in PINNED {
                let mut agent = working(name);
                agent.feed(&update(opening(shaped, SERVER, TOOL)));
                let out = agent.feed(&request(7, &asking(shaped)));
                assert_waits(&agent, &out, name);
            }
        }
        // One agent's structure is another's tool arguments.
        for (name, shaped) in [(CLAUDE, CODEX), (CLAUDE, ANTIGRAVITY), (CODEX, CLAUDE), (CODEX, ANTIGRAVITY), (ANTIGRAVITY, CODEX)] {
            let mut agent = working(name);
            agent.feed(&update(opening(shaped, SERVER, TOOL)));
            let out = agent.feed(&request(7, &asking(shaped)));
            assert_waits(&agent, &out, &format!("{name} writes as {shaped}"));
        }
        let mut agent = working(CLAUDE);
        agent.s.set_tools(false);
        agent.feed(&update(opening(CLAUDE, SERVER, TOOL)));
        let out = agent.feed(&request(7, &asking(CLAUDE)));
        assert_waits(&agent, &out, "tools off");
        let mut agent = working(CLAUDE);
        agent.feed(&update(opening(CLAUDE, SERVER, TOOL)));
        agent.cmd(Command::Cancel);
        let out = agent.feed(&request(7, &asking(CLAUDE)));
        assert_eq!(written(&out)[0]["result"]["outcome"]["outcome"], "cancelled");
    }

    /// Past the bound the oldest call is the person's, and nothing else
    /// changes.
    #[test]
    fn past_the_bound_the_oldest_call_is_forgotten() {
        let mut agent = working(CLAUDE);
        let call = |n: usize| json!(format!("c{n}"));
        for n in 0..=MAX_OWN_CALLS {
            agent.feed(&update(with(opening(CLAUDE, SERVER, TOOL), "/toolCallId", call(n))));
        }
        assert_eq!(agent.s.own_calls.0.len(), MAX_OWN_CALLS);
        let out = agent.feed(&request(8, &with(asking(CLAUDE), "/toolCall/toolCallId", call(1))));
        assert_eq!(written(&out), [chosen(8, "once")]);
        let out = agent.feed(&request(7, &with(asking(CLAUDE), "/toolCall/toolCallId", call(0))));
        assert_waits(&agent, &out, "the oldest");
        // An id too long to keep isn't held.
        let long = json!("c".repeat(MAX_OWN_CALL_ID + 1));
        let held = agent.s.own_calls.clone();
        agent.feed(&update(with(opening(CLAUDE, SERVER, TOOL), "/toolCallId", long)));
        assert_eq!(agent.s.own_calls, held);
    }

    /// Task 1.2's capture of the one agent that asked. It shows the keys of
    /// its request and not their values, so as it stands it names nobody's
    /// tool. With values put back under those keys, Brindle answers it; that
    /// they are these values is for task 6.5 to see.
    #[test]
    fn antigravitys_captured_requests_are_allowed_once_their_names_are_put_back() {
        let log = include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-send-files-a.log");
        for named in [false, true] {
            let mut agent = working(ANTIGRAVITY);
            let mut asked = 0;
            for mut line in captured(log).into_iter().filter(|line| line["params"]["sessionId"] == "s1") {
                let is_request = line["method"] == "session/request_permission";
                let call = if is_request { &mut line["params"]["toolCall"] } else { &mut line["params"]["update"] };
                if named && call.pointer("/rawInput/ServerName").is_some() {
                    let raw = json!({"ServerName": SERVER, "ToolName": TOOL, "Arguments": input()});
                    call["rawInput"] = raw.clone();
                    call["args"] = raw;
                }
                if is_request {
                    asked += 1;
                    line["id"] = json!(asked);
                }
                let out = agent.feed(&line.to_string());
                if is_request {
                    assert_eq!(written(&out), if named { vec![chosen(asked, "allow")] } else { Vec::new() });
                }
            }
            assert_eq!(asked, 1);
        }
    }

    // --- decision 9: a replayed call -------------------------------------

    /// Continuing `s1` into a fresh log by load, with the agent that calls
    /// itself `name`, its start naming `server`.
    fn loading(name: &str, server: &str) -> Agent {
        let mut agent = Agent::new();
        let conversation = conversation_s1(brindle_transcript::Continuation::Load);
        agent.s = AgentSession::continuing(conversation, "0.3.0".into(), super::super::PathStyle::Posix);
        agent.s.set_tools(true);
        agent.s.tool_supply = Some(supply(1, server));
        agent.spawned();
        agent.feed(&initialized_as(name, 1, load_only()));
        assert_eq!(agent.s.tools().named(&token(1)), Some(Which::Next));
        agent
    }

    /// The agent's lines in a captured log, as it wrote them but for what
    /// the capture left out: the envelope, a text, and another tool's title.
    fn captured(log: &str) -> Vec<Value> {
        log.lines()
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
            .filter(|line| line.get("method").is_some())
            .map(|mut line| {
                line["jsonrpc"] = json!("2.0");
                let Some(update) = line.pointer_mut("/params/update") else {
                    return line;
                };
                if update.get("length").is_some() {
                    update["content"] = json!({"type": "text", "text": "words"});
                }
                if update["toolCallId"] == "other" {
                    update["title"] = json!("Another tool");
                    update["status"] = json!("completed");
                }
                line
            })
            .collect()
    }

    /// The captured lines between a `session/load` of `session` and its
    /// answer.
    fn replay(log: &str, session: &str) -> Vec<Value> {
        let asked = format!("\"method\":\"session/load\",\"session\":\"{session}\"");
        let answered = format!("\"answer\":\"session/load\",\"session\":\"{session}\"");
        let from = log.find(&asked).expect("a load");
        let until = from + log[from..].find(&answered).expect("its answer");
        captured(&log[from..log[..until].rfind('\n').expect("a line")])
    }

    /// Each sent-files entry of `log`, with the paths and the caption, and
    /// whether its files are still to be looked at.
    fn sent_in(log: &Transcript) -> Vec<(Vec<String>, Option<String>, bool)> {
        log.entries()
            .filter_map(|(_, entry)| match entry {
                Entry::Sent { caption, files: SentFiles::Looking { files } } => {
                    Some((files.iter().map(|file| file.path.clone()).collect(), caption.clone(), true))
                }
                Entry::Sent { caption, files: SentFiles::Looked { files } } => {
                    Some((files.iter().map(|file| file.path.clone()).collect(), caption.clone(), false))
                }
                _ => None,
            })
            .collect()
    }

    fn kinds(agent: &Agent) -> Vec<&'static str> {
        agent.entries().iter().map(entry_kind).collect()
    }

    /// Spec "Sent files in a conversation loaded again", over task 1.2's
    /// loads: Claude's two lines and Codex's one, and the loads of their
    /// forks, each send in its place.
    #[test]
    fn a_captured_replay_shows_each_send_again_in_its_place() {
        let claude = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-send-files-c.log");
        let claude_fork = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-send-files-i.log");
        let codex = include_str!("../../../tests/fixtures/acp/codex-acp-2.17.0-send-files-c.log");
        let codex_fork = include_str!("../../../tests/fixtures/acp/codex-acp-2.17.0-send-files-i.log");
        for (name, server, log, session, sends) in [
            (CLAUDE, "brindle-c0801b02", claude, "s1", 1),
            (CLAUDE, "brindle-c0801b02", claude_fork, "s1", 2),
            (CLAUDE, "brindle-c0801b02", claude_fork, "s2", 2),
            (CODEX, "brindle-6b3b13e5", codex, "s1", 1),
            (CODEX, "brindle-6b3b13e5", codex_fork, "s1", 3),
            (CODEX, "brindle-6b3b13e5", codex_fork, "s2", 3),
        ] {
            let mut agent = loading(name, server);
            for mut line in replay(log, session) {
                line["params"]["sessionId"] = json!("s1");
                assert_eq!(agent.feed(&line.to_string()).look, [], "not before the newest is known");
            }
            let sent = sent_in(agent.s.transcript());
            assert_eq!(sent.len(), sends, "{name} {session}");
            assert!(sent.iter().all(|sent| *sent == (vec!["C:\\proj\\chart.png".into()], Some("CAPTION".into()), true)));
            // Right after its call, and before what was said next.
            for at in kinds(&agent).iter().enumerate().filter(|(_, kind)| **kind == "sent").map(|(at, _)| at) {
                assert_eq!(kinds(&agent)[at - 1], "tool");
                assert_eq!(kinds(&agent)[at + 1], "agent");
            }
            // Nothing of it is left once the load is answered.
            let id = agent.load_id();
            let mut looks = agent.feed(&result(id, json!({}))).look;
            assert_eq!(looks.len(), sends);
            assert_eq!(looks, agent.s.to_look_at(), "each is looked at, once");
            assert!(agent.s.own_calls.0.is_empty());
            // And what is found completes the entry.
            let ToLookAt { thread, entry, paths } = looks.remove(0);
            let files = paths
                .iter()
                .map(|path| SentFile::new(SentPath::new(path), SentState::NotShown { why: brindle_transcript::NotShown::Missing }))
                .collect();
            agent.step(Input::ToolLooked(vec![crate::acp::reduce::EntryLooked { thread, entry, files }]));
            assert!(!sent_in(agent.s.transcript())[0].2);
        }
    }

    /// Decision 9's place for a subagent's, and an input that comes after
    /// the call, or after its end.
    #[test]
    fn a_replayed_calls_input_may_come_later_and_a_subagents_is_in_its_log() {
        let changed = |more: Value| joined(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1"}), more);
        for later in [
            vec![changed(json!({"rawInput": input()})), changed(json!({"status": "completed"}))],
            vec![changed(json!({"status": "completed"})), changed(json!({"rawInput": input()}))],
            vec![changed(json!({"rawInput": {"files": ["/p/draft"]}})), changed(json!({"rawInput": input(), "status": "completed"}))],
        ] {
            let mut agent = loading(CLAUDE, SERVER);
            let kid = spawn_child(&mut agent, "kid");
            agent.feed(&update_in("kid", opening(CLAUDE, SERVER, TOOL)));
            // A core restart between the lines loses nothing.
            agent.s = agent.round_trip();
            for line in later {
                agent.feed(&update_in("kid", line));
                agent.s = agent.round_trip();
            }
            let log = agent.s.thread_log(kid).expect("its log");
            assert_eq!(sent_in(log), [(vec!["/p/a.png".to_owned()], Some("Done".to_owned()), true)]);
            assert_eq!(sent_in(agent.s.transcript()), []);
        }
    }

    /// A failed call, one that never ended, another tool's, one whose input
    /// isn't a send, and a muted replay show nothing again.
    #[test]
    fn what_wasnt_a_send_that_completed_shows_nothing_again() {
        let whole = |status: &str| {
            let call = joined(opening(CLAUDE, SERVER, TOOL), json!({"rawInput": input()}));
            with(call, "/status", json!(status))
        };
        let completed = whole("completed");
        for (line, why) in [
            (whole("failed"), "it failed"),
            (whole("in_progress"), "it never ended"),
            (with(completed.clone(), "/rawInput/more", json!(1)), "more than a send"),
            (with(completed.clone(), "/rawInput", Value::Null), "no input"),
            (joined(opening(CLAUDE, "brindle-00000000", TOOL), json!({"rawInput": input(), "status": "completed"})), "another server"),
            (joined(opening(CLAUDE, SERVER, "SendUserFile"), json!({"rawInput": input(), "status": "completed"})), "another tool"),
        ] {
            let mut agent = loading(CLAUDE, SERVER);
            agent.feed(&update(line));
            let id = agent.load_id();
            let out = agent.feed(&result(id, json!({})));
            assert!(sent_in(agent.s.transcript()).is_empty() && out.look.is_empty(), "{why}");
            assert!(agent.s.own_calls.0.is_empty(), "{why}");
            // The one left open is no sender in the open conversation.
            assert_eq!(kinds(&agent).iter().filter(|kind| **kind == "tool").count(), 1);
        }
        let mut agent = loading(CLAUDE, SERVER);
        agent.feed(&update(completed.clone()));
        assert_eq!(sent_in(agent.s.transcript()).len(), 1, "and a whole one does");
        // Its log is kept: the replay adds nothing (spec "A kept log").
        let id = agent.load_id();
        agent.feed(&result(id, json!({})));
        agent.exit();
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.s.tool_supply = Some(supply(2, SERVER));
        agent.spawned();
        let id = agent.last("initialize")["id"].as_u64().expect("an id");
        agent.feed(&initialized_as(CLAUDE, id, load_only()));
        assert!(matches!(agent.s.phase(), Phase::Loading { replay: Replay::Muted { .. }, .. }));
        assert!(agent.feed(&update(completed)).look.is_empty());
        let id = agent.load_id();
        agent.feed(&result(id, json!({})));
        assert_eq!(sent_in(agent.s.transcript()).len(), 1);
    }

    /// 30 sends in one replay, each of the most files with the longest
    /// paths, in one read of the agent's output.
    #[test]
    fn thirty_sends_in_one_replay_are_all_shown_again() {
        let files: Vec<String> = (0..20).map(|n| format!("/{}/{n}.png", "\"".repeat(4_000))).collect();
        let lines: Vec<String> = (0..30)
            .flat_map(|n| {
                let call = joined(opening(CLAUDE, SERVER, TOOL), json!({"toolCallId": format!("c{n}"), "rawInput": {"files": files}}));
                let end = json!({"sessionUpdate": "tool_call_update", "toolCallId": format!("c{n}"), "status": "completed"});
                [update(call), update(end)]
            })
            .collect();
        // An agent that dies during the load leaves them to be looked at too.
        for dies in [true, false] {
            let mut agent = loading(CLAUDE, SERVER);
            assert_eq!(agent.feed(&lines.join("\n")).look, []);
            assert_eq!(sent_in(agent.s.transcript()).len(), 30);
            assert!(agent.s.own_calls.0.is_empty());
            let look = if dies {
                agent.exit().look
            } else {
                let id = agent.load_id();
                agent.feed(&result(id, json!({}))).look
            };
            assert_eq!(look.len(), 30);
            assert_eq!(look, agent.s.to_look_at());
        }
    }

    fn spawn_child(agent: &mut Agent, session: &str) -> ThreadId {
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": session,
            "name": session, "task": "look", "prompt": "look"})));
        agent.s.transcript().children().last().expect("a subagent").thread
    }
}
