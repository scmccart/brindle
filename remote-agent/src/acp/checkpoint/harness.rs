use brindle_remote_protocol::serde_json::{self, Value, json};
use brindle_transcript::{AgentState, Entry, NoticeLevel, ThreadId};

use crate::acp::reduce::{Command, Input, Output, Phase, step};
use crate::acp::share::Greeter;

use super::adopt::Adopted;
use super::*;
use brindle_term_core::shell_integration::PathStyle;

/// A fixed-seed xorshift, so the fuzz run is the same every time.
pub(super) struct XorShift(pub(super) u64);

impl XorShift {
    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(super) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

pub(super) fn line(value: Value) -> Vec<u8> {
    let mut line = value.to_string().into_bytes();
    line.push(b'\n');
    line
}

pub(super) fn result(id: u64, result: Value) -> Vec<u8> {
    line(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub(super) fn update(update: Value) -> Vec<u8> {
    line(json!({"jsonrpc": "2.0", "method": "session/update",
                "params": {"sessionId": "s1", "update": update}}))
}

pub(super) fn chunk(text: &str) -> Vec<u8> {
    update(json!({"sessionUpdate": "agent_message_chunk",
                  "content": {"type": "text", "text": text}}))
}

pub(super) fn permission(id: Value) -> Vec<u8> {
    line(
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
        "params": {"sessionId": "s1", "toolCall": {"toolCallId": "c1"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}}),
    )
}

/// A form of one boolean field, `elicitation/create` with request id `id`.
pub(super) fn question(id: Value) -> Vec<u8> {
    line(
        json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create",
        "params": {"sessionId": "s1", "mode": "form", "message": "Go on?",
            "requestedSchema": {"type": "object", "properties": {"go": {"type": "boolean"}}}}}),
    )
}

/// The JSON lines in `stdin`.
pub(super) fn sent(stdin: &[u8]) -> Vec<Value> {
    stdin
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).expect("a JSON line"))
        .collect()
}

pub(super) struct Agent {
    pub(super) s: AgentSession,
    pub(super) now: Instant,
    /// The connection standing in for the core's while it greets the
    /// agent (`agents-shared-process`, decision 4).
    greeting: Option<Greeter>,
}

impl Agent {
    pub(super) fn new() -> Self {
        Self {
            s: AgentSession::new("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix),
            now: Instant::now(),
            greeting: None,
        }
    }

    /// An agent session `s` under test.
    pub(super) fn with(s: AgentSession, now: Instant) -> Self {
        Self { s, now, greeting: None }
    }

    /// The holder's `SPAWNED`, as the core's connection takes it: a session
    /// waiting for its process has it greeted under the session's next id
    /// (`initialize` returned as the output's stdin). Nothing for a session
    /// not waiting.
    pub(super) fn spawned(&mut self) -> Output {
        let Some((greeter, line)) = Greeter::spawned(&mut self.s) else {
            return Output::default();
        };
        self.greeting = Some(greeter);
        Output {
            stdin: line,
            ..Output::default()
        }
    }

    /// Spawned, `initialize` (id 1, offering load and resume) and
    /// `session/new` (id 2) answered.
    pub(super) fn ready() -> Self {
        Self::ready_with(json!({}))
    }

    /// [`Self::ready`] with an agent that takes a message into its running
    /// turn (`agents-prompt-ghost-text-send-now`).
    pub(super) fn steerable() -> Self {
        Self::ready_with(json!({"steering": {"supported": true}}))
    }

    fn ready_with(meta: Value) -> Self {
        let mut agent = Self::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
            "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}},
            "agentInfo": {"name": "fake", "version": "1.0"}, "_meta": meta}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(
            agent.s.phase,
            Phase::Ready {
                session: "s1".into()
            }
        );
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
        let out = step(&mut self.s, input, self.now);
        let Some(greeter) = self.greeting.take_if(|_| settled) else {
            return out;
        };
        let Some(greeted) = greeter.joined() else {
            return out;
        };
        out.then(step(&mut self.s, Input::Joined { greeted }, self.now))
    }

