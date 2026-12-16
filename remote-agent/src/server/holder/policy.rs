//! The holder's policies, as pure functions of what its loop gathers
//! (`fcis R1`): the handlers in `holder.rs` read their state, call these,
//! and apply what comes back. `now` is always an argument.
//!
//! - **Spawns:** which `SPAWN`s, `SPAWN_PIPES` and `SPAWN_RECORD`s are
//!   refused, and with what text ([`spawn_refusal`], [`pipe_spawn_refusal`],
//!   [`record_refusal`]; a record's refused program messages,
//!   [`no_program`]).
//! - **Pipe sessions and older cores:** whether a core is shown a session
//!   ([`shown`]: not a pipe session, below H1 version 3).
//! - **Appended checkpoints:** which `CHECKPOINT_APPEND`s are refused
//!   ([`append_open_refusal`] on the message, [`append_refusal`] at its
//!   `CHECKPOINT_END`), by length and version alone (`process R1`).
//! - **Exits:** when a reaped program's session is finished, its output
//!   drained ([`drained`]).
//! - **Supervision:** when a holder with sessions and no core starts one,
//!   with backoff ([`CoreStart`]).
//! - **Names:** which index a starting holder takes, never one used before
//!   in the server directory ([`first_unused_index`]), and which logs of
//!   holders that are gone it removes ([`stale_logs`]).

use std::fmt;
use std::time::{Duration, Instant};

use brindle_remote_protocol::holder::{MAX_CHECKPOINT_LEN, Spawn, SpawnMode, SpawnPipes};
use brindle_remote_protocol::{SessionId, server_dir};

use super::{CORE_BACKOFF_MAX, CORE_BACKOFF_START, CORE_GRACE};
use crate::pty::{OUTPUT_DRAIN_IDLE, OUTPUT_DRAIN_LIMIT};

/// Why a `SPAWN` is refused; its text is the `SPAWN_FAILED`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpawnRefusal {
    /// The holder was told to `DRAIN`.
    Draining,
    /// It has a session with this id already.
    Exists(SessionId),
    /// The command is there, but empty.
    EmptyCommand,
    /// The PTY would have no rows or no columns.
    NoSize,
}

impl fmt::Display for SpawnRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Draining => f.write_str("the holder is draining and takes no new sessions"),
            Self::Exists(id) => write!(f, "session {id} already exists"),
            Self::EmptyCommand => f.write_str("command must not be empty"),
            Self::NoSize => f.write_str("PTY rows and columns must be non-zero"),
        }
    }
}

/// Why `spawn` is refused by a holder that is `draining` or (`exists`)
/// already has a session with its id; the first reason in that order.
pub(super) fn spawn_refusal(draining: bool, exists: bool, spawn: &Spawn) -> Option<SpawnRefusal> {
    if draining {
        Some(SpawnRefusal::Draining)
    } else if exists {
        Some(SpawnRefusal::Exists(spawn.session))
    } else if spawn.command.as_deref() == Some("") {
        Some(SpawnRefusal::EmptyCommand)
    } else if spawn.cols == 0 || spawn.rows == 0 {
        Some(SpawnRefusal::NoSize)
    } else {
        None
    }
}

/// Why a `SPAWN_PIPES` is refused by a holder that is `draining` or
/// (`exists`) already has a session with its id; the first reason in that
/// order, as for a `SPAWN`. Its command is required, so an empty one is
/// refused too (the core refuses it first, decision 2).
pub(super) fn pipe_spawn_refusal(
    draining: bool,
    exists: bool,
    spawn: &SpawnPipes,
) -> Option<SpawnRefusal> {
    if draining {
        Some(SpawnRefusal::Draining)
    } else if exists {
        Some(SpawnRefusal::Exists(spawn.session))
    } else if spawn.command.is_empty() {
        Some(SpawnRefusal::EmptyCommand)
    } else {
        None
    }
}

/// Why a `SPAWN_RECORD` (H1 3, OpenSpec change `agents-shared-process`,
/// decision 3) is refused by a holder that (`exists`) already has a
/// session or a record with its id; its text is the `ERROR`'s. A draining
/// holder takes a record, since it starts no program: a fork's session
/// joins an agent process on a holder of an older build.
pub(super) fn record_refusal(exists: bool, session: SessionId) -> Option<SpawnRefusal> {
    exists.then_some(SpawnRefusal::Exists(session))
}

