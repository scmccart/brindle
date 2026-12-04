//! A session's pseudoconsole and program for the holder: ConPTY
//! ([`crate::conpty`]) over a pair of named pipes whose holder ends are
//! overlapped and reported by the holder's loop.
//!
//! - **Pipes:** each session has two one-way pipes, one for the program's
//!   input and one for its output, named
//!   `brindle_remote_protocol::server_dir::pty_pipe` with two numbers in a
//!   row. Each is the name's first and only instance, with the server
//!   pipes' security, and takes no remote client. The holder's ends are
//!   overlapped and make one [`Source`]; the console host gets plain
//!   (synchronous) ends, which is what ConPTY reads and writes.
//! - **The host** is chosen per session: the ConPTY built into Windows when
//!   the session's environment has `BRINDLE_CONPTY=inbox`, else the
//!   packaged one. The holder's own environment doesn't count.
//! - **The environment** is the session's, complete, as the client sent it.
//! - **Exit:** [`Program::watch`] has the loop woken when the program
//!   exits. [`Program::try_wait`] then closes the pseudoconsole, which
//!   releases and closes it on a short-lived thread
//!   ([`crate::conpty::Pseudoconsole`]'s drop), while the loop goes on
//!   reading: the host writes what it still holds and exits, and only then
//!   does [`Pty::read`] report the end. So the end of output follows the
//!   last byte, and the holder reports `EXITED` after it.
//! - **Hangup:** [`Group::hang_up`], like dropping the [`Pty`], closes the
//!   pseudoconsole in the same way, never waiting for it. The console host
//!   then ends the programs attached to the console, as closing a console
//!   window does. The close first waits, on its thread, for the program to
//!   be on the console: one that reaches the host sooner (a session hung
//!   up as it starts) reaches neither the program nor what it starts. The
//!   host takes the end of its input as the close too, so a copy of the
//!   holder's end stays open until then. A program another one starts just
//!   as the close goes out can still miss it, and the host stays for it.
//!   So after the grace the holder calls [`Group::kill_remaining`], which
//!   terminates every process still on the session's console host, and the
//!   session's root process if it is still running. A program that left the
//!   console (a GUI program started from the shell) keeps running: no job
//!   object holds a session's processes.
//! - **The console window's owner:** [`reparent`] has the packaged host
//!   make a window the owner of the console window, the one programs get
//!   from `GetConsoleWindow`, so that their dialogs belong to that window.
//!   The ConPTY built into Windows can't, which is logged once. The owner
//!   is never cleared: when its window is destroyed the console window
//!   stays, with no owner, until the next one is set.

