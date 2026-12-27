//! `run_bounded` on Linux (OpenSpec changes `agents-git-status` decision
//! 2 and `agents-usage-antigravity` decision 2): a program the core runs
//! to read something, bounded in time and output. It starts with stdin
//! null, exactly the environment given (its `PATH` finds the program), in
//! a process group of its own, and with `SIGKILL` as its parent-death
//! signal (which follows the thread that started it, the worker); at the
//! deadline, or when the core exits mid-read (`Trees::kill_all`), its
//! whole group gets `SIGKILL`, and it is reaped
//! (`platform::bounded::collect`).

use std::collections::BTreeMap;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use super::super::bounded::{End, Kill, Started, Trees, collect};
use crate::program::RunOutcome;

/// Runs `program` with `args` in `dir` (the core's own without one) and
/// exactly `env`, at most `time`, reading at most `cap` of its stdout and
/// `RUN_ERRORS` of its stderr; at the deadline its group is killed and
/// reaped. It is in `trees` while it runs. Blocks: on a worker thread
/// only.
pub fn run_bounded(
    program: &str,
    args: &[&str],
    dir: Option<&Path>,
    env: &BTreeMap<String, String>,
    time: Duration,
    cap: usize,
    trees: &Trees,
) -> RunOutcome {
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(env).stdin(Stdio::null());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    run(command, program, time, cap, trees)
}