/// The `ERROR` for `INPUT`, `RESIZE`, `REPARENT`, `PAUSE` or `RESUME` of a
/// record, which has no program.
pub(super) fn no_program(session: SessionId) -> String {
    format!("session {session} is a record and has no program")
}

/// The H1 version from which a core is shown pipe sessions (the core's
/// `policy::PIPES_PROTOCOL` is the same number, for placing them).
pub(super) const PIPES_PROTOCOL: u32 = 3;

/// Whether a core that negotiated H1 `protocol` is shown a session of
/// `mode`: in `WELCOME`, by its output, checkpoints' tails and exit. One
/// below [`PIPES_PROTOCOL`] isn't shown pipe sessions at all (an older core
/// adopting a newer holder, decision 2): they keep running, their output
/// only grows the tail, and they come back with a core that speaks it.
pub(super) fn shown(protocol: u32, mode: SpawnMode) -> bool {
    match mode {
        SpawnMode::Pty => true,
        // A record is made only by `SPAWN_RECORD`, which only H1 3 has.
        SpawnMode::Pipes | SpawnMode::Record => protocol >= PIPES_PROTOCOL,
    }
}

/// Why a `CHECKPOINT_APPEND` is refused; its text is the `ERROR`'s. The
/// stored checkpoint and the tail stay as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AppendRefusal {
    /// The core negotiated an H1 version below [`APPEND_PROTOCOL`].
    NeedsVersion,
    /// The session's stored checkpoint is empty: there is no header to
    /// append to.
    NothingToAppendTo,
    /// The stored checkpoint and the append would pass the limit.
    PastLimit { len: u64 },
    /// A checkpoint for the session failed since its last whole one was
    /// stored: an append now would follow a gap.
    AfterAFailure,
}

impl fmt::Display for AppendRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsVersion => {
                write!(f, "CHECKPOINT_APPEND needs H1 version {APPEND_PROTOCOL}")
            }
            Self::NothingToAppendTo => {
                f.write_str("the checkpoint append was refused: nothing to append to")
            }
            Self::PastLimit { len } => write!(
                f,
                "the checkpoint append was refused: the checkpoint would be {len} bytes, past the holder's {}",
                MAX_CHECKPOINT_LEN
            ),
            Self::AfterAFailure => f.write_str(
                "the checkpoint append was refused: an earlier checkpoint failed, so a whole one must come first",
            ),
        }
    }
}

/// The H1 version that has `CHECKPOINT_APPEND`.
pub(super) const APPEND_PROTOCOL: u32 = 3;

/// Whether a session's stored checkpoint can be appended to: a checkpoint
/// for it failed (an append refused, or a blob that didn't hold together)
/// since the last whole one was stored, so the core's next segments would
/// follow a gap until it writes whole (OpenSpec change
/// `agents-checkpoint-partial-line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Chain {
    Whole,
    Broken,
}

/// Why a core that negotiated H1 `protocol` may not open an append to a
/// session whose stored checkpoint is `chain`.
pub(super) fn append_open_refusal(protocol: u32, chain: Chain) -> Option<AppendRefusal> {
    if protocol < APPEND_PROTOCOL {
        return Some(AppendRefusal::NeedsVersion);
    }
    match chain {
        Chain::Broken => Some(AppendRefusal::AfterAFailure),
        Chain::Whole => None,
    }
}

/// Why `adding` bytes can't be appended to a stored checkpoint of
/// `stored` bytes: it is empty, or the two would pass
/// [`MAX_CHECKPOINT_LEN`].
pub(super) fn append_refusal(stored: u64, adding: u64) -> Option<AppendRefusal> {
    let len = stored.saturating_add(adding);
    if stored == 0 {
        Some(AppendRefusal::NothingToAppendTo)
    } else if len > MAX_CHECKPOINT_LEN {
        Some(AppendRefusal::PastLimit { len })
    } else {
        None
    }
}

