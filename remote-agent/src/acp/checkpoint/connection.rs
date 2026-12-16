//! A shared agent process's connection checkpoint (OpenSpec change
//! `agents-shared-process`, decision 14): what the core stores in the
//! process's holder entry so the next core rebuilds its
//! [`Connection`](crate::acp::share::Connection). Always written whole, and
//! small: format 1.
//!
//! | bytes | what |
//! | --- | --- |
//! | 4 | [`MAGIC`], `BACN` |
//! | 2 | the format, big-endian: [`FORMAT`] (1) |
//! | 4 | the JSON state's length in bytes, big-endian |
//! | that many | the JSON state: one object |
//! | the rest | the partial line's collected bytes |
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
//! from `base` has the line's bytes. Always whole, so a long line's bytes
//! are written again at each checkpoint (OpenSpec change
//! `agents-checkpoint-partial-line` may append them instead).
//!
//! At most [`CONNECTION_CHECKPOINT`] bytes, far under what a holder stores
//! (a `const` assertion in `acp::limits`). Reading one never panics
//! (`railway R5`): bytes that aren't one, another format, or a state that
//! doesn't hold together are [`Unreadable`].
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_remote_protocol::serde_json::{self, Map, Value, json};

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

/// `connection` at stdout offset `base`, where the tail the holder keeps
/// starts, or how long it would be past [`CONNECTION_CHECKPOINT`]. At the
/// connection's offset the line in progress is stored with it; `base`
/// earlier is a line's end at or before that line's start, and the tail
/// holds the line.
pub fn encode(connection: &Connection, base: u64) -> Result<Vec<u8>, TooLarge> {
    let fresh = Lines::new();
    let (lines, partial): (&Lines, &[u8]) = if base >= connection.offset() {
        let partial = match connection.lines().partial() {
            Partial::Collecting(bytes) => bytes.as_slice(),
            Partial::TooLong { .. } | Partial::Resyncing { .. } => &[],
        };
        (connection.lines(), partial)
    } else {
        (&fresh, &[])
    };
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
        "lines": lines_value(lines),
    });
    // Writing a `Value` into a `Vec` fails only for a non-string map key,
    // which `json!` never makes.
    let state = serde_json::to_vec(&state).map_err(|_| TooLarge { len: u64::MAX })?;
    let len = PREFIX_LEN + 4 + state.len() + partial.len();
    let state_len = u32::try_from(state.len()).ok().filter(|_| len <= CONNECTION_CHECKPOINT);
    let Some(state_len) = state_len else {
        return Err(TooLarge { len: len as u64 });
    };
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT.to_be_bytes());
    out.extend_from_slice(&state_len.to_be_bytes());
    out.extend_from_slice(&state);
    out.extend_from_slice(partial);
    Ok(out)
}

/// The connection `bytes` hold, at the stdout offset its `base` names, or
/// why they don't read.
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
    let rest = &bytes[PREFIX_LEN..];
    let (state_len, rest) = rest.split_first_chunk::<4>().ok_or(Unreadable::Truncated)?;
    let state_len = usize::try_from(u32::from_be_bytes(*state_len)).map_err(|_| Unreadable::Truncated)?;
    if rest.len() < state_len {
        return Err(Unreadable::Truncated);
    }
    let (state, partial) = rest.split_at(state_len);
    let state: Value = serde_json::from_slice(state).map_err(|error| Unreadable::NotJson {
        error: error.to_string(),
    })?;
    let Value::Object(state) = state else {
        return Err(Unreadable::NotJson {
            error: "not an object".to_owned(),
        });
    };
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
    let lines = restore_lines(lines, partial)?;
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
        assert!(matches!(decode(b"BACN\x00\x01\x00\x00\x00\x08not json"), Err(Unreadable::NotJson { .. })));
        assert!(matches!(decode(b"BACN\x00\x01\x00\x00\x00\x03[1]"), Err(Unreadable::NotJson { .. })));
        let state: Value = serde_json::from_slice(&good[10..]).unwrap_or_default();
        let with = |state: &Value, partial: &[u8]| {
            let state = serde_json::to_vec(state).unwrap_or_default();
            let mut bytes = b"BACN\x00\x01".to_vec();
            bytes.extend((state.len() as u32).to_be_bytes());
            bytes.extend(state);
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

    /// A fuzz run (`railway R5`): every cut and every flipped byte of a
    /// checkpoint decodes or is refused, never a panic.
    #[test]
    fn mutated_checkpoints_never_panic() {
        let mut connection = greeted();
        connection.route(b"{\"jsonrpc\":\"2.0\",\"method\":");
        let good = encode(&connection, connection.offset()).unwrap_or_default();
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
