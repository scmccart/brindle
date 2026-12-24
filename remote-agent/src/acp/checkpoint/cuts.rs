//! Whatever cuts the log (a clear, a rewind, a trim), the state written
//! next reads back: no reference from the state into the log outlives the
//! entry it names (`process R2`). A core that can't read what the one
//! before it wrote shows the conversation as not restored, so this drives
//! the reducer through random steps, cuts among them, and reads a
//! checkpoint after every one. The subagents' logs are cut too (OpenSpec
//! change `agents-breadcrumb-menus`), by trims, by being made short, and
//! entry by entry, with requests open in them. So are the files the agent
//! sends with Brindle's own tool, its calls, and the starts whose tokens
//! take them (OpenSpec change `agents-mcp-server`): a token takes files
//! while its start is the conversation's, and never again. The copies its
//! entries name (`agents-sent-files`) are read back with the store that
//! numbered them, and no number is given twice.

use std::collections::BTreeSet;

use brindle_remote_protocol::client::Reply;
use brindle_remote_protocol::serde_json::{Value, json};
use brindle_remote_protocol::tools::{FileAnswer, ToolToken};
use brindle_transcript::{
    Entry, EntryId, ImageType, NotKept, NotShown, Original, PermissionOutcome, Picture, SentCopy, SentFile, SentPath,
    SentState, StoreName, Thread, Transcript,
};

use crate::acp::reduce::{Command, Input, Output, Phase, blocked_apart, check_children, over};
use crate::acp::reduce::{SentCall, SentStore, TOOL, ToolAnswer, ToolServer, ToolSupply, Which};
use crate::acp::rpc::{Ask, Purpose};

use super::harness::*;
use super::*;

/// The agent under test, with what the holder stores of it and every
/// request it made of the person, by id, with how many answers it got.
struct Run {
    agent: Agent,
    stored: Stored,
    asked: BTreeMap<String, usize>,
    /// The requests of the processes that ended, which nothing may answer:
    /// the next process never made them. How many were answered.
    ended: BTreeSet<String>,
    answered_late: usize,
    /// How many of the answers chose an option, and how many the person
    /// did.
    selected: usize,
    chosen: usize,
    /// The tokens given to its starts, in order.
    tokens: Vec<ToolToken>,
    /// The next id for whatever a step names.
    n: u64,
    cuts: Cuts,
    /// The subagents' requests as an attached client was told of them.
    told: Transcript,
}

/// How often each cut happened, and with a request open.
#[derive(Debug, Default)]
struct Cuts {
    clears: usize,
    rewinds: usize,
    trims: usize,
    settled: usize,
    /// Of the subagents' logs: their trims, and their newest entries cut.
    child_trims: usize,
    child_cuts: usize,
    /// The subagents' requests told of, and settled.
    asked: usize,
    ask_settled: usize,
    /// The steps after which a rewind had left subagents' logs behind.
    past: usize,
    /// The sends that were shown, in the main log and in a subagent's, those
    /// of a start that was over, and the ones looked at later.
    shown: usize,
    shown_apart: usize,
    refused: usize,
    looked: usize,
    /// The copies named after each step, together.
    named: usize,
    /// The requests for the tool itself that Brindle allowed.
    allowed: usize,
}

/// The name of Brindle's MCP server here.
const SERVER: &str = "brindle-3f9c2a1b";

/// How many files `thread`'s log shows as sent.
fn sent_in(session: &AgentSession, thread: Thread) -> usize {
    let log = match thread {
        Thread::Main => Some(&session.transcript),
        Thread::Child(child) => session.thread_log(child),
    };
    log.map_or(0, |log| log.entries().filter(|(_, entry)| matches!(entry, Entry::Sent { .. })).count())
}

impl Run {
    /// Ready in `s0`, its agent offering a login, and, when `closes`, all
    /// of AIR's session management.
    fn ready(closes: bool) -> Self {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        *agent.s.sent_store_mut() = StoreName::new("20261223-00ab34cd56ef7890").map(SentStore::new);
        agent.spawned();
        let mut run = Self {
            stored: Stored::whole(&agent.s),
            agent,
            asked: BTreeMap::new(),
            ended: BTreeSet::new(),
            answered_late: 0,
            selected: 0,
            chosen: 0,
            tokens: Vec::new(),
            n: 0,
            cuts: Cuts::default(),
            told: Transcript::new(),
        };
        run.greet(1, closes);
        run.settle(json!({"sessionId": "s0"}));
        for _ in 0..2 {
            run.prompt();
            run.said("words", false);
            run.settle(json!({"stopReason": "end_turn"}));
        }
        run
    }

