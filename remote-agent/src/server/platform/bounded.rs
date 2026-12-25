//! The half of `run_bounded` (OpenSpec changes `agents-git-status`
//! decision 2 and `agents-usage-antigravity` decision 2) both platforms
//! share, over a started program's two pipes and a way to wait for it:
//! reading its stdout and stderr each to its cap, waiting for its exit
//! until a deadline, and at the deadline killing its tree through the
//! platform's kill (a process group's `SIGKILL`, a job's
//! `TerminateJobObject`) and reaping it. Each platform's `run_bounded`
//! starts the program in its own group or job and hands it here.
//!
//! It runs on a worker thread of the core (`process R8`'s child-process
//! workers), never on a loop: the reads and the wait each take a thread of
//! their own, and the worker waits on their channel with the deadline.
//!
//! The rest is pure and of no platform, so it is tested on every one
//! (`.agents/rules/remote-agent.md`: platform modules are thin): what a
//! run came to ([`verdict`]), and the command line a batch file is run
//! with through `cmd` on Windows ([`batch_line`]).
//!
//! What runs is kept in [`Trees`] while it runs, so a core that exits
//! mid-read ends every tree it started (`agents-usage-antigravity`,
//! decision 8): a process group outlives the worker thread that started
//! it, and its parent-death signal reaches its leader alone.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::program::RunOutcome;

/// The most of a program's stderr read.
pub const RUN_ERRORS: usize = 16 * 1024;

/// How long, after its tree is killed, the worker waits for the program's
/// exit and its pipes' ends; a process that left the tree and still holds
/// a pipe is then let go with its reader thread (at most one blocked
/// thread a run). A run holds its place for at most its time and this
/// (`process R8`).
pub const AFTER_KILL: Duration = Duration::from_secs(2);

/// Ends a running program's whole tree; safe to call more than once, and
/// after the tree is gone.
pub(super) type Kill = Arc<dyn Fn() + Send + Sync>;

/// The trees of the programs `run_bounded` runs now, each by the kill that
/// ends it: what the core ends when it exits with reads in flight
/// (`process R16`'s quit work, done in `Core::shutdown`). Shared by the
/// core and its workers.
#[derive(Clone, Default)]
pub struct Trees(Arc<Mutex<Running>>);

/// The kills of the runs in flight, by a number of their own, and whether
/// the trees are closed: the core is exiting, and a run that starts now is
/// ended as it starts.
#[derive(Default)]
struct Running {
    next: u64,
    kills: BTreeMap<u64, Kill>,
    closed: bool,
}

impl Trees {
    /// Ends the tree of every program running now.
    pub fn kill_all(&self) {
        let kills: Vec<Kill> = self.0.lock().unwrap_or_else(PoisonError::into_inner).kills.values().cloned().collect();
        for kill in kills {
            kill();
        }
    }

    /// The core exits: ends the tree of every program running now, and of
    /// every one a worker starts after this (a read's next command), as it
    /// starts, so none outlives the core (`process R8`, `R16`).
    pub fn close(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        self.kill_all();
    }

    /// How many programs run now.
    #[cfg(test)]
    pub fn running(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).kills.len()
    }

    /// Keeps `kill` while the run it ends lasts: until the [`Held`] goes,
    /// on the run's return or its unwinding. On closed trees the run is
    /// ended at once.
    fn hold(&self, kill: Kill) -> Held {
        let mut running = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let id = running.next;
        running.next += 1;
        running.kills.insert(id, kill.clone());
        let closed = running.closed;
        drop(running);
        if closed {
            kill();
        }
        Held { trees: self.clone(), id }
    }
}

/// A run's place in [`Trees`], given up when it is dropped: the run is
/// over (its program reaped, or let go after [`AFTER_KILL`]).
struct Held {
    trees: Trees,
    id: u64,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.trees.0.lock().unwrap_or_else(PoisonError::into_inner).kills.remove(&self.id);
    }
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(unix, test)), allow(dead_code, reason = "every end is a code on Windows"))]
pub(super) enum End {
    Code(i32),
    /// It was killed, which only another can do to it.
    Killed,
    /// Another signal, such as a crash's.
    Signal,
}