    pub(super) fn feed(&mut self, bytes: &[u8]) -> Output {
        self.step(Input::Stdout(bytes))
    }

    pub(super) fn prompt(&mut self, text: &str) -> Output {
        self.step(Input::Command(Command::prompt(text)))
    }

    /// Mid-turn (prompt 3 out) with a tool call, a waiting permission
    /// request (id `"p1"`, a string), a prompt waiting in the slot, a
    /// chunk run and half a line in progress.
    pub(super) fn busy() -> Self {
        let mut agent = Self::ready();
        assert_eq!(agent.prompt("first").reply, Some(Ok(())));
        agent.feed(&chunk("Working on "));
        agent.feed(&chunk("it"));
        agent.feed(&update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Write", "kind": "edit", "status": "pending"}),
        ));
        agent.feed(&permission(json!("p1")));
        assert_eq!(agent.prompt("second").reply, Some(Ok(())));
        agent.feed(b"{\"jsonrpc\":\"2.0\",\"method\":\"session/up");
        agent
    }

    pub(super) fn round_trip(&self) -> AgentSession {
        let bytes = encode(&self.s).expect("it fits").bytes;
        decode(&bytes, self.now).expect("it reads")
    }
}

pub(super) fn entries(session: &AgentSession) -> Vec<Entry> {
    session
        .transcript
        .entries()
        .map(|(_, e)| e.clone())
        .collect()
}

/// Spawned and `initialize` (id 1, offering both ways to continue and
/// two login methods) answered; `session/new` (id 2) is out.
pub(super) fn creating() -> Agent {
    let mut agent = Agent::new();
    agent.spawned();
    agent.feed(&result(
        1,
        json!({"protocolVersion": 1,
        "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}},
        "agentInfo": {"name": "fake", "version": "1.0"},
        "authMethods": auth_methods()}),
    ));
    agent
}

pub(super) fn auth_error(id: u64, message: &str) -> Vec<u8> {
    line(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": message}}))
}

pub(super) fn login_cmd(agent: &mut Agent, method: &str) -> Output {
    agent.step(Input::Command(Command::Login {
        method: method.into(),
    }))
}

/// A checkpoint of one base record holding `state` and the line bytes
/// `partial`: a state edited by hand.
pub(super) fn rebuild(state: &Value, partial: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&FORMAT.to_be_bytes());
    out.extend_from_slice(&record(BASE, 0, state, partial));
    out
}

/// A record of `kind`, numbered `seq`, of the state `state` and the line
/// bytes `partial`.
pub(super) fn record(kind: u8, seq: u32, state: &Value, partial: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    push_record(
        &mut out,
        kind,
        seq,
        |out| serde_json::to_writer(out, state).map_err(std::io::Error::from),
        partial,
        MAX_CHECKPOINT_LEN,
    )
    .expect("it fits");
    out
}

/// A checkpoint's base record's state and line bytes.
pub(super) fn state_of(bytes: &[u8]) -> (Value, Vec<u8>) {
    assert_eq!(&bytes[4..6], &FORMAT.to_be_bytes());
    let mut rest = &bytes[PREFIX_LEN..];
    let base = next_record(&mut rest).expect("a record").expect("a base");
    assert_eq!(base.kind, BASE);
    let state = serde_json::from_slice(base.state).expect("JSON");
    (state, base.partial.to_vec())
}

/// Each record of a checkpoint: its kind, its state and its line bytes.
pub(super) fn records(bytes: &[u8]) -> Vec<(u8, Value, Vec<u8>)> {
    let mut rest = &bytes[PREFIX_LEN..];
    let mut out = Vec::new();
    while let Some(record) = next_record(&mut rest).expect("a record") {
        let state = serde_json::from_slice(record.state).expect("JSON");
        out.push((record.kind, state, record.partial.to_vec()));
    }
    out
}

