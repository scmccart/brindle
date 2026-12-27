use brindle_remote_protocol::serde_json::{self, json};
use brindle_transcript::{Activity, AgentTurn, ChildState, Continuation, LoginKind, SendingHow, StopReason, ToolItem};

use super::list::Page;
use super::*;
use crate::acp::share::Greeter;

/// ACP v1's login demand, which the tests' agents answer with; the reducer
/// reads it only through `Dialect::failure`.
pub(super) const AUTH_REQUIRED: i64 = -32000;

/// An agent session under test, with a client's copy of its log folded
/// from every event `step` returned (checked equal to the session's
/// after each step) and every line written to the agent.
pub(super) struct Agent {
    pub(super) s: AgentSession,
    pub(super) client: Transcript,
    pub(super) now: Instant,
    pub(super) events: Vec<Event>,
    pub(super) sent: Vec<Value>,
    /// The emit guard's limit, `MAX_EVENT` unless a test lowers it.
    pub(super) event_limit: usize,
    /// Each subagent's log as its watcher folds it.
    pub(super) threads: std::collections::BTreeMap<brindle_transcript::ThreadId, Transcript>,
    /// The subagents' requests as an attached client folds them from
    /// `Output::asks` (`agents-breadcrumb-menus`, decision 4): apart from
    /// `client`, which is compared whole with the session's log.
    pub(super) told: Transcript,
    /// The process's connection standing in for the core's while it greets
    /// the agent (OpenSpec change `agents-shared-process`, decision 4): the
    /// stdout fed is read through it too, and its greeting's answer steps
    /// `Input::Joined`.
    pub(super) greeting: Option<Greeter>,
}

/// The first subagent whose record reads blocked with no request of its own
/// waiting, or the other way round: an ended one with a request waiting is
/// one.
pub(in crate::acp) fn blocked_apart(s: &AgentSession) -> Option<(brindle_transcript::ThreadId, ChildState)> {
    let apart = |child: &&brindle_transcript::Child| {
        (child.state == ChildState::Blocked) != s.rpc.child_waiting(child.thread).next().is_some()
    };
    s.transcript.children().iter().find(apart).map(|child| (child.thread, child.state.clone()))
}

/// Whether no start of Brindle's MCP server is the session's any more.
pub(in crate::acp) fn over(s: &AgentSession) -> bool {
    matches!(&s.tools, Tools::Off | Tools::On(Starts { now: None, next: None, .. })) && s.own_calls.0.is_empty()
}

/// What holds of every subagent's log after a step (OpenSpec change
/// `agents-breadcrumb-menus`, decision 5): it is within its size's limit,
/// at most four are full, the requests it shows pending are the ones
/// awaited, its record reads blocked exactly while one waits, and nothing
/// the session keeps points at an entry or an item a trim or a cut took.
pub(in crate::acp) fn check_children(s: &AgentSession) {
    assert_eq!(blocked_apart(s), None, "a subagent's record and its waiting requests differ");
    for Announced { thread, log, .. } in s.children.all() {
        assert_eq!(
            log.book.tools,
            tool_index(&log.transcript, log.book.tool_epoch),
            "thread {thread}'s tool book isn't its log's tool entries"
        );
        assert_eq!(
            pending_permissions(&log.transcript),
            s.rpc.child_waiting(*thread).collect::<Vec<_>>(),
            "thread {thread}'s pending permission requests aren't the ones awaited"
        );
        if let Some(run) = log.run {
            assert!(log.transcript.entry(run.entry).is_some(), "thread {thread}'s run is at a gone entry");
        }
        for (terminal, open) in &log.book.outputs {
            let item = match log.transcript.entry(open.entry) {
                Some(Entry::Tool { content, .. }) => content.get(open.item as usize),
                _ => None,
            };
            assert!(matches!(item, Some(ToolItem::Output(_))), "thread {thread}'s output {terminal} is gone");
        }
        assert!(log.transcript.encoded_len() <= log.size.limit(), "thread {thread} is past its limit");
    }
    assert!(s.children.full_logs() <= crate::acp::limits::MAX_FULL_LOGS);
    assert!(s.children.held() <= crate::acp::limits::MAX_CHILDREN);
}

