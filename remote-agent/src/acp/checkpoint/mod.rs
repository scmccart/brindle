//! An agent session's checkpoint (design decision 11 of the OpenSpec change
//! `agents-sessions`): what the core stores in the session's holder so that
//! the next core, after a crash or an upgrade, carries on the conversation.
//!
//! **The format** (2, OpenSpec change `agents-log-paging`, design decision
//! 7): a header, then a base record and any number of segment records, so
//! the core can append what changed since its last checkpoint
//! (`CHECKPOINT_APPEND`) instead of rewriting the whole log:
//!
//! | bytes | what |
//! | --- | --- |
//! | 4 | [`MAGIC`], `BACP` |
//! | 2 | the format, big-endian: [`FORMAT`] (2) |
//! | then, repeated | a record |
//! | 1 | its kind: `B` (the base, first and only once) or `S` (a segment) |
//! | 4 | its sequence number, big-endian: the base 0, each segment one more |
//! | 4 | the JSON state's length in bytes, big-endian |
//! | that many | the JSON state: one object |
//! | 4 | the partial line's length, big-endian (0 unless [`Partial::Collecting`]) |
//! | that many | the partial line's bytes, from `lines.from` on |
//!
//! **The state** is in the *delta shape* (OpenSpec change
//! `agents-checkpoint-deltas`, which amended format 2 in place). The base's
//! holds the log as the events of [`Transcript::replay`] (the queue slot,
//! the turn and the agent's state among them, streamed from the session
//! straight into the record), the ACP version (`acp`, always 1 here), the
//! cwd and version, the [`Phase`] (with the ACP session id once ready,
//! what a spawn starts or continues, what `initialize` offered, a load's
//! muted count, and a login's message and what follows it; a continue a
//! client picked carries `"chosen": true` on its `start` or its resuming or
//! loading phase, left out otherwise: OpenSpec change
//! `agents-reducer-phase-flags`, which amended format 2 in place), the [`Rpc`]
//! parts (the next outgoing id, the core's requests awaiting a response
//! and what each was for, the agent's waiting permission requests by entry
//! with their JSON-RPC ids as sent), the chunk run, `tool_epoch` (the first
//! entry id of the running agent process), the outputs still appended to
//! by the agent's terminal id (`outputs`: each one's entry, its `Output`
//! item and its plain-text filter's state, a half-received escape sequence
//! or character included; left out when there are none), the count of a
//! bad-line run not yet written as a notice, the [`Lines`] state (which
//! partial it is and `covers`, every stdout byte fed, the partial line's
//! included; a line already past `MAX_LINE` writes its length and its
//! `scan`, the bounded state that finds its top-level `id` and `method`,
//! its captures as hex: OpenSpec change `agents-bounds-no-silent-loss`,
//! decision 9), the login methods the agent advertised (`methods`, left out
//! when there are none), `lists` (left out when false), and
//! each held option's key by its id (`option_keys`) and the mode values
//! last in effect (`modes`), each left out when empty; the commands and
//! options themselves are log events, and a set of an option out isn't
//! kept. The tool calls by call id aren't written: reading rebuilds
//! them from the log, as the tool entries from `tool_epoch` on.
//!
//! A segment's state has `events` in place of `log`: the events the session
//! applied since the previous record, in order, with consecutive
//! `Appended`s of one entry merged up to [`TEXT_CHUNK`] and consecutive
//! `ToolOutput`s of one item up to [`ITEM_LIMIT`], the later exit kept
//! (`agents-tool-content` decision 8). Its other fields are written by
//! size (decision 4):
//!
//! | field | in a segment |
//! | --- | --- |
//! | `events` | always |
//! | `lines` and the partial's bytes | always; the bytes as a delta (below) |
//! | `tool_epoch`, `acp`, `cwd`, `version`, `phase`, `rpc`, `run`, `bad_lines`, `lists`, `option_keys`, `modes`, `files_source` and `files_home` (whose files beside the agent are read and where, by source: OpenSpec change `agents-usage-codex`), and `usage` (the agent process's run, the agent's name and title, and whether the conversation was continued: `agents-usage-ledger`), and `tools` and `own_calls` (the starts of Brindle's MCP server, and its tool's calls that are held: `agents-mcp-server`), and `heard_calls` (what was heard of the calls that run, beside what the log keeps: `agents-permission-rules`), with `heard_lost` when something of a call was lost, as it is when `heard_calls` doesn't read; `rules` and `worktrees` are in no record, since the core steps them in again | always, whole |
//! | `methods` | only when they changed since the last record; `[]` when emptied |
//! | `dismissed` (the plans a client dismissed, OpenSpec change `agents-plans`) | only when they changed since the last record; `[]` when emptied |
//! | `outputs` | a patch: `{terminal: output}` for each one opened or changed, `{terminal: null}` for each one closed; left out when none changed |
//!
//! A new field bounded under 1 KiB in the typical case and under 64 KiB at
//! worst is written whole in every record; a larger one only when it
//! changed, or as a patch. `own_calls` passes the 64 KiB only while a load
//! replays a call of very long paths, between its line and its result's.
//!
//! **The partial line's delta** (decision 3). When the partial line is the
//! one the last record collected, in the same agent process (the same
//! `tool_epoch`), started at the same offset and grown, a segment writes
//! `lines.from`, how many of its bytes are stored already, and only the
//! bytes past them; otherwise `from` is left out and the bytes are whole.
//! A base always writes them whole. [`Written`] is what the core keeps of
//! the last record to tell. [`Segment::line`] says which a segment wrote
//! ([`LineWritten`]: none, the line whole, or the bytes it added), so the
//! core counts a line still arriving beside the base rather than as the
//! segments' growth over it (OpenSpec change
//! `agents-checkpoint-partial-line`, decision 2).
//!
//! Reading folds the base's log, then each segment's events; joins the
//! partial line's bytes; takes the last `methods` and `dismissed` written
//! (none before `agents-plans`) and patches the
//! `outputs`; and takes the rest from the last record. A record with no
//! `tool_epoch` (every one written before `agents-checkpoint-deltas`), a
//! delta that doesn't continue the record before it, and a patch closing an
//! output the chain doesn't hold are unreadable, and so is format 1:
//! checkpoints from before the delta shape aren't read (decision 1).
//! [`encode`] writes the header and a base; [`encode_segment`] one segment
//! record.
//!
//! **Bounds.** A checkpoint is at most [`MAX_CHECKPOINT_LEN`] (96 MiB, what a
//! holder keeps). That a whole one fits is `acp::limits`' invariant I2:
//! the log's stored form is at most twice its 16 MiB measure, beside an
//! 8 MiB partial line (or an over-long line's scan, within `MAX_ID_LEN` +
//! `MAX_METHOD` + 64), the login methods, 64 open outputs, 4 MiB of plans
//! (`PLANS_LIMIT`, held and dismissed), the two lists (`LISTS_STATE`), the
//! terminals, the anchors, the subagents, and the rest of the state
//! (`STATE_PARTS`), `LARGEST_CHECKPOINT` (about 65 MiB) in all, with about
//! 31 MiB to spare (`agents-event-bounds` decision 1,
//! `agents-bounds-no-silent-loss` decision 9). [`encode`] still refuses
//! one past it rather than send what the holder drops. A base and its
//! segments can be longer than a whole checkpoint of the same session; the
//! core's `agent_checkpoint_form` keeps the chain within the same 96 MiB,
//! which the holder also enforces on an append.
//!
//! **Reading one never panics** (`railway R5`). A checkpoint that isn't one,
//! that a newer core wrote in a format this one doesn't know, or whose state
//! doesn't hold together is adopted as a session whose conversation could
//! not be restored ([`adopt_with`]): a log holding one notice, the agent
//! `Failed` and left running, its lines ignored, so prompts are refused
//! rather than sent with lost ids.
//!
//! One fault is repaired instead, since an earlier core wrote it in ordinary
//! use: a clear or a rewind that cut an open permission request or question
//! from the log and went on awaiting it. The request is taken out
//! ([`Restored::cut`]), and [`adopt_with`] has it answered cancelled.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`): time is an argument.

use std::collections::BTreeMap;
use std::time::Instant;

use brindle_remote_protocol::holder::MAX_CHECKPOINT_LEN;
use brindle_transcript::{EntryId, Event, LoginMethod, Plan, ThreadId};

use super::lines::Partial;
use super::reduce::{AgentSession, OpenOutput};
use super::rpc::Cancelled;

mod adopt;
pub mod connection;
mod format;
mod state;

#[cfg(test)]
mod cuts;
#[cfg(test)]
mod harness;

#[cfg(test)]
pub use adopt::adopt;
pub use adopt::{NOT_RESTORED, adopt_with};
pub use format::{FORMAT, MAGIC, TooLarge, Unreadable};

use format::{BASE, PREFIX_LEN, SEGMENT, next_record, push_record};
use state::{
    Body, Changes, Folded, array, fold_child_logs, fold_log, merged, partial_bytes, restore, restore_log,
    state_object, write_state,
};

/// What the stored records leave of the fields a segment writes as changes
/// (OpenSpec change `agents-checkpoint-deltas`, decision 5): the partial
/// line the last record collected, the login methods and the open outputs
/// last written. The core keeps it beside what the holder stores, and the
/// next segment is written against it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    line: Option<LineMark>,
    methods: Vec<LoginMethod>,
    outputs: BTreeMap<String, OpenOutput>,
    /// The dismissed plans' records last written (`agents-plans`).
    dismissed: BTreeMap<String, Plan>,
    /// The agent's message ids and the placed cursors last written
    /// (`agents-air-session-management`, decision 13).
    messages: BTreeMap<String, EntryId>,
    cursors: BTreeMap<String, EntryId>,
}

/// What changed of id map `now` since `last`: each id set or, `None`,
/// forgotten.
fn id_changes<'a>(
    now: &'a BTreeMap<String, EntryId>,
    last: &'a BTreeMap<String, EntryId>,
) -> Vec<(&'a str, Option<EntryId>)> {
    let mut changes: Vec<(&str, Option<EntryId>)> = now
        .iter()
        .filter(|(id, entry)| last.get(*id) != Some(*entry))
        .map(|(id, entry)| (id.as_str(), Some(*entry)))
        .collect();
    changes.extend(last.keys().filter(|id| !now.contains_key(*id)).map(|id| (id.as_str(), None)));
    changes
}

/// Id map `now` whole, as a base writes it.
fn all_ids(now: &BTreeMap<String, EntryId>) -> Vec<(&str, Option<EntryId>)> {
    now.iter().map(|(id, entry)| (id.as_str(), Some(*entry))).collect()
}

/// Applies id-map changes to `map`.
fn apply_ids(map: &mut BTreeMap<String, EntryId>, changes: Vec<(String, Option<EntryId>)>) {
    for (id, entry) in changes {
        match entry {
            Some(entry) => {
                map.insert(id, entry);
            }
            None => {
                map.remove(&id);
            }
        }
    }
}

fn owned_ids(changes: &[(&str, Option<EntryId>)]) -> Vec<(String, Option<EntryId>)> {
    changes.iter().map(|(id, entry)| ((*id).to_owned(), *entry)).collect()
}

/// A collected partial line as a record left it: the tool epoch (its agent
/// process), the stream offset its line started at, and how many of its
/// bytes are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineMark {
    epoch: EntryId,
    start: u64,
    len: u64,
}

/// What a segment wrote of the fields kept as changes, for
/// [`Written::apply`] once it is appended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenChanges {
    line: Option<LineMark>,
    /// The methods, when they changed.
    methods: Option<Vec<LoginMethod>>,
    /// Each output set or, `None`, closed.
    outputs: Vec<(String, Option<OpenOutput>)>,
    /// The dismissed plans' records, when they changed.
    dismissed: Option<BTreeMap<String, Plan>>,
    /// Each message id and cursor set or, `None`, forgotten.
    messages: Vec<(String, Option<EntryId>)>,
    cursors: Vec<(String, Option<EntryId>)>,
}

impl Written {
    /// Folds in what an appended segment wrote.
    pub fn apply(&mut self, changes: WrittenChanges) {
        self.line = changes.line;
        if let Some(methods) = changes.methods {
            self.methods = methods;
        }
        if let Some(dismissed) = changes.dismissed {
            self.dismissed = dismissed;
        }
        apply_ids(&mut self.messages, changes.messages);
        apply_ids(&mut self.cursors, changes.cursors);
        for (terminal, open) in changes.outputs {
            match open {
                Some(open) => {
                    self.outputs.insert(terminal, open);
                }
                None => {
                    self.outputs.remove(&terminal);
                }
            }
        }
    }
}

/// A whole checkpoint, and what it leaves for the next segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub written: Written,
}

/// One segment record, what it changes of [`Written`] once appended, and
/// what it wrote of the partial line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub bytes: Vec<u8>,
    pub changes: WrittenChanges,
    pub line: LineWritten,
}

/// What one segment wrote of the partial line (OpenSpec change
/// `agents-checkpoint-partial-line`, decision 1): the core counts a line
/// still arriving beside the base by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineWritten {
    /// No collected partial: none, an over-long line's scan, or resyncing.
    None,
    /// The partial from its first byte (`from` left out): a new line, a new
    /// process, or a line that didn't continue the last record's.
    Whole { len: u64 },
    /// Only the bytes past those already stored (`lines.from` > 0).
    Continued { added: u64 },
}

/// What a segment wrote of the partial line `line`, its bytes from `from`.
fn line_written(line: Option<LineMark>, from: u64) -> LineWritten {
    match line {
        None => LineWritten::None,
        Some(mark) if from == 0 => LineWritten::Whole { len: mark.len },
        Some(mark) => LineWritten::Continued {
            added: mark.len.saturating_sub(from),
        },
    }
}

/// The partial line `session` collects, as a record of it leaves it.
fn line_mark(session: &AgentSession) -> Option<LineMark> {
    match session.process.lines.partial() {
        Partial::Collecting(bytes) => Some(LineMark {
            epoch: session.process.book.tool_epoch,
            start: session.process.lines.covers().saturating_sub(bytes.len() as u64),
            len: bytes.len() as u64,
        }),
        Partial::TooLong { .. } | Partial::Resyncing { .. } => None,
    }
}

/// Where a segment's partial line bytes start (decision 3): past those
/// `last` stored when the partial is the same line, in the same agent
/// process, grown; 0 (written whole) otherwise.
fn line_from(now: Option<LineMark>, last: Option<LineMark>) -> u64 {
    match (now, last) {
        (Some(now), Some(last))
            if now.epoch == last.epoch && now.start == last.start && now.len >= last.len =>
        {
            last.len
        }
        (Some(_) | None, _) => 0,
    }
}

/// Encodes `session` whole (the header and a base record), or refuses
/// past [`MAX_CHECKPOINT_LEN`].
pub fn encode(session: &AgentSession) -> Result<Encoded, TooLarge> {
    encode_within(session, MAX_CHECKPOINT_LEN)
}

fn encode_within(session: &AgentSession, limit: u64) -> Result<Encoded, TooLarge> {
    let mut bytes = Vec::new();
    let written = encode_into(session, &mut bytes, limit)?;
    Ok(Encoded { bytes, written })
}

/// Writes `session` whole into `out`, the log streamed from the session
/// (decision 8); past `limit` it is refused and `out` holds at most the
/// header.
fn encode_into(session: &AgentSession, out: &mut Vec<u8>, limit: u64) -> Result<Written, TooLarge> {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT.to_be_bytes());
    let book = &session.process.book;
    let changes = Changes {
        from: 0,
        methods: (!session.methods.is_empty()).then_some(session.methods.as_slice()),
        outputs: book
            .outputs
            .iter()
            .map(|(terminal, open)| (terminal.as_str(), Some(open)))
            .collect(),
        dismissed: (!session.dismissed.is_empty()).then_some(&session.dismissed),
        messages: all_ids(&session.anchors.messages),
        cursors: all_ids(&session.anchors.cursors),
    };
    push_record(
        out,
        BASE,
        0,
        |out| {
            let log = Body::Log(session.transcript.replay_ref());
            write_state(out, session, &changes, log)
        },
        partial_bytes(session),
        limit,
    )?;
    Ok(Written {
        line: line_mark(session),
        methods: session.methods.clone(),
        outputs: book.outputs.clone(),
        dismissed: session.dismissed.clone(),
        messages: session.anchors.messages.clone(),
        cursors: session.anchors.cursors.clone(),
    })
}

