//! A shared agent process's connection checkpoint (OpenSpec change
//! `agents-shared-process`, decision 14): what the core stores in the
//! process's holder entry so the next core rebuilds its
//! [`Connection`](crate::acp::share::Connection). Format 1: a header, a
//! base record ([`encode`], `CHECKPOINT_BEGIN`), and the segment records
//! appended after it ([`encode_segment`], `CHECKPOINT_APPEND`).
//!
//! | bytes | what |
//! | --- | --- |
//! | 4 | [`MAGIC`], `BACN` |
//! | 2 | the format, big-endian: [`FORMAT`] (1) |
//! | then, for each record, the base first: | |
//! | 4 | the JSON state's length in bytes, big-endian |
//! | that many | the JSON state: one object |
//! | 4 | the partial line's bytes in this record, big-endian |
//! | that many | those bytes |
//!
//! The state holds the process's sharing (`"shared"` or `"alone"`), its
//! greeting (`unsent`; `sent` with its id; `greeted` with the ACP version
//! and the answer as it came, which [`decode`] reads again; `failed` with
//! its words), the next id under slot 0 and the next slot handed out (the
//! members' own slots are their records', so the slots aren't repeated
//! here), the forks remembered oldest first, the bytes written to the
//! process and those shown read, whether it is retired, `base`, the
//! absolute stdout offset of the tail's first byte, and `lines`, the line
//! in progress as a member's checkpoint writes its own (which partial it
//! is, an over-long line's length and scan, and `covers`).
//!
//! **The partial line** (decision 14, amended overnight on 2026-12-15): a
//! checkpoint whose `base` is the connection's offset holds the line in
//! progress, its collected bytes after the state, so the tail the holder
//! keeps can drop them and a line longer than that tail survives a core
//! kill. One whose `base` is earlier, a line's end, holds none: the tail
//! from `base` has the line's bytes.
//!
//! **Segments** (OpenSpec change `agents-checkpoint-partial-line`): each
//! segment holds the connection's state whole, which is small, and the
//! line's bytes as a delta, as an agent session's segment does: when the
//! line held is the one the stored records hold (it starts at the same
//! offset) and grown, the state's `lines.from` says how many of its bytes
//! are stored already, and only the bytes past them follow; otherwise
//! `from` is left out and the bytes are the line whole (none when the
//! record holds no line). [`HeldLine`] is what the core keeps of the
//! stored records to tell, and [`Segment::line`] says what a segment wrote
//! ([`LineWritten`]), so the core counts the line beside the base. So a
//! long line's bytes are sent to the holder once, not again at each
//! checkpoint. [`decode`] takes the last record's state and joins the line's
//! bytes; a delta that doesn't continue the bytes before it is
//! [`Unreadable::PartialGap`].
//!
//! A whole one is at most [`CONNECTION_CHECKPOINT`] bytes, far under what a
//! holder stores (a `const` assertion in `acp::limits`), and so is each
//! segment on its own; the core keeps a base and its segments within what a
//! holder stores. Reading one never panics (`railway R5`): bytes that
//! aren't one, another format, or a state that doesn't hold together are
//! [`Unreadable`].
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_remote_protocol::serde_json::{self, Map, Value, json};

use super::LineWritten;
use super::format::{TooLarge, Unreadable};
use super::state::{lines_value, restore_lines};
use crate::acp::dialect::{Dialect, Unsupported};
use crate::acp::limits::CONNECTION_CHECKPOINT;
use crate::acp::lines::{Lines, Partial};
use crate::acp::share::{Connection, Fork, Greeted, Greeting, MAX_FORKS, MAX_SLOTS, Sharing, Slot};

/// The four bytes a connection checkpoint starts with.
pub const MAGIC: [u8; 4] = *b"BACN";

/// The format [`encode`] writes and the only one [`decode`] reads.
pub const FORMAT: u16 = 1;

/// The magic and the format.
const PREFIX_LEN: usize = 4 + 2;

/// What the stored records hold of the connection's line in progress: the
/// stdout offset it starts at, and how many of its bytes. The core keeps
/// it beside what the holder stores, and the next segment is written
/// against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldLine {
    start: u64,
    len: u64,
}

/// A whole connection checkpoint, and what it leaves for the next segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub held: Option<HeldLine>,
}

/// One segment record, what the stored records hold of the line once it is
/// appended, and what it wrote of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub bytes: Vec<u8>,
    pub held: Option<HeldLine>,
    pub line: LineWritten,
}