use std::ffi::OsString;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use brindle_remote_protocol::{hresult, server_dir, win};
use brindle_term_core::shell_integration::PathStyle;
use windows::Win32::Foundation::{
    FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, INFINITE, OpenProcess, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::core::PCWSTR;

use super::event_loop::{ExitWatch, Source, Waker, os_error, win32};
use super::pipe::Pipe;
use super::piped::Job;
use crate::conpty::cmdline::{self, Resolved, launch_line};
use crate::conpty::hosts::{self, HostSeen, Listed};
use crate::conpty::{Process, Pseudoconsole, choice};
use crate::pty::{PtyCommand, Reparented};

/// How the programs on these pseudoconsoles spell the directories they
/// report (OSC 9;9's `C:\src`, OSC 7's `/C:/src`), for the core's
/// emulators.
pub const PATH_STYLE: PathStyle = PathStyle::Windows;

/// Each pipe's own buffers.
const PIPE_BUFFER: u32 = 64 * 1024;

/// The exit code of a process the holder terminated.
const KILLED: u32 = 1;

/// A session's pseudoconsole, shared by its [`Pty`] and its [`Program`]:
/// whichever is done with it first (the program exited, or the session was
/// hung up) takes it out, which closes it.
type Console = Arc<Mutex<Option<Pseudoconsole>>>;

fn console(shared: &Console) -> MutexGuard<'_, Option<Pseudoconsole>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A session's pseudoconsole: its input and output, which never block.
/// Dropping it closes the pseudoconsole.
pub struct Pty {
    /// The holder's ends of the input and the output pipe.
    pipe: Pipe,
    console: Console,
    /// Whether the packaged ConPTY made the pseudoconsole.
    #[cfg(test)]
    packaged: bool,
}

impl Pty {
    /// What an event loop waits on: readable while the program's output is
    /// waiting, writable while the pseudoconsole takes input.
    pub fn source(&self) -> Source {
        self.pipe.source()
    }

    /// Reads the program's output. `Ok(0)` means there will be no more
    /// (the console host has exited); `WouldBlock` that none is waiting.
    pub fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.pipe.read(buffer)
    }

    /// Writes input for the program, as much as is taken; `WouldBlock` when
    /// none is.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.pipe.write(bytes)
    }

    /// Resizes the console to `cols` by `rows` cells. A console has no
    /// pixel size, and one whose program has exited no size to change.
    pub fn resize(&self, cols: u16, rows: u16, _cell_w: u16, _cell_h: u16) -> io::Result<()> {
        match console(&self.console).as_ref() {
            Some(console) => console.resize(cols, rows),
            None => Ok(()),
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Closing never blocks (see `Pseudoconsole`'s drop). The pipes
        // close after it, so a host that is still writing stops.
        console(&self.console).take();
    }
}

/// A session's program: the process started on the pseudoconsole, or on
/// plain pipes in a job of its own (`piped`).
pub struct Program {
    /// Shared with its [`Group`]s, which outlive it.
    process: Arc<Process>,
    ends: Ends,
    /// Wakes the loop when the process exits.
    watch: Option<ExitWatch>,
}

/// What ends a session's processes with it (`types R1`).
#[derive(Clone)]
enum Ends {
    /// A PTY session's pseudoconsole: its host ends the processes on it.
    Console(Console),
    /// A pipe session's job, which holds every process the program starts
    /// (and ends them once the last handle to it closes).
    Job(Arc<Job>),
}

impl Program {
    /// A pipe session's program, `process`, running in `job`.
    pub(super) fn in_job(process: Process, job: Job) -> Self {
        Self {
            process: Arc::new(process),
            ends: Ends::Job(Arc::new(job)),
            watch: None,
        }
    }
}

/// How a program ended.
pub struct Exit {
    /// Its exit code; `None` when a signal killed it (never on Windows).
    pub code: Option<i32>,
    /// The signal that killed it (never on Windows).
    pub signal: Option<i32>,
}

impl Program {
    pub fn pid(&self) -> u32 {
        self.process.pid()
    }

    /// The processes to hang up and kill with this program.
    pub fn group(&self) -> Group {
        Group {
            root: Arc::clone(&self.process),
            ends: self.ends.clone(),
        }
    }

    /// Has `waker`'s loop woken when the program exits, for its owner to
    /// call [`Program::try_wait`].
    pub fn watch(&mut self, waker: &Waker) -> io::Result<()> {
        self.watch = Some(waker.wake_on_exit(self.process.handle())?);
        Ok(())
    }

    /// Whether the program has exited, and how. Once it has, the
    /// pseudoconsole is closed, so that its output ends after what the
    /// host still holds.
    pub fn try_wait(&mut self) -> io::Result<Option<Exit>> {
        let Some(code) = self.process.exit_code()? else {
            return Ok(None);
        };
        self.watch = None;
        match &self.ends {
            Ends::Console(shared) => drop(console(shared).take()),
            // What it started may still run, and the hang-up's steps or the
            // job's close end that.
            Ends::Job(_) => {}
        }
        Ok(Some(Exit {
            // Exit codes are unsigned here; an NTSTATUS reads as negative.
            code: Some(code as i32),
            signal: None,
        }))
    }

    /// Waits for the program to exit.
    pub fn wait(&mut self) -> io::Result<()> {
        // SAFETY: the process handle is open while `self` lives.
        let waited = unsafe { WaitForSingleObject(raw(self.process.handle()), INFINITE) };
        if waited != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        self.try_wait().map(drop)
    }
}

/// The processes that end with a session's program: for a PTY session
/// those attached to its console, and its root process; for a pipe session
/// those in its job. It outlives the program.
///
/// Windows has no process group to signal. The console's processes are the
/// console host's to end, which it does when the pseudoconsole closes, and
/// the group ends those the close missed. The group holds the root process
/// open, so its pid stays its own, and the console host it was on can be
/// asked for after it exits. Processes that left the console aren't in the
/// group. A pipe session's job holds whatever its program starts.
#[derive(Clone)]
pub struct Group {
    root: Arc<Process>,
    ends: Ends,
}

impl Group {
    /// Tells the processes their terminal is gone: closes the pseudoconsole
    /// if it is still open, on a thread of its own
    /// ([`crate::conpty::Pseudoconsole`]'s drop), so this never waits for
    /// the console host. The host then ends the console's processes. A pipe
    /// session has no terminal, and its job's processes are ended
    /// (`TerminateJobObject`): its hang-up's `EndGroup` step, which follows
    /// the close of its stdin.
    pub fn hang_up(&self) {
        match &self.ends {
            Ends::Console(shared) => drop(console(shared).take()),
            Ends::Job(job) => job.terminate(),
        }
    }

    /// Hangs the console's processes up, and ends them and the root process
    /// at once, as [`Group::kill_remaining`] does and counts.
    pub fn kill(&self) -> io::Result<usize> {
        self.hang_up();
        self.kill_remaining()
    }

    /// Ends what a hang-up left running: every process still on the
    /// session's console host, and the root process. The close reaches only
    /// the programs on the console as it goes out, so one that connected
    /// just after it was never told, and the host stays for it. When Windows
    /// doesn't say which host the root was on, only the root is ended.
    ///
    /// How many processes on the host it ended, the root aside; an error
    /// when they couldn't be listed (the root is ended all the same).
    ///
    /// A pipe session's job leaves nothing running once ended, so this ends
    /// it again (in case a hang-up never came) and counts none.
    pub fn kill_remaining(&self) -> io::Result<usize> {
        let ended = match &self.ends {
            Ends::Console(_) => match self.host() {
                Some(host) => host.end_its_programs(),
                None => Ok(0),
            },
            Ends::Job(job) => {
                job.terminate();
                Ok(0)
            }
        };
        // Fails for a process that has exited, which is as wanted.
        // SAFETY: the handle is open and may terminate the process.
        let _ = unsafe { TerminateProcess(raw(self.root.handle()), KILLED) };
        ended
    }

    /// The session's console host, if it still runs: the one the root
    /// process is on, or was on when it exited. Whether it is the session's
    /// is [`hosts::is_session_host`]'s.
    fn host(&self) -> Option<Host> {
        let pid = crate::conpty::console_host(self.root.handle())?;
        let process = open_process(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)?;
        // It exits once nothing is on it.
        // SAFETY: the handle is open.
        let exited = unsafe { WaitForSingleObject(raw(process.as_handle()), 0) } == WAIT_OBJECT_0;
        let host_started = start_time(process.as_handle()).ok();
        let root_started = start_time(self.root.handle()).ok();
        if !hosts::is_session_host(exited, host_started, root_started) {
            return None;
        }
        Some(Host {
            seen: HostSeen {
                pid,
                started: host_started?,
            },
            _process: process,
        })
    }
}

/// A session's console host, held open while its programs are ended, so
/// that its pid stays its own.
struct Host {
    seen: HostSeen,
    _process: OwnedHandle,
}

impl Host {
    /// Terminates every process on this console host, and says how many it
    /// did. Which ones are is [`hosts`]'s. An error when the processes
    /// can't be listed (the Toolhelp snapshot failed), which ends none.
    fn end_its_programs(&self) -> io::Result<usize> {
        let processes = processes()?;
        let snapshot: Vec<Listed> = processes
            .iter()
            .map(|entry| Listed {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
            })
            .collect();
        let own = std::process::id();
        if !hosts::is_ours(&snapshot, self.seen.pid, own) {
            return Ok(0);
        }
        let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
        let mut ended = 0;
        for pid in hosts::candidates(&snapshot, self.seen.pid, own) {
            // Asked and terminated through one handle, so it is one process.
            let Some(process) = open_process(pid, access) else {
                continue;
            };
            let on = crate::conpty::console_host(process.as_handle());
            let started = start_time(process.as_handle()).ok();
            // One that exited meanwhile fails, which is as wanted.
            // SAFETY: the handle is open and may terminate the process.
            if hosts::ends(on, started, &self.seen)
                && unsafe { TerminateProcess(raw(process.as_handle()), KILLED) }.is_ok()
            {
                ended += 1;
            }
        }
        Ok(ended)
    }
}

/// The process `pid`, opened with `access`, or `None` when it can't be (it
/// has gone, with every handle to it, or isn't this user's).
fn open_process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: opens a process by pid; the handle is owned at once.
    let process = unsafe { OpenProcess(access, false, pid) }.ok()?;
    // SAFETY: the handle is new and owned by nothing else.
    Some(unsafe { OwnedHandle::from_raw_handle(process.0) })
}

