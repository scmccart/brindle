//! The shared-process captures C1–C8 (OpenSpec change
//! `agents-shared-process`, "Capture requests") replayed through one
//! connection and a reducer per zone: the capture's `initialize` is the
//! connection's greeting, each `session/new`, `session/load` or
//! `session/resume` a member joining, its prompts, cancels and forks the
//! member's commands, a `session/close` of a member's conversation that
//! member leaving, and the agent's lines routed by the connection to the
//! member that owns each. A request the replay's reducer writes
//! differently (a continue it starts another way, a set or a prompt it
//! doesn't send) is skipped with its answer.

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::serde_json::{self, Value};
use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{Continuation, Conversation, Entry};

use super::harness::*;
use super::*;
use crate::acp::share::{Connection, Delivery, Greeting, Sharing, Slot, Target, target};

macro_rules! capture {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../../../tests/fixtures/acp/", $name, ".log")) as &[u8])
    };
}

const CAPTURES: [(&str, &[u8]); 42] = [
    capture!("antigravity-1.5.27-shared-cancel"),
    capture!("antigravity-1.5.27-shared-continue-here-resume-setup"),
    capture!("antigravity-1.5.27-shared-continue-here-resume"),
    capture!("antigravity-1.5.27-shared-continue-here-setup"),
    capture!("antigravity-1.5.27-shared-continue-here"),
    capture!("antigravity-1.5.27-shared-cwd"),
    capture!("antigravity-1.5.27-shared-fork-here-open"),
    capture!("antigravity-1.5.27-shared-fork-here"),
    capture!("antigravity-1.5.27-shared-ids"),
    capture!("antigravity-1.5.27-shared-overlap"),
    capture!("claude-agent-acp-0.117.1-shared-cancel"),
    capture!("claude-agent-acp-0.117.1-shared-close-busy"),
    capture!("claude-agent-acp-0.117.1-shared-continue-here-resume-setup"),
    capture!("claude-agent-acp-0.117.1-shared-continue-here-resume"),
    capture!("claude-agent-acp-0.117.1-shared-continue-here-setup"),
    capture!("claude-agent-acp-0.117.1-shared-continue-here"),
    capture!("claude-agent-acp-0.117.1-shared-cwd"),
    capture!("claude-agent-acp-0.117.1-shared-fork-here-open"),
    capture!("claude-agent-acp-0.117.1-shared-fork-here"),
    capture!("claude-agent-acp-0.117.1-shared-ids"),
    capture!("claude-agent-acp-0.117.1-shared-overlap"),
    capture!("claude-agent-acp-0.117.1-shared-permission"),
    capture!("codex-acp-2.14.0-shared-cancel"),
    capture!("codex-acp-2.14.0-shared-close-busy"),
    capture!("codex-acp-2.14.0-shared-continue-here-resume-setup"),
    capture!("codex-acp-2.14.0-shared-continue-here-resume"),
    capture!("codex-acp-2.14.0-shared-continue-here-setup"),
    capture!("codex-acp-2.14.0-shared-continue-here"),
    capture!("codex-acp-2.14.0-shared-cwd"),
    capture!("codex-acp-2.14.0-shared-fork-here-open"),
    capture!("codex-acp-2.14.0-shared-fork-here"),
    capture!("codex-acp-2.14.0-shared-ids"),
    capture!("codex-acp-2.14.0-shared-overlap"),
    capture!("codex-acp-2.14.0-shared-permission"),
    capture!("copilot-1.0.127-shared-cancel"),
    capture!("copilot-1.0.127-shared-continue-here-resume-setup"),
    capture!("copilot-1.0.127-shared-continue-here-resume"),
    capture!("copilot-1.0.127-shared-continue-here-setup"),
    capture!("copilot-1.0.127-shared-continue-here"),
    capture!("copilot-1.0.127-shared-cwd"),
    capture!("copilot-1.0.127-shared-ids"),
    capture!("copilot-1.0.127-shared-overlap"),
];

/// One zone on the process: its reducer, its slot, and the ACP sessions
/// the capture gave it.
struct Member {
    agent: Agent,
    slot: Slot,
    sessions: Vec<String>,
    /// The prompts the capture sent it that its reducer sent too.
    prompts: Vec<String>,
    /// It left the process.
    left: bool,
}

/// What a replay left: the members and the requests it skipped.
struct Replayed {
    members: Vec<Member>,
    skipped: Vec<String>,
}

fn message(line: &[u8]) -> Value {
    serde_json::from_slice(line).expect("a captured line")
}

/// The id of the request `method` `out` wrote, if it wrote one.
fn written(out: &Output, method: &str) -> Option<u64> {
    out.stdin
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|line| line["method"] == method)
        .and_then(|line| line["id"].as_u64())
}

