//! `run_bounded` on Windows (OpenSpec changes `agents-git-status` decision
//! 2 and `agents-usage-antigravity` decision 2): a program the core runs
//! to read something, bounded in time and output. It is found in the
//! given environment's `PATH` as a pipe session's program is
//! (`conpty::cmdline::resolve_program`, so a bare name is never looked up
//! beside the helper's image), and a batch file named with its extension
//! (`agy.cmd`) runs through `cmd /d /s /c` with plain arguments only
//! (`platform::bounded::batch_line`). It is started as a pipe session's
//! program is (`piped::spawn_piped`):
//!
//! - **In its job before it runs:** a job of its own with
//!   `KILL_ON_JOB_CLOSE`, given as `PROC_THREAD_ATTRIBUTE_JOB_LIST`, so
//!   nothing it starts is ever outside it. At the deadline, or when the
//!   core exits mid-read (`Trees::kill_all`), the job is ended
//!   (`TerminateJobObject`), so what a `.cmd` shim started goes with it;
//!   whatever is left when the run is over goes with the job's handle.
//! - **Its own handles alone:** stdin `NUL` and two anonymous pipes for
//!   stdout and stderr, made inheritable and named in its
//!   `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so it inherits no other handle
//!   the core holds (a holder's ready pipe while one starts).
//! - `piped::CREATION_FLAGS` (no console window, a process group of its
//!   own, a Unicode environment block of exactly the environment given)
//!   and `STARTF_USESTDHANDLES`.
//!
//! Its stdout and stderr are read, and it is waited for and reaped, by
//! `platform::bounded::collect`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, INFINITE, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOEXW, STARTUPINFOW_FLAGS, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use super::super::bounded::{End, Kill, Started, Trees, batch_line, collect, is_batch};
use super::super::piped::{CREATION_FLAGS, ChildEnds, STARTUP_FLAGS};
use super::event_loop::{os_error, win32};
use super::piped::{AttributeList, Job, inheritable};
use crate::conpty::cmdline::{self, Resolved, environment_block, resolve_program};
use crate::program::RunOutcome;

/// Runs `program` with `args` in `dir` (the core's own without one) and
/// exactly `env`, at most `time`, reading at most `cap` of its stdout and
/// `RUN_ERRORS` of its stderr; at the deadline its job is ended and it is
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
    let path = env.iter().find(|(key, _)| key.eq_ignore_ascii_case("PATH")).map_or("", |(_, value)| value.as_str());
    let is_file = |candidate: &str| Path::new(candidate).is_file();
    let file = match resolve_program(program, path, is_file) {
        Resolved::Found(file) if is_file(&file) => file,
        Resolved::Found(_) | Resolved::NotFound => return RunOutcome::NotFound,
    };
    let (application, line) = if is_batch(&file) {
        let cmd = match resolve_program(cmdline::program(None, env), path, is_file) {
            Resolved::Found(cmd) => cmd,
            Resolved::NotFound => return RunOutcome::Failed(format!("can't find cmd to run {program}")),
        };
        match batch_line(&cmdline::command_line(&cmd, &[]), &file, args) {
            Some(line) => (cmd, line),
            None => return RunOutcome::Failed(format!("can't pass these arguments to the batch file {program}")),
        }
    } else {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (file, cmdline::command_line(program, &args))
    };
    let child = match start(&application, &line, dir, env) {
        Ok(child) => child,
        Err(error) => return RunOutcome::Failed(format!("can't start {program}: {error}")),
    };
    let Child { pid, process, job, stdout, stderr } = child;
    let kill: Kill = Arc::new(move || job.terminate());
    collect(Started { pid, stdout, stderr, wait: move || exit_code(&process) }, kill, trees, time, cap)
}

/// A started program: its id, its process, the job it runs in, and the
/// read ends of its stdout and stderr.
struct Child {
    pid: u32,
    process: OwnedHandle,
    job: Job,
    stdout: File,
    stderr: File,
}

/// An anonymous pipe, synchronous at both ends and inheritable at neither:
/// (read, write).
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: CreatePipe fills both handles; they aren't inheritable.
    unsafe { CreatePipe(&mut read, &mut write, None, 0) }.map_err(|error| os_error(win32(&error)))?;
    // SAFETY: both handles are new and owned by nothing else.
    Ok(unsafe { (OwnedHandle::from_raw_handle(read.0), OwnedHandle::from_raw_handle(write.0)) })
}