/// The line in progress a record of `connection` at `base` holds, and its
/// collected bytes: at the connection's offset, the line it collects.
fn held_line(connection: &Connection, base: u64) -> Option<(HeldLine, &[u8])> {
    if base < connection.offset() {
        return None;
    }
    match connection.lines().partial() {
        Partial::Collecting(bytes) => Some((
            HeldLine {
                start: connection.line_start(),
                len: bytes.len() as u64,
            },
            bytes.as_slice(),
        )),
        Partial::TooLong { .. } | Partial::Resyncing { .. } => None,
    }
}

/// `connection` at stdout offset `base`, where the tail the holder keeps
/// starts, as a header and a base record, or how long it would be past
/// [`CONNECTION_CHECKPOINT`]. At the connection's offset the line in
/// progress is stored with it; `base` earlier is a line's end at or before
/// that line's start, and the tail holds the line.
pub fn encode(connection: &Connection, base: u64) -> Result<Encoded, TooLarge> {
    let held = held_line(connection, base);
    let partial = held.map_or(&[][..], |(_, bytes)| bytes);
    let state = state(connection, base, 0)?;
    let len = PREFIX_LEN + RECORD_HEADER + state.len() + partial.len();
    if len > CONNECTION_CHECKPOINT {
        return Err(TooLarge { len: len as u64 });
    }
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT.to_be_bytes());
    push_record(&mut out, &state, partial)?;
    Ok(Encoded {
        bytes: out,
        held: held.map(|(held, _)| held),
    })
}

/// `connection` at `base` as one segment record, to append to stored
/// records that hold `last` of its line: the state whole, and the line's
/// bytes past those stored when it is the same line grown, else whole.
/// Refused past [`CONNECTION_CHECKPOINT`] on its own; whether it fits
/// beside what is stored is the core's to judge.
pub fn encode_segment(connection: &Connection, base: u64, last: Option<HeldLine>) -> Result<Segment, TooLarge> {
    let held = held_line(connection, base);
    let from = match (held, last) {
        (Some((now, _)), Some(last)) if now.start == last.start && now.len >= last.len => last.len,
        (Some(_) | None, _) => 0,
    };
    let partial = held.map_or(&[][..], |(_, bytes)| bytes);
    let delta = partial.get(from as usize..).unwrap_or_default();
    let state = state(connection, base, from)?;
    let len = RECORD_HEADER + state.len() + delta.len();
    if len > CONNECTION_CHECKPOINT {
        return Err(TooLarge { len: len as u64 });
    }
    let mut out = Vec::with_capacity(len);
    push_record(&mut out, &state, delta)?;
    let line = match held {
        None => LineWritten::None,
        Some((now, _)) if from == 0 => LineWritten::Whole { len: now.len },
        Some((now, _)) => LineWritten::Continued {
            added: now.len.saturating_sub(from),
        },
    };
    Ok(Segment {
        bytes: out,
        held: held.map(|(held, _)| held),
        line,
    })
}

/// A record's two length fields.
const RECORD_HEADER: usize = 4 + 4;

/// Appends a record: the state's length, the state, the line bytes'
/// length, the bytes.
fn push_record(out: &mut Vec<u8>, state: &[u8], bytes: &[u8]) -> Result<(), TooLarge> {
    let too_large = || TooLarge {
        len: (RECORD_HEADER + state.len() + bytes.len()) as u64,
    };
    let state_len = u32::try_from(state.len()).map_err(|_| too_large())?;
    let bytes_len = u32::try_from(bytes.len()).map_err(|_| too_large())?;
    out.extend_from_slice(&state_len.to_be_bytes());
    out.extend_from_slice(state);
    out.extend_from_slice(&bytes_len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

/// The JSON state of `connection` at `base`; `from` > 0 is how many of
/// the line's bytes the stored records hold already.
fn state(connection: &Connection, base: u64, from: u64) -> Result<Vec<u8>, TooLarge> {
    let fresh = Lines::new();
    let lines = if base >= connection.offset() { connection.lines() } else { &fresh };
    let mut lines = lines_value(lines);
    if from > 0
        && let Some(object) = lines.as_object_mut()
    {
        object.insert("from".into(), from.into());
    }
    let greeting = match connection.greeting() {
        Greeting::Unsent => json!({"state": "unsent"}),
        Greeting::Sent { id } => json!({"state": "sent", "id": id}),
        Greeting::Greeted(greeted) => {
            json!({"state": "greeted", "acp": greeted.dialect.version(), "answer": greeted.answer()})
        }
        Greeting::Failed { message } => json!({"state": "failed", "message": message}),
    };
    let forks: Vec<Value> = connection.forks().map(|fork| json!([fork.conversation, fork.cwd])).collect();
    let state = json!({
        "sharing": match connection.sharing() {
            Sharing::Shared => "shared",
            Sharing::Alone => "alone",
        },
        "greeting": greeting,
        "next_id": connection.next_id(),
        "next_slot": connection.next_slot(),
        "forks": forks,
        "written": connection.written(),
        "confirmed": connection.confirmed(),
        "retired": connection.retired(),
        "base": base,
        "lines": lines,
    });
    // Writing a `Value` into a `Vec` fails only for a non-string map key,
    // which `json!` never makes.
    serde_json::to_vec(&state).map_err(|_| TooLarge { len: u64::MAX })
}

/// The next record of `rest`, its state parsed, and its line bytes.
fn next_record<'a>(rest: &mut &'a [u8]) -> Result<(Map<String, Value>, &'a [u8]), Unreadable> {
    let length = |bytes: &'a [u8]| -> Result<(usize, &'a [u8]), Unreadable> {
        let (len, after) = bytes.split_first_chunk::<4>().ok_or(Unreadable::Truncated)?;
        let len = usize::try_from(u32::from_be_bytes(*len)).map_err(|_| Unreadable::Truncated)?;
        if after.len() < len {
            return Err(Unreadable::Truncated);
        }
        Ok((len, after))
    };
    let (state_len, after) = length(rest)?;
    let (state, after) = after.split_at(state_len);
    let (line_len, after) = length(after)?;
    let (line, after) = after.split_at(line_len);
    *rest = after;
    let state: Value = serde_json::from_slice(state).map_err(|error| Unreadable::NotJson {
        error: error.to_string(),
    })?;
    let Value::Object(state) = state else {
        return Err(Unreadable::NotJson {
            error: "not an object".to_owned(),
        });
    };
    Ok((state, line))
}

