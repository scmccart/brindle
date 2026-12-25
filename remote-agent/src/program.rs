//! What a program the server ran with a bound came to (the platform seam's
//! `run_bounded`, OpenSpec changes `agents-git-status` decision 2 and
//! `agents-usage-antigravity` decision 2), with no platform type in it.
//!
//! A Band 2 helper module of its own (`ports R15`), named by no reader in
//! particular: the pure readers of a run's output (`usage::agy`, and git's
//! reader) take it in, and the seam, in the `server` band above, returns
//! it. It names no other module.

/// How a bounded run of a program ended (`types R1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// It exited before its deadline: its code (none when it crashed, or a
    /// signal but the kill ended it), at most the cap of its stdout and of its stderr, and whether
    /// either was cut there.
    Exited { code: Option<i32>, stdout: Vec<u8>, stderr: Vec<u8>, truncated: bool },
    /// Something killed it before its deadline, which no program can keep it
    /// from: the kernel when memory ran out, a person, or the core as it
    /// exits.
    Killed,
    /// The program isn't there to start.
    NotFound,
    /// It ran past its deadline, and was killed with every process it
    /// started, and reaped.
    TimedOut,
    /// It couldn't be started or watched, saying why.
    Failed(String),
}