/// A started program as [`collect`] watches it: its id (for messages), its
/// stdout's and stderr's read ends, and a wait for its end, its failure as
/// text.
pub(super) struct Started<O, E, W> {
    pub pid: u32,
    pub stdout: O,
    pub stderr: E,
    pub wait: W,
}

/// What the threads watching a program send.
enum Part {
    Stdout(Vec<u8>, bool),
    Stderr(Vec<u8>, bool),
    Exit(Result<End, String>),
}

/// At most `cap` bytes of `pipe`, the rest read and dropped to its end so
/// the program never blocks on a full pipe; whether any was dropped.
fn read_capped(mut pipe: impl Read, cap: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let room = cap.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..read.min(room)]);
                truncated |= read > room;
            }
        }
    }
    (kept, truncated)
}

/// A program's exit as the worker saw it: how it ended, or why it couldn't be
/// waited for, and whether it came before the deadline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Exit {
    pub end: Result<End, String>,
    pub in_time: bool,
}

/// What a run came to: an exit before the deadline is `Exited` with what
/// was read of its pipes (each with whether it was cut), or `Killed`, and a
/// failure to wait for it `Failed`; no exit, or one past the deadline, timed
/// out. `pid` names the program in a failure.
pub(super) fn verdict(exit: Option<Exit>, stdout: (Vec<u8>, bool), stderr: (Vec<u8>, bool), pid: u32) -> RunOutcome {
    let exited = |code| RunOutcome::Exited { code, stdout: stdout.0, stderr: stderr.0, truncated: stdout.1 || stderr.1 };
    match exit {
        Some(Exit { end: Ok(End::Code(code)), in_time: true }) => exited(Some(code)),
        Some(Exit { end: Ok(End::Signal), in_time: true }) => exited(None),
        Some(Exit { end: Ok(End::Killed), in_time: true }) => RunOutcome::Killed,
        Some(Exit { end: Err(why), in_time: true }) => RunOutcome::Failed(format!("can't wait for program {pid}: {why}")),
        Some(Exit { in_time: false, .. }) | None => RunOutcome::TimedOut,
    }
}

