//! `run_bounded` on Linux (OpenSpec changes `agents-git-status` decision
//! 2 and `agents-usage-antigravity` decision 2): a program the core runs
//! to read something, bounded in time and output. It starts with stdin
//! null, exactly the environment given (its `PATH` finds the program), in
//! a process group of its own, and with `SIGKILL` as its parent-death
//! signal, so a core that ends mid-read leaves no reader behind (the
//! signal follows the thread that started it, the worker, which waits out
//! the run); at the
//! deadline its whole group gets `SIGKILL` and it is reaped
//! (`platform::bounded::collect`).

use std::collections::BTreeMap;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::super::bounded::collect;
use crate::usage::RunOutcome;

/// Runs `program` with `args` in `dir` (the core's own without one) and
/// exactly `env`, at most `time`, reading at most `cap` of its stdout and
/// `RUN_ERRORS` of its stderr; at the deadline its group is killed and
/// reaped. Blocks: on a worker thread only.
pub fn run_bounded(
    program: &str,
    args: &[&str],
    dir: Option<&Path>,
    env: &BTreeMap<String, String>,
    time: Duration,
    cap: usize,
) -> RunOutcome {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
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
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return RunOutcome::NotFound,
        Err(error) => return RunOutcome::Failed(format!("can't start {program}: {error}")),
    };
    let group = libc::pid_t::try_from(child.id()).unwrap_or(0);
    collect(
        child,
        move || {
            if group > 0 {
                // SAFETY: a signal to the group the child leads; a group
                // already gone is no error.
                unsafe {
                    libc::killpg(group, libc::SIGKILL);
                }
            }
        },
        time,
        cap,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> BTreeMap<String, String> {
        BTreeMap::from([("PATH".to_string(), "/usr/bin:/bin".to_string())])
    }

    #[test]
    fn a_program_exits_with_its_code_and_output() {
        let ran = run_bounded("sh", &["-c", "printf out; printf err >&2; exit 3"], None, &env(), Duration::from_secs(10), 1024);
        assert_eq!(
            ran,
            RunOutcome::Exited { code: Some(3), stdout: b"out".to_vec(), stderr: b"err".to_vec(), truncated: false }
        );
    }

    #[test]
    fn output_past_the_cap_is_cut() {
        let ran = run_bounded("sh", &["-c", "head -c 5000 /dev/zero"], None, &env(), Duration::from_secs(10), 100);
        let RunOutcome::Exited { code: Some(0), stdout, truncated: true, .. } = ran else { panic!("{ran:?}") };
        assert_eq!(stdout.len(), 100);
    }

    #[test]
    fn a_missing_program_is_not_found() {
        assert_eq!(
            run_bounded("brindle-no-such-program", &[], None, &env(), Duration::from_secs(10), 100),
            RunOutcome::NotFound
        );
    }

    #[test]
    fn a_sleeping_child_and_its_grandchild_are_killed_at_the_deadline() {
        let dir = std::env::temp_dir().join(format!("brindle-run-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pids = dir.join("pids");
        // The child starts a sleeping grandchild, says both pids, and
        // sleeps itself.
        let script = format!("sleep 600 & echo $$ $! > '{}'; sleep 600", pids.display());
        let ran = run_bounded("sh", &["-c", &script], Some(&dir), &env(), Duration::from_millis(300), 100);
        assert_eq!(ran, RunOutcome::TimedOut);
        let text = std::fs::read_to_string(&pids).unwrap();
        for pid in text.split_whitespace() {
            let pid: libc::pid_t = pid.parse().unwrap();
            // Reaped or killed: no such process, or a dead one its new
            // parent hasn't reaped yet. Its pipes had closed before
            // `run_bounded` returned, so it is past running; the retries
            // only cover the moment between closing its files and its
            // state saying so.
            let gone = (0..10_000).any(|_| {
                // SAFETY: a null signal only checks the pid.
                let alive = unsafe { libc::kill(pid, 0) } == 0;
                let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                    .map(|stat| stat.rsplit(')').next().is_some_and(|rest| matches!(rest.trim_start().chars().next(), Some('Z' | 'X'))))
                    .unwrap_or(true);
                !alive || zombie || {
                    std::thread::yield_now();
                    false
                }
            });
            assert!(gone, "process {pid} still runs");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