/// Whether more of a session's output may come from its PTY.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    Open,
    /// It ended (the program's side closed, or reading failed), or the
    /// session was hung up and its PTY closed.
    Closed,
}

/// Whether the session of a program reaped at `reaped_at` is finished at
/// `now`: its output is closed, or has been quiet for [`OUTPUT_DRAIN_IDLE`]
/// (since the reap or its `last_output`, whichever is later), or the reap
/// is [`OUTPUT_DRAIN_LIMIT`] old, so a child that keeps the PTY open and
/// writing doesn't keep the session.
pub(super) fn drained(now: Instant, reaped_at: Instant, last_output: Instant, output: Output) -> bool {
    let quiet_since = reaped_at.max(last_output);
    match output {
        Output::Closed => true,
        Output::Open => now >= quiet_since + OUTPUT_DRAIN_IDLE || now >= reaped_at + OUTPUT_DRAIN_LIMIT,
    }
}

/// When a holder with sessions and no core starts one: after
/// [`CORE_GRACE`] without a core, then again after a backoff that starts at
/// [`CORE_BACKOFF_START`] and doubles up to [`CORE_BACKOFF_MAX`], until a
/// core connects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CoreStart {
    /// When it starts the next one; `None` until a core is needed.
    next: Option<Instant>,
    /// How long it waits after that one.
    backoff: Duration,
}

impl CoreStart {
    pub(super) fn new() -> Self {
        Self {
            next: None,
            backoff: CORE_BACKOFF_START,
        }
    }

    /// A core connected: the next one it misses gets the grace and the
    /// first backoff again.
    pub(super) fn connected(&mut self) {
        *self = Self::new();
    }

    /// The core left at `now`: the next one starts after [`CORE_GRACE`],
    /// unless one connects first.
    pub(super) fn lost(&mut self, now: Instant) {
        self.next = Some(now + CORE_GRACE);
    }

    /// One turn of the loop at `now`, in which a core is `needed` (it has
    /// sessions and no core): whether to start one now.
    pub(super) fn step(&mut self, now: Instant, needed: bool) -> bool {
        if !needed {
            return false;
        }
        let due = *self.next.get_or_insert(now + CORE_GRACE);
        if now < due {
            return false;
        }
        self.next = Some(now + self.backoff);
        self.backoff = (self.backoff * 2).min(CORE_BACKOFF_MAX);
        true
    }
}

/// What a holder's file in the server directory is, by its name's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HolderFile {
    /// `.lock`, held for the holder's life and taken away when it exits.
    Lock,
    /// `.sock`, Linux's endpoint.
    Socket,
    /// `.log`, kept once the holder has gone.
    Log,
}

/// The index of build `build`'s holder file `name` (`holder-<build>-<n>.…`)
/// and which file it is; `None` for any other name.
fn holder_file(build: &str, name: &str) -> Option<(u32, HolderFile)> {
    let (stem, file) = [
        (".lock", HolderFile::Lock),
        (".sock", HolderFile::Socket),
        (".log", HolderFile::Log),
    ]
    .into_iter()
    .find_map(|(suffix, file)| Some((name.strip_suffix(suffix)?, file)))?;
    let (named, n) = server_dir::parse_holder_stem(stem)?;
    (named == build).then_some((n, file))
}

/// Where a new holder of `build` starts looking for its index: past every
/// index a file in the server directory (`names`) gives that build. An
/// exiting holder takes its lock file away before its endpoint has gone (a
/// Windows pipe's name lasts until its last handle closes), but its log
/// stays, so no start takes the name of a holder still going away, nor of
/// one gone before. `None` once the indexes run out.
pub(super) fn first_unused_index<'a>(
    build: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> Option<u32> {
    let highest = names
        .into_iter()
        .filter_map(|name| holder_file(build, name))
        .map(|(n, _)| n)
        .max();
    match highest {
        None => Some(0),
        Some(n) => n.checked_add(1),
    }
}