/// Starts `application` with the command line `line` in `dir`, with
/// exactly `env`, in a job of its own, inheriting its three standard
/// handles alone.
fn start(application: &str, line: &str, dir: Option<&Path>, env: &BTreeMap<String, String>) -> io::Result<Child> {
    let child_input = OwnedHandle::from(File::open("NUL")?);
    let (stdout, child_output) = pipe()?;
    let (stderr, child_error) = pipe()?;
    for end in [&child_input, &child_output, &child_error] {
        inheritable(end)?;
    }
    let raw = |end: &OwnedHandle| HANDLE(end.as_raw_handle());
    let ends = ChildEnds { input: raw(&child_input), output: raw(&child_output), error: raw(&child_error) };
    let handles = ends.handle_list();
    let job = Job::new()?;
    let jobs = [job.raw()];

    let mut attributes = AttributeList::new(2)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTUPINFOW_FLAGS(STARTUP_FLAGS);
    startup.StartupInfo.hStdInput = ends.input;
    startup.StartupInfo.hStdOutput = ends.output;
    startup.StartupInfo.hStdError = ends.error;
    startup.lpAttributeList = attributes.list;

    let application: Vec<u16> = application.encode_utf16().chain(Some(0)).collect();
    let mut line: Vec<u16> = line.encode_utf16().chain(Some(0)).collect();
    let block = environment_block(env.iter().map(|(name, value)| (name.as_str(), value.as_str())));
    let cwd: Option<Vec<u16>> = dir.map(|dir| dir.to_string_lossy().encode_utf16().chain(Some(0)).collect());
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call, the attribute list's
    // values (`handles`, `jobs`) included; the command line buffer is
    // writable, as CreateProcessW requires. Only the handle list is
    // inherited, though inheritance is on.
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            PROCESS_CREATION_FLAGS(CREATION_FLAGS),
            Some(block.as_ptr().cast()),
            cwd.as_ref().map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr())),
            &startup.StartupInfo,
            &mut info,
        )
    }
    .map_err(|error| os_error(win32(&error)))?;
    drop(attributes);
    // The program has its own copies: the reads end when it and what it
    // started have closed theirs.
    drop((child_input, child_output, child_error));
    // SAFETY: the thread handle is ours and unused.
    let _ = unsafe { CloseHandle(info.hThread) };
    // SAFETY: the process handle is ours.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    Ok(Child { pid: info.dwProcessId, process, job, stdout: File::from(stdout), stderr: File::from(stderr) })
}