    /// The agent's last request owed answered with `answer`.
    fn settle(&mut self, answer: Value) {
        if let Some(id) = self.agent.s.rpc.outgoing().keys().last().copied() {
            self.feed(&result(id, answer));
        }
    }

    /// A prompt, then, once it is out, the cursor before it.
    fn prompt(&mut self) {
        self.cmd(Command::prompt("go on"));
        let user = self.agent.s.transcript.entries().last().is_some_and(|(_, entry)| matches!(entry, Entry::User { .. }));
        let last = self.agent.s.anchors.messages.iter().max_by_key(|(_, entry)| **entry).map(|(id, _)| id.clone());
        if let (true, Some(message)) = (user, last) {
            let cursor = format!("k{}", self.next());
            self.update(json!({"sessionUpdate": "cursor_update", "cursorId": cursor,
                "capabilities": {"fork": {}, "rewind": {}},
                "anchor": {"type": "agent_message", "messageId": message, "position": "after"}}));
        }
    }

    /// The process's `initialize` `id` answered.
    fn greet(&mut self, id: u64, closes: bool) {
        let capabilities = if closes {
            json!({"loadSession": true, "sessionCapabilities": {"resume": {}, "close": {}, "fork": {}, "list": {}}})
        } else {
            json!({"loadSession": true, "sessionCapabilities": {"resume": {}}})
        };
        self.feed(&result(
            id,
            json!({"protocolVersion": 1, "agentCapabilities": capabilities,
                "agentInfo": {"name": "claude-agent-acp", "version": "1.0"}, "authMethods": auth_methods(),
                "_meta": {"jetbrains": {"air": {"version": 1,
                    "capabilities": ["sessionIndex", "sessionArchive", "sessionRename", "sessionRewind"]}}}}),
        ));
    }

    fn step(&mut self, input: Input<'_>) -> Output {
        let open = self.open_requests();
        let ends = matches!(input, Input::Exited { .. });
        // As the core's shell supplies a start. A joined process's start is
        // written in the step of its greeting's answer, which this can't
        // tell from another line, so those are supplied too.
        if self.agent.s.may_start(&input) || matches!(self.agent.s.phase, Phase::Spawning { .. }) {
            let mut bits = [0; 16];
            bits[..8].copy_from_slice(&self.next().to_be_bytes());
            let token = ToolToken::new(bits);
            let server = ToolServer { name: SERVER.into(), command: "/opt/helper".into(), endpoint: "/run/core".into() };
            self.agent.s.tool_supply = Some(ToolSupply { server, token });
        } else {
            self.agent.s.tool_supply = None;
        }
        let supplied = self.agent.s.tool_supply.clone();
        let out = self.agent.step(input);
        if let (Some(supplied), None) = (supplied, &self.agent.s.tool_supply) {
            self.tokens.push(supplied.token);
        }
        self.took(out, open, ends)
    }

    fn open_requests(&self) -> usize {
        self.agent.s.rpc.waiting().len() + self.agent.s.rpc.children_waiting().len()
    }