impl Agent {
    pub(super) fn new() -> Self {
        Self::in_dir("/home/u/src")
    }

    pub(super) fn in_dir(cwd: &str) -> Self {
        Self {
            s: AgentSession::new(cwd.into(), "0.3.0".into(), PathStyle::Posix),
            client: Transcript::new(),
            now: Instant::now(),
            events: Vec::new(),
            sent: Vec::new(),
            event_limit: MAX_EVENT,
            threads: std::collections::BTreeMap::new(),
            told: Transcript::new(),
            greeting: None,
        }
    }

    /// The holder's `SPAWNED`, as the core's connection takes it: a session
    /// waiting for its process has it greeted, `initialize` written (and
    /// returned as the output's stdin) under the session's next id, as its
    /// own `initialize` was before slots, so the ids after it stay as they
    /// were. Nothing for a session not waiting.
    pub(super) fn spawned(&mut self) -> Output {
        let Some((greeter, line)) = Greeter::spawned(&mut self.s) else {
            return Output::default();
        };
        self.greeting = Some(greeter);
        for line in line.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            self.sent.push(serde_json::from_slice(line).expect("a JSON line"));
        }
        Output {
            stdin: line,
            ..Output::default()
        }
    }

    /// Spawned, `initialize` and `session/new` answered: ready in ACP
    /// session `s1`.
    pub(super) fn ready() -> Self {
        Self::ready_in("s1")
    }

    pub(super) fn ready_in(session: &str) -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"}}),
        ));
        agent.feed(&result(2, json!({"sessionId": session})));
        assert_eq!(
            *agent.s.phase(),
            Phase::Ready {
                session: session.into()
            }
        );
        agent
    }

    /// Ready in ACP session `s1` as Antigravity, by the name it gives
    /// `initialize`.
    pub(super) fn antigravity() -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentInfo": {"name": "Antigravity ACP Server", "version": "1.5.17"}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    /// One step, then `Input::Joined` when the stdout fed answered the
    /// process's greeting.
    pub(super) fn step(&mut self, input: Input<'_>) -> Output {
        let settled = if let (Input::Stdout(bytes), Some(greeter)) = (&input, self.greeting.as_mut()) {
            greeter.read(bytes)
        } else {
            false
        };
        let out = self.step_once(input);
        let Some(greeter) = self.greeting.take_if(|_| settled) else {
            return out;
        };
        let Some(greeted) = greeter.joined() else {
            return out;
        };
        let joined = self.step_once(Input::Joined { greeted });
        out.then(joined)
    }

    fn step_once(&mut self, input: Input<'_>) -> Output {
        let may_start = self.s.may_start(&input);
        let out = run(&mut self.s, input, self.now, self.event_limit);
        // The shell gives a step what its start names only when it may write
        // one (`agents-mcp-server`, decision 4).
        for line in out.stdin.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            let line: Value = serde_json::from_slice(line).expect("a JSON line");
            let starts = matches!(line["method"].as_str(), Some("session/new" | "session/load" | "session/resume"));
            assert!(may_start || !starts, "a start nobody expected: {line}");
        }
        for event in &out.events {
            assert_eq!(Event::from_value(&event.to_value()).as_ref(), Ok(event));
            self.client
                .apply(event)
                .unwrap_or_else(|e| panic!("{event:?}: {e}"));
        }
        assert_eq!(self.client, self.s.transcript, "the client's fold differs");
        // Each subagent's log as a watcher folds it from its events
        // (`agents-air-background-work`, decision 3), and its waiting
        // requests are the ones awaited.
        for (thread, event) in &out.threads {
            assert_eq!(Event::from_value(&event.to_value()).as_ref(), Ok(event));
            self.threads
                .entry(*thread)
                .or_default()
                .apply(event)
                .unwrap_or_else(|e| panic!("thread {thread}: {event:?}: {e}"));
        }
        for Announced { thread, log, .. } in self.s.children.all() {
            let watched = self.threads.get(thread).cloned().unwrap_or_default();
            assert_eq!(watched, log.transcript, "thread {thread}'s fold differs");
        }
        check_children(&self.s);
        // A client that was told of each request as it came, and one that
        // attaches now, know the same ones, in the same order; and the
        // session's own log holds none.
        for event in &out.asks {
            assert_eq!(Event::from_value(&event.to_value()).as_ref(), Ok(event));
            assert!(event.encoded_len() <= MAX_EVENT);
            self.told.apply(event).unwrap_or_else(|e| panic!("{event:?}: {e}"));
        }
        let mut attached = Transcript::new();
        for event in self.s.asks() {
            attached.apply(&event).unwrap_or_else(|e| panic!("{event:?}: {e}"));
        }
        let places = |copy: &Transcript| copy.asks().iter().map(|ask| (ask.thread, ask.entry)).collect::<Vec<_>>();
        assert_eq!(places(&self.told), places(&attached), "a live client's requests aren't a new one's");
        assert_eq!(places(&attached).len(), self.s.rpc.children_waiting().len(), "a waiting request isn't told");
        assert!(self.s.transcript.asks().is_empty());
        assert_eq!(
            self.s.process.book.tools,
            tool_index(&self.s.transcript, self.s.process.book.tool_epoch),
            "the tool book isn't the log's tool entries from its epoch"
        );
        assert_eq!(
            pending_permissions(&self.s.transcript),
            self.s.rpc.waiting_entries(crate::acp::rpc::Ask::Permission),
            "the log's pending permission requests aren't the ones awaited"
        );
        assert_eq!(
            super::question::waiting_questions(&self.s.transcript),
            self.s.rpc.waiting_entries(crate::acp::rpc::Ask::Question),
            "the log's waiting questions aren't the ones awaited"
        );
        assert_eq!(
            matches!(self.s.transcript.slot(), Slot::Sending { how: SendingHow::Steering, .. }),
            self.s.rpc.steering(),
            "a message is with the agent exactly while its answer is awaited: {:?}",
            self.s.transcript.slot()
        );
        if matches!(
            self.s.phase,
            Phase::Restarting { .. } | Phase::Refused | Phase::Broken | Phase::Exited | Phase::Lost
        ) {
            assert!(
                self.s.rpc.waiting().is_empty()
                    && self.s.rpc.children_waiting().is_empty()
                    && self.s.rpc.listing().is_none(),
                "a process the session is done with has requests out: {:?}",
                self.s.rpc
            );
            // No token of it names anything (`agents-mcp-server`, decision
            // 4), and none of its calls is held.
            assert!(over(&self.s), "a start outlives its process: {:?} {:?}", self.s.tools, self.s.own_calls);
        }
        for line in out.stdin.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            self.sent
                .push(serde_json::from_slice(line).expect("a JSON line"));
        }
        self.events.extend(out.events.iter().cloned());
        out
    }

    /// The session as a core that adopts its checkpoint has it.
    pub(super) fn round_trip(&self) -> AgentSession {
        let bytes = crate::acp::checkpoint::encode(&self.s).expect("it fits").bytes;
        crate::acp::checkpoint::decode(&bytes, self.now).expect("it reads")
    }

    pub(super) fn feed(&mut self, line: &str) -> Output {
        self.step(Input::Stdout(format!("{line}\n").as_bytes()))
    }

    pub(super) fn cmd(&mut self, command: Command) -> Output {
        self.step(Input::Command(command))
    }

    pub(super) fn prompt(&mut self, text: &str) -> Output {
        self.cmd(Command::prompt(text))
    }

    /// The id of the last `session/prompt` written.
    pub(super) fn prompt_id(&self) -> u64 {
        self.last("session/prompt")["id"].as_u64().expect("an id")
    }

    pub(super) fn last(&self, method: &str) -> &Value {
        self.sent
            .iter()
            .rev()
            .find(|line| line["method"] == method)
            .unwrap_or_else(|| panic!("no {method} was sent"))
    }

    pub(super) fn sent_methods(&self) -> Vec<&str> {
        self.sent
            .iter()
            .filter_map(|line| line["method"].as_str())
            .collect()
    }

    /// Starts a turn with `text` and returns its prompt's id.
    pub(super) fn turn(&mut self, text: &str) -> u64 {
        assert_eq!(self.prompt(text).reply, Some(Ok(())));
        self.prompt_id()
    }

    pub(super) fn end(&mut self, id: u64, stop: &str) -> Output {
        self.feed(&result(id, json!({"stopReason": stop})))
    }

    pub(super) fn slot(&self) -> &Slot {
        self.s.transcript().slot()
    }

    pub(super) fn turn_state(&self) -> &TurnState {
        self.s.transcript.turn()
    }

    pub(super) fn agent_state(&self) -> &AgentState {
        self.s.transcript.agent()
    }

    pub(super) fn activity(&self) -> Activity {
        self.s.transcript.activity()
    }

    pub(super) fn entries(&self) -> Vec<Entry> {
        self.s
            .transcript
            .entries()
            .map(|(_, entry)| entry.clone())
            .collect()
    }

    pub(super) fn last_entry(&self) -> (EntryId, Entry) {
        self.s
            .transcript
            .entries()
            .last()
            .map(|(id, entry)| (id, entry.clone()))
            .expect("an entry")
    }

    pub(super) fn notices(&self) -> Vec<String> {
        self.entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Notice { text, .. } => Some(text),
                Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. } | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => None,
            })
            .collect()
    }

    /// Asks permission with request id `id` and these `(id, kind)`
    /// options; returns its entry.
    pub(super) fn ask(&mut self, id: Value, options: &[(&str, &str)]) -> EntryId {
        self.feed(&permission(id, "call_1", options));
        let (entry, _) = self.last_permission();
        entry
    }

    pub(super) fn last_permission(&self) -> (EntryId, Entry) {
        self.s
            .transcript
            .entries()
            .rfind(|(_, entry)| matches!(entry, Entry::Permission { .. }))
            .map(|(id, entry)| (id, entry.clone()))
            .expect("a permission entry")
    }
}