/// The processes running now, from a Toolhelp snapshot.
fn processes() -> io::Result<Vec<PROCESSENTRY32W>> {
    // SAFETY: takes a snapshot of every process; the handle is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| os_error(win32(&error)))?;
    // SAFETY: the handle is new and owned by nothing else.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    // SAFETY: the snapshot is open, and `entry` has its size set.
    let mut more = unsafe { Process32FirstW(raw(snapshot.as_handle()), &mut entry) }.is_ok();
    while more {
        found.push(entry);
        // SAFETY: as above.
        more = unsafe { Process32NextW(raw(snapshot.as_handle()), &mut entry) }.is_ok();
    }
    Ok(found)
}

/// Makes the window `hwnd` the owner of the console window of `program`'s
/// session (`REPARENT`). It is advisory: a session that is gone (`None`) or
/// whose pseudoconsole has closed has nothing to give an owner, which is
/// `Done`. The ConPTY built into Windows can't (`Unsupported`), and the
/// host applies it a moment later. The caller logs what isn't `Done`.
pub fn reparent(program: Option<&Program>, hwnd: u64) -> io::Result<Reparented> {
    let Some(program) = program else {
        return Ok(Reparented::Done);
    };
    match &program.ends {
        Ends::Console(shared) => match console(shared).as_ref() {
            Some(console) => console.reparent(hwnd).map_err(plain),
            None => Ok(Reparented::Done),
        },
        // A pipe session has no console window (the holder refuses its
        // `REPARENT` before it gets here).
        Ends::Job(_) => Ok(Reparented::Done),
    }
}

/// A session's foreground program, for the core's `PROCESS` reports: none
/// on Windows, whose clients find it themselves (a console has no
/// foreground process group to read).
pub fn foreground(_pid: u32) -> Option<crate::pty::Foreground> {
    None
}

/// An error of [`crate::conpty`] with its Win32 code. Those carry it as an
/// `HRESULT`, which `io::Error` can't tell the kind of.
fn plain(error: io::Error) -> io::Error {
    match error
        .raw_os_error()
        .and_then(|code| hresult::win32_code(code as u32))
    {
        Some(code) => os_error(code),
        None => error,
    }
}

fn raw(handle: BorrowedHandle<'_>) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// When `process` was created, in 100 ns units since 1601.
fn start_time(process: BorrowedHandle<'_>) -> io::Result<u64> {
    let mut created = FILETIME::default();
    let mut unused = [FILETIME::default(); 3];
    let [exited, kernel, user] = &mut unused;
    // SAFETY: the handle is open, and each time outlives the call.
    unsafe { GetProcessTimes(raw(process), &mut created, exited, kernel, user) }
        .map_err(|error| os_error(win32(&error)))?;
    Ok(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

/// The program `request` runs ([`cmdline::program`]): its command, or else
/// the session's command interpreter.
pub fn program_name(request: &PtyCommand) -> OsString {
    cmdline::program(request.command, request.env).into()
}

/// The program's environment ([`cmdline::environment`]): the request's when
/// it is exact, else this process's UTF-8 variables with the request's over
/// them, by name whatever the case.
fn environment(request: &PtyCommand) -> Vec<(String, String)> {
    let own = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    cmdline::environment(request.env, request.exact_env, own)
}

/// Whether the session asks for the ConPTY built into Windows
/// ([`choice::wants_inbox`]).
fn wants_inbox(request: &PtyCommand) -> bool {
    choice::wants_inbox(request.env)
}

/// A one-way pipe of this process's own: the holder's overlapped end, with
/// `access` (inbound to read from it, outbound to write to it), and the
/// plain end for the console host (or a pipe session's program, `piped`),
/// opened with `client_access` and not inheritable.
pub(super) fn pipe(
    access: FILE_FLAGS_AND_ATTRIBUTES,
    client_access: u32,
) -> io::Result<(OwnedHandle, OwnedHandle)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = server_dir::pty_pipe(std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let failed = |what: &str, error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("can't {what} the pipe {name}: {error}"),
        )
    };
    let security = win::Security::for_pipe()?;
    // The name's first and only instance: nobody else serves it, and only
    // the open below connects to it.
    // SAFETY: the name is NUL-terminated, and it and the security
    // attributes outlive the call.
    let server = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            access | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            PIPE_BUFFER,
            PIPE_BUFFER,
            0,
            Some(security.attributes()),
        )
    };
    if server == INVALID_HANDLE_VALUE {
        return Err(failed("create", io::Error::last_os_error()));
    }
    // SAFETY: the handle is new and owned by nothing else.
    let server = unsafe { OwnedHandle::from_raw_handle(server.0) };
    // Not overlapped: ConPTY reads and writes its ends synchronously. It
    // isn't inherited; ConPTY duplicates it for its host.
    // SAFETY: the name is NUL-terminated and outlives the call.
    let client = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            client_access,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            None,
        )
    }
    .map_err(|error| failed("open", os_error(win32(&error))))?;
    // SAFETY: as above.
    let client = unsafe { OwnedHandle::from_raw_handle(client.0) };
    Ok((server, client))
}