/// The connection `bytes` hold, at the stdout offset the last record's
/// `base` names, or why they don't read.
pub fn decode(bytes: &[u8]) -> Result<Connection, Unreadable> {
    if bytes.len() < PREFIX_LEN {
        return Err(Unreadable::Short { len: bytes.len() });
    }
    if bytes[..4] != MAGIC {
        return Err(Unreadable::NotACheckpoint);
    }
    let format = u16::from_be_bytes([bytes[4], bytes[5]]);
    if format != FORMAT {
        return Err(Unreadable::Format { format });
    }
    let mut rest = &bytes[PREFIX_LEN..];
    // The base, then each segment: the last state wins, and the line's
    // bytes are joined, a record without `from` starting them again.
    let (mut state, mut line) = next_record(&mut rest)?;
    let mut partial = Vec::new();
    loop {
        let from = match state.get("lines").and_then(|lines| lines.get("from")) {
            None => None,
            Some(from) => Some(from.as_u64().ok_or(Unreadable::Field { name: "lines" })?),
        };
        match from {
            None => partial.clear(),
            Some(from) if from == partial.len() as u64 => {}
            Some(from) => {
                return Err(Unreadable::PartialGap {
                    from,
                    held: partial.len() as u64,
                });
            }
        }
        partial.extend_from_slice(line);
        if rest.is_empty() {
            break;
        }
        let (next, line_next) = next_record(&mut rest)?;
        state = next;
        line = line_next;
    }
    let sharing = match state.get("sharing").and_then(Value::as_str) {
        Some("shared") => Sharing::Shared,
        Some("alone") => Sharing::Alone,
        Some(_) | None => return Err(Unreadable::Field { name: "sharing" }),
    };
    let greeting = restore_greeting(state.get("greeting"))?;
    let next_id = number(&state, "next_id")?;
    if !Slot::CONNECTION.holds(next_id) {
        return Err(Unreadable::Field { name: "next_id" });
    }
    let next_slot = u32::try_from(number(&state, "next_slot")?)
        .ok()
        .filter(|slot| (1..=MAX_SLOTS).contains(slot))
        .ok_or(Unreadable::Field { name: "next_slot" })?;
    let forks = restore_forks(state.get("forks"))?;
    let written = number(&state, "written")?;
    let confirmed = number(&state, "confirmed")?;
    if confirmed > written {
        return Err(Unreadable::Field { name: "confirmed" });
    }
    let retired = state
        .get("retired")
        .and_then(Value::as_bool)
        .ok_or(Unreadable::Field { name: "retired" })?;
    let base = number(&state, "base")?;
    let Some(Value::Object(lines)) = state.get("lines") else {
        return Err(Unreadable::Field { name: "lines" });
    };
    let lines = restore_lines(lines, &partial)?;
    // The line in progress ends at `base`, so it can't start before 0.
    if lines.held() > base {
        return Err(Unreadable::Field { name: "lines" });
    }
    let mut connection =
        Connection::from_parts(sharing, greeting, next_id, next_slot, VecDeque::new(), written, confirmed, retired, base);
    connection.restore_lines(lines);
    for fork in forks {
        connection.record_fork(&fork.conversation, &fork.cwd);
    }
    if connection.forks().count() != forks_len(state.get("forks")) {
        return Err(Unreadable::Field { name: "forks" });
    }
    Ok(connection)
}