/// Waits for `process` to exit: its exit code.
fn exit_code(process: &OwnedHandle) -> Result<End, String> {
    let handle = HANDLE(process.as_raw_handle());
    // SAFETY: the process handle is open while `process` lives.
    if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error().to_string());
    }
    let mut code = 0u32;
    // SAFETY: as above; `code` outlives the call.
    unsafe { GetExitCodeProcess(handle, &mut code) }.map_err(|error| error.to_string())?;
    // An exit code is a DWORD; a status such as 0xC000013A reads negative.
    Ok(End::Code(code as i32))
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Threading::PROCESS_SYNCHRONIZE;

    use super::super::pty::{open_process, processes};
    use super::*;
    use crate::server::dir::tests::TempDir;
    use crate::test_support::until;

    fn env() -> BTreeMap<String, String> {
        std::env::vars()
            .filter(|(key, _)| ["PATH", "SYSTEMROOT", "COMSPEC"].iter().any(|name| key.eq_ignore_ascii_case(name)))
            .collect()
    }

    fn run(program: &str, args: &[&str], dir: Option<&Path>, time: Duration, trees: &Trees) -> RunOutcome {
        run_bounded(program, args, dir, &env(), time, 1024, trees)
    }

    #[test]
    fn a_program_exits_with_its_code_and_output() {
        let trees = Trees::default();
        let ran = run("cmd.exe", &["/d", "/c", "echo out& echo err>&2& exit /b 3"], None, Duration::from_secs(10), &trees);
        let RunOutcome::Exited { code: Some(3), stdout, stderr, truncated: false } = ran else { panic!("{ran:?}") };
        assert!(String::from_utf8_lossy(&stdout).starts_with("out"), "{stdout:?}");
        assert!(String::from_utf8_lossy(&stderr).starts_with("err"), "{stderr:?}");
        assert_eq!(trees.running(), 0, "the run left the trees");
    }

    #[test]
    fn a_missing_program_is_not_found() {
        let trees = Trees::default();
        assert_eq!(run("brindle-no-such-program", &[], None, Duration::from_secs(10), &trees), RunOutcome::NotFound);
        assert_eq!(run(r"C:\brindle-no-such-dir\agy.cmd", &[], None, Duration::from_secs(10), &trees), RunOutcome::NotFound);
    }

    #[test]
    fn a_batch_file_named_with_its_extension_runs_with_its_arguments() {
        let dir = TempDir::new("run-bounded-batch");
        let shim = dir.0.join("agy.cmd");
        std::fs::write(&shim, "@echo off\r\necho %1 %2\r\nexit /b 0\r\n").unwrap();
        let ran = run(&shim.to_string_lossy(), &["usage", "--json"], None, Duration::from_secs(10), &Trees::default());
        let RunOutcome::Exited { code: Some(0), stdout, .. } = ran else { panic!("{ran:?}") };
        assert_eq!(String::from_utf8_lossy(&stdout).trim_end(), "usage --json");
        let refused = run(&shim.to_string_lossy(), &["a&calc"], None, Duration::from_secs(10), &Trees::default());
        assert!(matches!(refused, RunOutcome::Failed(_)), "{refused:?}");
    }

    #[test]
    fn a_shims_sleeping_child_goes_with_its_job_at_the_deadline() {
        let dir = TempDir::new("run-bounded");
        // A `.cmd` shim that starts a sleeping grandchild and waits on it.
        let shim = dir.0.join("sleepy.cmd");
        std::fs::write(&shim, "@echo off\r\nping -n 600 127.0.0.1 >nul\r\n").unwrap();
        let ran = run(&shim.to_string_lossy(), &[], Some(&dir.0), Duration::from_millis(500), &Trees::default());
        assert_eq!(ran, RunOutcome::TimedOut);
    }

    /// The `PING.EXE`s whose parent is a `cmd.exe` this test process
    /// started: a shim's grandchildren.
    fn shims_pings() -> Vec<u32> {
        let listed = processes().unwrap();
        let name = |entry: &windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W| {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
            String::from_utf16_lossy(&entry.szExeFile[..end])
        };
        let cmds: Vec<u32> = listed
            .iter()
            .filter(|entry| entry.th32ParentProcessID == std::process::id() && name(entry).eq_ignore_ascii_case("cmd.exe"))
            .map(|entry| entry.th32ProcessID)
            .collect();
        listed
            .iter()
            .filter(|entry| cmds.contains(&entry.th32ParentProcessID) && name(entry).eq_ignore_ascii_case("ping.exe"))
            .map(|entry| entry.th32ProcessID)
            .collect()
    }

    /// Whether process `pid` has exited (or is gone with every handle).
    fn exited(pid: u32) -> bool {
        match open_process(pid, PROCESS_SYNCHRONIZE) {
            // SAFETY: the handle is open while `process` lives.
            Some(process) => {
                // SAFETY: as above.
                let waited = unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) };
                waited == WAIT_OBJECT_0
            }
            None => true,
        }
    }

    /// The review's M3 (`agents-usage-antigravity`): a `.cmd` shim's
    /// grandchildren are in the job from the start, so ending the job (as
    /// the deadline does, and a core's exit) leaves neither running.
    #[test]
    fn ending_the_job_ends_a_shims_grandchildren() {
        let dir = TempDir::new("run-bounded-job");
        let shim = dir.0.join("sleepy.cmd");
        let started = dir.0.join("started");
        let script = format!(
            "@echo off\r\nstart /b \"\" ping -n 600 127.0.0.1 >nul\r\necho started>\"{}\"\r\nping -n 600 127.0.0.1 >nul\r\n",
            started.display()
        );
        std::fs::write(&shim, script).unwrap();
        let trees = Trees::default();
        let worker = {
            let (trees, shim, dir) = (trees.clone(), shim.to_string_lossy().into_owned(), dir.0.clone());
            std::thread::spawn(move || run(&shim, &[], Some(&dir), Duration::from_secs(600), &trees))
        };
        let pings = until("the shim's two pings run, and the run is held", Duration::from_secs(20), || {
            let pings = shims_pings();
            (started.exists() && pings.len() >= 2 && trees.running() == 1).then_some(pings)
        });
        trees.kill_all();
        let ran = worker.join().unwrap();
        assert!(matches!(ran, RunOutcome::Exited { .. }), "ended before its deadline: {ran:?}");
        // Ended with the job: the moment between its handles closing and
        // its process object saying so is all that is waited for.
        for pid in pings {
            until(&format!("ping {pid} has exited"), Duration::from_secs(10), || exited(pid).then_some(()));
        }
        assert_eq!(trees.running(), 0);
    }
}