/// The file `request`'s program is ([`cmdline::resolve_program`]), looked
/// up in the `PATH` of the environment `env` it gets. A name
/// without a directory is never looked for beside this process's image,
/// which for a server role is the helper copy's directory.
fn application(program: &str, env: &[(String, String)]) -> io::Result<String> {
    let path = cmdline::variable(env, "PATH");
    match cmdline::resolve_program(program, path, |file| Path::new(file).is_file()) {
        Resolved::Found(file) => Ok(file),
        Resolved::NotFound => Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{program} is in no directory of the session's PATH"),
        )),
    }
}

/// Opens a pseudoconsole and starts `request`'s program on it.
pub fn spawn(request: &PtyCommand) -> io::Result<(Pty, Program)> {
    let program = program_name(request);
    let program = program.to_string_lossy();
    let env = environment(request);
    let application = application(&program, &env)?;
    let line = launch_line(&program, request.args);

    let (input, host_input) = pipe(PIPE_ACCESS_OUTBOUND, GENERIC_READ.0)?;
    let (output, host_output) = pipe(PIPE_ACCESS_INBOUND, GENERIC_WRITE.0)?;
    let mut pseudoconsole = Pseudoconsole::create(
        wants_inbox(request),
        request.cols,
        request.rows,
        host_input.as_handle(),
        host_output.as_handle(),
    )
    .map_err(plain)?;
    // The host has its own copies, so the output ends when the host exits.
    drop((host_input, host_output));
    // The host takes the end of its input as a close too, and the holder's
    // end goes with the `Pty`: this copy stays until the close goes out.
    pseudoconsole.hold_input_open(input.try_clone()?);
    #[cfg(test)]
    let packaged = pseudoconsole.is_packaged();

    let process = pseudoconsole
        .start(
            &application,
            &line,
            request.cwd.map(Path::new),
            env.iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        )
        .map_err(plain)?;
    let console = Arc::new(Mutex::new(Some(pseudoconsole)));
    Ok((
        Pty {
            pipe: Pipe::of(Some(output), Some(input)),
            console: Arc::clone(&console),
            #[cfg(test)]
            packaged,
        },
        Program {
            process: Arc::new(process),
            ends: Ends::Console(console),
            watch: None,
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GW_OWNER, GetWindow, MSG, PM_REMOVE,
        PeekMessageW, WINDOW_EX_STYLE, WS_OVERLAPPED,
    };
    use windows::core::w;

    use super::*;
    use crate::server::event_loop::{Event, EventLoop, Interest, Loop};

    const LIMIT: Duration = Duration::from_secs(60);
    const TOKEN: usize = 7;

    /// This process's environment, with `extra` over it.
    fn env(extra: &[(&str, &str)]) -> BTreeMap<String, String> {
        let set = |name: &str| extra.iter().any(|(set, _)| set.eq_ignore_ascii_case(name));
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .filter(|(name, _)| !set(name))
            .chain(
                extra
                    .iter()
                    .map(|(name, value)| (name.to_string(), value.to_string())),
            )
            .collect()
    }

    /// Starts `command` on a new pseudoconsole, in the temporary directory.
    fn run(
        command: &str,
        args: &[&str],
        extra: &[(&str, &str)],
        cols: u16,
        rows: u16,
    ) -> (Pty, Program) {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        let env = env(extra);
        let temp = std::env::temp_dir();
        let (pty, program) = spawn(&PtyCommand {
            command: Some(command),
            args: &args,
            cwd: temp.to_str(),
            env: &env,
            cols,
            rows,
            cell_width: 0,
            cell_height: 0,
            exact_env: true,
        })
        .unwrap();
        assert_ne!(program.pid(), 0);
        (pty, program)
    }

    /// The processes `parent` started that are still running: each one's
    /// pid, a handle to wait for and end it with, and its program's file
    /// name.
    fn children(parent: &Process) -> Vec<(u32, OwnedHandle, String)> {
        // A process names its parent by pid, which may have been another
        // process's: only one younger than `parent` is its child.
        let since = start_time(parent.handle()).unwrap();
        let running = processes().unwrap().into_iter();
        let children = running.filter(|entry| entry.th32ParentProcessID == parent.pid());
        let running = |entry: PROCESSENTRY32W| {
            let process = open_to_end(entry.th32ProcessID)?;
            if start_time(process.as_handle()).ok()? < since {
                return None;
            }
            let name = entry.szExeFile.split(|unit| *unit == 0).next().unwrap();
            Some((entry.th32ProcessID, process, String::from_utf16_lossy(name)))
        };
        children.filter_map(running).collect()
    }

    fn has_exited(process: &OwnedHandle) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(raw(process.as_handle()), 0) == WAIT_OBJECT_0 }
    }

    /// A hidden top-level window of this thread's, destroyed on drop.
    struct Window(HWND);

    impl Window {
        fn new() -> Self {
            // SAFETY: a window of a system class, with no parent, menu or
            // parameter; it is never shown.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("brindle test owner"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    100,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
            };
            Self(window.unwrap())
        }

        fn id(&self) -> u64 {
            self.0.0 as usize as u64
        }

        /// Handles what other threads sent this thread's windows: a host
        /// that makes one an owner may wait for it to answer.
        fn pump() {
            let mut message = MSG::default();
            // SAFETY: `message` outlives each call.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: the message was just read.
                unsafe { DispatchMessageW(&message) };
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: the window is this thread's, as `Window` isn't `Send`.
            unsafe { DestroyWindow(self.0) }.unwrap();
        }
    }

    /// The owner of the window `window`, if it has one (0 if not).
    fn owner(window: u64) -> u64 {
        let window = HWND(window as usize as *mut std::ffi::c_void);
        // SAFETY: any window handle may be asked about.
        let owner = unsafe { GetWindow(window, GW_OWNER) };
        owner.map_or(0, |owner| owner.0 as usize as u64)
    }

    /// PowerShell that prints its console window as `hwnd=N;` and waits.
    const CONSOLE_WINDOW: &str = "$w = (Add-Type -Name Console -Namespace BrindleTest -PassThru \
        -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern System.IntPtr \
        GetConsoleWindow();')::GetConsoleWindow(); Write-Host ('hwnd=' + $w + ';'); \
        Start-Sleep -Seconds 600";

    /// The window [`CONSOLE_WINDOW`] printed, once the whole `hwnd=N;` is in
    /// `text`.
    fn printed_window(text: &str) -> Option<u64> {
        let (_, rest) = text.split_once("hwnd=")?;
        let (digits, _) = rest.split_once(';')?;
        digits.parse().ok()
    }

    /// A session of [`CONSOLE_WINDOW`], and its console window.
    fn session_with_a_console_window(extra: &[(&str, &str)]) -> (Session, u64) {
        let args = ["-NoProfile", "-Command", CONSOLE_WINDOW];
        let mut session = Session::start("powershell.exe", &args, extra);
        // Waits for the `hwnd=` line itself: the host's title (`ESC ] 0 ;`)
        // has a `;` too, and may come in an earlier read.
        let deadline = Instant::now() + LIMIT;
        let window = loop {
            if let Some(window) = printed_window(&session.text()) {
                break window;
            }
            assert!(
                Instant::now() < deadline && !session.ended,
                "no console window in {:?}",
                session.text()
            );
            session.turn();
        };
        assert_ne!(window, 0, "a console window of 0 in {:?}", session.text());
        (session, window)
    }

    /// A session as the holder runs one: its pseudoconsole registered with
    /// a loop, and its program watched.
    struct Session {
        ev: Loop,
        pty: Pty,
        program: Program,
        output: Vec<u8>,
        /// The output has ended.
        ended: bool,
        exit: Option<i32>,
    }

    impl Session {
        fn start(command: &str, args: &[&str], extra: &[(&str, &str)]) -> Self {
            Self::sized(command, args, extra, 80, 24)
        }

        fn sized(
            command: &str,
            args: &[&str],
            extra: &[(&str, &str)],
            cols: u16,
            rows: u16,
        ) -> Self {
            let (pty, mut program) = run(command, args, extra, cols, rows);
            let mut ev = Loop::new().unwrap();
            ev.register(&pty.source(), TOKEN, Interest::READABLE)
                .unwrap();
            program.watch(&ev.waker()).unwrap();
            Self {
                ev,
                pty,
                program,
                output: Vec::new(),
                ended: false,
                exit: None,
            }
        }

        /// One turn of the holder's loop: waits, reads what is there, and
        /// reaps. Says whether the loop was woken.
        fn turn(&mut self) -> bool {
            let mut events: Vec<Event> = Vec::new();
            let woken = self
                .ev
                .wait(&mut events, Some(Duration::from_millis(100)))
                .unwrap();
            if !events.is_empty() {
                self.read();
            }
            if self.exit.is_none()
                && let Some(exit) = self.program.try_wait().unwrap()
            {
                assert_eq!(exit.signal, None);
                self.exit = exit.code;
            }
            woken
        }

        fn read(&mut self) {
            let mut buffer = [0u8; 32 * 1024];
            while !self.ended {
                match self.pty.read(&mut buffer) {
                    Ok(0) => self.ended = true,
                    Ok(read) => self.output.extend_from_slice(&buffer[..read]),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("reading output: {error}"),
                }
            }
        }

        fn text(&self) -> String {
            String::from_utf8_lossy(&self.output).into_owned()
        }

        /// Turns until the output has `text`.
        fn until(&mut self, text: &str) {
            let deadline = Instant::now() + LIMIT;
            while !self.text().contains(text) {
                assert!(
                    Instant::now() < deadline && !self.ended,
                    "no {text:?} in {:?}",
                    self.text()
                );
                self.turn();
            }
        }

        fn send(&mut self, text: &str) {
            let mut bytes = text.as_bytes();
            let deadline = Instant::now() + LIMIT;
            while !bytes.is_empty() {
                match self.pty.write(bytes) {
                    Ok(written) => bytes = &bytes[written..],
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "the console takes no input");
                        self.turn();
                    }
                    Err(error) => panic!("writing input: {error}"),
                }
            }
        }

        /// Turns until the program has exited and its output has ended;
        /// the output and the exit code.
        fn finish(mut self) -> (String, i32) {
            let deadline = Instant::now() + LIMIT;
            while !(self.ended && self.exit.is_some()) {
                assert!(
                    Instant::now() < deadline,
                    "ended: {}, exit: {:?}, {} bytes of output",
                    self.ended,
                    self.exit,
                    self.output.len()
                );
                self.turn();
            }
            (self.text(), self.exit.unwrap())
        }
    }

    #[test]
    fn a_program_runs_and_its_output_ends_after_it_exits() {
        let (output, code) = Session::start("cmd.exe", &["/c", "echo hello"], &[]).finish();
        assert!(output.contains("hello"), "output: {output:?}");
        assert_eq!(code, 0);
    }

    #[test]
    fn typed_input_reaches_an_interactive_program() {
        let mut session = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        session.until("ready>");
        // The echo of what is typed has the caret; the command's output
        // doesn't.
        session.send("echo brin^dle\r");
        session.until("brindle");
        session.send("exit 5\r");
        let (_, code) = session.finish();
        assert_eq!(code, 5);
    }

    #[test]
    fn a_resize_reaches_the_program() {
        const SIZE: &str = "powershell -NoProfile -Command \"$s = $Host.UI.RawUI.WindowSize; \
                            Write-Host ('size=' + $s.Width + 'x' + $s.Height + ';')\"\r";
        let mut session = Session::sized("cmd.exe", &["/D"], &[("PROMPT", "ready$G")], 90, 20);
        session.until("ready>");
        session.send(SIZE);
        session.until("size=90x20;");
        session.pty.resize(101, 33, 0, 0).unwrap();
        // The resize and the input travel separately, so ask until it has
        // arrived.
        let reports = |session: &Session| {
            // The typed line's echo has no digit after `size=`.
            let text = session.text();
            let digit = |at: usize| text[at + 5..].starts_with(|next: char| next.is_ascii_digit());
            text.match_indices("size=")
                .filter(|(at, _)| digit(*at))
                .count()
        };
        let deadline = Instant::now() + LIMIT;
        while !session.text().contains("size=101x33;") {
            let before = reports(&session);
            session.send(SIZE);
            // The report, then the next prompt.
            while reports(&session) == before || !session.text().ends_with("ready>") {
                assert!(Instant::now() < deadline, "output: {:?}", session.text());
                session.turn();
            }
        }
        session.send("exit\r");
        session.finish();
    }

    #[test]
    fn the_exit_wakes_the_loop_and_gives_the_exit_code() {
        let mut session = Session::start("cmd.exe", &["/c", "exit 3"], &[]);
        // Nothing is read, so only the exit can end a wait.
        session.ev.modify(TOKEN, Interest::NONE).unwrap();
        let mut events = Vec::new();
        assert!(
            session.ev.wait(&mut events, Some(LIMIT)).unwrap(),
            "not woken"
        );
        let exit = session.program.try_wait().unwrap().expect("it has exited");
        assert_eq!((exit.code, exit.signal), (Some(3), None));
        session.exit = exit.code;
        session.pty.resize(100, 30, 0, 0).unwrap();
        session.program.wait().unwrap();
        session.ev.modify(TOKEN, Interest::READABLE).unwrap();
        assert_eq!(session.finish().1, 3);
    }

    #[test]
    fn a_flood_followed_by_exit_loses_no_output() {
        const LINES: usize = 40_000;
        let path =
            std::env::temp_dir().join(format!("brindle-pty-flood-{}.txt", std::process::id()));
        let mut file = String::new();
        for line in 0..LINES {
            file.push_str(&format!("#{line:07}# {}\r\n", "x".repeat(60)));
        }
        std::fs::write(&path, &file).unwrap();
        let session = Session::sized(
            "cmd.exe",
            &["/c", "type", path.to_str().unwrap()],
            &[],
            100,
            30,
        );
        let (output, code) = session.finish();
        std::fs::remove_file(&path).ok();
        assert_eq!(code, 0);
        assert!(
            output.len() >= file.len(),
            "{} of {} bytes",
            output.len(),
            file.len()
        );
        let mut from = 0;
        for line in 0..LINES {
            let marker = format!("#{line:07}# {}", "x".repeat(60));
            match output[from..].find(&marker) {
                Some(at) => from += at + marker.len(),
                None => panic!(
                    "line {line} is missing after byte {from} of {}",
                    output.len()
                ),
            }
        }
    }

    /// Brindle's PowerShell script, in a real PowerShell 7 and Windows
    /// PowerShell 5.1 on a pseudoconsole: a failing native command gets
    /// A, B, C and D;3, the directory is reported, and `$LASTEXITCODE`
    /// survives the prompt.
    #[test]
    fn the_powershell_script_marks_commands() {
        const PROMPT_END: &str = "\x1b]133;B\x07";
        let script = std::env::temp_dir().join(format!("brindle-si-{}.ps1", std::process::id()));
        std::fs::write(
            &script,
            include_str!("../../../../../shell-integration/brindle.ps1"),
        )
        .unwrap();
        let on_path = |exe: &str| {
            std::env::var_os("PATH").is_some_and(|paths| {
                std::env::split_paths(&paths).any(|dir| dir.join(exe).is_file())
            })
        };
        let mut ran = 0;
        for shell in ["pwsh.exe", "powershell.exe"] {
            if !on_path(shell) {
                eprintln!("{shell} isn't on PATH; skipped");
                continue;
            }
            ran += 1;
            let load = format!(". '{}'", script.display());
            let args = ["-NoLogo", "-NoProfile", "-NoExit", "-Command", &load];
            let mut session = Session::sized(shell, &args, &[], 120, 30);
            // Each line is typed at the next prompt.
            for (prompts, line) in ["cmd /c exit 3\r", "\"code=$LASTEXITCODE\"\r"]
                .iter()
                .enumerate()
            {
                let deadline = Instant::now() + LIMIT;
                while session.text().matches(PROMPT_END).count() <= prompts {
                    assert!(
                        Instant::now() < deadline,
                        "{shell}: no prompt in {:?}",
                        session.text()
                    );
                    session.turn();
                }
                session.send(line);
            }
            session.until("code=3");
            let out = session.text();
            for mark in [
                "\x1b]133;A\x07",
                PROMPT_END,
                "\x1b]133;C\x07",
                "\x1b]133;D;3\x07",
                "\x1b]7;file://",
            ] {
                assert!(out.contains(mark), "{shell}: no {mark:?} in {out:?}");
            }
            session.send("exit\r");
            session.finish();
        }
        std::fs::remove_file(&script).ok();
        assert!(ran > 0, "no PowerShell on PATH");
    }

    #[test]
    fn the_sessions_environment_picks_the_host() {
        let inbox = Session::start(
            "cmd.exe",
            &["/c", "echo %BRINDLE_CONPTY%"],
            &[("BRINDLE_CONPTY", "inbox")],
        );
        assert!(!inbox.pty.packaged);
        let (output, code) = inbox.finish();
        assert!(output.contains("inbox"), "output: {output:?}");
        assert_eq!(code, 0);

        // Another value, and the holder's own environment, don't count.
        let packaged = Session::start(
            "cmd.exe",
            &["/c", "echo hello"],
            &[("BRINDLE_CONPTY", "other")],
        );
        assert_eq!(packaged.pty.packaged, crate::conpty::has_embedded());
        assert_eq!(packaged.finish().1, 0);
    }

    #[test]
    fn a_program_that_cannot_start_fails_the_spawn() {
        let env = env(&[]);
        let spawned = spawn(&PtyCommand {
            command: Some("brindle-no-such-program.exe"),
            args: &[],
            cwd: None,
            env: &env,
            cols: 80,
            rows: 24,
            cell_width: 0,
            cell_height: 0,
            exact_env: true,
        });
        assert_eq!(
            spawned.err().map(|error| error.kind()),
            Some(io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn dropping_the_pty_ends_the_program_on_its_console() {
        let mut session = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        session.until("ready>");
        let Session {
            pty, mut program, ..
        } = session;
        // A hang-up: the pseudoconsole closes, and the console's programs
        // end with it.
        drop(pty);
        let deadline = Instant::now() + LIMIT;
        while program.try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "the program outlived its console"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_kill_ends_the_sessions_processes_and_no_others() {
        let mut session = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        let mut other = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        session.until("ready>");
        other.until("ready>");
        let group = session.program.group();
        group.kill_remaining().unwrap();
        let (_, code) = session.finish();
        assert_eq!(code, KILLED as i32);
        // Again, once its program and host are gone, and with a hang-up.
        group.kill_remaining().unwrap();
        group.kill().unwrap();
        // The other session's console has another host.
        assert!(other.program.try_wait().unwrap().is_none());
        other.send("exit 4\r");
        assert_eq!(other.finish().1, 4);
    }

    #[test]
    fn a_hang_up_ends_the_program_and_its_console_children() {
        let mut session = Session::start("cmd.exe", &["/c", "ping -t localhost"], &[]);
        session.until("Reply from");
        let running = children(&session.program.process);
        let ping = running
            .iter()
            .find(|(_, _, name)| name.eq_ignore_ascii_case("PING.EXE"));
        let (_, ping, _) = ping.expect("ping is the shell's child");

        // As the holder's `HANGUP` does: the PTY goes, the group is hung
        // up, and after the grace what remains is killed.
        let Session {
            mut ev,
            pty,
            mut program,
            ..
        } = session;
        let group = program.group();
        let hung_up = Instant::now();
        ev.deregister(TOKEN).unwrap();
        drop(pty);
        group.hang_up();
        assert!(
            hung_up.elapsed() < Duration::from_millis(500),
            "the hang-up waited"
        );
        let grace = hung_up + crate::pty::GRACEFUL_SHUTDOWN;
        while !(has_exited(ping) && program.try_wait().unwrap().is_some()) {
            assert!(
                Instant::now() < grace,
                "the console's programs outlived the grace"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Nothing remains, and the pid may be another process's by now.
        group.kill_remaining().unwrap();
        assert_ne!(
            program.try_wait().unwrap().unwrap().code,
            Some(KILLED as i32)
        );
    }

    /// Learns the console host of `program` while it is on its console, on
    /// a thread of its own, as it may not be on it for long: a handle to
    /// the host, to wait for and end, or `None` if the program exited first.
    fn watch_console_host(program: &Program) -> std::thread::JoinHandle<Option<OwnedHandle>> {
        let process = program.process.handle().try_clone_to_owned().unwrap();
        std::thread::spawn(move || {
            loop {
                let exited = has_exited(&process);
                if let Some(host) = crate::conpty::console_host(process.as_handle()) {
                    return open_to_end(host);
                }
                if exited {
                    return None;
                }
                std::thread::yield_now();
            }
        })
    }

    /// The running process `pid`, to wait for and terminate.
    fn open_to_end(pid: u32) -> Option<OwnedHandle> {
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
        let process = open_process(pid, access)?;
        (!has_exited(&process)).then_some(process)
    }

    /// What a session of `cmd /c ping` may leave running: its root, the
    /// `ping` the root started, and its console host. They are ended on
    /// drop, also when a test fails.
    struct Leftovers {
        group: Group,
        host: Option<OwnedHandle>,
    }

    impl Leftovers {
        /// The `ping`s the root started that still run, and handles that
        /// may end them.
        fn ping_processes(&self) -> Vec<(u32, OwnedHandle)> {
            let running = children(&self.group.root).into_iter();
            let pings = running.filter(|(_, _, name)| name.eq_ignore_ascii_case("PING.EXE"));
            pings.map(|(pid, process, _)| (pid, process)).collect()
        }

        fn pings(&self) -> Vec<u32> {
            self.ping_processes()
                .into_iter()
                .map(|(pid, _)| pid)
                .collect()
        }

        fn host_runs(&self) -> bool {
            self.host.as_ref().is_some_and(|host| !has_exited(host))
        }
    }

    impl Drop for Leftovers {
        fn drop(&mut self) {
            // A test's cleanup: what it can't end, the next round's checks
            // find.
            let _ = self.group.kill();
            let pings = self
                .ping_processes()
                .into_iter()
                .map(|(_, process)| process);
            for process in pings.chain(self.host.take()) {
                // SAFETY: the handle is open and may terminate the process.
                let _ = unsafe { TerminateProcess(raw(process.as_handle()), KILLED) };
            }
        }
    }

    /// Starts `cmd /c ping` (round by round on each host), hangs it up as
    /// the holder's `HANGUP` does once `ready` says, and after the grace
    /// ends what remains as the holder does. Neither `ping` nor the console
    /// host outlives that, and the close reached `cmd`: it wasn't
    /// terminated.
    fn hang_up_a_ping(round: usize, ready: impl Fn(&Leftovers) -> bool) {
        let host: &[(&str, &str)] = match round % 2 {
            0 => &[],
            _ => &[("BRINDLE_CONPTY", "inbox")],
        };
        let (pty, program) = run("cmd.exe", &["/c", "ping -t localhost"], host, 80, 24);
        let mut watcher = Some(watch_console_host(&program));
        let mut left = Leftovers {
            group: program.group(),
            host: None,
        };
        let deadline = Instant::now() + LIMIT;
        while !ready(&left) {
            assert!(Instant::now() < deadline, "round {round}: never ready");
        }

        let hung_up = Instant::now();
        drop(pty);
        left.group.hang_up();
        assert!(
            hung_up.elapsed() < Duration::from_millis(500),
            "the hang-up waited"
        );
        // The holder lets go of a program it has reaped; the group holds it.
        drop(program);
        let root = Arc::clone(&left.group.root);
        let grace = hung_up + crate::pty::GRACEFUL_SHUTDOWN;
        let deadline = grace + Duration::from_secs(2);
        let mut killed = false;
        loop {
            if !killed && Instant::now() >= grace {
                left.group.kill_remaining().unwrap();
                killed = true;
            }
            if root.exit_code().unwrap().is_some() {
                if let Some(watcher) = watcher.take() {
                    left.host = watcher.join().unwrap();
                }
                // Nothing on the console outlives it, nor does the host.
                if left.pings().is_empty() && !left.host_runs() {
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "round {round}: ping {:?} and the console host ({}) outlived the grace; \
                 the program's exit: {:#x?}",
                left.pings(),
                if left.host_runs() {
                    "running"
                } else {
                    "gone or unknown"
                },
                root.exit_code().unwrap(),
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let code = root.exit_code().unwrap();
        assert_ne!(
            code,
            Some(KILLED),
            "round {round}: the close never reached the program"
        );
    }

    #[test]
    fn a_hang_up_as_the_program_starts_ends_it_and_its_console_children() {
        // The close can reach the console host before `cmd` is on the
        // console, and `ping` starts only once it is.
        for round in 0..20 {
            hang_up_a_ping(round, |_| true);
        }
    }

    #[test]
    fn a_hang_up_as_a_program_starts_another_ends_both() {
        // The close can reach the console host before `ping` is on the
        // console, as `ping` exists from when `cmd` starts it, which only
        // the end of the grace catches. That is a round in ten to fifty
        // here, and rounds run side by side, which makes it likelier.
        const SIDE_BY_SIDE: usize = 4;
        const ROUNDS: usize = 75;
        let workers: Vec<_> = (0..SIDE_BY_SIDE)
            .map(|worker| {
                std::thread::spawn(move || {
                    for round in worker * ROUNDS..(worker + 1) * ROUNDS {
                        hang_up_a_ping(round, |left| !left.pings().is_empty());
                    }
                })
            })
            .collect();
        // Every round ends what it started, so all of them finish first.
        let ended: Vec<_> = workers.into_iter().map(|worker| worker.join()).collect();
        if let Some(panic) = ended.into_iter().find_map(Result::err) {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn a_kill_after_the_grace_ends_a_root_that_left_its_console() {
        // No console close reaches a root whose console is someone else's,
        // which stands for one that ignores the close.
        let mut session = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        session.until("ready>");
        let group = session.program.group();
        let stale = Group {
            ends: Ends::Console(Arc::default()),
            ..group.clone()
        };
        stale.hang_up();
        assert!(session.program.try_wait().unwrap().is_none());
        stale.kill_remaining().unwrap();
        assert_eq!(session.finish().1, KILLED as i32);
    }

    #[test]
    fn the_loop_serves_another_session_while_a_close_is_in_flight() {
        const OTHER: usize = 8;
        // A session whose output nobody reads: a host that closes only
        // once its output is read (older ones) can't finish closing.
        let flood = [
            "/c",
            "for /l %i in () do @echo brindle brindle brindle brindle",
        ];
        let (stuck, mut stuck_program) = run("cmd.exe", &flood, &[], 80, 24);
        let mut session = Session::start("cmd.exe", &["/D"], &[("PROMPT", "ready$G")]);
        session
            .ev
            .register(&stuck.source(), OTHER, Interest::NONE)
            .unwrap();
        session.until("ready>");

        let hung_up = Instant::now();
        stuck_program.group().hang_up();
        assert!(
            hung_up.elapsed() < Duration::from_millis(500),
            "the hang-up waited"
        );
        // The close is in flight, or blocked, and the loop goes on.
        for round in 0..3 {
            session.send(&format!("echo round^{round}\r"));
            session.until(&format!("round{round}"));
        }

        // Once the pipes are gone, the host can't be writing.
        session.ev.deregister(OTHER).unwrap();
        drop(stuck);
        let deadline = Instant::now() + LIMIT;
        while stuck_program.try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "the program outlived its console"
            );
            if Instant::now() > hung_up + crate::pty::GRACEFUL_SHUTDOWN {
                stuck_program.group().kill_remaining().unwrap();
            }
            session.turn();
        }
        session.send("exit\r");
        session.finish();
    }

    #[test]
    fn a_reparent_gives_the_console_window_an_owner() {
        if !crate::conpty::has_embedded() {
            eprintln!("skipped: this build has no packaged ConPTY");
            return;
        }
        let (mut session, console_window) = session_with_a_console_window(&[]);
        assert_eq!(owner(console_window), 0);
        let first = Window::new();
        let second = Window::new();
        for window in [&first, &second] {
            let done = reparent(Some(&session.program), window.id()).unwrap();
            assert_eq!(done, Reparented::Done);
            // The host does it a moment later.
            let deadline = Instant::now() + Duration::from_secs(5);
            while owner(console_window) != window.id() {
                assert!(
                    Instant::now() < deadline,
                    "the owner is {:#x}, not {:#x}",
                    owner(console_window),
                    window.id()
                );
                Window::pump();
                session.turn();
            }
        }
        // A destroyed owner leaves the console window, with no owner.
        drop(second);
        session.turn();
        assert_eq!(owner(console_window), 0);
        reparent(Some(&session.program), first.id()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while owner(console_window) != first.id() {
            assert!(
                Instant::now() < deadline,
                "no owner after the first one went"
            );
            Window::pump();
            session.turn();
        }

        // A session that is gone, and one whose console has closed: nothing
        // to give an owner.
        assert_eq!(reparent(None, first.id()).unwrap(), Reparented::Done);
        session.program.group().kill().unwrap();
        let closed = reparent(Some(&session.program), first.id()).unwrap();
        assert_eq!(closed, Reparented::Done);
        session.finish();
    }

    #[test]
    fn the_inbox_host_ignores_a_reparent() {
        let (mut session, console_window) =
            session_with_a_console_window(&[("BRINDLE_CONPTY", "inbox")]);
        assert!(!session.pty.packaged);
        let window = Window::new();
        for _ in 0..2 {
            let unsupported = reparent(Some(&session.program), window.id()).unwrap();
            assert_eq!(unsupported, Reparented::Unsupported);
        }
        let settled = Instant::now() + Duration::from_secs(1);
        while Instant::now() < settled {
            Window::pump();
            session.turn();
        }
        assert_eq!(owner(console_window), 0);
        session.program.group().kill().unwrap();
        session.finish();
    }
}