pub(super) fn result(id: u64, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

pub(super) fn error(id: u64, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// The line bound [`Agent::small_lines`] sets, so a test drops a line of a
/// few hundred bytes as one over `MAX_LINE` is (`agents-bounds-no-silent-loss`).
pub(super) const SMALL_LINE: usize = 256;

impl Agent {
    /// Lines past [`SMALL_LINE`] are dropped as too long from here on.
    pub(super) fn small_lines(&mut self) {
        self.s.process.lines = Lines::with_limit(SMALL_LINE);
        if let Some(greeter) = &mut self.greeting {
            greeter.limit_lines(SMALL_LINE);
        }
    }
}

/// An answer to `id` with both `result` and `error`: its id reads, its
/// body doesn't.
pub(super) fn bad_answer(id: u64) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": {}, "error": {"code": 1, "message": "m"}}).to_string()
}

/// A result for `id` past [`SMALL_LINE`], its id last as Antigravity
/// writes it.
pub(super) fn long_answer(id: u64) -> String {
    format!(r#"{{"jsonrpc":"2.0","result":{{"pad":"{}"}},"id":{id}}}"#, "x".repeat(SMALL_LINE))
}

/// What an answer from [`long_answer`] says of itself in a message.
pub(super) fn long_cause(id: u64) -> String {
    format!("was {} bytes, over the 8 MiB limit", long_answer(id).len())
}

pub(super) fn update(update: Value) -> String {
    json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}})
        .to_string()
}