/// The capture's agent text for each of its ACP sessions, in order.
fn agent_text(log: &[u8], session: &str) -> String {
    log.split(|b| *b == b'\n')
        .filter_map(|line| line.strip_suffix(b"\r").unwrap_or(line).strip_prefix(b"a>c\t"))
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|line| line["params"]["sessionId"] == session)
        .filter(|line| line["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
        .filter_map(|line| line["params"]["update"]["content"]["text"].as_str().map(str::to_owned))
        .collect()
}

struct Replay {
    connection: Connection,
    members: Vec<Member>,
    /// The capture's request ids and the ids the replay wrote for them.
    ours: Vec<(Value, u64)>,
    skipped: Vec<Value>,
    skipped_methods: Vec<String>,
    req: RequestId,
}

impl Replay {
    fn new() -> Self {
        Self {
            connection: Connection::new(Sharing::Shared),
            members: Vec::new(),
            ours: Vec::new(),
            skipped: Vec::new(),
            skipped_methods: Vec::new(),
            req: 100,
        }
    }

    /// Member `index`'s step: its room set first, as the shell sets it,
    /// and what it writes counted by the connection.
    fn step(&mut self, index: usize, input: Input<'_>) -> Output {
        let member = &mut self.members[index];
        member.agent.s.room = self.connection.room();
        let out = member.agent.step(input);
        self.connection.wrote(&out.stdin);
        assert!(
            !matches!(member.agent.s.phase(), Phase::Broken),
            "member {index} faulted: {:?}",
            member.agent.notices()
        );
        out
    }

    fn map(&mut self, captured: Value, method: &str, own: Option<u64>) {
        match own {
            Some(own) => self.ours.push((captured, own)),
            None => {
                self.skipped.push(captured);
                self.skipped_methods.push(method.to_owned());
            }
        }
    }

    /// The live member whose conversation is `session`.
    fn owner(&self, session: &str) -> Option<usize> {
        self.members.iter().position(|member| !member.left && member.sessions.iter().any(|own| own == session))
    }

    /// A zone joins the process to start `session` (a new conversation,
    /// or a continue of `continued`), the greeting already answered.
    fn join(&mut self, session: AgentSession, continued: Option<String>) -> usize {
        let index = self.members.len();
        let slot = self.connection.join(index as SessionId + 1).expect("a slot");
        let mut agent = Agent::new();
        agent.s = session;
        agent.s.join(slot);
        self.members.push(Member {
            agent,
            slot,
            sessions: continued.into_iter().collect(),
            prompts: Vec::new(),
            left: false,
        });
        let Greeting::Greeted(greeted) = self.connection.greeting().clone() else {
            panic!("a member joined before the greeting was answered: {:?}", self.connection.greeting());
        };
        self.step(index, Input::Joined { greeted: Ok(&greeted) });
        index
    }

    fn client(&mut self, sent: Value) {
        let id = sent["id"].clone();
        let params = &sent["params"];
        let Some(method) = sent["method"].as_str() else {
            // The client's answer to an agent's request: each member
            // answers its own.
            return;
        };
        self.req += 1;
        let cwd = || params["cwd"].as_str().expect("a cwd").to_owned();
        let session = params["sessionId"].as_str().map(str::to_owned);
        match method {
            "initialize" => {
                let line = self.connection.greet("0.3.0", false);
                let own = message(line.strip_suffix(b"\n").unwrap_or(&line))["id"].as_u64();
                self.map(id, method, own);
            }
            "session/new" => {
                let index = self.join(AgentSession::new(cwd(), "0.3.0".into(), PathStyle::Windows), None);
                let own = self.members[index].agent.last("session/new")["id"].as_u64();
                self.map(id, method, own);
            }
            // A zone continuing a conversation: a restart's continue for
            // a captured resume (resume preferred), a new zone's for a load
            // (load preferred), each as the greeting offers.
            "session/load" | "session/resume" => {
                let session = session.expect("a session");
                let conversation = Conversation {
                    id: session.clone(),
                    cwd: cwd(),
                    ..conversation_s1(Continuation::ResumeAndLoad)
                };
                let log = if method == "session/resume" { Log::Kept } else { Log::Fresh };
                let start = Start::Continue {
                    conversation,
                    log,
                    origin: ContinueOrigin::Named,
                };
                let starting = AgentSession::starting(start, cwd(), "0.3.0".into(), PathStyle::Windows);
                let index = self.join(starting, Some(session));
                let own = self.members[index].agent.sent.last().filter(|line| line["method"] == method).and_then(|line| line["id"].as_u64());
                self.map(id, method, own);
            }
            "session/prompt" => {
                let text = params["prompt"][0]["text"].as_str().expect("text").to_owned();
                let own = self.owner(&session.expect("a session")).and_then(|index| {
                    let out = self.step(index, Input::Command(Command::prompt(&text)));
                    let own = written(&out, method);
                    if own.is_some() {
                        self.members[index].prompts.push(text);
                    }
                    own
                });
                self.map(id, method, own);
            }
            "session/cancel" => {
                if let Some(index) = self.owner(&session.expect("a session")) {
                    self.step(index, Input::Command(Command::Cancel));
                }
            }
            "session/fork" => {
                let req = self.req;
                let own = self.owner(&session.expect("a session")).and_then(|index| {
                    let out = self.step(index, Input::Command(Command::Fork { req, entry: None }));
                    written(&out, method)
                });
                self.map(id, method, own);
            }
            "session/close" => {
                let session = session.expect("a session");
                match self.owner(&session) {
                    // A member's own conversation: the zone leaves, and the
                    // connection closes its session under slot 0.
                    Some(index) => {
                        let line = self.connection.close(&session);
                        let own = message(line.strip_suffix(b"\n").unwrap_or(&line))["id"].as_u64();
                        self.members[index].left = true;
                        let slot = self.members[index].slot;
                        self.connection.leave(slot);
                        self.map(id, method, own);
                    }
                    // A fork's: the forking member closes it on its own.
                    None => {
                        let own = self.members.iter().find_map(|member| {
                            member
                                .agent
                                .sent
                                .iter()
                                .rev()
                                .find(|line| line["method"] == "session/close" && line["params"]["sessionId"] == *session)
                                .and_then(|line| line["id"].as_u64())
                        });
                        self.map(id, method, own);
                    }
                }
            }
            // The replay sets no option: its answer is skipped.
            _ => self.map(id, method, None),
        }
    }

    fn agent(&mut self, line: &[u8]) {
        let mut bytes = line.to_vec();
        if let Ok(mut message) = serde_json::from_slice::<Value>(line)
            && message.get("method").is_none()
            && let Some(id) = message.get("id").cloned()
        {
            if self.skipped.contains(&id) {
                return;
            }
            if let Some((_, own)) = self.ours.iter().find(|(captured, _)| *captured == id) {
                message["id"] = Value::from(*own);
            }
            bytes = message.to_string().into_bytes();
        }
        // A new conversation's id, for the member that asked for it.
        let answered_new = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|message| Some((message["id"].as_u64()?, message["result"]["sessionId"].as_str()?.to_owned())));
        bytes.push(b'\n');
        for routed in self.connection.route(&bytes) {
            let live = self.members.iter().enumerate().filter(|(_, member)| !member.left);
            let to: Vec<usize> = match target(&routed.key, live.map(|(index, member)| (index, &member.agent.s))) {
                Target::Member(index) => vec![index],
                Target::Everyone => (0..self.members.len()).filter(|index| !self.members[*index].left).collect(),
                Target::Connection | Target::Nobody => Vec::new(),
            };
            for index in to {
                // Its `session/new`'s answer; a fork's names a conversation
                // that isn't the zone's.
                if let Some((id, session)) = &answered_new
                    && self.members[index].slot.holds(*id)
                    && self.members[index].sessions.is_empty()
                {
                    self.members[index].sessions.push(session.clone());
                }
                match &routed.delivery {
                    Delivery::Line(line) => {
                        let mut line = line.clone();
                        line.push(b'\n');
                        self.step(index, Input::Stdout(&line));
                    }
                    Delivery::TooLong { len, head } => {
                        self.step(index, Input::TooLong { len: *len, head: head.clone() });
                    }
                }
                if matches!(routed.key, crate::acp::share::RouteKey::Session(_)) {
                    let slot = self.members[index].slot;
                    self.connection.updated(slot);
                }
            }
        }
    }
}