/// One segment record, numbered `seq`, to append to a stored checkpoint
/// whose records left `last`: `events`, the events `session` applied since
/// the previous record, with consecutive `Appended`s of one entry merged;
/// the partial line's bytes past those stored; the methods when they
/// changed, the outputs that changed; and the rest of the session whole.
/// Refused past [`MAX_CHECKPOINT_LEN`] on its own; whether it fits beside
/// what is stored is the core's to judge.
pub fn encode_segment(
    session: &AgentSession,
    events: Vec<Event>,
    threads: Vec<(ThreadId, Event)>,
    seq: u32,
    last: &Written,
) -> Result<Segment, TooLarge> {
    let events = merged(events);
    let threads = merged_threads(threads);
    let line = line_mark(session);
    let from = line_from(line, last.line);
    let methods = (session.methods != last.methods).then_some(session.methods.as_slice());
    let now = &session.process.book.outputs;
    let mut outputs: Vec<(&str, Option<&OpenOutput>)> = now
        .iter()
        .filter(|(terminal, open)| last.outputs.get(*terminal) != Some(*open))
        .map(|(terminal, open)| (terminal.as_str(), Some(open)))
        .collect();
    outputs.extend(
        last.outputs
            .keys()
            .filter(|terminal| !now.contains_key(*terminal))
            .map(|terminal| (terminal.as_str(), None)),
    );
    let dismissed = (session.dismissed != last.dismissed).then_some(&session.dismissed);
    let changes = Changes {
        from,
        methods,
        outputs,
        dismissed,
        messages: id_changes(&session.anchors.messages, &last.messages),
        cursors: id_changes(&session.anchors.cursors, &last.cursors),
    };
    let partial = partial_bytes(session);
    let mut bytes = Vec::new();
    push_record(
        &mut bytes,
        SEGMENT,
        seq,
        |out| write_state(out, session, &changes, Body::Events(&events, &threads)),
        partial.get(from as usize..).unwrap_or_default(),
        MAX_CHECKPOINT_LEN,
    )?;
    let changes = WrittenChanges {
        line,
        methods: changes.methods.map(<[LoginMethod]>::to_vec),
        outputs: changes
            .outputs
            .into_iter()
            .map(|(terminal, open)| (terminal.to_owned(), open.cloned()))
            .collect(),
        dismissed: changes.dismissed.cloned(),
        messages: owned_ids(&changes.messages),
        cursors: owned_ids(&changes.cursors),
    };
    Ok(Segment {
        bytes,
        changes,
        line: line_written(line, from),
    })
}

/// `threads`, the subagents' events since the last record, with each
/// thread's runs of `Appended`s to one entry merged as [`merged`] merges
/// the main log's, the order across threads kept.
fn merged_threads(threads: Vec<(ThreadId, Event)>) -> Vec<(ThreadId, Event)> {
    let mut out: Vec<(ThreadId, Event)> = Vec::with_capacity(threads.len());
    let mut run: Option<(ThreadId, Vec<Event>)> = None;
    let flush = |run: Option<(ThreadId, Vec<Event>)>, out: &mut Vec<(ThreadId, Event)>| {
        if let Some((thread, events)) = run {
            out.extend(merged(events).into_iter().map(|event| (thread, event)));
        }
    };
    for (thread, event) in threads {
        match &mut run {
            Some((held, events)) if *held == thread => events.push(event),
            Some(_) | None => flush(run.replace((thread, vec![event])), &mut out),
        }
    }
    flush(run, &mut out);
    out
}

/// A session read from a checkpoint, and the requests its core still
/// awaited though a clear or a rewind had cut their entries: taken out of
/// the session, each with its cancelled answer. Cores before the cut
/// answered them wrote such checkpoints; this one writes none.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Restored {
    pub(super) session: AgentSession,
    pub(super) cut: Vec<Cancelled>,
}

/// The session `bytes` encode as they are: a checkpoint that needs a repair
/// ([`Restored::cut`]) is refused, so a test finds a core that writes one.
#[cfg(test)]
pub fn decode(bytes: &[u8], now: Instant) -> Result<AgentSession, Unreadable> {
    let Restored { session, cut } = read(bytes, now)?;
    match cut.first() {
        None => Ok(session),
        Some(cancelled) => Err(Unreadable::Entry {
            name: state::ask_name(cancelled.ask),
            entry: cancelled.entry,
        }),
    }
}

/// The session `bytes` encode, or why they don't. A bad-line run comes
/// back with `now` as its last line's time, so its notice is written a
/// quiet second after the adoption.
fn read(bytes: &[u8], now: Instant) -> Result<Restored, Unreadable> {
    let prefix = bytes
        .get(..PREFIX_LEN)
        .ok_or(Unreadable::Short { len: bytes.len() })?;
    let (magic, format) = prefix.split_at(4);
    if magic != MAGIC {
        return Err(Unreadable::NotACheckpoint);
    }
    match u16::from_be_bytes([format[0], format[1]]) {
        FORMAT => decode_2(&bytes[PREFIX_LEN..], now),
        format => Err(Unreadable::Format { format }),
    }
}