pub(super) fn chunk(kind: &str, text: &str) -> String {
    update(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
}

pub(super) fn said(text: &str) -> String {
    chunk("agent_message_chunk", text)
}

pub(super) fn tool_call(call: &str, title: &str, status: &str) -> String {
    update(
        json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "edit", "status": status}),
    )
}

pub(super) fn tool_update(call: &str, status: &str) -> String {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": status}))
}

pub(super) fn permission(id: Value, call: &str, options: &[(&str, &str)]) -> String {
    let options: Vec<Value> = options
        .iter()
        .map(|(id, kind)| json!({"optionId": id, "name": id.to_uppercase(), "kind": kind}))
        .collect();
    json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
           "params": {"sessionId": "s1", "toolCall": {"toolCallId": call, "title": "Write a file"}, "options": options}})
        .to_string()
}

pub(super) const ALLOW_REJECT: [(&str, &str); 2] =
    [("allow-once", "allow_once"), ("reject-once", "reject_once")];

pub(super) fn waiting(text: &str) -> Slot {
    Slot::waiting(text)
}

pub(super) fn held(text: &str, reason: HoldReason) -> Slot {
    Slot::held(text, reason)
}

pub(super) fn ended(stop: StopReason) -> TurnState {
    TurnState::Ended { stop }
}