fn replay(log: &[u8]) -> Replayed {
    let mut replay = Replay::new();
    for line in log.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(sent) = line.strip_prefix(b"c>a\t") {
            replay.client(message(sent));
        } else if let Some(from_agent) = line.strip_prefix(b"a>c\t") {
            replay.agent(from_agent);
        }
    }
    Replayed {
        members: replay.members,
        skipped: replay.skipped_methods,
    }
}

/// Every capture replays with no fault, and each member's log holds only
/// its own conversation: its user entries are the prompts it sent, and
/// its agent text came from its own sessions.
#[test]
fn every_shared_capture_replays_each_zone_with_only_its_own_entries() {
    for (name, log) in CAPTURES {
        let replayed = replay(log);
        assert!(!replayed.members.is_empty(), "{name}: no zone joined");
        for (index, member) in replayed.members.iter().enumerate() {
            let users: Vec<String> = member
                .agent
                .s
                .transcript
                .entries()
                .filter_map(|(_, entry)| match entry {
                    Entry::User { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect();
            let replayed_prompts: Vec<&String> =
                users.iter().filter(|text| member.prompts.contains(text)).collect();
            assert_eq!(replayed_prompts.len(), member.prompts.len(), "{name}: member {index}'s prompts {users:?}");
            let own: String = member.sessions.iter().map(|session| agent_text(log, session)).collect();
            let others: Vec<String> = replayed
                .members
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .flat_map(|(_, other)| other.sessions.iter().map(|session| agent_text(log, session)))
                .collect();
            for (_, entry) in member.agent.s.transcript.entries() {
                if let Entry::Agent { text, .. } = entry {
                    let text = text.trim();
                    if text.is_empty() || own.contains(text) {
                        continue;
                    }
                    assert!(
                        !others.iter().any(|other| other.contains(text)),
                        "{name}: member {index} holds another zone's text {text:?}"
                    );
                }
            }
        }
        // A zone continuing a conversation, or a fork, on a process another
        // zone uses (C4, C7) is ready there; Copilot's resume is C7's
        // refusal, which the replay never sends.
        let continued = name.ends_with("-continue-here")
            || name.ends_with("-fork-here")
            || name.ends_with("-fork-here-open")
            || (name.ends_with("-continue-here-resume") && !name.starts_with("copilot-"));
        if continued {
            let last = replayed.members.last().expect("a member");
            assert_eq!(replayed.members.len(), 2, "{name}");
            assert!(
                matches!(last.agent.s.phase(), Phase::Ready { .. }),
                "{name}: {:?} {:?} {:?}",
                last.agent.s.phase(),
                last.agent.sent_methods(),
                replayed.skipped
            );
            assert!(!last.prompts.is_empty(), "{name}: a prompt in the continued conversation");
        }
        // Two zones of one process each opened their own conversation.
        let overlapping = name.ends_with("-overlap") || name.ends_with("-cancel") || name.ends_with("-permission");
        if overlapping {
            assert_eq!(replayed.members.len(), 2, "{name}");
            for member in &replayed.members {
                assert!(
                    matches!(member.agent.s.phase(), Phase::Ready { .. }),
                    "{name}: {:?} {:?}",
                    member.agent.s.phase(),
                    replayed.skipped
                );
                assert!(!member.prompts.is_empty(), "{name}: a prompt sent");
                let spoke = member.sessions.iter().any(|session| !agent_text(log, session).is_empty());
                let said = member.agent.s.transcript.entries().any(|(_, entry)| matches!(entry, Entry::Agent { .. }));
                assert_eq!(said, spoke, "{name}: the agent's text for the zone is in its own log");
            }
        }
    }
}

/// Copilot offers no `session/resume` (capture C7): a zone continuing a
/// conversation on its process sends `session/load`, never the resume it
/// would refuse, and the conversation goes on there.
#[test]
fn a_copilot_continue_sends_session_load_never_session_resume() {
    for (name, log) in CAPTURES.iter().filter(|(name, _)| name.starts_with("copilot-")) {
        let replayed = replay(log);
        for member in &replayed.members {
            assert!(!member.agent.sent_methods().contains(&"session/resume"), "{name}");
        }
    }
    for name in ["copilot-1.0.127-shared-continue-here", "copilot-1.0.127-shared-continue-here-resume"] {
        let log = CAPTURES.iter().find(|(own, _)| *own == name).map(|(_, log)| *log).expect("a capture");
        let replayed = replay(log);
        assert_eq!(replayed.members.len(), 2, "{name}");
        let continuing = &replayed.members[1];
        assert!(continuing.agent.sent_methods().contains(&"session/load"), "{name}: {:?}", continuing.agent.sent_methods());
    }
    // Where the capture loaded, the load's answer continues the zone.
    let log = CAPTURES
        .iter()
        .find(|(own, _)| *own == "copilot-1.0.127-shared-continue-here")
        .map(|(_, log)| *log)
        .expect("a capture");
    let replayed = replay(log);
    assert!(matches!(replayed.members[1].agent.s.phase(), Phase::Ready { .. }), "{:?}", replayed.members[1].agent.s.phase());
}

/// A zone that closes while the other works (C8) leaves: the connection
/// closes its session, and the agent's later lines for it reach no one,
/// while the other zone's turn ends in its own log.
#[test]
fn a_zone_closed_mid_turn_leaves_and_the_other_zone_goes_on() {
    for name in ["claude-agent-acp-0.117.1-shared-close-busy", "codex-acp-2.14.0-shared-close-busy"] {
        let log = CAPTURES.iter().find(|(own, _)| *own == name).map(|(_, log)| *log).expect("a capture");
        let replayed = replay(log);
        assert!(replayed.members[0].left, "{name}");
        assert!(!replayed.members[1].left, "{name}");
        assert!(matches!(replayed.members[1].agent.s.phase(), Phase::Ready { .. }), "{name}");
    }
}