fn number(state: &Map<String, Value>, name: &'static str) -> Result<u64, Unreadable> {
    state.get(name).and_then(Value::as_u64).ok_or(Unreadable::Field { name })
}

fn restore_greeting(value: Option<&Value>) -> Result<Greeting, Unreadable> {
    let bad = Unreadable::Field { name: "greeting" };
    let Some(Value::Object(greeting)) = value else {
        return Err(bad);
    };
    match greeting.get("state").and_then(Value::as_str) {
        Some("unsent") => Ok(Greeting::Unsent),
        Some("sent") => {
            let id = greeting.get("id").and_then(Value::as_u64).filter(|id| Slot::CONNECTION.holds(*id));
            id.map(|id| Greeting::Sent { id }).ok_or(bad)
        }
        Some("greeted") => {
            let acp = greeting.get("acp").and_then(Value::as_u64).ok_or(Unreadable::Field { name: "greeting" })?;
            let dialect = Dialect::from_version(acp).map_err(|Unsupported { version }| Unreadable::Acp { version })?;
            let answer = greeting.get("answer").cloned().ok_or(Unreadable::Field { name: "greeting" })?;
            Greeted::decoded(dialect, answer).map(Greeting::Greeted).ok_or(bad)
        }
        Some("failed") => greeting
            .get("message")
            .and_then(Value::as_str)
            .map(|message| Greeting::Failed {
                message: message.to_owned(),
            })
            .ok_or(bad),
        Some(_) | None => Err(bad),
    }
}

fn restore_forks(value: Option<&Value>) -> Result<Vec<Fork>, Unreadable> {
    let bad = Unreadable::Field { name: "forks" };
    let Some(Value::Array(forks)) = value else {
        return Err(bad);
    };
    if forks.len() > MAX_FORKS {
        return Err(bad);
    }
    forks
        .iter()
        .map(|fork| match fork.as_array().map(Vec::as_slice) {
            Some([Value::String(conversation), Value::String(cwd)]) => Ok(Fork {
                conversation: conversation.clone(),
                cwd: cwd.clone(),
            }),
            Some(_) | None => Err(Unreadable::Field { name: "forks" }),
        })
        .collect()
}