/// The events of kinds that order a turn, as short names.
pub(super) fn shape(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            Event::Added { entry, .. } => format!("added {}", entry_kind(entry)),
            Event::Appended { .. } => "appended".into(),
            Event::Cited { .. } => "cited".into(),
            Event::ToolChanged { .. } => "tool changed".into(),
            Event::ToolItems { .. } => "tool items".into(),
            Event::ToolOutput { .. } => "tool output".into(),
            Event::Answered { .. } => "answered".into(),
            Event::Replied { .. } => "replied".into(),
            Event::Queue { slot } => match slot {
                Slot::Empty => "queue empty".into(),
                Slot::Waiting { .. } => "queue waiting".into(),
                Slot::Held { .. } => "queue held".into(),
                Slot::Sending { how: SendingHow::Steering, .. } => "queue steering".into(),
                Slot::Sending { how: SendingHow::Stopping, .. } => "queue stopping".into(),
            },
            Event::Turn { state } => format!("turn {}", turn_name(state)),
            Event::AgentTurn { state } => format!("agent turn {}", agent_turn_name(*state)),
            Event::Agent { state } => format!("agent {}", agent_name(state)),
            Event::Conversation { .. } => "conversation".into(),
            Event::Trimmed { .. } => "trimmed".into(),
            Event::Cleared { .. } => "cleared".into(),
            Event::Pointed { point: Some(_), .. } => "pointed".into(),
            Event::Pointed { point: None, .. } => "point cleared".into(),
            Event::Rewound { .. } => "rewound".into(),
            Event::Window { .. } => "window".into(),
            Event::Commands { commands, .. } => format!("commands {}", commands.len()),
            Event::Options { options, .. } => format!("options {}", options.len()),
            Event::Plan { .. } => "plan".into(),
            Event::PlanAppended { .. } => "plan appended".into(),
            Event::PlanRemoved { .. } => "plan removed".into(),
            Event::Revised { .. } => "revised".into(),
            Event::Compacted { .. } => "compacted".into(),
            Event::Suggested { text: Some(_) } => "suggested".into(),
            Event::Suggested { text: None } => "suggestion cleared".into(),
            Event::Child { .. } => "child".into(),
            Event::Asked(_) => "asked".into(),
            Event::AskSettled { .. } => "ask_settled".into(),
            Event::Cut { .. } => "cut".into(),
            Event::SentLooked { .. } => "sent looked".into(),
            Event::Task { .. } => "task".into(),
            Event::TaskRemoved { .. } => "task removed".into(),
            Event::Goal { goal: Some(_) } => "goal".into(),
            Event::Goal { goal: None } => "goal cleared".into(),
            Event::RemoteControl { state } => {
                format!("remote {}", state.as_ref().map_or("unknown", brindle_transcript::RemoteControl::name))
            }
            Event::Rules { state: Some(_) } => "rules".into(),
            Event::Rules { state: None } => "no rules".into(),
        })
        .collect()
}