    /// What a step did, `open` requests having waited before it; `ends` for
    /// one that ends the process.
    fn took(&mut self, out: Output, open: usize, ends: bool) -> Output {
        let added = out.events.iter().chain(out.threads.iter().map(|(_, event)| event));
        let allowed = added.filter(|event| {
            let Event::Added { entry: Entry::Permission { outcome, .. }, .. } = event else {
                return false;
            };
            matches!(outcome, Some(PermissionOutcome::AllowedByBrindle { .. }))
        });
        let allowed = allowed.count();
        self.cuts.allowed += allowed;
        self.chosen += allowed;
        for line in sent(&out.stdin) {
            self.answered_late += usize::from(line["id"].as_str().is_some_and(|id| self.ended.contains(id)));
            let Some(answers) = line["id"].as_str().and_then(|id| self.asked.get_mut(id)) else {
                continue;
            };
            *answers += 1;
            let picked = &line["result"]["outcome"]["outcome"];
            self.selected += usize::from(picked == "selected" || line["result"]["action"] == "accept");
        }
        let left = self.open_requests();
        for event in &out.events {
            let cut = match event {
                Event::Cleared { .. } => &mut self.cuts.clears,
                Event::Rewound { .. } => &mut self.cuts.rewinds,
                Event::Trimmed { .. } => &mut self.cuts.trims,
                _ => continue,
            };
            *cut += 1;
            self.cuts.settled += open.saturating_sub(left);
        }
        for (_, event) in &out.threads {
            match event {
                Event::Trimmed { .. } => self.cuts.child_trims += 1,
                Event::Cut { .. } => self.cuts.child_cuts += 1,
                _ => {}
            }
        }
        // The main log's events reach a client first: a clear takes the
        // requests with it.
        for event in out.events.iter().filter(|event| matches!(event, Event::Cleared { .. })) {
            self.told = Transcript::new();
            assert!(!out.asks.iter().any(|ask| matches!(ask, Event::Asked(_))), "asked in the step of {event:?}");
        }
        for event in &out.asks {
            match event {
                Event::Asked(_) => self.cuts.asked += 1,
                Event::AskSettled { .. } => self.cuts.ask_settled += 1,
                other => panic!("not an ask: {other:?}"),
            }
            self.told.apply(event).expect("it folds");
        }
        self.cuts.past += usize::from(!self.agent.s.children.past.is_empty());
        // No process is left to answer (`process R19`).
        if ends || matches!(self.agent.s.phase, Phase::Restarting { .. } | Phase::Refused) {
            self.ended.extend(std::mem::take(&mut self.asked).into_keys());
        }
        self.stored.saw(out)
    }

    fn feed(&mut self, bytes: &[u8]) -> Output {
        self.step(Input::Stdout(bytes))
    }

    fn cmd(&mut self, command: Command) -> Output {
        self.step(Input::Command(command))
    }

    fn next(&mut self) -> u64 {
        self.n += 1;
        self.n
    }

    /// The conversation's ACP session, or one it hasn't named yet.
    fn session(&self) -> String {
        self.agent.s.transcript.conversation().map_or_else(|| "s0".to_owned(), |conversation| conversation.id.clone())
    }

    fn update(&mut self, update: Value) -> Output {
        let session = self.session();
        self.on(&session, update)
    }

    fn on(&mut self, session: &str, update: Value) -> Output {
        self.feed(&line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": update}})))
    }

    /// The agent asks `session`'s person for a permission or, with `form`,
    /// an answer.
    fn ask(&mut self, session: &str, call: &str, form: bool) -> Output {
        // An agent that ended asks nothing.
        if matches!(self.agent.s.phase, Phase::Restarting { .. } | Phase::Refused | Phase::Broken | Phase::Exited) {
            return self.step(Input::Tick);
        }
        let id = format!("ask-{}", self.next());
        self.asked.insert(id.clone(), 0);
        self.feed(&line(if form {
            json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create",
                "params": {"sessionId": session, "mode": "form", "message": "Go on?",
                    "requestedSchema": {"type": "object", "properties": {"go": {"type": "boolean"}}}}})
        } else {
            json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
                "params": {"sessionId": session, "toolCall": {"toolCallId": call},
                    "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}})
        }))
    }