/// Format 2: a base record, then segments in sequence (decision 6).
fn decode_2(mut rest: &[u8], now: Instant) -> Result<Restored, Unreadable> {
    let Some(base) = next_record(&mut rest)? else {
        return Err(Unreadable::NoBase);
    };
    match base.kind {
        BASE => {}
        SEGMENT => return Err(Unreadable::NoBase),
        kind => return Err(Unreadable::RecordKind { kind }),
    }
    if base.seq != 0 {
        return Err(Unreadable::Sequence {
            expected: 0,
            found: base.seq,
        });
    }
    let mut state = state_object(base.state)?;
    let mut transcript = restore_log(array(&state, "log")?)?;
    let mut child_logs = BTreeMap::new();
    fold_child_logs(&mut child_logs, &state)?;
    let mut folded = Folded::base(&mut state, base.partial)?;
    let mut expected: u32 = 1;
    while let Some(record) = next_record(&mut rest)? {
        if record.kind != SEGMENT {
            return Err(Unreadable::RecordKind { kind: record.kind });
        }
        if record.seq != expected {
            return Err(Unreadable::Sequence {
                expected,
                found: record.seq,
            });
        }
        expected = expected.saturating_add(1);
        state = state_object(record.state)?;
        fold_log(&mut transcript, array(&state, "events")?)?;
        fold_child_logs(&mut child_logs, &state)?;
        folded.segment(&mut state, record.partial)?;
    }
    restore(&state, transcript, child_logs, folded, now)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use brindle_remote_protocol::serde_json::{self, Value, json};
    use brindle_transcript::{Entry, NoticeWeight, Slot, TEXT_CHUNK, ToolHint};

    use crate::acp::dialect::Dialect;
    use crate::acp::lines::{Lines, Partial};
    use crate::acp::limits;
    use crate::acp::reduce::{self, Command, Input, LogSize, Output, Phase, Refused, Replay, step};
    use crate::acp::rpc::BadParts;

    use super::format::{Limited, RECORD_HEADER_LEN};
    use super::harness::*;
    use super::*;
    use brindle_term_core::shell_integration::PathStyle;

    // --- bounds ---------------------------------------------------------

    #[test]
    fn a_checkpoint_past_the_limit_is_refused_with_its_length() {
        let agent = Agent::busy();
        let len = encode(&agent.s).expect("it fits").bytes.len() as u64;
        assert_eq!(
            encode_within(&agent.s, len),
            Ok(encode(&agent.s).expect("it fits"))
        );
        assert_eq!(encode_within(&agent.s, len - 1), Err(TooLarge { len }));
    }

    /// `agents-checkpoint-deltas` decision 8: the state is written straight
    /// into the checkpoint's buffer, which never passes the limit; past it
    /// the rest is only counted, so the refusal still names the length.
    #[test]
    fn a_checkpoint_past_the_limit_is_refused_while_it_is_written() {
        use std::io::Write;
        let mut out = b"head".to_vec();
        let mut limited = Limited::new(&mut out, 10);
        limited.write_all(b"123456").expect("it writes");
        limited.write_all(b"789").expect("past the room, counted");
        limited.write_all(b"0").expect("counted");
        assert_eq!(limited.over(), 4);
        assert_eq!(out, b"head123456");
        // A whole checkpoint a byte past its limit leaves no more than the
        // limit in its buffer before it is refused.
        let agent = Agent::busy();
        let len = encode(&agent.s).expect("it fits").bytes.len() as u64;
        let mut out = Vec::new();
        assert_eq!(encode_into(&agent.s, &mut out, len - 1), Err(TooLarge { len }));
        assert!((out.len() as u64) < len, "{} bytes held", out.len());
    }

    #[test]
    fn a_full_log_a_full_partial_line_and_a_full_prompt_fit_in_64_mib() {
        let mut agent = Agent::ready();
        agent.prompt("go");
        // Entries of text that escapes to twice its length, up to just
        // below the log's bound (16 MiB encoded), where it is largest.
        // Agent and thought chunks alternate, so each is an entry of its own.
        let piece = "\"".repeat(32 * 1024);
        let thought = update(json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": piece}}));
        while agent.s.transcript.encoded_len() <= limits::LOG_LIMIT - 300 * 1024 {
            agent.feed(&chunk(&piece));
            agent.feed(&thought);
        }
        assert_eq!(agent.s.transcript.dropped(), 0, "no trim yet");
        assert!(agent.s.transcript.encoded_len() <= limits::LOG_LIMIT);
        assert!(agent.s.transcript.encoded_len() > limits::LOG_LIMIT - 512 * 1024);
        agent.prompt(&"q".repeat(limits::MAX_PROMPT));
        assert!(matches!(agent.s.transcript.slot(), Slot::Waiting { .. }));
        agent.s.process.lines = Lines::restore(
            Partial::Collecting(vec![b'"'; super::super::lines::MAX_LINE + 1]),
            0,
        );
        let bytes = encode(&agent.s).expect("it fits in 96 MiB").bytes;
        assert!(
            (bytes.len() as u64) < MAX_CHECKPOINT_LEN / 2,
            "{}",
            bytes.len()
        );
        assert_eq!(decode(&bytes, agent.now).expect("it reads"), agent.s);
    }

    /// A format 2 checkpoint written before a replay grouped a tool entry's
    /// items, one item a `tool_items` event, still decodes to the same
    /// session (`agents-event-bounds` task 2.3).
    #[test]
    fn a_format_2_checkpoint_written_with_one_item_an_event_still_decodes() {
        let mut agent = Agent::ready();
        agent.prompt("go");
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Read", "kind": "read", "status": "completed",
            "content": [
                {"type": "content", "content": {"type": "text", "text": "one"}},
                {"type": "content", "content": {"type": "text", "text": "two"}},
                {"type": "content", "content": {"type": "text", "text": "three"}},
            ]})));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let (mut state, partial) = state_of(&bytes);
        let log = state["log"].as_array().expect("a log").clone();
        let mut split = Vec::new();
        let mut grouped = 0;
        for event in log {
            match event["event"].as_str() {
                Some("tool_items") if event["items"].as_array().is_some_and(|items| items.len() > 1) => {
                    grouped += 1;
                    let from = event["from"].as_u64().expect("from");
                    for (at, item) in event["items"].as_array().expect("items").iter().enumerate() {
                        let mut one = event.clone();
                        one["from"] = json!(from + at as u64);
                        one["items"] = json!([item]);
                        split.push(one);
                    }
                }
                Some(_) | None => split.push(event),
            }
        }
        assert_eq!(grouped, 1, "the replay groups the three items");
        state["log"] = Value::Array(split);
        assert_eq!(decode(&rebuild(&state, &partial), agent.now).expect("it reads"), agent.s);
    }

    // --- checkpoints that don't read ------------------------------------

    /// A phase this core doesn't know (a later build's) is adopted as a
    /// conversation that could not be restored, its agent left running.
    #[test]
    fn an_unknown_phase_is_adopted_as_not_restored() {
        let agent = Agent::ready();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["phase"] = json!({"phase": "logging_out", "method": "m"});
        let adopted = adopt(&rebuild(&state, &partial), false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Err(Unreadable::Field { name: "phase" }));
        assert_not_restored(&adopted);
    }

    #[test]
    fn a_newer_format_is_adopted_as_a_conversation_that_could_not_be_restored() {
        let mut bytes = encode(&Agent::busy().s).expect("it fits").bytes;
        bytes[4..6].copy_from_slice(&3u16.to_be_bytes());
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, Instant::now());
        assert_eq!(adopted.restored, Err(Unreadable::Format { format: 3 }));
        assert_not_restored(&adopted);
        let entries = entries(&adopted.session);
        assert!(matches!(&entries[0], Entry::Notice { text, .. }
            if text.contains("format 3") && text.contains("reads format 2")));
    }

    #[test]
    fn bytes_that_arent_a_checkpoint_are_adopted_as_not_restored() {
        for (bytes, why) in [
            (&b"BAC"[..], Unreadable::Short { len: 3 }),
            (&b"\x1bc\x1b[2Jhello there"[..], Unreadable::NotACheckpoint),
            (
                &b"BACP\x00\x02B\x00\x00\x00\x00\x00\x00\x00\x09{}"[..],
                Unreadable::Truncated,
            ),
            (
                &b"BACP\x00\x00\x00\x00\x00\x00"[..],
                Unreadable::Format { format: 0 },
            ),
        ] {
            let adopted = adopt(bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, Instant::now());
            assert_eq!(adopted.restored, Err(why));
            assert_not_restored(&adopted);
        }
    }

    #[test]
    fn a_session_that_wasnt_restored_refuses_prompts_and_ignores_its_agent() {
        let adopted = adopt(
            b"garbage!!!!!",
            false,
            "/home/u/src",
            "0.3.0",
            PathStyle::Posix,
            Instant::now(),
        );
        let mut session = adopted.session;
        let now = Instant::now();
        let out = step(
            &mut session,
            Input::Command(Command::prompt("hi")),
            now,
        );
        assert_eq!(
            out.reply,
            Some(Err(Refused::Failed {
                message: NOT_RESTORED.into()
            }))
        );
        let out = step(&mut session, Input::Stdout(&chunk("ignored")), now);
        assert!(out.events.is_empty() && out.stdin.is_empty());
        assert!(out.release.is_none(), "the agent is left running");
    }

    #[test]
    fn a_state_that_names_an_entry_the_log_doesnt_hold_is_unreadable() {
        let agent = Agent::busy();
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let mut bad_run = state.clone();
        bad_run["run"] = json!({"kind": "agent", "entry": 99});
        // Its message's mark is a number, when it is there.
        let mut bad_mark = state.clone();
        bad_mark["run"]["message"] = json!("m1");
        assert_eq!(decode(&rebuild(&bad_mark, &partial), agent.now), Err(Unreadable::Field { name: "run" }));
        let mut bad_permission = state.clone();
        bad_permission["rpc"]["permissions"] = json!([[1, 0]]);
        // The tool calls aren't stored: they are the log's (decision 2).
        for (state, name, entry) in [(bad_run, "run", 99), (bad_permission, "permissions", 1)] {
            assert_eq!(
                decode(&rebuild(&state, &partial), agent.now),
                Err(Unreadable::Entry {
                    name,
                    entry: EntryId(entry)
                })
            );
        }
    }

    /// `agents-form-elicitation` task 2.6: a waiting question's id is kept
    /// in `rpc.questions` and answered after a restore by its own id; a
    /// checkpoint with no question has no `questions` field.
    #[test]
    fn a_waiting_question_round_trips_and_is_answered_by_its_own_id() {
        let mut agent = Agent::busy();
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert!(state["rpc"].get("questions").is_none(), "{state}");
        agent.feed(b"\n");
        agent.feed(&question(json!("q1")));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let entry = agent
            .s
            .rpc
            .asked(crate::acp::rpc::Ask::Question)
            .map(|(entry, _)| entry)
            .next()
            .expect("a question");
        assert_eq!(state["rpc"]["questions"], json!([[entry.0, "q1"]]));
        let mut restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let out = step(
            &mut restored,
            Input::Command(Command::Reply {
                entry,
                reply: brindle_remote_protocol::client::Reply::Skip,
            }),
            agent.now,
        );
        assert_eq!(out.reply, Some(Ok(())));
        let lines = sent(&out.stdin);
        assert_eq!(lines[0]["id"], "q1");
        assert_eq!(lines[0]["result"]["action"], "decline");
    }

    /// `agents-form-elicitation` decision 15: a secret answer never reaches
    /// a checkpoint, and the restored log reads it hidden.
    #[test]
    fn a_secret_answer_never_reaches_a_checkpoint() {
        let mut agent = Agent::busy();
        agent.feed(b"\n");
        agent.feed(&line(
            json!({"jsonrpc": "2.0", "id": "q", "method": "elicitation/create",
                    "params": {"sessionId": "s1", "mode": "form", "message": "Your pin?",
                               "requestedSchema": {"type": "object", "properties": {
                                   "pin": {"type": "string", "_meta": {"codex": {"isSecret": true}}}}}}}),
        ));
        let entry = agent
            .s
            .rpc
            .asked(crate::acp::rpc::Ask::Question)
            .map(|(entry, _)| entry)
            .next()
            .expect("a question");
        let mut values = std::collections::BTreeMap::new();
        values.insert("pin".to_owned(), json!("hunter2"));
        let out = step(
            &mut agent.s,
            Input::Command(Command::Reply {
                entry,
                reply: brindle_remote_protocol::client::Reply::Submit { values },
            }),
            agent.now,
        );
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(sent(&out.stdin)[0]["result"]["content"], json!({"pin": "hunter2"}));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        assert!(!bytes.windows(7).any(|window| window == b"hunter2"));
        let restored = agent.round_trip();
        let Some(brindle_transcript::Entry::Question { outcome, .. }) = restored.transcript.entry(entry) else {
            panic!("no question");
        };
        assert_eq!(
            *outcome,
            Some(brindle_transcript::QuestionOutcome::Answered {
                values: [("pin".to_owned(), brindle_transcript::FormValue::Hidden)].into_iter().collect()
            })
        );
    }

    /// `agents-form-elicitation` task 2.7: the agent's own turn rides in
    /// the log, so a checkpoint taken while it runs restores it running,
    /// and the agent's later `idle` ends it.
    #[test]
    fn the_agents_own_turn_round_trips_running() {
        let status = |kind: &str| {
            update(json!({"sessionUpdate": "session_info_update",
                "_meta": {"codex": {"threadStatus": {"type": kind}}}}))
        };
        let mut agent = Agent::ready();
        let out = agent.feed(&status("active"));
        assert_eq!(out.checkpoint, Some(reduce::Moment::AgentTurn));
        assert_eq!(agent.s.transcript.agent_turn(), brindle_transcript::AgentTurn::Running);
        let mut restored = agent.round_trip();
        assert_eq!(restored, agent.s);
        let out = step(&mut restored, Input::Stdout(&status("idle")), agent.now);
        assert!(out.events.contains(&brindle_transcript::Event::AgentTurn {
            state: brindle_transcript::AgentTurn::Idle
        }));
        assert_eq!(restored.transcript.agent_turn(), brindle_transcript::AgentTurn::Idle);
    }

    #[test]
    fn a_checkpoint_whose_questions_and_log_disagree_is_unreadable() {
        let mut agent = Agent::busy();
        agent.feed(b"\n");
        agent.feed(&question(json!("q1")));
        let entry = agent
            .s
            .rpc
            .asked(crate::acp::rpc::Ask::Question)
            .map(|(entry, _)| entry)
            .next()
            .expect("a question");
        let permission = agent
            .s
            .rpc
            .asked(crate::acp::rpc::Ask::Permission)
            .map(|(entry, _)| entry)
            .next()
            .expect("a permission");
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        // The log's waiting question isn't awaited.
        let mut forgotten = state.clone();
        forgotten["rpc"].as_object_mut().expect("rpc").remove("questions");
        // A question awaited at an entry that isn't one.
        let mut misplaced = state.clone();
        misplaced["rpc"]["questions"] = json!([[entry.0, "q1"], [1, "q2"]]);
        // A permission's entry kept as a question.
        let mut crossed = state.clone();
        crossed["rpc"]["permissions"] = json!([]);
        crossed["rpc"]["questions"] = json!([[permission.0, "p1"], [entry.0, "q1"]]);
        for (bad, name, at) in [
            (forgotten, "questions", entry),
            (misplaced, "questions", EntryId(1)),
            (crossed, "questions", permission),
        ] {
            let refused = decode(&rebuild(&bad, &partial), agent.now);
            assert_eq!(refused, Err(Unreadable::Entry { name, entry: at }), "{bad}");
        }
        // One entry waiting twice isn't a checkpoint this core wrote.
        let mut twice = state;
        twice["rpc"]["questions"] = json!([[permission.0, "p1"], [entry.0, "q1"]]);
        assert_eq!(
            decode(&rebuild(&twice, &partial), agent.now),
            Err(Unreadable::Field { name: "questions" })
        );
    }

    /// The converse of the check above (`agents-process-lifecycle`
    /// decision 3): a pending permission request in the log that `Rpc`
    /// doesn't await could never be answered, so the checkpoint is refused.
    #[test]
    fn a_checkpoint_with_a_pending_permission_rpc_doesnt_await_is_unreadable() {
        let agent = Agent::busy();
        let entry = *agent.s.rpc.waiting().keys().next().expect("a request");
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["rpc"]["permissions"] = json!([]);
        let refused = decode(&rebuild(&state, &partial), agent.now);
        assert_eq!(
            refused,
            Err(Unreadable::Entry {
                name: "permissions",
                entry
            })
        );
        assert_eq!(
            refused.unwrap_err().to_string(),
            format!("its checkpoint's permissions and its log disagree about entry {entry}")
        );
    }

    #[test]
    fn another_acp_version_is_unreadable() {
        let agent = Agent::ready();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["acp"] = json!(2);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Acp { version: 2 })
        );
    }

    #[test]
    fn a_log_that_doesnt_fold_is_unreadable() {
        let agent = Agent::busy();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let log = state["log"].as_array_mut().expect("an array");
        log.insert(0, log[0].clone());
        assert!(matches!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Log { .. })
        ));
    }

    #[test]
    fn requests_that_dont_hold_together_are_unreadable() {
        let agent = Agent::busy();
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        state["rpc"]["next_id"] = json!(3);
        assert_eq!(
            decode(&rebuild(&state, &partial), agent.now),
            Err(Unreadable::Rpc {
                parts: BadParts::IdNotBelowNext
            })
        );
    }

    #[test]
    fn line_bytes_beside_a_partial_that_isnt_collected_are_unreadable() {
        let mut agent = Agent::ready();
        agent.s.process.lines = Lines::restore(Partial::Resyncing { len: 3 }, 10);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(
            decode(&rebuild(&state, b"abc"), agent.now),
            Err(Unreadable::StrayBytes { len: 3 })
        );
    }

    #[test]
    fn a_missing_field_is_unreadable_naming_it() {
        let agent = Agent::ready();
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        for name in [
            "acp",
            "cwd",
            "version",
            "phase",
            "log",
            "rpc",
            "run",
            "tool_epoch",
            "bad_lines",
            "lines",
        ] {
            let mut state = state.clone();
            state.as_object_mut().expect("an object").remove(name);
            assert_eq!(
                decode(&rebuild(&state, &partial), agent.now),
                Err(Unreadable::Field { name }),
                "{name}"
            );
        }
    }

    // --- format 2: segments (agents-log-paging decision 7) ----------------

    #[test]
    fn a_base_and_three_segments_decode_to_the_live_session_the_last_record_winning() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("first"));
        stored.saw(agent.feed(&chunk("Working on ")));
        stored.saw(agent.feed(&chunk("it")));
        stored.append(&agent.s);
        stored.saw(agent.feed(&update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Write", "kind": "edit", "status": "pending"}),
        )));
        stored.saw(agent.feed(&permission(json!("p1"))));
        stored.saw(agent.prompt("second"));
        stored.saw(agent.feed(b"{\"jsonrpc\":\"2.0\",\"method\":\"session/up"));
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        assert_eq!(stored.decode(agent.now).rpc.waiting().len(), 1);
        // The partial line completes, the turn ends and the permission goes:
        // the last record's partial, phase and requests win.
        stored.saw(agent.feed(b"date\",\"params\":{\"sessionId\":\"s1\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\" done\"}}}}\n"));
        stored.saw(agent.feed(&result(3, json!({"stopReason": "end_turn"}))));
        agent.s.methods = creating().s.methods;
        stored.append(&agent.s);
        assert_eq!(stored.seq, 3);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert!(matches!(decoded.process.lines.partial(), Partial::Collecting(bytes) if bytes.is_empty()));
        assert_eq!(decoded.methods.len(), 2);
    }

    // --- `agents-air-background-work` task 3.6: subagents and tasks -------

    /// A line on ACP session `session`.
    fn on(session: &str, update: Value) -> Vec<u8> {
        line(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": update}}))
    }

    fn child_said(session: &str, text: &str) -> Vec<u8> {
        on(session, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}))
    }

    fn spawned(child: &str) -> Vec<u8> {
        on("s1", json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": child,
            "name": format!("Worker {child}"), "task": "look"}))
    }

    /// Mid-turn with a subagent `c1` that said something, ran a command and
    /// waits on a permission request, an ended subagent `c2`, and two
    /// background tasks, one ended.
    fn with_children(stored: &mut Stored, agent: &mut Agent) {
        stored.saw(agent.prompt("go"));
        stored.saw(agent.feed(&spawned("c1")));
        stored.saw(agent.feed(&child_said("c1", "Looking ")));
        stored.saw(agent.feed(&child_said("c1", "around")));
        stored.saw(agent.feed(&on("c1", json!({"sessionUpdate": "tool_call", "toolCallId": "k1",
            "title": "ls", "kind": "execute", "status": "in_progress"}))));
        stored.saw(agent.feed(&line(json!({"jsonrpc": "2.0", "id": "cp1", "method": "session/request_permission",
            "params": {"sessionId": "c1", "toolCall": {"toolCallId": "k1",
                "rawInput": {"command": "ls -la", "cwd": "/elsewhere", "timeout": 5}},
                "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}}))));
        stored.saw(agent.feed(&spawned("c2")));
        stored.saw(agent.feed(&child_said("c2", "Done.")));
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "subagent_state_update",
            "subagentSessionId": "c2", "state": "completed"}))));
        for id in ["b1", "b2"] {
            stored.saw(agent.feed(&update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": id,
                "name": id, "taskType": "shell", "canStop": true}))));
        }
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b2",
            "state": "completed"}))));
    }

    #[test]
    fn subagents_their_logs_and_waiting_requests_and_the_tasks_round_trip_whole_and_in_segments() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("first"));
        stored.append(&agent.s);
        with_children(&mut stored, &mut agent);
        assert_eq!(agent.s.children.full_logs(), 2);
        assert_eq!(agent.s.rpc.children_waiting().len(), 1);
        assert_eq!(agent.s.task_ends, ["b2"]);
        // Whole.
        assert_eq!(agent.round_trip(), agent.s);
        // As segments, the child logs from their events alone.
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        stored.saw(agent.feed(&child_said("c1", " more")));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        let log = decoded.children.log(ThreadId(1)).expect("c1's log");
        let said: Vec<&str> = log
            .transcript
            .entries()
            .filter_map(|(_, entry)| match entry {
                Entry::Agent { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(said, ["Looking around", " more"]);
        // Where each started, a call that messaged one, and a message no
        // call sent, whole and in a segment
        // (`agents-messaged-line-from-call`, 2.2).
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "m1", "title": "SendMessage",
            "kind": "other", "status": "pending", "rawInput": {"to": "Worker c2", "message": "again"},
            "_meta": {"claudeCode": {"toolName": "SendMessage"}}}))));
        for (generation, task) in [(2, "again"), (3, "once more")] {
            stored.saw(agent.feed(&on("s1", json!({"sessionUpdate": "subagent_spawned",
                "subagentSessionId": format!("c2:generation:{generation}"), "name": "Worker", "task": task}))));
        }
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert_eq!(agent.round_trip(), agent.s);
        let marks: Vec<Entry> = entries(&decoded)
            .into_iter()
            .filter(|entry| matches!(entry, Entry::Subagent { .. } | Entry::SubagentMessage { .. }))
            .collect();
        let sent_by = decoded.process.book.tools["m1"];
        let hint = ToolHint::Message { thread: ThreadId(2), text: "again".into() };
        assert!(matches!(decoded.transcript.entry(sent_by), Some(Entry::Tool { hint: Some(held), .. }) if *held == hint));
        assert_eq!(
            marks,
            [
                Entry::Subagent { thread: ThreadId(1) },
                Entry::Subagent { thread: ThreadId(2) },
                Entry::SubagentMessage { thread: ThreadId(2), task: Some("once more".into()) },
            ]
        );
        // A core restart adopts it with the child's log, and the adopted
        // session goes on: the child's request is answered.
        let adopted = adopt(&stored.bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(
            adopted.session.children.log(ThreadId(1)).map(|log| &log.transcript),
            agent.s.children.log(ThreadId(1)).map(|log| &log.transcript)
        );
        let mut restored = Agent::with(adopted.session, agent.now);
        let (entry, _) = restored.s.children.log(ThreadId(1)).expect("a log").transcript.entries()
            .find(|(_, entry)| matches!(entry, Entry::Permission { .. })).expect("the request");
        let out = restored.step(Input::Command(Command::AnswerSubagent { thread: ThreadId(1), entry,
            option: Some("allow".into()) }));
        assert_eq!(out.reply, Some(Ok(())));
        assert!(String::from_utf8_lossy(&out.stdin).contains("\"cp1\""));
    }

    /// `agents-breadcrumb-menus` task 2.4: a log made short between two
    /// records, its trim and its cut carried by the segment, reads back
    /// short; whole too.
    #[test]
    fn a_child_log_made_short_or_begun_between_records_follows_the_last_records_children() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        for _ in 0..3 {
            stored.saw(agent.feed(&child_said("c2", &"\"".repeat(60 * 1024))));
        }
        stored.append(&agent.s);
        // Four more children: the fifth log makes ended `c2`'s short, and
        // the sixth, no other having ended, starts so.
        for child in ["c3", "c4", "c5", "c6"] {
            stored.saw(agent.feed(&spawned(child)));
            stored.saw(agent.feed(&child_said(child, "hi")));
        }
        for thread in [2, 6] {
            assert_eq!(agent.s.children.log(ThreadId(thread)).map(|log| log.size), Some(LogSize::Short), "{thread}");
        }
        for kind in ["trimmed", "cut"] {
            assert!(stored.threads.iter().any(|(_, event)| event.kind() == kind), "a segment with a {kind}");
        }
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        assert_eq!(agent.round_trip(), agent.s);
        // A full log's size is left out, as every log's was before.
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let sizes: Vec<&Value> = state["children"]["sessions"].as_array().expect("sessions").iter()
            .map(|session| &session["log"]["size"]).collect();
        assert_eq!(sizes, [&Value::Null, &json!("short"), &Value::Null, &Value::Null, &Value::Null, &json!("short")]);
    }

    /// `agents-breadcrumb-menus` task 2.4: a state an older core wrote may
    /// hold a subagent whose log it dropped, or, after a rewind, only the
    /// record of one. Each reads with an empty short log, so it can be
    /// watched, and takes what the agent says next; the record's old `log`
    /// field is ignored.
    #[test]
    fn an_older_states_dropped_logs_read_as_empty_short_ones() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        stored.saw(agent.feed(&spawned("c3")));
        let (mut state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        // c2 ended with its log dropped, c3 runs with none, and c4, thread
        // 4, is a record a rewind left.
        for (at, thread) in [(1, "2"), (2, "3")] {
            state["children"]["sessions"][at].as_object_mut().expect("a session").remove("log");
            state["child_logs"].as_object_mut().expect("logs").remove(thread);
        }
        state["children"]["next"] = json!(5);
        let log = state["log"].as_array_mut().expect("a log");
        for event in log.iter_mut().filter(|event| event["event"] == "child") {
            let kept = event["child"]["thread"] == 1;
            event["child"]["log"] = json!(if kept { "kept" } else { "dropped" });
        }
        log.push(json!({"event": "child", "child": {"thread": 4, "name": "Old", "task": "look",
            "state": {"state": "ended", "end": {"end": "disconnected"}}, "log": "dropped"}}));
        let session = decode(&rebuild(&state, &partial), agent.now).expect("an older state reads");
        let of = |thread| session.children.log(ThreadId(thread)).expect("a log");
        assert_eq!((of(1).size, of(1).transcript.entries().count()), (LogSize::Full, 3));
        let ended = |stop| brindle_transcript::TurnState::Ended { stop };
        let turns = [
            (2, ended(brindle_transcript::StopReason::EndTurn)),
            (3, brindle_transcript::TurnState::Working),
            (4, brindle_transcript::TurnState::failed("the agent stopped reporting this subagent")),
        ];
        for (thread, turn) in turns {
            let log = of(thread);
            assert_eq!((log.size, log.transcript.entries().count(), log.transcript.dropped()), (LogSize::Short, 0, 0));
            assert_eq!(*log.transcript.turn(), turn, "thread {thread}");
            assert!(session.thread_log(ThreadId(thread)).is_some());
        }
        assert_eq!(session.asks(), agent.s.asks(), "c1's request still waits");
        let mut restored = Agent::with(session, agent.now);
        restored.feed(&child_said("c3", "still here"));
        assert_eq!(restored.s.children.log(ThreadId(3)).map(|log| log.transcript.entries().count()), Some(1));
        assert_eq!(restored.round_trip(), restored.s);
    }

    /// Every way a subagent's log is cut or trimmed, with requests coming,
    /// answered, withdrawn, and stopped, subagents ending and coming back,
    /// and the core restarting at any step (OpenSpec change
    /// `agents-breadcrumb-menus`, task 2.4): after
    /// every step the session reads back from a whole checkpoint, and at
    /// some from the base and its segments, exactly as it was, with the
    /// same requests waiting. A checkpoint that names an entry a cut took
    /// wouldn't read. Each request is answered once, and never with an
    /// option but by the person.
    #[test]
    fn a_checkpoint_reads_back_after_every_step_of_busy_subagents() {
        let (mut trims, mut cuts, mut answered, mut restarts) = (0, 0, 0, 0);
        for seed in 1..=6u64 {
            let mut rng = Rng(0x5eed_0b5e ^ (seed << 40));
            let mut agent = Agent::ready();
            let mut stored = Stored::whole(&agent.s);
            stored.saw(agent.prompt("go"));
            // Four quiet ones take the full logs, so the busy ones' are
            // short and are trimmed and cut often.
            for child in ["q0", "q1", "q2", "q3", "c0", "c1", "c2", "c3", "c4"] {
                stored.saw(agent.feed(&spawned(child)));
            }
            let mut next = 100u64;
            let mut answers: BTreeMap<u64, Vec<Value>> = BTreeMap::new();
            let mut chosen: BTreeSet<u64> = BTreeSet::new();
            for at in 0..140 {
                let child = format!("c{}", rng.below(5));
                let quotes = |len: usize| "\"".repeat(len);
                let out = match rng.below(16) {
                    0 | 1 => agent.feed(&spawned(&child)),
                    2 => agent.feed(&update(json!({"sessionUpdate": "subagent_state_update",
                        "subagentSessionId": child, "state": "completed"}))),
                    3..=5 => agent.feed(&child_said(&child, &quotes(rng.below(20 * 1024)))),
                    6 | 7 => {
                        let content = match rng.below(3) {
                            0 => json!([{"type": "terminal", "terminalId": format!("{child}-t")}]),
                            1 => json!([{"type": "content", "content": {"type": "text", "text": quotes(40 * 1024)}}]),
                            _ => json!([{"type": "diff", "path": "/w/a", "oldText": "o\n".repeat(rng.below(8000)),
                                "newText": "n\n"}, {"type": "terminal", "terminalId": format!("{child}-t")}]),
                        };
                        agent.feed(&on(&child, json!({"sessionUpdate": "tool_call", "toolCallId": format!("k{}", rng.below(3)),
                            "title": "Run", "kind": "execute", "status": "in_progress", "content": content})))
                    }
                    8 | 9 => agent.feed(&on(&child, json!({"sessionUpdate": "tool_call_update",
                        "toolCallId": format!("k{}", rng.below(3)), "_meta": {"terminal_output_delta":
                            {"terminal_id": format!("{child}-t"), "data": format!("{}\n", quotes(rng.below(30 * 1024)))}}}))),
                    10..=12 => {
                        next += 1;
                        let title = quotes(if rng.below(4) == 0 { 60 * 1024 } else { 20 });
                        agent.feed(&line(json!({"jsonrpc": "2.0", "id": next, "method": "session/request_permission",
                            "params": {"sessionId": child, "toolCall": {"toolCallId": format!("k{}", rng.below(3)), "title": title},
                                "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}})))
                    }
                    13 => match agent.s.rpc.children_waiting().first().cloned() {
                        Some(held) => {
                            let id = held.id.to_value().as_u64().expect("our id");
                            chosen.insert(id);
                            answered += 1;
                            let answer = || Command::AnswerSubagent { thread: held.thread, entry: held.entry,
                                option: Some("allow".into()) };
                            let out = agent.step(Input::Command(answer()));
                            assert_eq!(out.reply, Some(Ok(())));
                            let again = agent.step(Input::Command(answer()));
                            assert!(matches!(again.reply, Some(Err(_))) && again.stdin.is_empty(), "answered once");
                            out.then(again)
                        }
                        None => continue,
                    },
                    14 if rng.below(3) == 0 => agent.step(Input::Command(Command::Cancel)),
                    14 => match agent.s.rpc.children_waiting().last().cloned() {
                        Some(held) => agent.feed(&line(json!({"jsonrpc": "2.0", "method": "$/cancel_request",
                            "params": {"requestId": held.id.to_value()}}))),
                        None => continue,
                    },
                    _ => {
                        // The core restarts from what it stored.
                        restarts += 1;
                        stored.append(&agent.s);
                        let restored = stored.decode(agent.now);
                        assert_eq!(restored.asks(), agent.s.asks());
                        agent = Agent::with(restored, agent.now);
                        stored = Stored::whole(&agent.s);
                        continue;
                    }
                };
                for sent in out.stdin.split(|byte| *byte == b'\n').filter(|sent| !sent.is_empty()) {
                    let sent: Value = serde_json::from_slice(sent).expect("a line");
                    if let (Some(id), Some(result)) = (sent["id"].as_u64(), sent.get("result")) {
                        answers.entry(id).or_default().push(result["outcome"].clone());
                    }
                }
                let out = stored.saw(out);
                trims += out.threads.iter().filter(|(_, event)| event.kind() == "trimmed").count();
                cuts += out.threads.iter().filter(|(_, event)| event.kind() == "cut").count();
                reduce::check_children(&agent.s);
                let restored = agent.round_trip();
                assert_eq!(restored, agent.s, "seed {seed}, step {at}");
                assert_eq!(restored.asks(), agent.s.asks(), "seed {seed}, step {at}");
                if rng.below(4) == 0 {
                    stored.append(&agent.s);
                    assert_eq!(stored.decode(agent.now), agent.s, "seed {seed}, step {at}, from segments");
                }
            }
            let waiting: BTreeSet<u64> =
                agent.s.rpc.children_waiting().iter().filter_map(|held| held.id.to_value().as_u64()).collect();
            for id in 101..=next {
                let given = answers.get(&id).map(Vec::as_slice).unwrap_or_default();
                match given {
                    // Still waiting, or for a subagent never announced,
                    // which is the main conversation's or nobody's.
                    [] => {}
                    [only] => {
                        assert!(!waiting.contains(&id), "seed {seed}: {id} answered and still waiting");
                        assert_eq!(only["outcome"] == "selected", chosen.contains(&id), "seed {seed}: {id} is {only}");
                    }
                    more => panic!("seed {seed}: {id} answered {} times", more.len()),
                }
            }
        }
        assert!(trims > 20 && cuts > 20 && answered > 10 && restarts > 10, "{trims} {cuts} {answered} {restarts}");
    }

    /// A seeded XorShift.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    #[test]
    fn a_clear_cuts_the_children_their_logs_and_the_tasks_and_keeps_the_thread_count() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        let out_for = |agent: &Agent, purpose: crate::acp::rpc::Purpose| {
            *agent.s.rpc.outgoing().iter().find(|(_, held)| **held == purpose).expect("a request out").0
        };
        let prompt = out_for(&agent, crate::acp::rpc::Purpose::Prompt);
        assert_eq!(stored.saw(agent.step(Input::Command(Command::Clear))).reply, Some(Ok(())));
        stored.saw(agent.feed(&result(prompt, json!({"stopReason": "cancelled"}))));
        let new = out_for(&agent, crate::acp::rpc::Purpose::NewSession);
        stored.saw(agent.feed(&result(new, json!({"sessionId": "s2"}))));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert!(decoded.children.sessions.is_empty() && decoded.transcript.tasks().is_empty());
        assert_eq!(decoded.children.next, ThreadId(3), "thread ids go on");
    }

    #[test]
    fn a_state_with_children_this_core_wouldnt_write_doesnt_read() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let bad = |change: &dyn Fn(&mut Value)| {
            let mut state = state.clone();
            change(&mut state);
            decode(&rebuild(&state, &partial), agent.now)
        };
        let field = |name| Err(Unreadable::Field { name });
        assert_eq!(bad(&|state| state["children"]["next"] = json!(1)), field("children"));
        assert_eq!(bad(&|state| state["children"]["sessions"][1]["thread"] = json!(1)), field("children"));
        assert_eq!(bad(&|state| state["children"]["sessions"][0]["session"] = json!("")), field("children"));
        assert_eq!(bad(&|state| state["children"]["sessions"][0]["log"]["size"] = json!("huge")), field("children"));
        assert_eq!(bad(&|state| state["children"]["past"] = json!([{"thread": 2}])), field("children"));
        // More full logs than a core keeps, or more subagents.
        let past = |count: u32, size: Option<&str>| -> Value {
            (10..10 + count)
                .map(|thread| match size {
                    Some(size) => json!({"thread": thread, "log": {"tool_epoch": 1, "size": size}}),
                    None => json!({"thread": thread, "log": {"tool_epoch": 1}}),
                })
                .collect()
        };
        let with_past = |past: Value| bad(&|state| {
            state["children"]["next"] = json!(200);
            state["children"]["past"] = past.clone();
        });
        assert!(with_past(past(2, None)).is_ok());
        assert_eq!(with_past(past(3, None)), field("children"));
        assert!(with_past(past(62, Some("short"))).is_ok());
        assert_eq!(with_past(past(63, Some("short"))), field("children"));
        assert_eq!(bad(&|state| state["task_ends"] = json!("b2")), field("task_ends"));
        // A waiting request the child's log doesn't show, and the converse.
        assert!(matches!(bad(&|state| state["rpc"]["child_permissions"][0][1] = json!(1)),
            Err(Unreadable::Entry { name: "child_permissions", .. })));
        assert!(matches!(bad(&|state| { state["rpc"].as_object_mut().unwrap().remove("child_permissions"); }),
            Err(Unreadable::Entry { name: "child_permissions", .. })));
    }

    /// `agents-messaged-line-from-call`, review N3: a checkpoint of the
    /// build before it (36ac1aa7, as #357 merged it) still reads, whole and
    /// with a segment: its message entries have a `name` and the `call` that
    /// sent them, its calls no message hint, and its open run no mark.
    #[test]
    fn a_checkpoint_with_the_older_message_entries_reads() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "m1", "title": "SendMessage",
            "kind": "other", "status": "completed", "rawInput": {"to": "Worker c2", "message": "again"}}))));
        let sent_by = agent.s.process.book.tools["m1"];
        let resume = |generation: u32, task: &str| {
            on("s1", json!({"sessionUpdate": "subagent_spawned", "name": "Worker", "task": task,
                "subagentSessionId": format!("c2:generation:{generation}")}))
        };
        stored.saw(agent.feed(&resume(2, "again")));
        // The base holds one message and the segment another, so both forms
        // of a record are read.
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(&resume(3, "")));
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "agent_message_chunk", "messageId": "a1",
            "content": {"type": "text", "text": "Asked"}}))));
        stored.append(&agent.s);

        let mut rewritten = 0;
        let records: Vec<_> = records(&stored.bytes)
            .into_iter()
            .map(|(kind, mut state, partial)| {
                let key = if state.get("events").is_some() { "events" } else { "log" };
                for event in state[key].as_array_mut().expect("the log's events") {
                    assert!(event["entry"].get("hint").is_none(), "{event}");
                    if event["entry"]["type"] == "subagent_message" {
                        event["entry"]["name"] = json!("Worker");
                        if event["entry"].get("task").is_some() {
                            event["entry"]["call"] = json!(sent_by.0);
                        }
                        rewritten += 1;
                    }
                }
                if let Some(run) = state["run"].as_object_mut() {
                    run.remove("message");
                }
                (kind, state, partial)
            })
            .collect();
        assert_eq!((records.len(), rewritten), (2, 2));
        let adopted = adopt(&chain(&records), false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session.transcript, agent.s.transcript);
        let mut restored = Agent::with(adopted.session, agent.now);
        restored.feed(&update(json!({"sessionUpdate": "agent_message_chunk", "messageId": "a1",
            "content": {"type": "text", "text": " it."}})));
        assert_eq!(entries(&restored.s).last(), Some(&Entry::agent("Asked it.".to_owned())));
        assert_eq!(restored.round_trip(), restored.s, "written again in the new form");
    }

    /// `agents-subagent-spawn-line` task 1.3, in the form
    /// `agents-messaged-line-from-call` gives it: where a subagent was
    /// started and messaged, by a call or none, reads back; an entry or a
    /// call's hint naming a subagent never announced, or with a text past
    /// its bound, doesn't, in the main log or a subagent's.
    #[test]
    fn a_subagent_entry_this_core_wouldnt_write_doesnt_read() {
        use crate::acp::limits::MAX_CHILD_TASK;
        use brindle_transcript::{Event, ToolKind, ToolStatus};
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        with_children(&mut stored, &mut agent);
        let messaged = |thread: u32, task: usize| Entry::SubagentMessage {
            thread: ThreadId(thread),
            task: Some("t".repeat(task)),
        };
        let sent = |thread: u32, text: usize| {
            let mut call = Entry::tool("m1".into(), "SendMessage".into(), ToolKind::Other, ToolStatus::Completed);
            if let Entry::Tool { hint, .. } = &mut call {
                *hint = Some(ToolHint::Message { thread: ThreadId(thread), text: "t".repeat(text) });
            }
            call
        };
        // `entry` after what the log holds, in the main log or c1's.
        let read = |thread: Option<ThreadId>, entry: Entry| {
            let mut session = agent.s.clone();
            let log = match thread {
                None => &mut session.transcript,
                Some(thread) => &mut session.children.log_mut(thread).expect("a log").transcript,
            };
            log.apply(&Event::Added { id: log.next_id(), entry }).expect("an entry");
            decode(&encode(&session).expect("it fits").bytes, agent.now).map(|_| ())
        };
        for thread in [None, Some(ThreadId(1))] {
            let log = match thread {
                None => &agent.s.transcript,
                Some(thread) => &agent.s.children.log(thread).expect("a log").transcript,
            };
            let refused = Err(Unreadable::Entry { name: "subagents", entry: log.next_id() });
            for good in [Entry::Subagent { thread: ThreadId(2) }, messaged(2, MAX_CHILD_TASK), sent(2, MAX_CHILD_TASK)] {
                assert_eq!(read(thread, good), Ok(()));
            }
            for bad in [
                Entry::Subagent { thread: ThreadId(3) },
                messaged(3, 1),
                messaged(1, MAX_CHILD_TASK + 1),
                sent(3, 1),
                sent(1, MAX_CHILD_TASK + 1),
            ] {
                assert_eq!(read(thread, bad.clone()), refused, "{bad:?}");
            }
        }
    }

    /// OpenSpec change `agents-prompt-context`, task 2.5: a held prompt's
    /// attachments and the store's next id round-trip as a base and as a
    /// base with segments, the last record's store winning.
    #[test]
    fn a_held_prompt_with_attachments_round_trips_as_a_base_and_with_segments() {
        use brindle_transcript::{Attachment, AttachmentId, HoldReason};
        let mut agent = Agent::ready();
        *agent.s.store_mut() = reduce::Store {
            root: "/c".into(),
            name: "s".into(),
            next: 1,
            keep_days: 14,
            home: None,
            windows: false,
        };
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("first"));
        let id = agent.s.store_mut().take_id();
        let attachments = vec![
            Attachment::Text {
                id,
                name: "cargo test".into(),
                bytes: 10,
                at: None,
            },
            Attachment::Link {
                path: "~/a.rs".into(),
                name: "a.rs".into(),
                at: None,
            },
        ];
        stored.saw(agent.step(Input::Command(Command::Prompt {
            text: "second".into(),
            attachments: attachments.clone(),
        })));
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        stored.saw(agent.step(Input::Command(Command::Cancel)));
        stored.saw(agent.feed(&result(3, json!({"stopReason": "cancelled"}))));
        assert_eq!(
            *agent.s.transcript.slot(),
            Slot::Held {
                text: "second".into(),
                reason: HoldReason::Cancelled,
                attachments
            }
        );
        assert_eq!(agent.s.store_mut().take_id(), AttachmentId(2));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert_eq!(decoded.store().next, 3);
        assert_eq!(agent.round_trip(), agent.s);
    }

    /// `agents-transcript-verbosity` 2.1: a checkpoint keeps a notice's
    /// weight, `detail` and `normal` alike.
    #[test]
    fn a_checkpoint_keeps_a_notices_weight() {
        let mut agent = Agent::ready();
        // One that can't be typed: the `detail` count.
        let commands: Vec<Value> = ["c0", "two words"]
            .iter()
            .map(|name| json!({"name": name, "description": "d"}))
            .collect();
        agent.feed(&update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands})));
        agent.feed(b"hello world\n");
        agent.feed(&chunk("hi"));
        let weights = |session: &AgentSession| -> Vec<NoticeWeight> {
            entries(session)
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Notice { weight, .. } => Some(weight),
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
        };
        assert_eq!(weights(&agent.s), [NoticeWeight::Detail, NoticeWeight::Normal]);
        assert_eq!(weights(&agent.round_trip()), [NoticeWeight::Detail, NoticeWeight::Normal]);
    }

    #[test]
    fn a_segment_written_while_logging_in_round_trips() {
        let mut agent = creating();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(&auth_error(2, "Authentication required")));
        stored.append(&agent.s);
        assert!(matches!(stored.decode(agent.now).phase, Phase::LoginRequired(_)));
        assert_eq!(stored.decode(agent.now), agent.s);
        stored.saw(login_cmd(&mut agent, "oauth-personal"));
        stored.append(&agent.s);
        assert!(matches!(stored.decode(agent.now).phase, Phase::LoggingIn { .. }));
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    #[test]
    fn a_segment_written_during_a_muted_load_round_trips() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("first"));
        stored.saw(agent.feed(&chunk("Done.")));
        stored.saw(agent.feed(&result(3, json!({"stopReason": "end_turn"}))));
        stored.saw(agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        }));
        stored.append(&agent.s);
        stored.saw(agent.step(Input::Restart));
        stored.saw(agent.spawned());
        stored.saw(agent.feed(&result(
            4,
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
        )));
        stored.saw(agent.feed(&chunk("replayed")));
        stored.saw(agent.feed(&permission(json!(9))));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert!(matches!(
            decoded.phase,
            Phase::Loading {
                replay: Replay::Muted { updates: 1 },
                ..
            }
        ));
        assert_eq!(decoded, agent.s);
    }

    #[test]
    fn a_segment_written_after_a_retitle_round_trips_with_the_title() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "title": "Hello.txt file creation"}))));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert_eq!(
            decoded.transcript.conversation().and_then(|c| c.title.as_deref()),
            Some("Hello.txt file creation")
        );
    }

    #[test]
    fn appended_text_is_merged_per_entry_within_a_chunk_and_folds_the_same() {
        let a = EntryId(1);
        let b = EntryId(2);
        let appended = |id, text: &str| Event::Appended {
            id,
            text: text.into(),
        };
        let events = [
            appended(a, "one "),
            appended(a, "two"),
            appended(b, "x"),
            appended(a, "three"),
        ];
        assert_eq!(
            merged(events.to_vec()),
            [appended(a, "one two"), appended(b, "x"), appended(a, "three")]
        );
        let half = "y".repeat(TEXT_CHUNK / 2 + 1);
        assert_eq!(
            merged(vec![appended(a, &half), appended(a, &half)]).len(),
            2,
            "a merge never passes TEXT_CHUNK"
        );
        // A run of chunks makes a segment of a few events that folds to the
        // same text.
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("go"));
        for n in 0..200 {
            stored.saw(agent.feed(&chunk(&format!("piece {n} "))));
        }
        let unsaved = stored.unsaved.len();
        stored.append(&agent.s);
        let mut rest = &stored.bytes[PREFIX_LEN..];
        next_record(&mut rest).expect("a base");
        let segment = next_record(&mut rest).expect("a record").expect("a segment");
        let state: Value = serde_json::from_slice(segment.state).expect("JSON");
        let written = state["events"].as_array().expect("events").len();
        assert!(written < unsaved / 10, "{written} of {unsaved}");
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    #[test]
    fn a_format_2_checkpoint_out_of_order_or_cut_short_is_adopted_as_not_restored() {
        let agent = Agent::ready();
        let base = encode(&agent.s).expect("it fits").bytes;
        let (state, _) = state_of(&base);
        let mut segment_state = state.clone();
        if let Some(object) = segment_state.as_object_mut() {
            object.remove("log");
            object.insert("events".into(), json!([]));
        }
        let header = base[..PREFIX_LEN].to_vec();
        let joined = |parts: &[&[u8]]| parts.concat();
        let segment = |seq| record(SEGMENT, seq, &segment_state, &[]);
        let cases: Vec<(Vec<u8>, Unreadable)> = vec![
            (header.clone(), Unreadable::NoBase),
            (joined(&[&header, &segment(0)]), Unreadable::NoBase),
            (
                joined(&[&header, &record(b'X', 0, &state, &[])]),
                Unreadable::RecordKind { kind: b'X' },
            ),
            (
                joined(&[&base, &record(BASE, 1, &state, &[])]),
                Unreadable::RecordKind { kind: BASE },
            ),
            (
                joined(&[&header, &record(BASE, 1, &state, &[])]),
                Unreadable::Sequence {
                    expected: 0,
                    found: 1,
                },
            ),
            (
                joined(&[&base, &segment(2)]),
                Unreadable::Sequence {
                    expected: 1,
                    found: 2,
                },
            ),
            (
                joined(&[&base, &segment(1)[..7]]),
                Unreadable::Truncated,
            ),
            (base[..base.len() - 1].to_vec(), Unreadable::Truncated),
        ];
        for (bytes, why) in cases {
            let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
            assert_eq!(adopted.restored, Err(why));
            assert_not_restored(&adopted);
        }
        // The segment itself reads.
        let fine = joined(&[&base, &segment(1)]);
        assert_eq!(decode(&fine, agent.now), Ok(agent.s.clone()));
    }

    #[test]
    fn the_new_refusals_read_as_what_went_wrong() {
        assert_eq!(
            Unreadable::NoBase.to_string(),
            "its checkpoint doesn't start with its base"
        );
        assert_eq!(
            Unreadable::RecordKind { kind: b'X' }.to_string(),
            "its checkpoint has a record of unknown kind 0x58"
        );
        assert_eq!(
            Unreadable::Sequence {
                expected: 2,
                found: 3
            }
            .to_string(),
            "its checkpoint's record 3 came where record 2 was due, so a part of it is missing"
        );
        assert_eq!(
            Unreadable::PartialGap { from: 5, held: 3 }.to_string(),
            "its checkpoint's partial line continues from byte 5, and the record before it held 3"
        );
    }

    #[test]
    fn a_checkpoint_with_a_title_and_a_login_adopts() {
        let mut agent = Agent::ready();
        agent.s.methods = creating().s.methods;
        agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "title": "Hello.txt file creation"})));
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        agent.feed(&auth_error(3, "expired"));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session, agent.s);
        assert!(matches!(adopted.session.phase, Phase::LoginRequired(_)));
    }

    /// `agents-tool-content` decision 2: the `acp` field restores the
    /// session's dialect, and the pinned bytes below decode to it.
    #[test]
    fn a_checkpoint_restores_its_dialect() {
        let agent = Agent::ready();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        assert_eq!(state_of(&bytes).0["acp"], 1);
        let session = decode(&bytes, agent.now).expect("it decodes");
        assert_eq!(session.rpc.dialect(), Dialect::newest());
        assert_eq!(session.rpc.dialect().version(), 1);
        let session = decode(&unhex(PINNED), Instant::now()).expect("it decodes");
        assert_eq!(session.rpc.dialect().version(), 1);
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

    #[test]
    fn a_small_sessions_format_2_bytes_are_pinned() {
        let session = AgentSession::new("/w".into(), "0.3.0".into(), PathStyle::Posix);
        let bytes = encode(&session).expect("it fits").bytes;
        assert_eq!(hex(&bytes), PINNED);
        assert_eq!(decode(&bytes, Instant::now()), Ok(session));
    }

    /// `BACP`, format 2, a base record numbered 0 with the state's length,
    /// the delta-shaped state (`agents-checkpoint-deltas`), and no partial
    /// line.
    const PINNED: &str = concat!(
        "4241435000024200000000000001417b22616370223a312c22637764223a222f7722",
        "2c2276657273696f6e223a22302e332e30222c227068617365223a7b227068617365",
        "223a22737061776e696e67227d2c22727063223a7b226e6578745f6964223a312c22",
        "6f7574676f696e67223a5b5d2c227065726d697373696f6e73223a5b5d7d2c227275",
        "6e223a6e756c6c2c22746f6f6c5f65706f6368223a312c226261645f6c696e657322",
        "3a302c226c696e6573223a7b227061727469616c223a22636f6c6c656374696e6722",
        "2c22636f76657273223a307d2c22736c6f74223a6e756c6c2c2273747265616d223a",
        "302c226c6f67223a5b7b226576656e74223a227475726e222c227374617465223a7b",
        "227475726e223a2269646c65227d7d2c7b226576656e74223a226167656e74222c22",
        "7374617465223a7b226167656e74223a227374617274696e67227d7d5d7d00000000",
    );

    /// A base and two segments (`agents-checkpoint-deltas` decisions 3 and
    /// 4): the first segment holds a partial line whole, the second its
    /// next bytes from where the first left off, and the login methods,
    /// which changed.
    #[test]
    fn a_base_and_two_segments_are_pinned() {
        let mut agent = Agent::new();
        agent.spawned();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(b"{\"jsonrpc\":\"2.0\","));
        stored.append(&agent.s);
        stored.saw(agent.feed(b"\"id\":1,"));
        agent.s.methods = creating().s.methods;
        stored.append(&agent.s);
        let records = records(&stored.bytes);
        assert_eq!(records[2].1["lines"]["from"], 17);
        assert_eq!(records[2].2, b"\"id\":1,");
        assert_eq!(records[2].1["methods"].as_array().map(Vec::len), Some(2));
        assert_eq!(hex(&stored.bytes), PINNED_CHAIN);
        assert_eq!(decode(&unhex(PINNED_CHAIN), agent.now), Ok(agent.s));
    }

    /// The base (no partial line), a segment holding the partial line's 17
    /// bytes whole, and one holding its next 7 from byte 17 and the
    /// methods.
    const PINNED_CHAIN: &str = concat!(
        "42414350000242000000000000014a7b22616370223a312c22637764223a222f686f",
        "6d652f752f737263222c2276657273696f6e223a22302e332e30222c227068617365",
        "223a7b227068617365223a22737061776e696e67227d2c22727063223a7b226e6578",
        "745f6964223a322c226f7574676f696e67223a5b5d2c227065726d697373696f6e73",
        "223a5b5d7d2c2272756e223a6e756c6c2c22746f6f6c5f65706f6368223a312c2262",
        "61645f6c696e6573223a302c226c696e6573223a7b227061727469616c223a22636f",
        "6c6c656374696e67222c22636f76657273223a307d2c22736c6f74223a6e756c6c2c",
        "2273747265616d223a302c226c6f67223a5b7b226576656e74223a227475726e222c",
        "227374617465223a7b227475726e223a2269646c65227d7d2c7b226576656e74223a",
        "226167656e74222c227374617465223a7b226167656e74223a227374617274696e67",
        "227d7d5d7d000000005300000001000000f77b22616370223a312c22637764223a22",
        "2f686f6d652f752f737263222c2276657273696f6e223a22302e332e30222c227068",
        "617365223a7b227068617365223a22737061776e696e67227d2c22727063223a7b22",
        "6e6578745f6964223a322c226f7574676f696e67223a5b5d2c227065726d69737369",
        "6f6e73223a5b5d7d2c2272756e223a6e756c6c2c22746f6f6c5f65706f6368223a31",
        "2c226261645f6c696e6573223a302c226c696e6573223a7b227061727469616c223a",
        "22636f6c6c656374696e67222c22636f76657273223a31377d2c22736c6f74223a6e",
        "756c6c2c2273747265616d223a302c226576656e7473223a5b5d7d000000117b226a",
        "736f6e727063223a22322e30222c53000000020000019f7b22616370223a312c2263",
        "7764223a222f686f6d652f752f737263222c2276657273696f6e223a22302e332e30",
        "222c227068617365223a7b227068617365223a22737061776e696e67227d2c227270",
        "63223a7b226e6578745f6964223a322c226f7574676f696e67223a5b5d2c22706572",
        "6d697373696f6e73223a5b5d7d2c2272756e223a6e756c6c2c22746f6f6c5f65706f",
        "6368223a312c226261645f6c696e6573223a302c226c696e6573223a7b2270617274",
        "69616c223a22636f6c6c656374696e67222c22636f76657273223a32342c2266726f",
        "6d223a31377d2c22736c6f74223a6e756c6c2c2273747265616d223a302c226d6574",
        "686f6473223a5b7b226964223a226f617574682d706572736f6e616c222c226e616d",
        "65223a224c6f6720696e207769746820476f6f676c65222c226b696e64223a226167",
        "656e74227d2c7b226964223a22636c69222c226e616d65223a22434c49222c226b69",
        "6e64223a227465726d696e616c222c2261726773223a5b222d2d6c6f67696e225d2c",
        "22656e76223a7b2241223a2231227d7d5d2c226576656e7473223a5b5d7d00000007",
        "226964223a312c",
    );

    /// The base record a build before `agents-checkpoint-deltas` wrote for
    /// a new session: a `tools` map and no `tool_epoch`.
    const PINNED_BEFORE_DELTAS: &str = concat!(
        "4241435000024200000000000001267b22616370223a312c22637764223a222f77222c2276657273",
        "696f6e223a22302e332e30222c227068617365223a7b227068617365223a22737061776e696e6722",
        "7d2c22727063223a7b226e6578745f6964223a312c226f7574676f696e67223a5b5d2c227065726d",
        "697373696f6e73223a5b5d7d2c2272756e223a6e756c6c2c22746f6f6c73223a7b7d2c226261645f",
        "6c696e6573223a302c226c696e6573223a7b227061727469616c223a22636f6c6c656374696e6722",
        "2c22636f76657273223a307d2c226c6f67223a5b7b226576656e74223a227475726e222c22737461",
        "7465223a7b227475726e223a2269646c65227d7d2c7b226576656e74223a226167656e74222c2273",
        "74617465223a7b226167656e74223a227374617274696e67227d7d5d7d00000000",
    );

    // --- the delta shape (agents-checkpoint-deltas) ---------------------

    /// Decision 1: a checkpoint of the earlier shape, or of format 1, isn't
    /// read; its session is adopted as not restored.
    #[test]
    fn a_checkpoint_from_before_the_delta_shape_is_unreadable() {
        let before = unhex(PINNED_BEFORE_DELTAS);
        assert_eq!(
            decode(&before, Instant::now()),
            Err(Unreadable::Field { name: "tool_epoch" })
        );
        let adopted = adopt(&before, false, "/w", "0.3.0", PathStyle::Posix, Instant::now());
        assert_not_restored(&adopted);
        let mut format_1 = before[..PREFIX_LEN].to_vec();
        format_1[5] = 1;
        format_1.extend_from_slice(b"\x00\x00\x00\x02{}");
        assert_eq!(
            decode(&format_1, Instant::now()),
            Err(Unreadable::Format { format: 1 })
        );
        assert_eq!(
            Unreadable::Format { format: 1 }.to_string(),
            "its checkpoint is in format 1, and this terminal server reads format 2"
        );
    }

    #[test]
    fn a_record_without_an_epoch_is_unreadable() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("go"));
        stored.append(&agent.s);
        let good = records(&stored.bytes);
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at].1.as_object_mut().expect("an object").remove("tool_epoch");
            assert_eq!(
                decode(&chain(&bad), agent.now),
                Err(Unreadable::Field { name: "tool_epoch" }),
                "record {at}"
            );
        }
        assert_eq!(decode(&chain(&good), agent.now), Ok(agent.s));
    }

    /// Decision 2: no record writes the tool calls, so a segment's size
    /// doesn't grow with them.
    #[test]
    fn a_segment_carries_no_tool_index_and_its_size_doesnt_grow_with_the_tool_calls() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("go"));
        stored.append(&agent.s);
        let mut sizes = Vec::new();
        for call in 1..=2000 {
            stored.saw(agent.feed(&update(json!({"sessionUpdate": "tool_call",
                "toolCallId": format!("toolu_{call:024}"), "title": "Read", "kind": "read",
                "status": "pending"}))));
            let before = stored.bytes.len();
            stored.append(&agent.s);
            // The first with as many calls held for the permission rules as
            // there may be (`agents-permission-rules`).
            if call == 40 || call == 2000 {
                let (mut state, _) = record_at(&stored.bytes[before..]);
                assert_eq!(state["heard_calls"].as_array().map(Vec::len), Some(crate::acp::reduce::MAX_HEARD_CALLS));
                assert!(state.get("tools").is_none(), "{state}");
                let events = state["events"].to_string().len();
                let object = state.as_object_mut().expect("an object");
                object.remove("events");
                object.remove("heard_calls");
                object["lines"]["covers"] = json!(0);
                sizes.push((stored.bytes.len() - before - events, state));
            }
        }
        assert_eq!(agent.s.process.book.tools.len(), 2000);
        let [(early, early_state), (late, late_state)] = &sizes[..] else {
            panic!("two segments");
        };
        assert_eq!(early_state, late_state, "the same but for the events and covers");
        assert!(late <= &(early + 8), "{early} bytes then {late}, past the events");
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    #[test]
    fn a_restored_session_rebuilds_its_tool_index_from_the_log_and_epoch() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        agent.prompt("go");
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Read", "kind": "read", "status": "pending"})));
        agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        restarted(&mut agent, &mut stored);
        assert!(matches!(agent.s.phase, Phase::Ready { .. }), "{:?}", agent.s.phase);
        let epoch = agent.s.process.book.tool_epoch;
        assert!(epoch > EntryId::FIRST);
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Read again", "kind": "read", "status": "pending"})));
        let second = agent.s.process.book.tools["c1"];
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let (state, _) = state_of(&bytes);
        assert_eq!(state["tool_epoch"], epoch.0);
        assert!(state.get("tools").is_none());
        let decoded = decode(&bytes, agent.now).expect("it reads");
        assert_eq!(decoded.process.book.tool_epoch, epoch);
        assert_eq!(
            decoded.process.book.tools,
            std::collections::BTreeMap::from([("c1".to_owned(), second)])
        );
        assert_eq!(decoded, agent.s);
    }

    /// Decision 3: a long line arriving in pieces is written once, each
    /// segment holding the bytes since the last.
    #[test]
    fn a_long_line_is_written_once_across_its_segments_and_decodes_whole() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("edit"));
        stored.append(&agent.s);
        let line = update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Edit", "kind": "edit", "status": "pending",
            "content": [{"type": "diff", "path": "/w/a", "newText": "x".repeat(1 << 20)}]}));
        let body = &line[..line.len() - 1];
        let (mut written, mut fed) = (0, 0);
        for piece in body.chunks(64 * 1024) {
            stored.saw(agent.feed(piece));
            fed += piece.len();
            let before = stored.bytes.len();
            stored.append(&agent.s);
            let (state, partial) = record_at(&stored.bytes[before..]);
            let from = state["lines"]["from"].as_u64().unwrap_or(0) as usize;
            assert_eq!((from, from + partial.len()), (written, fed));
            written += partial.len();
            assert_eq!(stored.decode(agent.now), agent.s);
        }
        assert_eq!(written, body.len(), "each byte once");
        stored.saw(agent.feed(b"\n"));
        stored.append(&agent.s);
        let decoded = stored.decode(agent.now);
        assert_eq!(decoded, agent.s);
        assert!(decoded.process.book.tools.contains_key("c1"));
    }

    /// Feeds `bytes`, appends a segment and returns its `lines` and line
    /// bytes, checking the chain decodes to the session.
    fn append_lines(agent: &mut Agent, stored: &mut Stored, bytes: &[u8]) -> (Value, Vec<u8>) {
        if !bytes.is_empty() {
            stored.saw(agent.feed(bytes));
        }
        let before = stored.bytes.len();
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        let (state, partial) = record_at(&stored.bytes[before..]);
        (state["lines"].clone(), partial)
    }

    #[test]
    fn a_partial_line_that_ended_or_was_cut_resets_its_delta() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b"{\"jsonrpc\"");
        assert_eq!((lines.get("from"), &bytes[..]), (None, &b"{\"jsonrpc\""[..]));
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b":\"2.0\"");
        assert_eq!((&lines["from"], &bytes[..]), (&json!(10), &b":\"2.0\""[..]));
        // The line ends and another starts: written whole.
        let (lines, bytes) =
            append_lines(&mut agent, &mut stored, b",\"method\":\"x\"}\n{\"a");
        assert_eq!((lines.get("from"), &bytes[..]), (None, &b"{\"a"[..]));
        // Cut, then resyncing: no bytes, and the next line is whole.
        let covers = agent.s.process.lines.covers();
        let scan = crate::acp::scan::Scan::new();
        agent.s.process.lines = Lines::restore(Partial::TooLong { len: 9 << 20, scan }, covers + (9 << 20));
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b"");
        assert_eq!((&lines["partial"], lines.get("from"), bytes.len()), (&json!("too_long"), None, 0));
        let covers = agent.s.process.lines.covers();
        agent.s.process.lines = Lines::restore(Partial::Resyncing { len: 3 }, covers);
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b"");
        assert_eq!((&lines["partial"], bytes.len()), (&json!("resyncing"), 0));
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b"zz\n{\"q");
        assert_eq!((&lines["partial"], lines.get("from"), &bytes[..]), (&json!("collecting"), None, &b"{\"q"[..]));
        let (lines, bytes) = append_lines(&mut agent, &mut stored, b"\"");
        assert_eq!((&lines["from"], &bytes[..]), (&json!(3), &b"\""[..]));
    }

    /// `agents-checkpoint-partial-line` decision 1: what each segment says
    /// it wrote of the partial line, beside the bytes its record carries
    /// (which `Stored::append` checks are the same).
    #[test]
    fn a_segment_says_what_it_wrote_of_the_partial_line() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        // The base collected nothing: the first segment writes the line whole.
        stored.saw(agent.feed(b"{\"jsonrpc\""));
        assert_eq!(stored.append(&agent.s), LineWritten::Whole { len: 10 });
        // Grown in the same process: only the bytes past those stored.
        stored.saw(agent.feed(b":\"2.0\""));
        assert_eq!(stored.append(&agent.s), LineWritten::Continued { added: 6 });
        // Not grown since: a continuation that added nothing.
        assert_eq!(stored.append(&agent.s), LineWritten::Continued { added: 0 });
        // It ends and another starts: the new line whole.
        stored.saw(agent.feed(b",\"method\":\"x\"}\n{\"a"));
        assert_eq!(stored.append(&agent.s), LineWritten::Whole { len: 3 });
        // Over long: only its scan, no bytes.
        let covers = agent.s.process.lines.covers();
        let scan = crate::acp::scan::Scan::new();
        agent.s.process.lines = Lines::restore(Partial::TooLong { len: 9 << 20, scan }, covers + (9 << 20));
        assert_eq!(stored.append(&agent.s), LineWritten::None);
        // Resyncing: none.
        let covers = agent.s.process.lines.covers();
        agent.s.process.lines = Lines::restore(Partial::Resyncing { len: 3 }, covers);
        assert_eq!(stored.append(&agent.s), LineWritten::None);
        // A line after it: whole, then continued.
        stored.saw(agent.feed(b"zz\n{\"q"));
        assert_eq!(stored.append(&agent.s), LineWritten::Whole { len: 3 });
        stored.saw(agent.feed(b"\""));
        assert_eq!(stored.append(&agent.s), LineWritten::Continued { added: 1 });
        // The line ended and nothing of the next came: an empty line whole.
        stored.saw(agent.feed(b"}\n"));
        assert_eq!(stored.append(&agent.s), LineWritten::Whole { len: 0 });
        assert_eq!(stored.decode(agent.now), agent.s);

        // A new agent process (`tool_epoch`), or a line that started
        // elsewhere, is written whole even at the same length.
        let last = LineMark { epoch: EntryId(4), start: 100, len: 50 };
        let grown = LineMark { len: 80, ..last };
        assert_eq!(line_written(Some(grown), line_from(Some(grown), Some(last))), LineWritten::Continued { added: 30 });
        let other_process = LineMark { epoch: EntryId(9), ..grown };
        assert_eq!(
            line_written(Some(other_process), line_from(Some(other_process), Some(last))),
            LineWritten::Whole { len: 80 }
        );
        let elsewhere = LineMark { start: 120, ..grown };
        assert_eq!(line_written(Some(elsewhere), line_from(Some(elsewhere), Some(last))), LineWritten::Whole { len: 80 });
        let shorter = LineMark { len: 20, ..last };
        assert_eq!(line_written(Some(shorter), line_from(Some(shorter), Some(last))), LineWritten::Whole { len: 20 });
        assert_eq!(line_written(None, line_from(None, Some(last))), LineWritten::None);
    }

    // agents-air-session-management 3.4: what the agent declares, the
    // anchors and cursors as patches, and a rewind out kept without its
    // client request.

    /// Ready in `s1` with an agent that does all of AIR's session
    /// management; "one" answered as message `m1`, then "two" with cursor
    /// `c2` (fork and rewind) after it, each step noted in `stored` once
    /// it is made.
    fn managing() -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1,
                "agentCapabilities": {"loadSession": true,
                    "sessionCapabilities": {"resume": {}, "list": {}, "fork": {}, "close": {}}},
                "agentInfo": {"name": "fake", "version": "1.0"},
                "_meta": {"jetbrains": {"air": {"version": 1,
                    "capabilities": ["sessionIndex", "sessionArchive", "sessionRename", "sessionRewind"]}}}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn said_as(text: &str, message: &str) -> Vec<u8> {
        update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "messageId": message}))
    }

    /// One turn of `text` answered as `message`, its prompt id 3 on.
    fn turn(agent: &mut Agent, stored: &mut Stored, text: &str, message: &str, cursor: Option<Value>) {
        let out = stored.saw(agent.prompt(text));
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        if let Some(cursor) = cursor {
            stored.saw(agent.feed(&update(cursor)));
        }
        stored.saw(agent.feed(&said_as(text, message)));
        stored.saw(agent.feed(&result(id, json!({"stopReason": "end_turn"}))));
    }

    fn cursor_after(id: &str, message: &str) -> Value {
        json!({"sessionUpdate": "cursor_update", "cursorId": id, "capabilities": {"fork": {}, "rewind": {}},
            "anchor": {"type": "agent_message", "messageId": message, "position": "after"}})
    }

    #[test]
    fn the_declaration_anchors_and_cursors_round_trip_as_a_base_and_with_segments() {
        let mut agent = managing();
        let mut stored = Stored::whole(&agent.s);
        let (base, _) = record_at(&stored.bytes[PREFIX_LEN..]);
        assert_eq!(base["air"], json!({"index": true, "archive": true, "rename": true, "rewind": true}));
        assert_eq!(base["forks"], json!(true));
        assert_eq!(base.get("anchors"), None, "none yet");
        turn(&mut agent, &mut stored, "one", "m1", None);
        stored.append(&agent.s);
        turn(&mut agent, &mut stored, "two", "m2", Some(cursor_after("c2", "m1")));
        let before = stored.bytes.len();
        stored.append(&agent.s);
        // A segment writes what changed: `m2` and `c2`, not `m1`.
        let (segment, _) = record_at(&stored.bytes[before..]);
        let anchors = &segment["anchors"];
        assert_eq!(anchors["messages"].as_object().map(|m| m.keys().cloned().collect::<Vec<_>>()), Some(vec!["m2".to_owned()]));
        assert!(anchors["cursors"].get("c2").is_some());
        assert_eq!(stored.decode(agent.now), agent.s);
        assert_eq!(agent.round_trip(), agent.s);
        assert_eq!(agent.s.anchors.cursors.len(), 1);
        // A clear forgets them, written as `null`s.
        let out = stored.saw(agent.step(Input::Command(Command::Clear)));
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        let out = stored.saw(agent.feed(&result(id, json!({"sessionId": "s2"}))));
        // The old session's close, which isn't kept, answered.
        let close = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        stored.saw(agent.feed(&result(close, json!({}))));
        assert!(agent.s.anchors.messages.is_empty());
        let before = stored.bytes.len();
        stored.append(&agent.s);
        let (segment, _) = record_at(&stored.bytes[before..]);
        assert_eq!(segment["anchors"]["messages"]["m1"], Value::Null);
        assert_eq!(stored.decode(agent.now), agent.s);
    }

    /// `agents-air-background-work` task 2.1: the goal's control rides in
    /// the `air` record, left out when the agent advertised none.
    #[test]
    fn the_goal_control_round_trips_in_the_declaration() {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true},
                "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": [],
                    "goal": {"version": 1, "controlMethod": "_session/goal", "actions": ["set", "pause", "clear"]}}}}}),
        ));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        let stored = Stored::whole(&agent.s);
        let (base, _) = record_at(&stored.bytes[PREFIX_LEN..]);
        assert_eq!(
            base["air"],
            json!({"index": false, "archive": false, "rename": false, "rewind": false, "goal": ["pause", "clear"]})
        );
        assert_eq!(stored.decode(agent.now), agent.s);
        assert_eq!(agent.round_trip(), agent.s);
        let stored = Stored::whole(&managing().s);
        let (base, _) = record_at(&stored.bytes[PREFIX_LEN..]);
        assert_eq!(base["air"].get("goal"), None);
    }

    #[test]
    fn a_restored_rewind_cuts_on_the_late_answer() {
        let mut agent = managing();
        let mut stored = Stored::whole(&agent.s);
        turn(&mut agent, &mut stored, "one", "m1", None);
        turn(&mut agent, &mut stored, "two", "m2", Some(cursor_after("c2", "m1")));
        let two = agent.s.transcript.entries().find_map(|(id, e)| matches!(e, Entry::User { text, .. } if text == "two").then_some(id)).expect("two");
        let out = stored.saw(agent.step(Input::Command(Command::Rewind { req: 9, entry: two })));
        assert_eq!(out.reply, Some(Ok(())));
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        stored.append(&agent.s);
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["rpc"]["outgoing"], json!([[id, "rewind", two.0]]));
        // Restored, the rewind is out with no client to answer.
        let mut restored = Agent::with(stored.decode(agent.now), agent.now);
        assert_eq!(restored.s.rpc.rewinding(), Some(two));
        let out = restored.feed(&result(id, json!({"rewound": true})));
        assert!(out.managed.is_empty(), "no client request waits");
        assert!(out.events.iter().any(|e| matches!(e, Event::Rewound { from } if *from == two)));
        let texts: Vec<Entry> = entries(&restored.s);
        assert!(!texts.iter().any(|e| matches!(e, Entry::User { text, .. } if text == "two")));
        // A refusal after a restore is said in the log.
        let mut restored = Agent::with(stored.decode(agent.now), agent.now);
        restored.feed(&result(id, json!({"rewound": false, "reason": "busy"})));
        assert!(entries(&restored.s).iter().any(|e| matches!(e, Entry::Notice { text, .. } if text.contains("busy"))));
    }

    /// OpenSpec change `agents-remote-control`, task 2.6: each state of
    /// Remote Control round-trips, a change that is out with what the agent
    /// has said of it, which its late answer then settles; a state from
    /// before reads as unknown, and one that doesn't add up is refused.
    #[test]
    fn remote_control_and_a_change_of_it_round_trip() {
        use brindle_transcript::RemoteControl;
        let update = |update: Value| {
            line(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}))
        };
        let said = |text: &str| update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}));
        let mut agent = managing();
        assert_eq!(agent.round_trip().transcript.remote_control(), None);
        agent.feed(&update(json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "remote-control", "description": "d", "input": {"hint": "[session name | off]"}}]})));
        agent.feed(&update(json!({"sessionUpdate": "notice", "severity": "info", "title": "Remote Control connected",
            "description": "At https://claude.ai/code/session_1"})));
        let on = agent.s.transcript.remote_control().cloned();
        assert!(on.as_ref().is_some_and(|state| state.link().is_some()));
        assert_eq!(agent.round_trip(), agent.s);
        let out = agent.step(Input::Command(Command::RemoteControl { on: false }));
        let id = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        assert_eq!(agent.round_trip(), agent.s);
        agent.feed(&said("Remote Control "));
        agent.step(Input::Command(Command::Cancel));
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let before = json!({"remote": "on", "link": "https://claude.ai/code/session_1"});
        let kept = json!({"on": false, "before": before, "said": "Remote Control ", "stopped": true});
        assert_eq!(state["rpc"]["outgoing"], json!([[id, "remote_control", kept]]));
        // The next core takes the rest of the answer.
        let mut restored = Agent::with(agent.round_trip(), agent.now);
        restored.feed(&said("is off."));
        let out = restored.feed(&result(id, json!({"stopReason": "end_turn"})));
        assert_eq!(restored.s.transcript.remote_control(), Some(&RemoteControl::Off));
        assert!(!out.events.iter().any(|event| matches!(event, Event::Added { .. })));
        assert_eq!(restored.round_trip(), restored.s);
        // A change with no state that says so, and one that doesn't read.
        let with = |outgoing: Value| {
            let mut bad = state.clone();
            bad["rpc"]["outgoing"] = outgoing;
            decode(&rebuild(&bad, &partial), agent.now).map(|_| ())
        };
        assert_eq!(with(json!([])), Err(Unreadable::Field { name: "remote_control" }));
        assert_eq!(with(json!([[id, "remote_control", {"on": true}]])), Ok(()));
        for bad in [
            json!([[id, "remote_control"]]),
            json!([[id, "remote_control", {}]]),
            json!([[id, "remote_control", {"on": 1}]]),
            json!([[id, "remote_control", {"on": true, "said": 1}]]),
            json!([[id, "remote_control", {"on": true, "stopped": "yes"}]]),
            json!([[id, "remote_control", {"on": true, "before": {"remote": "changing", "on": true}}]]),
        ] {
            assert_eq!(with(bad.clone()), Err(Unreadable::Field { name: "outgoing" }), "{bad}");
        }
    }

    #[test]
    fn a_fork_archive_or_rename_out_isnt_kept_but_its_id_is() {
        let mut agent = managing();
        let out = agent.step(Input::Command(Command::Fork { req: 1, entry: None }));
        assert_eq!(out.checkpoint, Some(reduce::Moment::BeforeRequest));
        agent.step(Input::Command(Command::Archive { req: 2, conversation: "c9".into(), archived: true }));
        let (state, _) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["rpc"]["outgoing"], json!([]));
        assert_eq!(state["rpc"]["next_id"], json!(agent.s.rpc.next_id()));
    }

    #[test]
    fn a_state_whose_anchors_or_rewind_disagree_with_the_log_is_unreadable() {
        let mut agent = managing();
        let mut stored = Stored::whole(&agent.s);
        turn(&mut agent, &mut stored, "one", "m1", None);
        turn(&mut agent, &mut stored, "two", "m2", Some(cursor_after("c2", "m1")));
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        let mut far = state.clone();
        far["anchors"]["messages"]["m9"] = json!(99);
        let mut not_user = state.clone();
        not_user["anchors"]["cursors"]["c9"] = json!(2);
        let mut forgot = state.clone();
        forgot["anchors"]["cursors"]["nope"] = Value::Null;
        for bad in [far, not_user, forgot] {
            assert_eq!(decode(&rebuild(&bad, &partial), agent.now), Err(Unreadable::Field { name: "anchors" }));
        }
        let mut rewind = state.clone();
        rewind["rpc"]["outgoing"] = json!([[3, "rewind", 2]]);
        assert_eq!(decode(&rebuild(&rewind, &partial), agent.now), Err(Unreadable::Entry { name: "rewind", entry: EntryId(2) }));
        let mut bare = state.clone();
        bare["rpc"]["outgoing"] = json!([[3, "rewind"]]);
        assert_eq!(decode(&rebuild(&bare, &partial), agent.now), Err(Unreadable::Field { name: "outgoing" }));
        let mut air = state;
        air["air"] = json!({"index": true});
        assert_eq!(decode(&rebuild(&air, &partial), agent.now), Err(Unreadable::Field { name: "air" }));
    }

    #[test]
    fn a_checkpoint_with_a_rewind_out_adopts_and_a_truncated_one_says_the_answer_was_lost() {
        let mut agent = managing();
        let mut stored = Stored::whole(&agent.s);
        turn(&mut agent, &mut stored, "one", "m1", None);
        turn(&mut agent, &mut stored, "two", "m2", Some(cursor_after("c2", "m1")));
        let two = agent.s.transcript.entries().find_map(|(id, e)| matches!(e, Entry::User { text, .. } if text == "two").then_some(id)).expect("two");
        agent.step(Input::Command(Command::Rewind { req: 9, entry: two }));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session.rpc.rewinding(), Some(two));
        assert_eq!(adopted.session.anchors, agent.s.anchors);
        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.session.rpc.rewinding(), None);
        assert!(entries(&adopted.session).iter().any(|e| matches!(e, Entry::Notice { text, .. } if text == reduce::REWIND_LOST)));
        assert!(entries(&adopted.session).iter().any(|e| matches!(e, Entry::User { text, .. } if text == "two")), "nothing cut");
    }

    // agents-plans 2.4: the plans as events, the dismissed records as a
    // field written when they change.

    fn plan_line(id: &str, status: &str) -> Vec<u8> {
        update(json!({"sessionUpdate": "plan_update", "plan": {"type": "items", "planId": id,
            "entries": [{"content": "Fix it", "status": status, "priority": "high"}]}}))
    }

    /// Gives a ready session an unnamed checklist, a Markdown plan and a
    /// named checklist it dismissed, each step's events noted in `stored`.
    fn add_plans(agent: &mut Agent, stored: &mut Stored) {
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read the test", "status": "completed", "priority": "medium"},
            {"content": "Fix it", "status": "in_progress", "priority": "medium"}]}))));
        stored.saw(agent.feed(&update(json!({"sessionUpdate": "plan_update", "plan": {"type": "markdown",
            "planId": "design", "content": "# Migration", "path": "/p/PLAN.md"}}))));
        stored.saw(agent.feed(&plan_line("steps", "pending")));
        let out = stored.saw(agent.step(Input::Command(Command::DismissPlan { plan: Some("steps".into()) })));
        assert_eq!(out.reply, Some(Ok(())));
    }

    #[test]
    fn plans_and_a_dismissed_one_round_trip_as_a_base_and_with_segments() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        add_plans(&mut agent, &mut stored);
        assert_eq!(agent.s.transcript.plans().len(), 2);
        assert_eq!(agent.s.dismissed.len(), 1);
        // As a base with segments.
        stored.append(&agent.s);
        assert_eq!(stored.decode(agent.now), agent.s);
        // As a base.
        assert_eq!(agent.round_trip(), agent.s);
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let (state, _) = record_at(&bytes[PREFIX_LEN..]);
        assert_eq!(state["dismissed"].as_array().map(Vec::len), Some(1));
    }

    /// Decision 12: `dismissed` only when it changed; `[]` when emptied;
    /// none in a checkpoint without any.
    #[test]
    fn dismissed_plans_are_written_only_when_they_change_and_emptied_read_empty() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        let (base, _) = record_at(&stored.bytes[PREFIX_LEN..]);
        assert_eq!(base.get("dismissed"), None, "none to write");
        let dismissed_of = |stored: &Stored, before: usize| record_at(&stored.bytes[before..]).0.get("dismissed").cloned();
        stored.saw(agent.feed(&plan_line("steps", "pending")));
        stored.saw(agent.step(Input::Command(Command::DismissPlan { plan: None })));
        let before = stored.bytes.len();
        stored.append(&agent.s);
        assert_eq!(dismissed_of(&stored, before).and_then(|d| d.as_array().map(Vec::len)), Some(1));
        let before = stored.bytes.len();
        stored.saw(agent.prompt("go"));
        stored.append(&agent.s);
        assert_eq!(dismissed_of(&stored, before), None, "unchanged");
        assert_eq!(stored.decode(agent.now).dismissed.len(), 1);
        // The agent moves the plan on: it is back, and the record goes.
        stored.saw(agent.feed(&plan_line("steps", "completed")));
        assert!(agent.s.dismissed.is_empty());
        let before = stored.bytes.len();
        stored.append(&agent.s);
        assert_eq!(dismissed_of(&stored, before), Some(json!([])));
        let decoded = stored.decode(agent.now);
        assert!(decoded.dismissed.is_empty());
        assert_eq!(decoded.transcript.plans().len(), 1);
        assert_eq!(decoded, agent.s);
    }

    /// A format 2 checkpoint written before `agents-plans` has no
    /// `dismissed` and no plan events: it decodes with none.
    #[test]
    fn a_checkpoint_from_before_plans_decodes_with_none() {
        let agent = Agent::busy();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        assert!(!String::from_utf8_lossy(&bytes).contains("dismissed"));
        let decoded = decode(&bytes, agent.now).expect("it reads");
        assert!(decoded.dismissed.is_empty() && decoded.transcript.plans().is_empty());
    }

    /// Decision 4.
    #[test]
    fn methods_are_written_only_when_they_change_and_an_emptied_list_reads_empty() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        let methods_of = |stored: &Stored, before: usize| record_at(&stored.bytes[before..]).0.get("methods").cloned();
        agent.s.methods = creating().s.methods;
        let before = stored.bytes.len();
        stored.append(&agent.s);
        assert_eq!(methods_of(&stored, before).and_then(|m| m.as_array().map(Vec::len)), Some(2));
        let before = stored.bytes.len();
        stored.saw(agent.prompt("go"));
        stored.append(&agent.s);
        assert_eq!(methods_of(&stored, before), None, "unchanged");
        assert_eq!(stored.decode(agent.now).methods.len(), 2);
        agent.s.methods.clear();
        let before = stored.bytes.len();
        stored.append(&agent.s);
        assert_eq!(methods_of(&stored, before), Some(json!([])));
        let decoded = stored.decode(agent.now);
        assert!(decoded.methods.is_empty());
        assert_eq!(decoded, agent.s);
    }

    fn terminal(call: &str, meta: Value) -> Vec<u8> {
        update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "_meta": meta}))
    }

    /// A tool call `call` showing the terminal `terminal`.
    fn command(call: &str, terminal: &str) -> Vec<u8> {
        update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Run",
            "kind": "execute", "content": [{"type": "terminal", "terminalId": terminal}]}))
    }

    #[test]
    fn outputs_are_patched_per_terminal_and_a_closed_one_is_removed() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("run"));
        stored.saw(agent.feed(&command("c1", "t1")));
        stored.saw(agent.feed(&command("c2", "t2")));
        let mut patch = |agent: &mut Agent, bytes: &[u8]| {
            if !bytes.is_empty() {
                stored.saw(agent.feed(bytes));
            }
            let before = stored.bytes.len();
            stored.append(&agent.s);
            assert_eq!(stored.decode(agent.now), agent.s);
            record_at(&stored.bytes[before..]).0.get("outputs").cloned()
        };
        let keys = |patch: Option<Value>| {
            patch.and_then(|patch| Some(patch.as_object()?.keys().cloned().collect::<Vec<_>>()))
        };
        // The two commands opened an output each.
        assert_eq!(keys(patch(&mut agent, b"")), Some(vec!["t1".to_owned(), "t2".to_owned()]));
        let delta = |terminal: &str, data: &str| {
            json!({"terminal_output_delta": {"terminal_id": terminal, "data": data}})
        };
        // A line held in a filter changes its output alone.
        let changed = patch(&mut agent, &terminal("c1", delta("t1", "x")));
        assert_eq!(keys(changed), Some(vec!["t1".to_owned()]));
        let changed = patch(&mut agent, &terminal("c2", delta("t2", "y")));
        assert_eq!(keys(changed), Some(vec!["t2".to_owned()]));
        assert_eq!(patch(&mut agent, b""), None, "nothing changed");
        let closed = patch(&mut agent, &terminal("c1", json!({"terminal_exit":
            {"terminal_id": "t1", "exit_code": 0}})));
        assert_eq!(closed, Some(json!({"t1": null})));
        assert_eq!(agent.s.process.book.outputs.len(), 1);
        assert_eq!(patch(&mut agent, b""), None);
    }

    #[test]
    fn an_outputs_patch_closing_a_terminal_it_doesnt_hold_is_unreadable() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.prompt("run"));
        stored.saw(agent.feed(&command("c1", "t1")));
        stored.saw(agent.feed(&terminal("c1", json!({"terminal_output_delta":
            {"terminal_id": "t1", "data": "x"}}))));
        stored.append(&agent.s);
        stored.saw(agent.feed(&terminal("c1", json!({"terminal_exit":
            {"terminal_id": "t1", "exit_code": 0}}))));
        stored.append(&agent.s);
        let good = records(&stored.bytes);
        assert_eq!(good[2].1["outputs"], json!({"t1": null}));
        assert_eq!(decode(&chain(&good), agent.now), Ok(agent.s.clone()));
        for (at, patch) in [(1, json!({"t9": null})), (2, json!({"t9": null})), (2, json!({"t1": null, "t1x": null}))] {
            let mut bad = good.clone();
            bad[at].1["outputs"] = patch;
            assert_eq!(
                decode(&chain(&bad), agent.now),
                Err(Unreadable::Field { name: "outputs" }),
                "record {at}"
            );
        }
    }

    #[test]
    fn a_segment_whose_partial_doesnt_continue_the_last_is_unreadable() {
        let mut agent = Agent::ready();
        let mut stored = Stored::whole(&agent.s);
        stored.saw(agent.feed(b"{\"a"));
        stored.append(&agent.s);
        stored.saw(agent.feed(b"bc"));
        stored.append(&agent.s);
        let good = records(&stored.bytes);
        assert_eq!(good[2].1["lines"]["from"], 3);
        assert_eq!(decode(&chain(&good), agent.now), Ok(agent.s.clone()));
        // Past what the record before held.
        let mut past = good.clone();
        past[2].1["lines"]["from"] = json!(5);
        // Not where that line started.
        let mut moved = good.clone();
        moved[2].1["lines"]["covers"] = json!(good[2].1["lines"]["covers"].as_u64().unwrap() + 1);
        // After a record that held no line.
        let mut lone = good.clone();
        lone[1].2.clear();
        lone[1].1["lines"]["covers"] = json!(0);
        // A base continuing nothing.
        let mut base = good.clone();
        base[0].1["lines"]["from"] = json!(2);
        base[0].2 = b"xy".to_vec();
        base[0].1["lines"]["covers"] = json!(4);
        for (bad, from, held) in [(past, 5, 3), (moved, 3, 3), (lone, 3, 0), (base, 2, 0)] {
            assert_eq!(
                decode(&chain(&bad), agent.now),
                Err(Unreadable::PartialGap { from, held }),
                "from {from}, held {held}"
            );
        }
        let mut malformed = good;
        malformed[2].1["lines"]["from"] = json!("3");
        assert_eq!(decode(&chain(&malformed), agent.now), Err(Unreadable::Field { name: "lines" }));
    }

    /// The log's pending permission requests are the ones `Rpc` awaits
    /// (`agents-process-lifecycle` decision 3), and a process the session
    /// is done with has nothing out: no permission and no list.
    fn invariant(session: &AgentSession) {
        assert_eq!(
            reduce::pending_permissions(session.transcript()),
            session.rpc.waiting_entries(crate::acp::rpc::Ask::Permission),
            "the log's pending permission requests aren't the ones awaited"
        );
        let closed = match session.phase {
            Phase::Restarting { .. } | Phase::Refused | Phase::Broken | Phase::Exited | Phase::Lost => true,
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. } => false,
        };
        if closed {
            assert!(
                session.rpc.waiting_entries(crate::acp::rpc::Ask::Permission).is_empty() && session.rpc.listing().is_none(),
                "{:?} left requests out: {:?}",
                session.phase,
                session.rpc
            );
        }
    }

    /// `Input::Restart` as the core steps it: after a login demand the old
    /// agent is hung up and the start is made again; once placed, the new
    /// agent's `SPAWNED`, and the answers that bring it to ready. Every
    /// output but the last is noted in `stored`; the last is returned.
    fn restarted(agent: &mut Agent, stored: &mut Stored) -> Output {
        let out = agent.step(Input::Restart);
        if out.reply != Some(Ok(())) {
            return out;
        }
        invariant(&agent.s);
        let mut outs = vec![out];
        if matches!(agent.s.phase, Phase::Restarting { .. }) {
            outs.push(agent.step(Input::Restart));
            invariant(&agent.s);
        }
        outs.push(agent.spawned());
        invariant(&agent.s);
        let request = |out: &Output| {
            sent(&out.stdin)
                .into_iter()
                .find_map(|m| Some((m["method"].as_str()?.to_owned(), m["id"].as_u64()?)))
        };
        if let Some((_, id)) = outs.last().and_then(request) {
            outs.push(agent.feed(&result(
                id,
                json!({"protocolVersion": 1,
                "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}}},
                "agentInfo": {"name": "fake", "version": "1.0"}}),
            )));
        }
        match outs.last().and_then(request) {
            Some((method, id)) if method == "session/new" => {
                outs.push(agent.feed(&result(id, json!({"sessionId": "s1"}))));
            }
            Some((_, id)) => outs.push(agent.feed(&result(id, json!({})))),
            None => {}
        }
        let last = outs.pop().unwrap_or_default();
        for out in outs {
            stored.saw(out);
            invariant(&agent.s);
        }
        last
    }

    /// Random reducer steps checkpointed at random points, whole or
    /// appended: what the holder stores always decodes to the live session,
    /// and the log's pending permission requests are always the ones
    /// awaited. The steps include the ends of an agent process: a login
    /// demand and its restart, an exit and the restart after it, a fault,
    /// answers and withdrawals of permissions, and a list out.
    #[test]
    fn random_steps_checkpointed_whole_or_appended_decode_to_the_live_session() {
        let mut rng = XorShift(0x5eed_5e9e_0000_0002);
        let mut steers = 0;
        for _ in 0..300 {
            // Half take a message into their running turn
            // (`agents-prompt-ghost-text-send-now`).
            let mut agent = if rng.below(2) == 0 { Agent::ready() } else { Agent::steerable() };
            // It offers lists too, so a list can be out when it stops.
            agent.s.lists = true;
            let mut stored = Stored::whole(&agent.s);
            let mut prompt_id = None;
            let mut list_id = None;
            let mut req = 0;
            // A long line arriving in pieces (`agents-checkpoint-deltas`
            // decision 3), and how much of it is fed.
            let mut long: Option<(Vec<u8>, usize)> = None;
            for _ in 0..40 {
                let out = match rng.below(25) {
                    // The waiting prompt sent now, by steering or by
                    // stopping the turn, and the agent's answers.
                    22 => {
                        for text in ["go on", "and then"] {
                            let out = agent.prompt(text);
                            if let Some(id) = sent(&out.stdin).first().and_then(|m| m["id"].as_u64()) {
                                prompt_id = Some(id);
                            }
                            stored.saw(out);
                        }
                        agent.step(Input::Command(Command::SendNow))
                    }
                    23 | 24 => {
                        let answer = match rng.below(4) {
                            0 => json!({"outcome": "injected"}),
                            1 => json!({"outcome": "promptRequired"}),
                            2 => json!({"outcome": "later"}),
                            _ => Value::Null,
                        };
                        match agent.s.rpc.steer_out() {
                            Some(id) if answer.is_null() => agent.feed(&auth_error(id, "no")),
                            Some(id) => {
                                steers += 1;
                                let out = agent.feed(&result(id, answer));
                                if let Some(id) = sent(&out.stdin).first().and_then(|m| m["id"].as_u64()) {
                                    prompt_id = Some(id);
                                }
                                out
                            }
                            None => agent.step(Input::Tick),
                        }
                    }
                    0 => {
                        let out = agent.prompt("go on");
                        if let Some(id) = sent(&out.stdin).first().and_then(|m| m["id"].as_u64()) {
                            prompt_id = Some(id);
                        }
                        out
                    }
                    1 | 2 => agent.feed(&chunk(&"text ".repeat(1 + rng.below(30)))),
                    3 => agent.feed(&update(json!({"sessionUpdate": "agent_thought_chunk",
                        "content": {"type": "text", "text": "hmm"}}))),
                    4 => {
                        let call = format!("c{}", rng.below(4));
                        agent.feed(&update(json!({"sessionUpdate": "tool_call",
                            "toolCallId": call, "title": "Run", "kind": "execute",
                            "status": "pending"})))
                    }
                    5 => {
                        let call = format!("c{}", rng.below(4));
                        agent.feed(&update(json!({"sessionUpdate": "tool_call_update",
                            "toolCallId": call, "status": "completed"})))
                    }
                    6 => agent.feed(&permission(json!(format!("p{}", rng.below(100))))),
                    7 => match prompt_id.take() {
                        Some(id) => agent.feed(&result(id, json!({"stopReason": "end_turn"}))),
                        None => agent.step(Input::Command(Command::Cancel)),
                    },
                    8 => agent.feed(&update(json!({"sessionUpdate": "session_info_update",
                        "title": format!("title {}", rng.below(3))}))),
                    9 => {
                        let line = chunk("split");
                        let at = rng.below(line.len());
                        agent.feed(&line[..at])
                    }
                    10 => agent.feed(b"not json\n"),
                    11 => agent.step(Input::Command(Command::Unqueue)),
                    // A login demand for the prompt out.
                    12 => match prompt_id.take() {
                        Some(id) => agent.feed(&auth_error(id, "log in")),
                        None => agent.step(Input::Tick),
                    },
                    // A restart: after a login demand or an exit, the agent
                    // is started again and brought to ready if it can be.
                    13 => {
                        let out = restarted(&mut agent, &mut stored);
                        // A refused restart leaves what was out.
                        prompt_id = prompt_id.filter(|id| agent.s.rpc.outgoing().contains_key(id));
                        list_id = list_id.filter(|id| agent.s.rpc.outgoing().contains_key(id));
                        out
                    }
                    14 => {
                        prompt_id = None;
                        list_id = None;
                        agent.step(Input::Exited {
                            code: Some(1),
                            stderr: b"gone",
                        })
                    }
                    15 => agent.step(Input::Fault {
                        reason: "random fault".into(),
                    }),
                    16 => match agent.s.rpc.waiting_entries(crate::acp::rpc::Ask::Permission).first() {
                        Some(&entry) => agent.step(Input::Command(Command::Answer {
                            entry,
                            option: Some("allow".into()),
                        })),
                        None => agent.step(Input::Tick),
                    },
                    17 => agent.feed(&line(json!({"jsonrpc": "2.0", "method": "$/cancel_request",
                        "params": {"requestId": format!("p{}", rng.below(100))}}))),
                    18 => {
                        req += 1;
                        let out = agent.step(Input::Command(Command::List { req, cursor: None, archived: false }));
                        if let Some(id) = sent(&out.stdin).first().and_then(|m| m["id"].as_u64()) {
                            list_id = Some(id);
                        }
                        out
                    }
                    19 | 20 => {
                        let (line, fed) = long.get_or_insert_with(|| {
                            let call = format!("c{}", rng.below(4));
                            let text = "z".repeat(1024 * (1 + rng.below(64)));
                            let line = update(json!({"sessionUpdate": "tool_call_update",
                                "toolCallId": call, "content": [{"type": "content",
                                    "content": {"type": "text", "text": text}}]}));
                            (line, 0)
                        });
                        let to = (*fed + 1 + rng.below(16 * 1024)).min(line.len());
                        let out = agent.feed(&line[*fed..to]);
                        *fed = to;
                        if to == line.len() {
                            long = None;
                        }
                        out
                    }
                    _ => match list_id.take() {
                        Some(id) => agent.feed(&result(id, json!({"sessions": []}))),
                        None => agent.step(Input::Tick),
                    },
                };
                stored.saw(out);
                invariant(&agent.s);
                match rng.below(5) {
                    0 => stored = Stored::whole(&agent.s),
                    1 | 2 => {
                        stored.append(&agent.s);
                        // What the segments say they wrote of the partial
                        // line is what they carry
                        // (`agents-checkpoint-partial-line` decision 1).
                        let carried: usize = records(&stored.bytes)
                            .iter()
                            .filter(|(kind, _, _)| *kind == SEGMENT)
                            .map(|(_, _, partial)| partial.len())
                            .sum();
                        assert_eq!(stored.line_reported, carried as u64);
                    }
                    _ => {}
                }
            }
            // A list out isn't checkpointed (`agents-session-list` flag
            // 4): it is answered before the comparison, on a line of its
            // own, since a line left in pieces may have swallowed an
            // earlier answer to it.
            let list_id = agent.s.rpc.outgoing().iter().find_map(|(id, purpose)| {
                matches!(purpose, crate::acp::rpc::Purpose::List { .. }).then_some(*id)
            });
            if let Some(id) = list_id {
                stored.saw(agent.feed(b"\n"));
                stored.saw(agent.feed(&result(id, json!({"sessions": []}))));
                invariant(&agent.s);
            }
            stored.append(&agent.s);
            assert_eq!(stored.decode(agent.now), agent.s);
        }
        assert!(steers > 20, "only {steers} steers were answered");
    }

    // --- fuzz -----------------------------------------------------------

    #[test]
    fn fuzz_decoding_never_panics_on_random_or_mutated_checkpoints() {
        let mut rng = XorShift(0x5eed_ac01_c4ec_0001);
        let now = Instant::now();
        let valid = encode(&Agent::busy().s).expect("it fits").bytes;
        // A base and two segments, so mutations reach format 2's records.
        let segmented = {
            let mut agent = Agent::ready();
            let mut stored = Stored::whole(&agent.s);
            stored.saw(agent.prompt("first"));
            stored.saw(agent.feed(&chunk("Working")));
            stored.append(&agent.s);
            stored.saw(agent.feed(&permission(json!("p1"))));
            stored.append(&agent.s);
            stored.bytes
        };
        // A delta-shaped chain: a long partial line across three segments
        // and an output opened, then closed by a patch.
        let deltas = {
            let mut agent = Agent::ready();
            let mut stored = Stored::whole(&agent.s);
            stored.saw(agent.prompt("run"));
            stored.saw(agent.feed(&command("c1", "t1")));
            stored.saw(agent.feed(&terminal("c1", json!({"terminal_output_delta":
                {"terminal_id": "t1", "data": "x\n"}}))));
            let long = chunk(&"z".repeat(300));
            stored.saw(agent.feed(&long[..100]));
            stored.append(&agent.s);
            stored.saw(agent.feed(&long[100..200]));
            stored.append(&agent.s);
            stored.saw(agent.feed(&long[200..]));
            stored.saw(agent.feed(&terminal("c1", json!({"terminal_exit":
                {"terminal_id": "t1", "exit_code": 0}}))));
            stored.append(&agent.s);
            assert_eq!(stored.decode(agent.now), agent.s);
            stored.bytes
        };
        for round in 0..4500 {
            let valid = match round % 3 {
                0 => &segmented,
                1 => &deltas,
                _ => &valid,
            };
            let bytes: Vec<u8> = match round % 4 {
                // Random bytes, sometimes behind a good header.
                0 => (0..rng.below(64)).map(|_| rng.next() as u8).collect(),
                1 => {
                    let mut bytes = valid[..PREFIX_LEN + rng.below(RECORD_HEADER_LEN)].to_vec();
                    bytes.extend((0..rng.below(256)).map(|_| rng.next() as u8));
                    bytes
                }
                // A valid checkpoint cut short or with bytes flipped.
                2 => valid[..rng.below(valid.len())].to_vec(),
                _ => {
                    let mut bytes = valid.to_vec();
                    for _ in 0..1 + rng.below(4) {
                        let at = rng.below(bytes.len());
                        bytes[at] ^= 1 << rng.below(8);
                    }
                    bytes
                }
            };
            let adopted = adopt(&bytes, round % 2 == 0, "/home/u/src", "0.3.0", PathStyle::Posix, now);
            if adopted.restored.is_ok() {
                // What reads encodes again.
                encode(&adopted.session).expect("it fits");
            }
        }
    }
}