pub(super) fn entry_kind(entry: &Entry) -> &'static str {
    match entry {
        Entry::User { .. } => "user",
        Entry::Agent { .. } => "agent",
        Entry::Thought { .. } => "thought",
        Entry::Relayed { .. } => "relayed",
        Entry::Tool { .. } => "tool",
        Entry::Permission { .. } => "permission",
        Entry::Question { .. } => "question",
        Entry::Notice { .. } => "notice",
        Entry::Failure(_) => "failure",
        Entry::Compaction { .. } => "compaction",
        Entry::Sent { .. } => "sent",
        Entry::Subagent { .. } => "subagent",
        Entry::SubagentMessage { .. } => "subagent message",
    }
}

pub(super) fn turn_name(state: &TurnState) -> &'static str {
    match state {
        TurnState::Idle => "idle",
        TurnState::Working => "working",
        TurnState::Blocked => "blocked",
        TurnState::Cancelling => "cancelling",
        TurnState::Ended { .. } => "ended",
        TurnState::Failed { .. } => "failed",
    }
}

pub(super) fn agent_turn_name(state: AgentTurn) -> &'static str {
    match state {
        AgentTurn::Idle => "idle",
        AgentTurn::Running => "running",
        AgentTurn::Stopping => "stopping",
    }
}

pub(super) fn agent_name(state: &AgentState) -> &'static str {
    match state {
        AgentState::Starting { .. } => "starting",
        AgentState::Ready { .. } => "ready",
        AgentState::LoginRequired { .. } => "login required",
        AgentState::LoggingIn { .. } => "logging in",
        AgentState::Failed { .. } => "failed",
        AgentState::Exited { .. } => "exited",
        AgentState::Lost { .. } => "lost",
        AgentState::Choosing { .. } => "choosing",
    }
}

pub(super) fn fixture_line(file: &str, n: usize) -> String {
    let text = match file {
        "initialize-32022" => include_str!("../../../tests/fixtures/acp/initialize-32022.jsonl"),
        "initialize-v2-reply" => {
            include_str!("../../../tests/fixtures/acp/initialize-v2-reply.jsonl")
        }
        "prompt-auth-required" => {
            include_str!("../../../tests/fixtures/acp/prompt-auth-required.jsonl")
        }
        other => panic!("no fixture {other}"),
    };
    text.lines().nth(n).expect("a line").to_owned()
}

// --- tool content (`agents-tool-content` decisions 3 to 7) ---------

pub(super) fn tool_entry(agent: &Agent, call: &str) -> Entry {
    let entry = *agent.s.process.book.tools.get(call).expect("a tool entry");
    agent.s.transcript.entry(entry).cloned().expect("held")
}

pub(super) fn content_of(entry: &Entry) -> Vec<ToolItem> {
    match entry {
        Entry::Tool { content, .. } => content.clone(),
        other => panic!("{other:?}"),
    }
}

pub(super) fn diff_item(path: &str, old: &str, new: &str) -> Value {
    json!({"type": "diff", "path": path, "oldText": old, "newText": new})
}

pub(super) fn meta(call: &str, meta: Value) -> String {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "_meta": meta}))
}

// --- the conversation's title (agents-session-title) ---------------

pub(super) fn titled(title: Value) -> String {
    update(json!({"sessionUpdate": "session_info_update", "title": title}))
}

pub(super) fn title_of(agent: &Agent) -> Option<&str> {
    agent
        .s
        .transcript()
        .conversation()
        .and_then(|conversation| conversation.title.as_deref())
}

// --- continuing a conversation (agents-session-recovery) -------------

/// `initialize`'s answer offering `capabilities`.
pub(super) fn initialized(id: u64, capabilities: Value) -> String {
    initialized_as("fake", id, capabilities)
}

/// Claude's adapter, as it names itself: one whose way of naming an MCP call
/// a capture pins (`own_calls`).
pub(super) const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";

/// [`initialized`] by an agent that calls itself `name`.
pub(super) fn initialized_as(name: &str, id: u64, capabilities: Value) -> String {
    result(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": capabilities,
               "agentInfo": {"name": name, "version": "2.0"}}),
    )
}

pub(super) fn both() -> Value {
    json!({"loadSession": true, "sessionCapabilities": {"resume": {}}})
}

pub(super) fn load_only() -> Value {
    json!({"loadSession": true, "sessionCapabilities": {"list": {}}})
}

