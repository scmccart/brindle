//! The half of `run_bounded` (OpenSpec changes `agents-git-status`
//! decision 2 and `agents-usage-antigravity` decision 2) both platforms
//! share, over `std::process::Child` alone: reading a started program's
//! stdout and stderr each to its cap, waiting for its exit until a
//! deadline, and at the deadline killing its tree through the platform's
//! `kill_tree` (a process group's `SIGKILL`, a job's `TerminateJobObject`)
//! and reaping it. Each platform's `run_bounded` starts the program in its
//! own group or job and hands it here.
//!
//! It runs on a worker thread of the core (`process R8`'s child-process
//! workers), never on a loop: the reads and the wait each take a thread of
//! their own, and the worker waits on their channel with the deadline.

use std::io::Read;
use std::process::Child;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::usage::RunOutcome;

/// The most of a program's stderr read.
pub const RUN_ERRORS: usize = 16 * 1024;

/// How long, after its tree is killed, the worker waits for the program's
/// exit and its pipes' ends; a process that left the tree and still holds
/// a pipe is then let go with its reader thread.
const AFTER_KILL: Duration = Duration::from_secs(2);

/// What the threads watching a program send.
enum Part {
    Stdout(Vec<u8>, bool),
    Stderr(Vec<u8>, bool),
    Exit(Result<Option<i32>, String>),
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

/// Watches `child` (started with piped stdout and stderr) until it exits
/// and its pipes end, at most `time`: past it, `kill_tree` ends its tree
/// and it is reaped, and the run timed out unless it had exited. Stdout is
/// read to `cap`, stderr to [`RUN_ERRORS`].
pub(super) fn collect(mut child: Child, kill_tree: impl FnOnce(), time: Duration, cap: usize) -> RunOutcome {
    let deadline = Instant::now() + time;
    let (sender, parts) = mpsc::channel();
    let mut expected = 0;
    if let Some(stdout) = child.stdout.take() {
        let sender = sender.clone();
        expected += usize::from(spawn("run-stdout", move || {
            let (bytes, truncated) = read_capped(stdout, cap);
            let _ = sender.send(Part::Stdout(bytes, truncated));
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let sender = sender.clone();
        expected += usize::from(spawn("run-stderr", move || {
            let (bytes, truncated) = read_capped(stderr, RUN_ERRORS);
            let _ = sender.send(Part::Stderr(bytes, truncated));
        }));
    }
    let pid = child.id();
    let waiting = spawn("run-wait", move || {
        let exit = child.wait().map(|status| status.code()).map_err(|error| error.to_string());
        let _ = sender.send(Part::Exit(exit));
    });
    if !waiting {
        kill_tree();
        return RunOutcome::Failed(format!("can't watch program {pid}: no thread to wait on"));
    }
    expected += 1;

    let mut stdout = (Vec::new(), false);
    let mut stderr = (Vec::new(), false);
    // Its exit, and whether it came before the deadline.
    let mut exit: Option<(Result<Option<i32>, String>, bool)> = None;
    let mut kill_tree = Some(kill_tree);
    let mut received = 0;
    while received < expected {
        let wait = match kill_tree {
            Some(_) => deadline.saturating_duration_since(Instant::now()),
            None => AFTER_KILL,
        };
        match parts.recv_timeout(wait) {
            Ok(part) => {
                received += 1;
                match part {
                    Part::Stdout(bytes, truncated) => stdout = (bytes, truncated),
                    Part::Stderr(bytes, truncated) => stderr = (bytes, truncated),
                    Part::Exit(code) => exit = Some((code, kill_tree.is_some())),
                }
            }
            // The deadline: its tree goes (a process it started holding a
            // pipe after it exited goes too), and the rest is waited for
            // a little longer.
            Err(RecvTimeoutError::Timeout) if kill_tree.is_some() => {
                if let Some(kill) = kill_tree.take() {
                    kill();
                }
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    match exit {
        Some((Ok(code), true)) => {
            RunOutcome::Exited { code, stdout: stdout.0, stderr: stderr.0, truncated: stdout.1 || stderr.1 }
        }
        Some((Err(why), true)) => RunOutcome::Failed(format!("can't wait for program {pid}: {why}")),
        Some((_, false)) | None => RunOutcome::TimedOut,
    }
}

/// Starts `work` on a named thread: whether it started.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().name(name.into()).spawn(work).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_is_read_to_its_cap_and_drained() {
        let bytes = vec![b'x'; 20_000];
        assert_eq!(read_capped(&bytes[..], 30_000), (bytes.clone(), false));
        let (kept, truncated) = read_capped(&bytes[..], 100);
        assert_eq!((kept.len(), truncated), (100, true));
        assert_eq!(read_capped(&b""[..], 0), (Vec::new(), false));
    }
}