/// Watches a started program until it exits and its pipes end, at most
/// `time`: past it, `kill` ends its tree and it is reaped, and the run
/// timed out unless it had exited. Stdout is read to `cap`, stderr to
/// [`RUN_ERRORS`]. `kill` is in `trees` until the run is over.
pub(super) fn collect<O, E, W>(started: Started<O, E, W>, kill: Kill, trees: &Trees, time: Duration, cap: usize) -> RunOutcome
where
    O: Read + Send + 'static,
    E: Read + Send + 'static,
    W: FnOnce() -> Result<End, String> + Send + 'static,
{
    let _held = trees.hold(kill.clone());
    let Started { pid, stdout, stderr, wait } = started;
    let deadline = Instant::now() + time;
    let (sender, parts) = mpsc::channel();
    let mut expected = 0;
    let out = sender.clone();
    expected += usize::from(spawn("run-stdout", move || {
        let (bytes, truncated) = read_capped(stdout, cap);
        let _ = out.send(Part::Stdout(bytes, truncated));
    }));
    let err = sender.clone();
    expected += usize::from(spawn("run-stderr", move || {
        let (bytes, truncated) = read_capped(stderr, RUN_ERRORS);
        let _ = err.send(Part::Stderr(bytes, truncated));
    }));
    let waiting = spawn("run-wait", move || {
        let _ = sender.send(Part::Exit(wait()));
    });
    if !waiting {
        kill();
        return RunOutcome::Failed(format!("can't watch program {pid}: no thread to wait on"));
    }
    expected += 1;

    let mut stdout = (Vec::new(), false);
    let mut stderr = (Vec::new(), false);
    let mut exit: Option<Exit> = None;
    let mut killed = false;
    let mut received = 0;
    while received < expected {
        let wait = match killed {
            false => deadline.saturating_duration_since(Instant::now()),
            true => AFTER_KILL,
        };
        match parts.recv_timeout(wait) {
            Ok(part) => {
                received += 1;
                match part {
                    Part::Stdout(bytes, truncated) => stdout = (bytes, truncated),
                    Part::Stderr(bytes, truncated) => stderr = (bytes, truncated),
                    Part::Exit(end) => exit = Some(Exit { end, in_time: !killed }),
                }
            }
            // The deadline: its tree goes (a process it started holding a
            // pipe after it exited goes too), and the rest is waited for
            // a little longer.
            Err(RecvTimeoutError::Timeout) if !killed => {
                killed = true;
                kill();
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    verdict(exit, stdout, stderr, pid)
}

/// Starts `work` on a named thread: whether it started.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().name(name.into()).spawn(work).is_ok()
}

/// Whether `file` (Windows' spelling) is a batch file, which `cmd` runs.
#[cfg_attr(not(any(windows, test)), allow(dead_code, reason = "Windows' run_bounded runs batch files through cmd"))]
pub(super) fn is_batch(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

/// The command line that runs the batch file `file` with `args` through
/// `cmd` (`cmd_line_program`, as `cmdline::command_line` writes it) on
/// Windows: `/d` (no AutoRun), `/s /c` and the whole command quoted, so
/// `cmd` takes it as written. None when the file or an argument holds what
/// `cmd` would read as its own (a quote, `%`, `!`, `^`, `&`, `|`, `<`, `>`,
/// parentheses or a line break), so no argument is ever run as a command;
/// an argument with a space, or an empty one, is quoted.
#[cfg_attr(not(any(windows, test)), allow(dead_code, reason = "Windows' run_bounded runs batch files through cmd"))]
pub(super) fn batch_line(cmd_line_program: &str, file: &str, args: &[&str]) -> Option<String> {
    const CMD_OWN: [char; 12] = ['"', '%', '!', '^', '&', '|', '<', '>', '(', ')', '\r', '\n'];
    if file.contains(CMD_OWN) || args.iter().any(|arg| arg.contains(CMD_OWN)) {
        return None;
    }
    let quoted = |text: &str| match text.is_empty() || text.contains([' ', '\t']) {
        true => format!("\"{text}\""),
        false => text.to_owned(),
    };
    let mut command = format!("\"{file}\"");
    for arg in args {
        command.push(' ');
        command.push_str(&quoted(arg));
    }
    Some(format!("{cmd_line_program} /d /s /c \"{command}\""))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_pipe_is_read_to_its_cap_and_drained() {
        let bytes = vec![b'x'; 20_000];
        assert_eq!(read_capped(&bytes[..], 30_000), (bytes.clone(), false));
        let (kept, truncated) = read_capped(&bytes[..], 100);
        assert_eq!((kept.len(), truncated), (100, true));
        assert_eq!(read_capped(&b""[..], 0), (Vec::new(), false));
    }

    #[test]
    fn an_exit_in_time_is_its_code_and_output_and_anything_else_timed_out() {
        let out = (b"out".to_vec(), false);
        let err = (b"err".to_vec(), true);
        assert_eq!(
            verdict(Some(Exit { end: Ok(End::Code(3)), in_time: true }), out.clone(), err.clone(), 9),
            RunOutcome::Exited { code: Some(3), stdout: b"out".to_vec(), stderr: b"err".to_vec(), truncated: true }
        );
        assert_eq!(
            verdict(Some(Exit { end: Err("no child".into()), in_time: true }), out.clone(), err.clone(), 9),
            RunOutcome::Failed("can't wait for program 9: no child".into())
        );
        // Killed at the deadline, whatever it then exited with.
        assert_eq!(verdict(Some(Exit { end: Ok(End::Killed), in_time: false }), out.clone(), err.clone(), 9), RunOutcome::TimedOut);
        assert_eq!(verdict(None, out.clone(), err.clone(), 9), RunOutcome::TimedOut);
        // Before it, something else did that; and one that crashed did it
        // itself.
        assert_eq!(verdict(Some(Exit { end: Ok(End::Killed), in_time: true }), out.clone(), err.clone(), 9), RunOutcome::Killed);
        let crashed = verdict(Some(Exit { end: Ok(End::Signal), in_time: true }), out, err, 9);
        assert!(matches!(crashed, RunOutcome::Exited { code: None, .. }), "{crashed:?}");
    }

    /// A kill that counts its calls in `count`.
    fn counting(count: &Arc<AtomicUsize>) -> Kill {
        let count = count.clone();
        Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn a_run_is_in_the_trees_while_it_lasts_and_killing_all_ends_it() {
        let trees = Trees::default();
        let kills = Arc::new(AtomicUsize::new(0));
        let held = trees.hold(counting(&kills));
        let other = trees.hold(counting(&kills));
        assert_eq!(trees.running(), 2);
        trees.kill_all();
        assert_eq!(kills.load(Ordering::SeqCst), 2, "each tree's kill");
        drop(held);
        assert_eq!(trees.running(), 1, "a run over leaves");
        drop(other);
        trees.kill_all();
        assert_eq!(kills.load(Ordering::SeqCst), 2, "nothing runs to kill");
    }

    #[test]
    fn closed_trees_end_what_runs_and_each_run_that_starts_after() {
        let trees = Trees::default();
        let kills = Arc::new(AtomicUsize::new(0));
        let running = trees.hold(counting(&kills));
        trees.close();
        assert_eq!(kills.load(Ordering::SeqCst), 1, "the run in flight");
        drop(running);
        // A worker's next command, started after the core closed them.
        let late = trees.hold(counting(&kills));
        assert_eq!(kills.load(Ordering::SeqCst), 2, "ended as it starts");
        drop(late);
        assert_eq!(trees.running(), 0);
    }

    #[test]
    fn a_run_that_ends_in_time_leaves_the_trees_and_one_past_its_time_is_killed() {
        let trees = Trees::default();
        let kills = Arc::new(AtomicUsize::new(0));
        let started = Started { pid: 1, stdout: &b"out"[..], stderr: &b""[..], wait: || Ok(End::Code(0)) };
        let ran = collect(started, counting(&kills), &trees, Duration::from_secs(60), 100);
        assert_eq!(ran, RunOutcome::Exited { code: Some(0), stdout: b"out".to_vec(), stderr: Vec::new(), truncated: false });
        assert_eq!((trees.running(), kills.load(Ordering::SeqCst)), (0, 0));
        // A program that exits only once killed, its time already up: it
        // is killed, and the run timed out.
        let (ended, end) = mpsc::channel::<()>();
        let ending = Mutex::new(ended);
        let count = kills.clone();
        let kill: Kill = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = ending.lock().unwrap_or_else(PoisonError::into_inner).send(());
        });
        let wait = move || end.recv().map(|()| End::Killed).map_err(|error| error.to_string());
        let started = Started { pid: 2, stdout: &b""[..], stderr: &b""[..], wait };
        assert_eq!(collect(started, kill, &trees, Duration::ZERO, 100), RunOutcome::TimedOut);
        assert_eq!((trees.running(), kills.load(Ordering::SeqCst)), (0, 1));
    }

    #[test]
    fn a_batch_file_runs_through_cmd_with_plain_arguments_only() {
        assert_eq!(
            batch_line(r"C:\Windows\System32\cmd.exe", r"C:\npm\agy.cmd", &["usage", "--json"]).as_deref(),
            Some(r#"C:\Windows\System32\cmd.exe /d /s /c ""C:\npm\agy.cmd" usage --json""#)
        );
        assert_eq!(
            batch_line("cmd.exe", r"C:\Program Files\npm\agy.cmd", &["two words", ""]).as_deref(),
            Some(r#"cmd.exe /d /s /c ""C:\Program Files\npm\agy.cmd" "two words" """"#)
        );
        for arg in ["a&b", "%PATH%", "x|y", "\"q\"", "^", "a\nb", "!v!", "(", "<in"] {
            assert_eq!(batch_line("cmd.exe", r"C:\agy.cmd", &[arg]), None, "{arg:?}");
        }
        assert_eq!(batch_line("cmd.exe", r"C:\a&b\agy.cmd", &[]), None);
        assert!(is_batch(r"C:\npm\AGY.CMD") && is_batch("x.bat") && !is_batch("agy.exe") && !is_batch("agy"));
    }
}