pub(super) fn resume_only() -> Value {
    json!({"sessionCapabilities": {"resume": {}}})
}

pub(super) fn conversation_s1(continuation: Continuation) -> Conversation {
    Conversation {
        id: "s1".into(),
        cwd: "/home/u/src".into(),
        continuation,
        title: None,
        usage: None,
        retitle: false,
        fork: false,
        details: Default::default(),
    }
}

impl Agent {
    /// Ready in ACP session `s1`, its agent offering `capabilities`.
    pub(super) fn ready_offering(capabilities: Value) -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    /// Ready offering both, one turn done ("first" → "Done."), then the
    /// agent exited with status 1.
    pub(super) fn ended() -> Self {
        let mut agent = Self::ready_offering(both());
        let id = agent.turn("first");
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent.exit();
        agent
    }

    pub(super) fn exit(&mut self) -> Output {
        self.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        })
    }

    /// `AGENT_RESTART`, then the holder's `SPAWNED`: returns the
    /// `initialize` id sent.
    pub(super) fn restart(&mut self) -> u64 {
        assert_eq!(self.step(Input::Restart).reply, Some(Ok(())));
        self.spawned();
        self.last("initialize")["id"].as_u64().expect("an id")
    }

    /// The lines sent from the `n`th on.
    pub(super) fn sent_since(&self, n: usize) -> &[Value] {
        &self.sent[n..]
    }

    /// An ended agent started again by `AGENT_RESTART` that offers only
    /// `session/load`: its load of `s1` is out, its replay muted.
    pub(super) fn muted_load() -> Self {
        let mut agent = Self::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        assert!(matches!(
            agent.s.phase(),
            Phase::Loading { replay: Replay::Muted { updates: 0 }, end: ReplayEnd::Open, .. }
        ));
        agent
    }

    /// A new session continuing `s1` into a fresh log, by load: its replay
    /// shown.
    pub(super) fn shown_load() -> Self {
        let mut agent = Self::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, load_only()));
        assert!(matches!(
            agent.s.phase(),
            Phase::Loading { replay: Replay::Shown, end: ReplayEnd::Open, .. }
        ));
        agent
    }

    /// The id of the last `session/load` written.
    pub(super) fn load_id(&self) -> u64 {
        self.last("session/load")["id"].as_u64().expect("an id")
    }
}

// agents-login 3.3: logging in.

/// Two agent methods and a terminal one.
pub(super) fn auth_methods() -> Value {
    json!([
        {"id": "oauth-personal", "name": "Log in with Google", "description": "Use your\u{1b}[31m Google account"},
        {"id": "api-key", "name": "API Key"},
        {"id": "cli", "name": "CLI", "type": "terminal", "args": ["--login"], "env": {"MODE": "device"}},
    ])
}

pub(super) fn methods() -> Vec<LoginMethod> {
    vec![
        LoginMethod {
            id: "oauth-personal".into(),
            name: "Log in with Google".into(),
            description: Some("Use your\u{FFFD}[31m Google account".into()),
            kind: LoginKind::Agent,
        },
        LoginMethod {
            id: "api-key".into(),
            name: "API Key".into(),
            description: None,
            kind: LoginKind::Agent,
        },
        LoginMethod {
            id: "cli".into(),
            name: "CLI".into(),
            description: None,
            kind: LoginKind::Terminal {
                args: vec!["--login".into()],
                env: [("MODE".to_owned(), "device".to_owned())].into(),
            },
        },
    ]
}

/// `initialize`'s answer from an agent that does all of AIR's session
/// management (OpenSpec change `agents-air-session-management`): it
/// lists, forks and closes, and declares the index, archive, rename and
/// rewind.
pub(super) fn initialized_managing(id: u64) -> String {
    result(
        id,
        json!({"protocolVersion": 1,
               "agentCapabilities": {"loadSession": true, "sessionCapabilities":
                   {"list": {}, "fork": {}, "close": {}, "resume": {}}},
               "agentInfo": {"name": "fake", "version": "2.0"},
               "_meta": {"jetbrains": {"air": {"version": 1, "capabilities":
                   ["sessionIndex", "sessionArchive", "sessionRename", "sessionRewind"]}}}}),
    )
}