    /// A call of Brindle's own tool in the conversation of `session`.
    fn own_call(&mut self, session: &str, call: &str) {
        let name = format!("mcp__{SERVER}__{TOOL}");
        self.on(session, json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Send", "status": "pending",
            "name": name, "_meta": {"claudeCode": {"toolName": name}}}));
    }

    /// The agent asks `session`'s person whether it may make that call, and
    /// Brindle answers for them when it is the first time and the server is
    /// there.
    fn own_ask(&mut self, session: &str, call: &str) {
        if self.no_process() {
            return;
        }
        let id = format!("ask-{}", self.next());
        self.asked.insert(id.clone(), 0);
        self.feed(&line(json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
            "sessionId": session, "toolCall": {"toolCallId": call, "rawInput": {"files": ["/p/a"]}},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}})));
    }

    /// Whether no process is there to say anything.
    fn no_process(&self) -> bool {
        matches!(self.agent.s.phase, Phase::Restarting { .. } | Phase::Refused | Phase::Broken | Phase::Exited)
    }

    /// The files of a call of the tool were looked at, for one of the tokens
    /// given so far. They are shown exactly when it is the conversation's
    /// start's, the call is new, and one of them is there; and in one log.
    fn send(&mut self, rng: &mut XorShift) {
        let newest = self.tokens.len().saturating_sub(1 + rng.below(2));
        let at = if rng.below(4) == 0 { rng.below(self.tokens.len()) } else { newest };
        let Some(token) = self.tokens.get(at).cloned() else {
            return;
        };
        let now = self.agent.s.tools().named(&token) == Some(Which::Now);
        let call = rng.below(6) as u64;
        let told = self.agent.s.tools().now().and_then(|start| start.calls().told(call)).map(<[_]>::to_vec);
        let files: Vec<(SentFile, FileAnswer)> = (0..=rng.below(3))
            .map(|n| {
                let path = SentPath::new(&format!("/p/{n}-{}.png", "\"".repeat(rng.below(300))));
                if rng.below(3) == 0 {
                    (SentFile::new(path, SentState::NotShown { why: NotShown::Missing }), FileAnswer::NotFound)
                } else {
                    let answer = if rng.below(4) == 0 { FileAnswer::LinkTooLarge } else { FileAnswer::Shown };
                    (self.copied(rng, path), answer)
                }
            })
            .collect();
        let answers: Vec<FileAnswer> = files.iter().map(|(_, answer)| *answer).collect();
        let shows = now && told.is_none() && answers.iter().any(|answer| answer.is_shown());
        let out = self.step(Input::ToolSent(SentCall { token: &token, call, caption: Some("Done"), files }));
        let sent = |event: &Event| matches!(event, Event::Added { entry: Entry::Sent { .. }, .. });
        let main = out.events.iter().filter(|event| sent(event)).count();
        let apart = out.threads.iter().filter(|(_, event)| sent(event)).count();
        assert_eq!(main + apart, usize::from(shows), "shown once, or not at all");
        let want = if now { ToolAnswer::Told(told.unwrap_or(answers)) } else { ToolAnswer::Over };
        assert_eq!(out.tool, Some(want));
        self.cuts.shown += main;
        self.cuts.shown_apart += apart;
        self.cuts.refused += usize::from(!now);
    }

    /// A file that is there, with a copy in the session's store or without
    /// one (`agents-sent-files`).
    fn copied(&mut self, rng: &mut XorShift, path: SentPath) -> SentFile {
        let copy = match self.agent.s.sent_store_mut() {
            Some(store) if rng.below(4) > 0 => {
                let picture = Picture::new(ImageType::Png, 1 + rng.below(9_000) as u32, rng.below(9_000) as u32);
                SentCopy::Kept { store: store.name.clone(), id: store.take(1), picture }
            }
            Some(_) | None => SentCopy::NotKept { why: NotKept::ALL[rng.below(NotKept::ALL.len())] },
        };
        SentFile::new(path, SentState::There { original: Original { path: None, bytes: 1, modified: None }, copy })
    }

    /// An entry of a replayed send, in the main log or a subagent's.
    fn resend(&mut self, rng: &mut XorShift) {
        if self.no_process() {
            return;
        }
        let threads: Vec<Thread> = self.agent.s.children.all().map(|held| Thread::Child(held.thread)).collect();
        let thread = if rng.below(2) == 0 { Thread::Main } else { *threads.get(rng.below(8)).unwrap_or(&Thread::Main) };
        let open = self.open_requests();
        let before = sent_in(&self.agent.s, thread);
        let (_, out) = self.agent.s.replay_sent_for_test(thread, &["/p/a.png", "~/b.png"]);
        assert!(sent_in(&self.agent.s, thread) <= before + 1);
        self.took(out, open, false);
    }

    /// The files of an entry still to be looked at were, or of one that has
    /// gone since.
    fn look(&mut self, rng: &mut XorShift) {
        let left = self.agent.s.to_look_at();
        let Some(look) = left.get(rng.below(left.len())) else {
            return;
        };
        let files: Vec<SentFile> = look.paths.iter().map(|path| self.copied(rng, SentPath::new(path))).collect();
        let entry = if rng.below(4) == 0 { EntryId(look.entry.0 + 1) } else { look.entry };
        self.step(Input::ToolLooked(vec![crate::acp::reduce::EntryLooked { thread: look.thread, entry, files }]));
        let now = self.agent.s.to_look_at().len();
        assert_eq!(now + usize::from(entry == look.entry), left.len(), "its own entry, and no other");
        self.cuts.looked += left.len() - now;
    }

    /// The agent answers one of the requests it owes an answer, any way it
    /// may.
    fn answer(&mut self, rng: &mut XorShift) -> Output {
        let owed: Vec<(u64, bool, bool)> = self
            .agent
            .s
            .rpc
            .outgoing()
            .iter()
            .map(|(id, purpose)| {
                (*id, matches!(purpose, Purpose::NewSession), matches!(purpose, Purpose::Rewind { .. }))
            })
            .collect();
        if owed.is_empty() {
            return self.step(Input::Tick);
        }
        let (id, opens, rewinds) = owed[rng.below(owed.len())];
        let how = rng.below(12);
        if how == 0 {
            return self.feed(&auth_error(id, "log in"));
        }
        if how == 1 {
            return self.feed(&line(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "no"}})));
        }
        let answer = if opens {
            json!({"sessionId": format!("s{}", self.next())})
        } else if rewinds {
            json!({"rewound": how > 2, "reason": "busy"})
        } else {
            json!({"stopReason": if how == 2 { "cancelled" } else { "end_turn" }})
        };
        self.feed(&result(id, answer))
    }

    /// The person answers one of the requests open.
    fn choose(&mut self, rng: &mut XorShift) -> Output {
        let child = self.agent.s.rpc.children_waiting().first().map(|held| (held.thread, held.entry));
        let main = self.agent.s.rpc.waiting().iter().next().map(|(entry, waiting)| (*entry, waiting.ask));
        let command = match (child, main) {
            (Some((thread, entry)), _) if rng.below(2) == 0 => {
                Command::AnswerSubagent { thread, entry, option: Some("allow".into()) }
            }
            (_, Some((entry, Ask::Permission))) => Command::Answer { entry, option: Some("allow".into()) },
            (_, Some((entry, Ask::Question))) => Command::Reply {
                entry,
                reply: Reply::Submit { values: [("go".to_owned(), json!(true))].into_iter().collect() },
            },
            (_, None) => return self.step(Input::Tick),
        };
        let out = self.cmd(command);
        self.chosen += usize::from(out.reply == Some(Ok(())));
        out
    }

    /// A message of its own id, from the agent or thought.
    fn said(&mut self, text: &str, thought: bool) -> Output {
        let message = format!("m{}", self.next());
        let kind = if thought { "agent_thought_chunk" } else { "agent_message_chunk" };
        self.update(json!({"sessionUpdate": kind, "messageId": message,
            "content": {"type": "text", "text": text}}))
    }

    /// A user entry whose point allows a rewind.
    fn point(&self) -> Option<EntryId> {
        self.agent
            .s
            .transcript
            .entries()
            .rfind(|(_, entry)| entry.point().is_some_and(|point| point.uses.rewinds()))
            .map(|(id, _)| id)
    }

    /// The agent is started again where it can be, and greeted.
    fn restart(&mut self, closes: bool) {
        self.step(Input::Restart);
        if matches!(self.agent.s.phase, Phase::Restarting { .. }) {
            self.step(Input::Restart);
        }
        let out = self.agent.spawned();
        let id = sent(&out.stdin).first().and_then(|line| line["id"].as_u64());
        self.stored.saw(out);
        if let Some(id) = id {
            self.greet(id, closes);
        }
    }

    /// The subagent a large text or call goes to: mostly one of the last
    /// four, whose logs are short once all eight are there, so few bytes
    /// trim and cut them.
    fn filled(rng: &mut XorShift) -> String {
        format!("kid{}", if rng.below(4) == 0 { rng.below(4) } else { 4 + rng.below(4) })
    }

    /// One random step, named for a failure's report.
    fn random(&mut self, rng: &mut XorShift, closes: bool) -> &'static str {
        let call = format!("c{}", rng.below(4));
        let child = format!("kid{}", rng.below(8));
        match rng.below(60) {
            // Brindle's own tool.
            48..=50 => {
                let session = if rng.below(2) == 0 { self.session() } else { child };
                let call = format!("own-{}", self.next());
                self.own_call(&session, &call);
                if rng.below(2) == 0 {
                    self.own_ask(&session, &call);
                }
                if rng.below(3) > 0 {
                    self.send(rng);
                }
                if rng.below(2) == 0 {
                    let status = if rng.below(4) == 0 { "failed" } else { "completed" };
                    self.on(&session, json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": status}));
                }
                "a call of the tool"
            }
            51..=54 => {
                self.send(rng);
                "files sent"
            }
            55 | 56 => {
                if let Some(token) = self.tokens.last().cloned() {
                    self.step(Input::ToolSeen { token: &token });
                }
                "the server's word"
            }
            57 | 58 => {
                self.resend(rng);
                "files to look at again"
            }
            59 => {
                self.look(rng);
                "files looked at"
            }
            0..=2 => {
                self.prompt();
                "a prompt"
            }
            3..=8 => {
                self.answer(rng);
                "the agent's answer"
            }
            9 | 10 => {
                self.said("words", rng.below(4) == 0);
                "a message"
            }
            11 => {
                self.update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Run", "kind": "execute",
                    "status": "in_progress", "content": [{"type": "terminal", "terminalId": call}]}));
                "a tool call"
            }
            12 => {
                self.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                    "_meta": {"terminal_output_delta": {"terminal_id": call, "data": "out\u{1b}["}}}));
                "a tool's output"
            }
            13 | 14 => {
                let session = self.session();
                self.ask(&session, &call, false);
                "a permission request"
            }
            15 | 16 => {
                let session = self.session();
                self.ask(&session, &call, true);
                "a question"
            }
            17 => {
                self.update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child,
                    "name": "Kid", "task": "look"}));
                "a subagent"
            }
            18 | 19 => {
                if self.agent.s.children.thread(&child).is_some() {
                    self.on(&child, json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "ls",
                        "kind": "execute", "status": "pending"}));
                    self.ask(&child, &call, false);
                }
                "a subagent's request"
            }
            20 => {
                self.update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": child,
                    "state": "completed"}));
                "a subagent's end"
            }
            21 => {
                self.update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": call, "name": call,
                    "taskType": "shell", "canStop": true}));
                if rng.below(2) == 0 {
                    self.update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": call,
                        "state": "completed"}));
                }
                "a background task"
            }
            22 | 23 => {
                self.choose(rng);
                "the person's answer"
            }
            24 | 25 => {
                self.cmd(Command::Clear);
                "a clear"
            }
            38 | 39 => {
                let child = Self::filled(rng);
                if self.agent.s.children.thread(&child).is_some() {
                    self.on(&child, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("x{}", rng.below(3)),
                        "content": {"type": "text", "text": "x".repeat(rng.below(64 * 1024))}}));
                }
                "a subagent's long text"
            }
            40 | 41 => {
                let child = Self::filled(rng);
                if self.agent.s.children.thread(&child).is_some() {
                    self.on(&child,json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "\"".repeat(rng.below(9000)),
                        "kind": "edit", "status": "in_progress", "content": [
                            {"type": "diff", "path": "/w/a", "oldText": "o\n".repeat(rng.below(900)), "newText": "n\n"},
                            {"type": "content", "content": {"type": "text", "text": "x".repeat(rng.below(128 * 1024))}},
                            {"type": "terminal", "terminalId": format!("{child}t")}]}));
                }
                "a subagent's large call"
            }
            42 => {
                let nested = format!("kid{}", rng.below(8));
                if nested != child && self.agent.s.children.thread(&child).is_some() {
                    self.on(&child, json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": nested,
                        "name": "Nested", "task": "look"}));
                }
                "a nested subagent"
            }
            43 | 44 => {
                if self.agent.s.children.thread(&child).is_some() {
                    self.ask(&child, &call, false);
                }
                "a subagent's request alone"
            }
            45..=47 => {
                for n in 0..8 {
                    self.update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": format!("kid{n}"),
                        "name": "Kid", "task": "look"}));
                }
                "eight subagents"
            }
            26..=28 | 34..=37 => {
                if let Some(entry) = self.point() {
                    let req = self.next();
                    self.cmd(Command::Rewind { req, entry });
                }
                "a rewind"
            }
            29 => {
                let asked = self.asked.keys().last().cloned().unwrap_or_default();
                self.feed(&line(json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": asked}})));
                "a withdrawal"
            }
            30 => {
                self.cmd(Command::Cancel);
                "a stop"
            }
            31 => {
                self.cmd(Command::Login { method: "oauth-personal".into() });
                "a login"
            }
            32 => {
                if rng.below(3) == 0 {
                    self.step(Input::OutputLost);
                    // The rest of the line the loss cut, which is dropped.
                    self.feed(b"\n");
                    "lost output"
                } else {
                    self.step(Input::Exited { code: Some(1), stderr: b"" });
                    "an exit"
                }
            }
            _ => {
                if !matches!(self.agent.s.phase, Phase::Ready { .. }) {
                    self.restart(closes);
                }
                "a restart"
            }
        }
    }

    /// What the session writes now reads back as it is, whole and, when
    /// `chained`, as the holder's chain of records; each request is either
    /// open or answered once, and never once its process ended; nothing was
    /// allowed that the person didn't; and a client attached all along
    /// knows the subagents' requests that wait, whose records say so.
    fn check(&mut self, chained: bool) -> Result<(), String> {
        let session = &self.agent.s;
        let same = |read: Result<AgentSession, Unreadable>, how: &str| {
            let read = read.map_err(|why| format!("{how} doesn't read: {why:?}"))?;
            if read.transcript != session.transcript
                || read.rpc.waiting() != session.rpc.waiting()
                || read.rpc.children_waiting() != session.rpc.children_waiting()
                || read.anchors != session.anchors
                || read.phase != session.phase
                || read.tools() != session.tools()
                || read.own_calls != session.own_calls
                || read.to_look_at() != session.to_look_at()
                || read.sent_store() != session.sent_store()
                || read.sent_named() != session.sent_named()
            {
                return Err(format!("{how} reads as another session"));
            }
            Ok(())
        };
        same(decode(&encode(session).expect("it fits").bytes, self.agent.now), "the checkpoint")?;
        if chained {
            self.stored.append(session);
            same(decode(&self.stored.bytes, self.agent.now), "the chain")?;
        }
        // Before `check_children`, which says the same without the seed.
        if let Some((thread, state)) = blocked_apart(session) {
            return Err(format!("a subagent's record and its waiting requests differ: {thread} is {state:?}"));
        }
        check_children(session);
        // A copy that an entry names was numbered by this session's store,
        // so its next number never is one that is in use.
        let next = session.sent_store().map_or(0, |store| store.next);
        self.cuts.named += session.sent_named().len();
        if session.sent_named().iter().any(|id| id.0 == 0 || id.0 >= next) {
            return Err("a copy is named that the store didn't number".into());
        }
        if self.no_process() && !over(session) {
            return Err("a start outlives its process".into());
        }
        let mut attached = Transcript::new();
        for event in session.asks() {
            attached.apply(&event).expect("it folds");
        }
        let places = |copy: &Transcript| copy.asks().iter().map(|ask| (ask.thread, ask.entry)).collect::<Vec<_>>();
        let waiting: Vec<_> = session.rpc.children_waiting().iter().map(|held| (held.thread, held.entry)).collect();
        if places(&self.told) != waiting || places(&attached) != waiting {
            return Err("a client is told of other requests than wait".into());
        }
        let open: Vec<&str> = session
            .rpc
            .waiting()
            .values()
            .map(|waiting| &waiting.id)
            .chain(session.rpc.children_waiting().iter().map(|held| &held.id))
            .filter_map(|id| self.asked.get_key_value(id.to_value().as_str()?).map(|(id, _)| id.as_str()))
            .collect();
        for (id, answers) in &self.asked {
            let want = usize::from(!open.contains(&id.as_str()));
            if *answers != want {
                return Err(format!("{id} got {answers} answers, not {want}"));
            }
        }
        if self.answered_late > 0 {
            return Err(format!("{} requests of a process that ended were answered", self.answered_late));
        }
        if self.selected != self.chosen {
            return Err(format!("{} requests were allowed, the person allowed {}", self.selected, self.chosen));
        }
        Ok(())
    }
}

