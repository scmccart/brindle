//! `run_bounded` on Windows (OpenSpec changes `agents-git-status` decision
//! 2 and `agents-usage-antigravity` decision 2): a program the core runs
//! to read something, bounded in time and output. It is found in the
//! given environment's `PATH` as a pipe session's program is
//! (`conpty::cmdline::resolve_program`, so a bare name is never looked up
//! beside the helper's image; a batch file runs when named with its
//! extension, `agy.cmd`), starts with stdin null, exactly that
//! environment, no console window and a process group of its own, and is
//! put in a job of its own with `KILL_ON_JOB_CLOSE`: at the deadline the
//! job is ended (`TerminateJobObject`), so what a `.cmd` shim started goes
//! with it, and whatever is left when the run is over, or when the core
//! ends, goes with the job's handle (`platform::bounded::collect`).

use std::collections::BTreeMap;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;

use super::super::bounded::collect;
use super::super::piped::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
use super::piped::Job;
use crate::conpty::cmdline::{Resolved, resolve_program};
use crate::usage::RunOutcome;

/// Runs `program` with `args` in `dir` (the core's own without one) and
/// exactly `env`, at most `time`, reading at most `cap` of its stdout and
/// `RUN_ERRORS` of its stderr; at the deadline its job is ended and it is
/// reaped. Blocks: on a worker thread only.
pub fn run_bounded(
    program: &str,
    args: &[&str],
    dir: Option<&Path>,
    env: &BTreeMap<String, String>,
    time: Duration,
    cap: usize,
) -> RunOutcome {
    let path = env.iter().find(|(key, _)| key.eq_ignore_ascii_case("PATH")).map_or("", |(_, value)| value.as_str());
    let file = match resolve_program(program, path, |candidate| Path::new(candidate).is_file()) {
        Resolved::Found(file) => file,
        Resolved::NotFound => return RunOutcome::NotFound,
    };
    let job = match Job::new() {
        Ok(job) => job,
        Err(error) => return RunOutcome::Failed(format!("can't make a job for {program}: {error}")),
    };
    let mut command = Command::new(&file);
    command
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return RunOutcome::NotFound,
        Err(error) => return RunOutcome::Failed(format!("can't start {program}: {error}")),
    };
    // In the job before it can have started much: what it starts from now
    // on is in the job too.
    if let Err(error) = job.assign(HANDLE(child.as_raw_handle())) {
        let _ = child.kill();
        let _ = child.wait();
        return RunOutcome::Failed(format!("can't put {program} in a job: {error}"));
    }
    collect(child, move || job.terminate(), time, cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> BTreeMap<String, String> {
        std::env::vars().filter(|(key, _)| key.eq_ignore_ascii_case("PATH") || key.eq_ignore_ascii_case("SYSTEMROOT") || key.eq_ignore_ascii_case("COMSPEC")).collect()
    }

    #[test]
    fn a_program_exits_with_its_code_and_output() {
        let ran = run_bounded("cmd.exe", &["/d", "/c", "echo out& echo err>&2& exit /b 3"], None, &env(), Duration::from_secs(10), 1024);
        let RunOutcome::Exited { code: Some(3), stdout, stderr, truncated: false } = ran else { panic!("{ran:?}") };
        assert!(String::from_utf8_lossy(&stdout).starts_with("out"), "{stdout:?}");
        assert!(String::from_utf8_lossy(&stderr).starts_with("err"), "{stderr:?}");
    }

    #[test]
    fn a_missing_program_is_not_found() {
        assert_eq!(run_bounded("brindle-no-such-program", &[], None, &env(), Duration::from_secs(10), 100), RunOutcome::NotFound);
    }

    #[test]
    fn a_shims_sleeping_child_goes_with_its_job_at_the_deadline() {
        let dir = std::env::temp_dir().join(format!("brindle-run-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A `.cmd` shim that starts a sleeping grandchild and waits on it.
        let shim = dir.join("sleepy.cmd");
        std::fs::write(&shim, "@echo off\r\nping -n 600 127.0.0.1 >nul\r\n").unwrap();
        let ran = run_bounded(&shim.to_string_lossy(), &[], Some(&dir), &env(), Duration::from_millis(500), 100);
        assert_eq!(ran, RunOutcome::TimedOut);
        std::fs::remove_dir_all(&dir).ok();
    }
}