/// The logs of `build`'s holders that are gone to remove, past the `keep`
/// newest: a log whose index has a lock file or a socket beside it is a
/// running holder's, and stays. Every start takes a new index, so without
/// this the logs would pile up. The newest log is always kept (`keep` is at
/// least 1), so [`first_unused_index`] never goes back.
pub(super) fn stale_logs<'a>(
    build: &str,
    names: impl IntoIterator<Item = &'a str>,
    keep: usize,
) -> Vec<&'a str> {
    let files: Vec<(u32, HolderFile, &str)> = names
        .into_iter()
        .filter_map(|name| holder_file(build, name).map(|(n, file)| (n, file, name)))
        .collect();
    let running = |index: u32| {
        files.iter().any(|(n, file, _)| {
            *n == index && matches!(file, HolderFile::Lock | HolderFile::Socket)
        })
    };
    let mut gone: Vec<(u32, &str)> = files
        .iter()
        .filter(|(n, file, _)| *file == HolderFile::Log && !running(*n))
        .map(|(n, _, name)| (*n, *name))
        .collect();
    gone.sort_unstable_by_key(|&(n, _)| std::cmp::Reverse(n));
    gone.into_iter().skip(keep.max(1)).map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use brindle_remote_protocol::serde_json::Value;

    use super::*;

    #[test]
    fn a_holder_started_after_one_exited_gets_another_index() {
        assert_eq!(first_unused_index("b1", []), Some(0));
        // Running: its lock file, its socket on Linux, its log.
        let running = ["holder-b1-0.lock", "holder-b1-0.sock", "holder-b1-0.log"];
        assert_eq!(first_unused_index("b1", running), Some(1));
        // Exiting, or gone: its lock file and socket went first, its log
        // stays, and the next start doesn't take its index again.
        assert_eq!(first_unused_index("b1", ["holder-b1-0.log"]), Some(1));
        // A lock file alone (a holder that failed before its log) counts.
        assert_eq!(first_unused_index("b1", ["holder-b1-4.lock"]), Some(5));
    }

    #[test]
    fn the_index_is_past_the_highest_of_its_own_build_only() {
        let names = [
            "core.lock",
            "core.log",
            "holder-b1-2.log",
            "holder-b1-10.log",
            "holder-b1-3.lock",
            "holder-b2-40.log",
            "holder-b1-x.log",
            "holder-b1-7.txt",
            "holder-b1-.log",
        ];
        assert_eq!(first_unused_index("b1", names), Some(11));
        assert_eq!(first_unused_index("b2", names), Some(41));
        assert_eq!(first_unused_index("b3", names), Some(0));
        // A build with dashes in it is everything before the last one.
        assert_eq!(first_unused_index("0.3.1-abc", ["holder-0.3.1-abc-2.log"]), Some(3));
        assert_eq!(first_unused_index("abc", ["holder-0.3.1-abc-2.log"]), Some(0));
        // No index past the last.
        assert_eq!(first_unused_index("b1", ["holder-b1-4294967295.log"]), None);
    }

    #[test]
    fn the_newest_logs_of_holders_that_are_gone_are_kept() {
        let names = [
            "holder-b1-0.log",
            "holder-b1-1.log",
            "holder-b1-1.lock",
            "holder-b1-2.log",
            "holder-b1-3.log",
            "holder-b1-4.log",
            "holder-b1-4.sock",
            "holder-b1-5.log",
            "holder-b2-0.log",
            "core.log",
        ];
        // 1 has its lock file and 4 its socket: running, so kept.
        let mut stale = stale_logs("b1", names, 2);
        stale.sort_unstable();
        assert_eq!(stale, ["holder-b1-0.log", "holder-b1-2.log"]);
        assert_eq!(stale_logs("b1", names, 8), Vec::<&str>::new());
        // The newest is kept even when asked to keep none, so the next
        // index still goes past it.
        let mut stale = stale_logs("b1", names, 0);
        stale.sort_unstable();
        assert_eq!(stale, ["holder-b1-0.log", "holder-b1-2.log", "holder-b1-3.log"]);
        assert_eq!(stale_logs("b2", names, 1), Vec::<&str>::new());
    }

    #[test]
    fn an_append_is_refused_onto_nothing_past_the_limit_and_below_version_3() {
        assert_eq!(append_open_refusal(2, Chain::Whole), Some(AppendRefusal::NeedsVersion));
        assert_eq!(append_open_refusal(1, Chain::Broken), Some(AppendRefusal::NeedsVersion));
        assert_eq!(append_open_refusal(3, Chain::Whole), None);
        assert_eq!(append_open_refusal(3, Chain::Broken), Some(AppendRefusal::AfterAFailure));
        assert!(AppendRefusal::AfterAFailure.to_string().ends_with("so a whole one must come first"));
        assert_eq!(append_refusal(0, 10), Some(AppendRefusal::NothingToAppendTo));
        assert_eq!(append_refusal(0, 0), Some(AppendRefusal::NothingToAppendTo));
        assert_eq!(append_refusal(10, 0), None);
        assert_eq!(append_refusal(10, MAX_CHECKPOINT_LEN - 10), None);
        assert_eq!(
            append_refusal(10, MAX_CHECKPOINT_LEN - 9),
            Some(AppendRefusal::PastLimit {
                len: MAX_CHECKPOINT_LEN + 1
            })
        );
        assert_eq!(
            AppendRefusal::NeedsVersion.to_string(),
            "CHECKPOINT_APPEND needs H1 version 3"
        );
        assert_eq!(
            AppendRefusal::NothingToAppendTo.to_string(),
            "the checkpoint append was refused: nothing to append to"
        );
        assert!(
            AppendRefusal::PastLimit { len: 5 }
                .to_string()
                .ends_with("would be 5 bytes, past the holder's 100663296")
        );
    }

    fn spawn(command: Option<&str>, cols: u16, rows: u16) -> Spawn {
        Spawn {
            session: 7,
            command: command.map(str::to_string),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            cols,
            rows,
            cell_w: 0,
            cell_h: 0,
            meta: Value::Null,
        }
    }

    #[test]
    fn a_spawn_is_refused_with_todays_texts_in_order() {
        let good = spawn(Some("sh"), 80, 24);
        let cases = [
            (false, false, good.clone(), None),
            (false, false, spawn(None, 80, 24), None),
            (true, true, spawn(Some(""), 0, 0), Some("the holder is draining and takes no new sessions")),
            (false, true, spawn(Some(""), 0, 0), Some("session 7 already exists")),
            (false, false, spawn(Some(""), 0, 0), Some("command must not be empty")),
            (false, false, spawn(Some("sh"), 0, 24), Some("PTY rows and columns must be non-zero")),
            (false, false, spawn(None, 80, 0), Some("PTY rows and columns must be non-zero")),
        ];
        for (draining, exists, spawn, refused) in cases {
            let refusal = spawn_refusal(draining, exists, &spawn).map(|refusal| refusal.to_string());
            assert_eq!(refusal.as_deref(), refused, "{draining} {exists} {spawn:?}");
        }
    }

    #[test]
    fn a_pipe_spawn_is_refused_draining_then_existing_then_with_no_command() {
        let spawn = |command: &str| SpawnPipes {
            session: 7,
            command: command.into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            meta: Value::Null,
        };
        let cases = [
            (false, false, spawn("agent"), None),
            (true, true, spawn(""), Some("the holder is draining and takes no new sessions")),
            (false, true, spawn(""), Some("session 7 already exists")),
            (false, false, spawn(""), Some("command must not be empty")),
        ];
        for (draining, exists, spawn, refused) in cases {
            let refusal = pipe_spawn_refusal(draining, exists, &spawn).map(|refusal| refusal.to_string());
            assert_eq!(refusal.as_deref(), refused, "{draining} {exists} {spawn:?}");
        }
    }

    /// `agents-shared-process` decision 3: a record is refused only for an
    /// id in use, by a draining holder too, and its program messages are
    /// refused naming it a record.
    #[test]
    fn a_record_is_refused_only_for_an_id_in_use() {
        assert_eq!(record_refusal(false, 7), None);
        assert_eq!(
            record_refusal(true, 7).map(|refusal| refusal.to_string()).as_deref(),
            Some("session 7 already exists")
        );
        assert_eq!(no_program(7), "session 7 is a record and has no program");
    }

    #[test]
    fn a_core_below_h1_3_is_shown_only_pty_sessions() {
        for protocol in 1..PIPES_PROTOCOL {
            assert!(shown(protocol, SpawnMode::Pty));
            assert!(!shown(protocol, SpawnMode::Pipes), "H1 {protocol}");
            assert!(!shown(protocol, SpawnMode::Record), "H1 {protocol}");
        }
        for protocol in [PIPES_PROTOCOL, PIPES_PROTOCOL + 1] {
            assert!(shown(protocol, SpawnMode::Pty));
            assert!(shown(protocol, SpawnMode::Pipes), "H1 {protocol}");
            assert!(shown(protocol, SpawnMode::Record), "H1 {protocol}");
        }
    }

    #[test]
    fn a_reaped_session_finishes_once_its_output_is_closed_quiet_or_too_long() {
        let reaped = Instant::now();
        let ms = Duration::from_millis;
        let cases = [
            // Closed: at once.
            (reaped, reaped, Output::Closed, true),
            // Open: quiet for the idle time since the reap...
            (reaped + OUTPUT_DRAIN_IDLE - ms(1), reaped, Output::Open, false),
            (reaped + OUTPUT_DRAIN_IDLE, reaped, Output::Open, true),
            // ...or since its last output, if later...
            (reaped + OUTPUT_DRAIN_IDLE, reaped + ms(10), Output::Open, false),
            (reaped + ms(10) + OUTPUT_DRAIN_IDLE, reaped + ms(10), Output::Open, true),
            // ...output before the reap counts from the reap...
            (reaped + OUTPUT_DRAIN_IDLE, reaped - ms(10), Output::Open, true),
            // ...and never past the limit.
            (reaped + OUTPUT_DRAIN_LIMIT - ms(1), reaped + OUTPUT_DRAIN_LIMIT - ms(2), Output::Open, false),
            (reaped + OUTPUT_DRAIN_LIMIT, reaped + OUTPUT_DRAIN_LIMIT, Output::Open, true),
        ];
        for (now, last_output, output, finished) in cases {
            assert_eq!(
                drained(now, reaped, last_output, output),
                finished,
                "{:?} after the reap, output {:?} after, {output:?}",
                now - reaped,
                last_output.checked_duration_since(reaped),
            );
        }
    }

    #[test]
    fn a_core_starts_after_the_grace_then_with_doubling_backoff() {
        let t0 = Instant::now();
        let secs = Duration::from_secs;
        let mut start = CoreStart::new();
        // Not needed: nothing, and no grace starts.
        assert!(!start.step(t0, false));
        assert_eq!(start, CoreStart::new());
        // Needed: the grace runs from the first turn that needs one.
        assert!(!start.step(t0 + secs(1), true));
        assert!(!start.step(t0 + secs(1) + CORE_GRACE - Duration::from_millis(1), true));
        let mut at = t0 + secs(1) + CORE_GRACE;
        assert!(start.step(at, true));
        // Then the backoff, doubling up to its cap.
        let mut backoff = CORE_BACKOFF_START;
        for _ in 0..8 {
            assert!(!start.step(at + backoff - Duration::from_millis(1), true));
            at += backoff;
            assert!(start.step(at, true));
            backoff = (backoff * 2).min(CORE_BACKOFF_MAX);
        }
        assert_eq!(backoff, CORE_BACKOFF_MAX);
    }

    #[test]
    fn a_connected_core_resets_the_backoff_and_a_lost_one_gives_the_grace() {
        let t0 = Instant::now();
        let mut start = CoreStart::new();
        assert!(!start.step(t0, true));
        assert!(start.step(t0 + CORE_GRACE, true));
        assert!(start.step(t0 + CORE_GRACE + CORE_BACKOFF_START, true));
        start.connected();
        assert_eq!(start, CoreStart::new());

        // A core lost at t1: the next starts after the grace from then,
        // with the first backoff.
        let t1 = t0 + Duration::from_secs(100);
        start.lost(t1);
        assert!(!start.step(t1 + CORE_GRACE - Duration::from_millis(1), true));
        assert!(start.step(t1 + CORE_GRACE, true));
        assert!(!start.step(t1 + CORE_GRACE + CORE_BACKOFF_START - Duration::from_millis(1), true));
        assert!(start.step(t1 + CORE_GRACE + CORE_BACKOFF_START, true));
    }
}