/// [`run_bounded`]'s half that is the same whatever the program's input is:
/// `command`, called `program` in a failure, has its input, its environment,
/// and its directory.
pub(super) fn run(mut command: Command, program: &str, time: Duration, cap: usize, trees: &Trees) -> RunOutcome {
    command.stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    // SAFETY: the closure runs in the child between fork and exec and
    // calls only `prctl`, which is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return RunOutcome::NotFound,
        Err(error) => return RunOutcome::Failed(format!("can't start {program}: {error}")),
    };
    let group = libc::pid_t::try_from(child.id()).unwrap_or(0);
    let kill: Kill = Arc::new(move || {
        if group > 0 {
            // SAFETY: a signal to the group the child leads; a group
            // already gone is no error.
            unsafe {
                libc::killpg(group, libc::SIGKILL);
            }
        }
    });
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        kill();
        let _ = child.wait();
        return RunOutcome::Failed(format!("can't read {program}'s output"));
    };
    let pid = child.id();
    let end = |status: ExitStatus| match (status.code(), status.signal()) {
        (Some(code), _) => End::Code(code),
        (None, Some(libc::SIGKILL)) => End::Killed,
        (None, _) => End::Signal,
    };
    let wait = move || child.wait().map(end).map_err(|error| error.to_string());
    collect(Started { pid, stdout, stderr, wait }, kill, trees, time, cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::dir::tests::TempDir;
    use crate::test_support::until;

    fn env() -> BTreeMap<String, String> {
        BTreeMap::from([("PATH".to_string(), "/usr/bin:/bin".to_string())])
    }

    fn run(args: &[&str], dir: Option<&Path>, time: Duration, cap: usize, trees: &Trees) -> RunOutcome {
        run_bounded("sh", args, dir, &env(), time, cap, trees)
    }

    #[test]
    fn a_program_exits_with_its_code_and_output() {
        let trees = Trees::default();
        let ran = run(&["-c", "printf out; printf err >&2; exit 3"], None, Duration::from_secs(10), 1024, &trees);
        assert_eq!(
            ran,
            RunOutcome::Exited { code: Some(3), stdout: b"out".to_vec(), stderr: b"err".to_vec(), truncated: false }
        );
        assert_eq!(trees.running(), 0, "the run left the trees");
    }

    /// The kernel out of memory, or a person, kills a program; one that
    /// crashes ends itself, by another signal.
    #[test]
    fn a_kill_is_told_from_a_crash() {
        let ran = |script: &str| run(&["-c", script], None, Duration::from_secs(10), 1024, &Trees::default());
        assert_eq!(ran("kill -KILL $$"), RunOutcome::Killed);
        for crash in ["ABRT", "SEGV", "SYS", "TERM"] {
            assert!(matches!(ran(&format!("kill -{crash} $$")), RunOutcome::Exited { code: None, .. }), "{crash}");
        }
    }

    #[test]
    fn output_past_the_cap_is_cut() {
        let ran = run(&["-c", "head -c 5000 /dev/zero"], None, Duration::from_secs(10), 100, &Trees::default());
        let RunOutcome::Exited { code: Some(0), stdout, truncated: true, .. } = ran else { panic!("{ran:?}") };
        assert_eq!(stdout.len(), 100);
    }

    #[test]
    fn a_missing_program_is_not_found() {
        assert_eq!(
            run_bounded("brindle-no-such-program", &[], None, &env(), Duration::from_secs(10), 100, &Trees::default()),
            RunOutcome::NotFound
        );
    }

    /// Whether `pid` is gone: no such process, or a dead one its new
    /// parent hasn't reaped yet. Its pipes had closed before `run_bounded`
    /// returned, so it is past running; the retries only cover the moment
    /// between closing its files and its state saying so.
    fn gone(pid: libc::pid_t) -> bool {
        (0..10_000).any(|_| {
            // SAFETY: a null signal only checks the pid.
            let alive = unsafe { libc::kill(pid, 0) } == 0;
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map(|stat| stat.rsplit(')').next().is_some_and(|rest| matches!(rest.trim_start().chars().next(), Some('Z' | 'X'))))
                .unwrap_or(true);
            !alive || zombie || {
                std::thread::yield_now();
                false
            }
        })
    }

    /// The pids `sh` wrote to `file` once it wrote both: its own and its
    /// sleeping child's.
    fn pids(file: &Path) -> Option<Vec<libc::pid_t>> {
        let text = std::fs::read_to_string(file).ok()?;
        let pids: Vec<libc::pid_t> = text.split_whitespace().filter_map(|pid| pid.parse().ok()).collect();
        (text.ends_with('\n') && pids.len() == 2).then_some(pids)
    }

    /// The child starts a sleeping grandchild, says both pids, and sleeps
    /// itself.
    fn sleepy(file: &Path) -> String {
        format!("sleep 600 & echo $$ $! > '{}'; sleep 600", file.display())
    }

    #[test]
    fn a_sleeping_child_and_its_grandchild_are_killed_at_the_deadline() {
        let dir = TempDir::new("run-bounded");
        let file = dir.0.join("pids");
        let ran = run(&["-c", &sleepy(&file)], Some(&dir.0), Duration::from_millis(300), 100, &Trees::default());
        assert_eq!(ran, RunOutcome::TimedOut);
        for pid in pids(&file).expect("both pids") {
            assert!(gone(pid), "process {pid} still runs");
        }
    }

    /// `agents-usage-antigravity` decision 8: a core that exits with a run
    /// in flight ends its whole group, the grandchild too, long before the
    /// run's deadline.
    #[test]
    fn killing_every_tree_ends_a_run_and_its_grandchild_before_the_deadline() {
        let dir = TempDir::new("run-bounded-trees");
        let file = dir.0.join("pids");
        let trees = Trees::default();
        let worker = {
            let (trees, dir, script) = (trees.clone(), dir.0.clone(), sleepy(&file));
            std::thread::spawn(move || run(&["-c", &script], Some(&dir), Duration::from_secs(600), 100, &trees))
        };
        // The child may write them before the run is held in the trees.
        let pids = until("both pids are written, and the run is held", Duration::from_secs(10), || {
            pids(&file).filter(|_| trees.running() == 1)
        });
        trees.kill_all();
        assert_eq!(worker.join().unwrap(), RunOutcome::Killed, "before its deadline");
        for pid in pids {
            assert!(gone(pid), "process {pid} still runs");
        }
        assert_eq!(trees.running(), 0);
    }
}