#[test]
fn whatever_cuts_the_log_the_next_checkpoint_reads_and_every_request_is_answered_once() {
    let mut total = Cuts::default();
    let mut failures: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for seed in 0..120u64 {
        let mut rng = XorShift(0x5eed_c075_0000_0001 ^ (seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let closes = rng.below(4) > 0;
        let mut run = Run::ready(closes);
        let mut done = Vec::new();
        for _ in 0..60 {
            done.push(run.random(&mut rng, closes));
            let chained = rng.below(4) == 0;
            if let Err(why) = run.check(chained) {
                let last = done[done.len().saturating_sub(6)..].join(", ");
                let kind = why.split(|c: char| c.is_ascii_digit()).next().unwrap_or_default().to_owned();
                failures.entry(kind).or_insert((0, format!("seed {seed}: {why} after {last}"))).0 += 1;
                break;
            }
        }
        total.clears += run.cuts.clears;
        total.rewinds += run.cuts.rewinds;
        total.settled += run.cuts.settled;
        total.child_trims += run.cuts.child_trims;
        total.child_cuts += run.cuts.child_cuts;
        total.asked += run.cuts.asked;
        total.ask_settled += run.cuts.ask_settled;
        total.past += run.cuts.past;
        total.shown += run.cuts.shown;
        total.shown_apart += run.cuts.shown_apart;
        total.refused += run.cuts.refused;
        total.looked += run.cuts.looked;
        total.named += run.cuts.named;
        total.allowed += run.cuts.allowed;
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(
        total.clears > 50 && total.rewinds > 30 && total.settled > 30,
        "the steps reach every cut: {total:?}"
    );
    assert!(
        total.child_trims > 20 && total.child_cuts > 20 && total.past > 50 && total.asked > 50 && total.ask_settled > 50,
        "and every cut of a subagent's log: {total:?}"
    );
    assert!(
        total.shown > 100 && total.shown_apart > 20 && total.refused > 50 && total.looked > 20 && total.allowed > 20 && total.named > 100,
        "and every way of a sent file: {total:?}"
    );
}

/// The trim, which takes 16 MiB, once, with everything it can leave
/// naming a trimmed entry: a rewind out, open requests, a subagent's
/// among them, an open output, and more message ids on one kept entry
/// than the entries left allow.
#[test]
fn a_trim_leaves_a_state_that_reads_whatever_was_open() {
    let mut run = Run::ready(true);
    let entry = run.point().expect("a point");
    assert_eq!(run.cmd(Command::Rewind { req: 1, entry }).reply, Some(Ok(())));
    for n in 0..300 {
        run.update(json!({"sessionUpdate": "tool_call", "toolCallId": format!("c{n}"), "title": "Run",
            "kind": "execute", "status": "in_progress", "content": [{"type": "terminal", "terminalId": "t"}]}));
    }
    run.ask("s0", "c1", false);
    run.ask("s0", "c1", true);
    run.update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"}));
    run.ask("kid", "c1", false);
    let text = "x".repeat(1024 * 1024);
    for n in 0..8 {
        run.said(&text, n % 2 == 0);
    }
    for _ in 0..200 {
        run.said("w", false);
    }
    run.check(true).expect("before the trim");
    for n in 0..10 {
        run.said(&text, n % 2 == 0);
    }
    assert_eq!(run.cuts.trims, 1);
    assert_eq!(run.agent.s.rpc.rewinding(), Some(entry));
    assert!(run.agent.s.transcript.entry(entry).is_none());
    assert!(run.agent.s.rpc.waiting().is_empty());
    assert_eq!(run.agent.s.rpc.children_waiting().len(), 1, "its own log isn't trimmed");
    run.check(true).expect("after the trim");
}