/// The one record `bytes` hold (a segment as appended): its state and its
/// line bytes.
pub(super) fn record_at(mut bytes: &[u8]) -> (Value, Vec<u8>) {
    let record = next_record(&mut bytes).expect("a record").expect("one");
    assert!(bytes.is_empty(), "one record");
    let state = serde_json::from_slice(record.state).expect("JSON");
    (state, record.partial.to_vec())
}

/// A checkpoint of the header and `records`.
pub(super) fn chain(records: &[(u8, Value, Vec<u8>)]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&FORMAT.to_be_bytes());
    for (seq, (kind, state, partial)) in records.iter().enumerate() {
        out.extend_from_slice(&record(*kind, seq as u32, state, partial));
    }
    out
}

pub(super) fn assert_not_restored(adopted: &Adopted) {
    let session = &adopted.session;
    assert_eq!(session.phase, Phase::Broken);
    assert_eq!(
        *session.transcript.agent(),
        AgentState::Failed {
            message: NOT_RESTORED.into()
        }
    );
    let entries = entries(session);
    assert!(
        matches!(entries.as_slice(), [Entry::Notice { level: NoticeLevel::Error, text, .. }]
            if text.starts_with("the conversation could not be restored: ")),
        "{entries:?}"
    );
    assert_eq!(adopted.output, Output::default());
}

/// A stored checkpoint the core appends to, as the holder keeps it, and
/// what its last record holds, as the core keeps it beside.
pub(super) struct Stored {
    pub(super) bytes: Vec<u8>,
    pub(super) seq: u32,
    pub(super) unsaved: Vec<Event>,
    /// The subagents' events since the last record, as the core keeps
    /// them (`agents-air-background-work`, decision 14).
    pub(super) threads: Vec<(ThreadId, Event)>,
    pub(super) written: Written,
    /// The partial line's bytes the segments since the base say they wrote
    /// ([`Segment::line`]).
    pub(super) line_reported: u64,
}

impl Stored {
    pub(super) fn whole(session: &AgentSession) -> Self {
        let Encoded { bytes, written } = encode(session).expect("it fits");
        Self {
            bytes,
            seq: 0,
            unsaved: Vec::new(),
            threads: Vec::new(),
            written,
            line_reported: 0,
        }
    }

    /// Notes what a step applied, as the core keeps `unsaved`.
    pub(super) fn saw(&mut self, out: Output) -> Output {
        self.unsaved.extend(out.events.iter().cloned());
        self.threads.extend(out.threads.iter().cloned());
        out
    }

    /// Appends a segment of `session` and returns what it wrote of the
    /// partial line, checked against the line bytes its record carries.
    pub(super) fn append(&mut self, session: &AgentSession) -> LineWritten {
        self.seq += 1;
        let unsaved = std::mem::take(&mut self.unsaved);
        let threads = std::mem::take(&mut self.threads);
        let segment = encode_segment(session, unsaved, threads, self.seq, &self.written).expect("it fits");
        let (_, carried) = record_at(&segment.bytes);
        let reported = match segment.line {
            LineWritten::None => 0,
            LineWritten::Whole { len } => len,
            LineWritten::Continued { added } => added,
        };
        assert_eq!(reported, carried.len() as u64, "{:?} for {} line bytes", segment.line, carried.len());
        self.line_reported += reported;
        self.bytes.extend_from_slice(&segment.bytes);
        self.written.apply(segment.changes);
        segment.line
    }

    pub(super) fn decode(&self, now: Instant) -> AgentSession {
        decode(&self.bytes, now).expect("it reads")
    }
}

pub(super) fn auth_methods() -> Value {
    json!([{"id": "oauth-personal", "name": "Log in with Google"},
           {"id": "cli", "name": "CLI", "type": "terminal", "args": ["--login"], "env": {"A": "1"}}])
}