fn forks_len(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map_or(0, Vec::len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::lines::MAX_LINE;
    use crate::acp::share::RouteKey;

    /// A whole checkpoint's bytes.
    fn encode(connection: &Connection, base: u64) -> Result<Vec<u8>, TooLarge> {
        super::encode(connection, base).map(|encoded| encoded.bytes)
    }

    fn greeted() -> Connection {
        let mut connection = Connection::new(Sharing::Shared);
        connection.greet("0.3.0", true);
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1,
            "agentInfo": {"name": "fake", "version": "1.0"},
            "agentCapabilities": {"loadSession": true}, "authMethods": [{"id": "a", "name": "A"}]}});
        let mut line = serde_json::to_vec(&answer).unwrap_or_default();
        line.push(b'\n');
        connection.route(&line);
        connection
    }

    #[test]
    fn a_connection_round_trips_at_its_base_with_its_greeting_forks_and_counts() {
        let mut connection = greeted();
        connection.join(1).ok();
        connection.join(2).ok();
        connection.record_fork("f1", "/w/a");
        connection.record_fork("f2", "/w/b");
        let _ = connection.close("S");
        connection.wrote(b"{\"jsonrpc\":\"2.0\",\"id\":4294967297,\"method\":\"session/prompt\",\"params\":{}}\n");
        connection.retire();
        let bytes = encode(&connection, 4096).unwrap_or_default();
        assert_eq!(&bytes[..6], b"BACN\x00\x01");
        let restored = decode(&bytes).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(restored.greeting(), connection.greeting());
        assert_eq!(restored.forks().collect::<Vec<_>>(), connection.forks().collect::<Vec<_>>());
        assert_eq!((restored.written(), restored.confirmed()), (connection.written(), connection.confirmed()));
        assert!(restored.retired());
        assert_eq!(restored.offset(), 4096, "the tail is fed from its base");
        assert_eq!(restored.next_slot(), 3, "a slot is never handed out again");
        assert_eq!(restored.next_id(), connection.next_id());
        assert!(restored.members().is_empty(), "the members come back from their records");
        // Each greeting state, and an exclusive process.
        for greeting in [
            Greeting::Unsent,
            Greeting::Sent { id: 1 },
            Greeting::Failed { message: "the agent couldn't start: no".into() },
        ] {
            let connection = Connection::from_parts(Sharing::Alone, greeting.clone(), 2, 1, VecDeque::new(), 0, 0, false, 0);
            let restored = decode(&encode(&connection, 0).unwrap_or_default()).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(*restored.greeting(), greeting);
            assert_eq!(restored.sharing(), Sharing::Alone);
        }
    }

    /// Decision 14, amended overnight: a checkpoint at the connection's
    /// offset keeps the line in progress, collected or scanned; one at an
    /// earlier line end keeps none, the tail holding it.
    #[test]
    fn the_line_in_progress_is_kept_only_at_the_connections_offset() {
        let mut connection = greeted();
        let start = connection.offset();
        let head = br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","pad":""#;
        assert!(connection.route(head).is_empty());
        assert_eq!(connection.line_start(), start);
        let bytes = encode(&connection, connection.offset()).unwrap_or_default();
        let mut restored = decode(&bytes).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(restored.offset(), start + head.len() as u64);
        assert_eq!(restored.line_start(), start);
        assert_eq!(restored.lines().partial(), connection.lines().partial());
        // The rest of the line, from the tail, completes it once.
        let routed = restored.route(b"x\"}}\n");
        assert_eq!(routed.len(), 1);
        assert_eq!(routed[0].key, RouteKey::Session("s1".into()));
        assert_eq!(routed[0].end, start + head.len() as u64 + 5);

        // At the line's start the tail has it: nothing is kept.
        let earlier = decode(&encode(&connection, start).unwrap_or_default()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(earlier.offset(), start);
        assert_eq!(earlier.lines().held(), 0);

        // A line past the bound keeps its length and its scan, no bytes.
        let mut long = greeted();
        long.restore_lines(Lines::with_limit(64));
        let request = br#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"pad":""#;
        assert!(long.route(request).is_empty());
        assert!(long.route(&[b'x'; 100]).is_empty());
        let bytes = encode(&long, long.offset()).unwrap_or_default();
        let restored = decode(&bytes).unwrap_or_else(|error| panic!("{error}"));
        let Partial::TooLong { len, .. } = restored.lines().partial() else {
            panic!("{:?}", restored.lines().partial());
        };
        assert_eq!(*len, request.len() as u64 + 100);
        assert_eq!(restored.lines().partial(), long.lines().partial());
        assert!(bytes.len() < 2048, "{}", bytes.len());
    }

    #[test]
    fn bytes_that_dont_hold_together_are_refused_naming_why() {
        let good = encode(&greeted(), 0).unwrap_or_default();
        assert_eq!(decode(b"BAC").err(), Some(Unreadable::Short { len: 3 }));
        assert_eq!(decode(b"BACP\x00\x01{}").err(), Some(Unreadable::NotACheckpoint));
        assert_eq!(decode(b"BACN\x00\x02{}").err(), Some(Unreadable::Format { format: 2 }));
        assert_eq!(decode(b"BACN\x00\x01\x00\x00").err(), Some(Unreadable::Truncated));
        assert_eq!(decode(b"BACN\x00\x01\x00\x00\x00\x09{}").err(), Some(Unreadable::Truncated));
        assert_eq!(decode(b"BACN\x00\x01\x00\x00\x00\x02{}").err(), Some(Unreadable::Truncated), "no line length");
        assert_eq!(decode(b"BACN\x00\x01\x00\x00\x00\x02{}\x00\x00\x00\x01").err(), Some(Unreadable::Truncated));
        assert!(matches!(decode(b"BACN\x00\x01\x00\x00\x00\x08not json\x00\x00\x00\x00"), Err(Unreadable::NotJson { .. })));
        assert!(matches!(decode(b"BACN\x00\x01\x00\x00\x00\x03[1]\x00\x00\x00\x00"), Err(Unreadable::NotJson { .. })));
        let state_len = u32::from_be_bytes([good[6], good[7], good[8], good[9]]) as usize;
        let state: Value = serde_json::from_slice(&good[10..10 + state_len]).unwrap_or_default();
        let with = |state: &Value, partial: &[u8]| {
            let state = serde_json::to_vec(state).unwrap_or_default();
            let mut bytes = b"BACN\x00\x01".to_vec();
            bytes.extend((state.len() as u32).to_be_bytes());
            bytes.extend(state);
            bytes.extend((partial.len() as u32).to_be_bytes());
            bytes.extend(partial);
            decode(&bytes).err()
        };
        let broken = |name: &str, value: Value| {
            let mut state = state.clone();
            state[name] = value;
            with(&state, b"")
        };
        let field = |name| Some(Unreadable::Field { name });
        assert_eq!(broken("lines", json!(null)), field("lines"));
        assert_eq!(broken("lines", json!({"partial": "maybe", "covers": 0})), field("partial"));
        // Bytes beside a line that isn't being collected, and a line in
        // progress that would start before the stdout did.
        let mut scanned = state.clone();
        scanned["lines"] = json!({"partial": "resyncing", "len": 3, "covers": 3});
        assert_eq!(with(&scanned, b"abc"), Some(Unreadable::StrayBytes { len: 3 }));
        let mut early = state.clone();
        early["lines"] = json!({"partial": "collecting", "covers": 3});
        early["base"] = json!(2);
        assert_eq!(with(&early, b"abc"), field("lines"));
        assert_eq!(broken("sharing", json!("both")), field("sharing"));
        assert_eq!(broken("greeting", json!({"state": "maybe"})), field("greeting"));
        assert_eq!(broken("greeting", json!({"state": "sent", "id": 1u64 << 32})), field("greeting"));
        assert_eq!(broken("greeting", json!({"state": "greeted", "acp": 2, "answer": {}})), Some(Unreadable::Acp { version: 2 }));
        assert_eq!(broken("greeting", json!({"state": "greeted", "acp": 1, "answer": {"protocolVersion": "x"}})), field("greeting"));
        assert_eq!(broken("next_id", json!(1u64 << 32)), field("next_id"));
        assert_eq!(broken("next_slot", json!(0)), field("next_slot"));
        assert_eq!(broken("next_slot", json!(u64::from(MAX_SLOTS) + 1)), field("next_slot"));
        assert_eq!(broken("forks", json!([["a"]])), field("forks"));
        assert_eq!(broken("forks", json!((0..17).map(|n| json!([format!("f{n}"), "/w"])).collect::<Vec<_>>())), field("forks"));
        assert_eq!(broken("forks", json!([["", "/w"]])), field("forks"), "a fork a process wouldn't keep");
        assert_eq!(broken("confirmed", json!(u64::MAX)), field("confirmed"));
        assert_eq!(broken("retired", json!("no")), field("retired"));
        assert_eq!(broken("base", json!(-1)), field("base"));
    }

    #[test]
    fn a_connection_at_its_bounds_stays_within_the_checkpoints_bound() {
        let mut connection = Connection::new(Sharing::Shared);
        connection.greet("0.3.0", false);
        // The greeting's answer as long as a line may be, mostly quotes,
        // which escape to twice their bytes.
        let pad = "\"".repeat((MAX_LINE - 200) / 2);
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1, "pad": pad}});
        let mut line = serde_json::to_vec(&answer).unwrap_or_default();
        assert!(line.len() <= MAX_LINE, "{}", line.len());
        line.push(b'\n');
        connection.route(&line);
        assert!(matches!(connection.greeting(), Greeting::Greeted(_)), "{:?}", connection.greeting());
        for n in 0..MAX_FORKS {
            let id = format!("{n:x}{}", "\"".repeat(crate::acp::limits::MAX_SESSION_ID - 2));
            connection.record_fork(&id, &"\\".repeat(brindle_transcript::MAX_PATH));
        }
        assert_eq!(connection.forks().count(), MAX_FORKS);
        // A line in progress as long as one is collected.
        connection.route(&vec![b'x'; MAX_LINE + 1]);
        assert!(matches!(connection.lines().partial(), Partial::Collecting(bytes) if bytes.len() == MAX_LINE + 1));
        let bytes = encode(&connection, u64::MAX).unwrap_or_else(|error| panic!("{error}"));
        assert!(bytes.len() <= CONNECTION_CHECKPOINT, "{}", bytes.len());
        assert!(decode(&bytes).is_ok());
    }

    /// `agents-checkpoint-partial-line`: segments carry the line in progress
    /// as a delta, each byte once, and decode to the connection; a line
    /// that doesn't continue the stored one, or none held, is written
    /// whole or not at all.
    #[test]
    fn segments_carry_the_line_in_progress_once_and_decode_joined() {
        let mut connection = greeted();
        let start = connection.offset();
        let head = br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","pad":""#;
        assert!(connection.route(head).is_empty());
        let base = super::encode(&connection, connection.offset()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(base.held, Some(HeldLine { start, len: head.len() as u64 }));
        let mut stored = base.bytes;
        let mut held = base.held;
        let restores = |stored: &[u8], connection: &Connection| {
            let restored = decode(stored).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(restored.lines().partial(), connection.lines().partial());
            assert_eq!(restored.offset(), connection.offset());
            assert_eq!(restored.written(), connection.written());
        };
        let mut chain = vec![stored.clone()];
        for n in 0..4u8 {
            connection.route(&[b'a' + n; 1000]);
            connection.wrote(b"{}\n");
            let segment =
                encode_segment(&connection, connection.offset(), held).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(segment.line, LineWritten::Continued { added: 1000 });
            let state_len = u32::from_be_bytes([segment.bytes[0], segment.bytes[1], segment.bytes[2], segment.bytes[3]]);
            assert_eq!(segment.bytes.len(), 8 + state_len as usize + 1000, "only the new bytes");
            stored.extend_from_slice(&segment.bytes);
            chain.push(segment.bytes);
            held = segment.held;
            restores(&stored, &connection);
        }
        // Not grown since: nothing of it again.
        let segment = encode_segment(&connection, connection.offset(), held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(segment.line, LineWritten::Continued { added: 0 });
        // A segment missing from the chain leaves a gap.
        let gapped: Vec<u8> = [&chain[0][..], &chain[2][..]].concat();
        assert_eq!(
            decode(&gapped).err(),
            Some(Unreadable::PartialGap {
                from: head.len() as u64 + 1000,
                held: head.len() as u64
            })
        );
        // The line ends and another starts: the new one whole.
        let routed = connection.route(b"\"}}\n{\"jsonrpc\"");
        assert_eq!(routed.len(), 1);
        let segment = encode_segment(&connection, connection.offset(), held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(segment.line, LineWritten::Whole { len: 10 });
        stored.extend_from_slice(&segment.bytes);
        held = segment.held;
        restores(&stored, &connection);
        // At the line's start, a member short of it: no line held.
        let line_start = connection.line_start();
        let segment = encode_segment(&connection, line_start, held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!((segment.line, segment.held), (LineWritten::None, None));
        stored.extend_from_slice(&segment.bytes);
        let restored = decode(&stored).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!((restored.offset(), restored.lines().held()), (line_start, 0));
        // Then at the offset again: the line whole.
        let segment = encode_segment(&connection, connection.offset(), None).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(segment.line, LineWritten::Whole { len: 10 });
        stored.extend_from_slice(&segment.bytes);
        restores(&stored, &connection);
        // Past the bound: its scan, no bytes.
        let mut long = greeted();
        long.restore_lines(Lines::with_limit(64));
        long.route(&[b'{'; 100]);
        let base = super::encode(&long, long.offset()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(base.held, None);
        let segment = encode_segment(&long, long.offset(), base.held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(segment.line, LineWritten::None);
        let restored = decode(&[base.bytes, segment.bytes].concat()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(restored.lines().partial(), long.lines().partial());
    }

    fn unhex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A greeted connection with a line in progress, at its offset.
    fn collecting() -> Connection {
        let mut connection = greeted();
        assert!(connection.route(br#"{"jsonrpc":"2.0","#).is_empty());
        connection
    }

    /// `process R6`: a whole checkpoint's bytes are pinned, and read back.
    #[test]
    fn a_greeted_connections_whole_checkpoint_with_a_line_in_progress_is_pinned() {
        let connection = collecting();
        let bytes = encode(&connection, connection.offset()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(hex(&bytes), PINNED);
        assert_eq!(decode(&unhex(PINNED)), Ok(connection));
    }

    /// `BACN`, format 1, one record: the state's length, the state (shared,
    /// greeted with its answer, the next id and slot, no forks, `written` (the
    /// `initialize` line's length, which grows with what it declares),
    /// `confirmed`, not retired, `base` at the offset, and `lines`
    /// collecting), then the 17 bytes of the line in progress.
    const PINNED: &str = concat!(
        "4241434e0001000001617b2273686172696e67223a22736861726564222c22677265",
        "6574696e67223a7b227374617465223a2267726565746564222c22616370223a312c",
        "22616e73776572223a7b2270726f746f636f6c56657273696f6e223a312c22616765",
        "6e74496e666f223a7b226e616d65223a2266616b65222c2276657273696f6e223a22",
        "312e30227d2c226167656e744361706162696c6974696573223a7b226c6f61645365",
        "7373696f6e223a747275657d2c22617574684d6574686f6473223a5b7b226964223a",
        "2261222c226e616d65223a2241227d5d7d7d2c226e6578745f6964223a322c226e65",
        "78745f736c6f74223a312c22666f726b73223a5b5d2c227772697474656e223a3537",
        "312c22636f6e6669726d6564223a3537312c2272657469726564223a66616c73652c",
        "2262617365223a3139362c226c696e6573223a7b227061727469616c223a22636f6c",
        "6c656374696e67222c22636f76657273223a3139367d7d000000117b226a736f6e72",
        "7063223a22322e30222c",
    );

    /// `process R6`: a base and two segments are pinned, and read back: the
    /// first segment continues the line in progress, and the second holds a
    /// new line whole after the first ended.
    #[test]
    fn a_connection_base_and_two_segments_are_pinned() {
        let mut connection = collecting();
        let base = super::encode(&connection, connection.offset()).unwrap_or_else(|error| panic!("{error}"));
        connection.route(br#""id":1,"#);
        let continued =
            encode_segment(&connection, connection.offset(), base.held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(continued.line, LineWritten::Continued { added: 7 });
        connection.route(b"\"result\":{}}\n{\"jsonrpc\"");
        let whole =
            encode_segment(&connection, connection.offset(), continued.held).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(whole.line, LineWritten::Whole { len: 10 });
        let chain = [base.bytes, continued.bytes, whole.bytes].concat();
        assert_eq!(hex(&chain), PINNED_CHAIN);
        assert_eq!(decode(&unhex(PINNED_CHAIN)), Ok(connection));
    }

    /// The base holding the line's first 17 bytes, a segment holding its
    /// next 7 from byte 17 (`lines.from`), and one holding a new line's 10
    /// bytes whole.
    const PINNED_CHAIN: &str = concat!(
        "4241434e0001000001617b2273686172696e67223a22736861726564222c22677265",
        "6574696e67223a7b227374617465223a2267726565746564222c22616370223a312c",
        "22616e73776572223a7b2270726f746f636f6c56657273696f6e223a312c22616765",
        "6e74496e666f223a7b226e616d65223a2266616b65222c2276657273696f6e223a22",
        "312e30227d2c226167656e744361706162696c6974696573223a7b226c6f61645365",
        "7373696f6e223a747275657d2c22617574684d6574686f6473223a5b7b226964223a",
        "2261222c226e616d65223a2241227d5d7d7d2c226e6578745f6964223a322c226e65",
        "78745f736c6f74223a312c22666f726b73223a5b5d2c227772697474656e223a3537",
        "312c22636f6e6669726d6564223a3537312c2272657469726564223a66616c73652c",
        "2262617365223a3139362c226c696e6573223a7b227061727469616c223a22636f6c",
        "6c656374696e67222c22636f76657273223a3139367d7d000000117b226a736f6e72",
        "7063223a22322e30222c0000016b7b2273686172696e67223a22736861726564222c",
        "226772656574696e67223a7b227374617465223a2267726565746564222c22616370",
        "223a312c22616e73776572223a7b2270726f746f636f6c56657273696f6e223a312c",
        "226167656e74496e666f223a7b226e616d65223a2266616b65222c2276657273696f",
        "6e223a22312e30227d2c226167656e744361706162696c6974696573223a7b226c6f",
        "616453657373696f6e223a747275657d2c22617574684d6574686f6473223a5b7b22",
        "6964223a2261222c226e616d65223a2241227d5d7d7d2c226e6578745f6964223a32",
        "2c226e6578745f736c6f74223a312c22666f726b73223a5b5d2c227772697474656e",
        "223a3537312c22636f6e6669726d6564223a3537312c2272657469726564223a6661",
        "6c73652c2262617365223a3230332c226c696e6573223a7b227061727469616c223a",
        "22636f6c6c656374696e67222c22636f76657273223a3230332c2266726f6d223a31",
        "377d7d00000007226964223a312c000001617b2273686172696e67223a2273686172",
        "6564222c226772656574696e67223a7b227374617465223a2267726565746564222c",
        "22616370223a312c22616e73776572223a7b2270726f746f636f6c56657273696f6e",
        "223a312c226167656e74496e666f223a7b226e616d65223a2266616b65222c227665",
        "7273696f6e223a22312e30227d2c226167656e744361706162696c6974696573223a",
        "7b226c6f616453657373696f6e223a747275657d2c22617574684d6574686f647322",
        "3a5b7b226964223a2261222c226e616d65223a2241227d5d7d7d2c226e6578745f69",
        "64223a322c226e6578745f736c6f74223a312c22666f726b73223a5b5d2c22777269",
        "7474656e223a3537312c22636f6e6669726d6564223a3537312c2272657469726564",
        "223a66616c73652c2262617365223a3232362c226c696e6573223a7b227061727469",
        "616c223a22636f6c6c656374696e67222c22636f76657273223a3232367d7d000000",
        "0a7b226a736f6e72706322",
    );

    /// A fuzz run (`railway R5`): every cut and every flipped byte of a
    /// checkpoint decodes or is refused, never a panic.
    #[test]
    fn mutated_checkpoints_never_panic() {
        let mut connection = greeted();
        connection.route(b"{\"jsonrpc\":\"2.0\",\"method\":");
        let base = super::encode(&connection, connection.offset()).unwrap_or_else(|error| panic!("{error}"));
        connection.route(b"\"session/update\",");
        let segment = encode_segment(&connection, connection.offset(), base.held).unwrap_or_else(|error| panic!("{error}"));
        // A base and a segment appended to it.
        let good = [base.bytes, segment.bytes].concat();
        assert!(decode(&good).is_ok());
        for cut in 0..good.len() {
            let _ = decode(&good[..cut]);
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..2000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let mut bytes = good.clone();
            let at = (seed as usize) % bytes.len();
            bytes[at] = (seed >> 32) as u8;
            let _ = decode(&bytes);
        }
    }
}