impl Agent {
    /// Ready in `s1` with an agent that does all of AIR's session
    /// management, after two turns ("one" → "One", "two" → "Two") whose
    /// second prompt got cursor `c2`, fork and rewind.
    pub(super) fn managing() -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&initialized_managing(1));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        let id = agent.turn("one");
        agent.feed(&update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "One"}, "messageId": "m1"})));
        agent.end(id, "end_turn");
        let id = agent.turn("two");
        agent.feed(&update(json!({"sessionUpdate": "cursor_update", "cursorId": "c2",
            "capabilities": {"fork": {}, "rewind": {}},
            "anchor": {"type": "agent_message", "messageId": "m1", "position": "after"}})));
        agent.feed(&update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Two"}, "messageId": "m2"})));
        agent.end(id, "end_turn");
        agent
    }

    /// The user entry with text `text`.
    pub(super) fn user_entry(&self, text: &str) -> EntryId {
        self.s
            .transcript
            .entries()
            .find_map(|(id, entry)| match entry {
                Entry::User { text: own, .. } if own == text => Some(id),
                _ => None,
            })
            .expect("a user entry")
    }
}

pub(super) fn initialized_with_methods(id: u64, capabilities: Value) -> String {
    result(
        id,
        json!({"protocolVersion": 1, "agentCapabilities": capabilities,
               "agentInfo": {"name": "fake", "version": "2.0"}, "authMethods": auth_methods()}),
    )
}

pub(super) fn login_required(message: &str) -> AgentState {
    AgentState::LoginRequired {
        message: message.into(),
        methods: methods(),
    }
}

pub(super) fn logging_in() -> AgentState {
    AgentState::LoggingIn {
        method: "oauth-personal".into(),
        name: "Log in with Google".into(),
    }
}

impl Agent {
    /// `initialize` (id 1) answered with [`auth_methods`] and
    /// `session/new` (id 2) with `-32000`.
    pub(super) fn needing_login() -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&initialized_with_methods(1, both()));
        agent.feed(&error(2, AUTH_REQUIRED, "Authentication required"));
        agent
    }

    /// Ready in `s1`, its agent having advertised [`auth_methods`].
    pub(super) fn ready_with_methods() -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&initialized_with_methods(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    pub(super) fn login(&mut self, method: &str) -> Output {
        self.cmd(Command::Login {
            method: method.into(),
        })
    }

    /// The id of the last `authenticate` written.
    pub(super) fn authenticate_id(&self) -> u64 {
        self.last("authenticate")["id"].as_u64().expect("an id")
    }
}

pub(super) fn listing_offered() -> Value {
    json!({"loadSession": true, "sessionCapabilities": {"resume": {}, "list": {}}})
}

impl Agent {
    /// A choosing start in `/home/u/src`, its `initialize` (id 1)
    /// answered offering `capabilities`.
    pub(super) fn choosing_offering(capabilities: Value) -> Self {
        let mut agent = Self::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        agent
    }

    pub(super) fn choose(&mut self, conversation: Option<&str>) -> Output {
        self.choose_bringing(conversation, Vec::new())
    }

    /// [`Self::choose`], bringing `kept` (`agents-option-restore-fresh`).
    pub(super) fn choose_bringing(&mut self, conversation: Option<&str>, kept: Vec<KeptValue>) -> Output {
        self.cmd(Command::Choose {
            conversation: conversation.map(str::to_owned),
            suggestions: Suggestions::On,
            kept,
        })
    }

    pub(super) fn list(&mut self, req: RequestId, cursor: Option<&str>) -> Output {
        self.cmd(Command::List {
            req,
            cursor: cursor.map(str::to_owned),
            archived: false,
        })
    }
}

pub(super) fn listed_ok(out: &Output) -> &Page {
    match &out.listed {
        Some(ListAnswer { result: Ok(page), .. }) => page,
        other => panic!("no page: {other:?}"),
    }
}
