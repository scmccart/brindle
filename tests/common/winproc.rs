//! Windows process queries for the harness, where Linux reads `/proc`: the
//! process list, a process's image and arguments, and ending one.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    TerminateProcess,
};

pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// The executable's file name, such as `OpenConsole.exe`.
    pub name: String,
}

/// A failed Windows call as an I/O error naming the call.
fn failed(call: &str, error: windows::core::Error) -> std::io::Error {
    std::io::Error::other(format!("{call}: {error}"))
}

/// Every running process, or why the list couldn't be taken.
pub fn all() -> std::io::Result<Vec<Process>> {
    let mut found = Vec::new();
    // SAFETY: a process snapshot, walked with a correctly sized entry and
    // closed afterwards.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| failed("CreateToolhelp32Snapshot", e))?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let first = Process32FirstW(snapshot, &mut entry);
        let mut more = first.is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            found.push(Process {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            // The end of the list is also a failure of `Process32NextW`.
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        CloseHandle(snapshot).ok();
        first.map_err(|e| failed("Process32FirstW", e))?;
    }
    Ok(found)
}

/// The image path of `pid`, if it is running and ours to ask about.
pub fn image(pid: u32) -> Option<PathBuf> {
    brindle_remote_protocol::win::image_path_of(pid).ok()
}

struct Opened(HANDLE);

impl Opened {
    fn new(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        // SAFETY: plain arguments; the handle is closed on drop.
        unsafe { OpenProcess(access, false, pid) }.ok().map(Self)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: this handle is ours and open.
        unsafe { CloseHandle(self.0) }.ok();
    }
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process: HANDLE,
        class: u32,
        info: *mut c_void,
        len: u32,
        used: *mut u32,
    ) -> i32;
}

/// `ProcessCommandLineInformation`: a `UNICODE_STRING`, then its text.
const COMMAND_LINE: u32 = 60;

/// The command line `pid` was started with.
pub fn command_line(pid: u32) -> Option<String> {
    #[repr(C)]
    struct UnicodeString {
        /// In bytes.
        length: u16,
        maximum: u16,
        buffer: *const u16,
    }
    let process = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    // A command line has at most 32767 units; u64s keep the header aligned.
    let mut info = vec![0u64; (std::mem::size_of::<UnicodeString>() + 2 * 32 * 1024) / 8];
    let mut used = 0;
    // SAFETY: the buffer is `len` bytes, aligned for the header the call
    // writes at its start, whose `buffer` points into the same allocation.
    unsafe {
        let len = (info.len() * 8) as u32;
        if NtQueryInformationProcess(
            process.0,
            COMMAND_LINE,
            info.as_mut_ptr().cast(),
            len,
            &mut used,
        ) < 0
        {
            return None;
        }
        let header = &*info.as_ptr().cast::<UnicodeString>();
        if header.buffer.is_null() {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(
            header.buffer,
            usize::from(header.length) / 2,
        )))
    }
}

/// The first argument in a command line, after the program (quoted when it
/// has spaces).
pub fn first_argument(command_line: &str) -> Option<&str> {
    let line = command_line.trim_start();
    let rest = match line.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.1,
        None => line.split_once(char::is_whitespace)?.1,
    };
    rest.split_whitespace().next()
}

/// Ends `pid` at once.
pub fn kill(pid: u32) {
    if let Some(process) = Opened::new(pid, PROCESS_TERMINATE) {
        // SAFETY: an open handle with the right to end the process.
        unsafe { TerminateProcess(process.0, 1) }.ok();
    }
}

/// Whether `pid` is still running.
pub fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::STILL_ACTIVE;
    use windows::Win32::System::Threading::GetExitCodeProcess;
    let Some(process) = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
        return false;
    };
    let mut code = 0;
    // SAFETY: an open handle with the right to ask.
    unsafe { GetExitCodeProcess(process.0, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32
}

/// The pid that started `pid`, as the process list has it (`None` when it
/// isn't listed), or why the list couldn't be taken.
pub fn parent(pid: u32) -> std::io::Result<Option<u32>> {
    Ok(all()?.into_iter().find(|p| p.pid == pid).map(|p| p.parent))
}

/// A window handle, as a number (0 for none).
pub type Window = isize;

/// The visible top-level window of `pid`, if it has one.
pub fn window_of(pid: u32) -> Option<Window> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows::core::BOOL;

    struct Found {
        pid: u32,
        window: Option<Window>,
    }
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the `Found` passed to EnumWindows below.
        let found = unsafe { &mut *(found.0 as *mut Found) };
        let mut pid = 0;
        // SAFETY: plain queries about a window that exists.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == found.pid && IsWindowVisible(hwnd).as_bool() {
                found.window = Some(hwnd.0 as isize);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found = Found { pid, window: None };
    // SAFETY: `found` outlives the enumeration.
    unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut Found as isize)) }.ok();
    found.window
}

fn hwnd(window: Window) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(window as *mut c_void)
}

/// The top-level window with the title `title`, if there is one.
pub fn window_titled(title: &str) -> Option<Window> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::{HSTRING, PCWSTR};
    let title = HSTRING::from(title);
    // SAFETY: a plain query with a NUL-terminated title.
    unsafe { FindWindowW(PCWSTR::null(), &title) }
        .ok()
        .map(|w| w.0 as isize)
}

/// `window`'s owner (`GW_OWNER`), if it has one.
pub fn owner(window: Window) -> Option<Window> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};
    // SAFETY: any window handle may be asked about.
    unsafe { GetWindow(hwnd(window), GW_OWNER) }
        .ok()
        .map(|w| w.0 as isize)
}

/// Posts `WM_CLOSE` to `window`: a message, not input.
pub fn post_close(window: Window) -> crate::Result {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    // SAFETY: a message with no pointers in it.
    unsafe { PostMessageW(Some(hwnd(window)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
        .map_err(|e| format!("posting WM_CLOSE to {window:#x}: {e}"))
}

/// Whether this process runs elevated (its token is the full one), or why
/// its token couldn't be read.
pub fn elevated() -> std::io::Result<bool> {
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    // SAFETY: this process's own token, closed below.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    opened.map_err(|e| failed("OpenProcessToken", e))?;
    let mut elevation = TOKEN_ELEVATION::default();
    let mut used = 0;
    // SAFETY: `elevation` is the size passed.
    let asked = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut used,
        )
    };
    // SAFETY: the token is ours and open.
    unsafe { CloseHandle(token) }.ok();
    asked.map_err(|e| failed("GetTokenInformation", e))?;
    Ok(elevation.TokenIsElevated != 0)
}

/// Whether `token` is elevated (`TokenElevation`); an unreadable one counts
/// as elevated.
fn token_elevated(token: HANDLE) -> bool {
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TokenElevation};
    let mut elevation = TOKEN_ELEVATION::default();
    let mut used = 0;
    // SAFETY: `elevation` is the size passed; the token is open.
    let asked = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut used,
        )
    };
    asked.is_err() || elevation.TokenIsElevated != 0
}

/// A primary token duplicated from the desktop shell's (Explorer's), which
/// runs unelevated beside an elevated process when UAC is on. The filtered
/// token linked to an elevated one can't be used instead: without
/// `SeTcbPrivilege` it comes back at `SecurityIdentification`, which
/// `DuplicateTokenEx` won't make a primary token (error 1346).
fn shell_token() -> crate::Result<HANDLE> {
    use windows::Win32::Security::{
        DuplicateTokenEx, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
        TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    // SAFETY: no arguments.
    let shell = unsafe { GetShellWindow() };
    if shell.is_invalid() {
        return Err("no desktop shell window".into());
    }
    let mut pid = 0;
    // SAFETY: a window handle and an out pointer to a local.
    unsafe { GetWindowThreadProcessId(shell, Some(&mut pid)) };
    // Another user's shell would put the unelevated Brindle's pipes under
    // another SID, apart from the elevated server's for the wrong reason.
    use brindle_remote_protocol::win;
    let shell_user = win::principal_of(pid)
        .map_err(|e| format!("the shell's user (pid {pid}): {e}"))?
        .sid;
    let own = win::own_sid().map_err(|e| format!("this process's user: {e}"))?;
    if shell_user != own {
        return Err(format!(
            "the shell (pid {pid}) runs as {shell_user}, not as this process's {own}"
        ));
    }
    let process = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION)
        .ok_or_else(|| format!("can't open the shell, pid {pid}"))?;
    let mut token = HANDLE::default();
    // SAFETY: the process handle is open; the token is closed below.
    unsafe { OpenProcessToken(process.0, TOKEN_DUPLICATE | TOKEN_QUERY, &mut token) }
        .map_err(|e| format!("opening the shell's token (pid {pid}): {e}"))?;
    let mut primary = HANDLE::default();
    let rights = TOKEN_QUERY
        | TOKEN_ASSIGN_PRIMARY
        | TOKEN_DUPLICATE
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    // SAFETY: the token is open; the duplicate is the caller's to close.
    let duplicated = unsafe {
        DuplicateTokenEx(
            token,
            rights,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        )
    };
    // SAFETY: ours and open.
    unsafe { CloseHandle(token) }.ok();
    duplicated.map_err(|e| format!("duplicating the shell's token (pid {pid}): {e}"))?;
    if token_elevated(primary) {
        // SAFETY: ours and open.
        unsafe { CloseHandle(primary) }.ok();
        return Err(format!(
            "the shell (pid {pid}) runs elevated too; is UAC off?"
        ));
    }
    Ok(primary)
}

/// Starts `command_line` unelevated, from an elevated process: with the
/// desktop shell's token ([`shell_token`]), the same user's unelevated one,
/// through `CreateProcessWithTokenW`, so it needs the Secondary Logon
/// service. Returns the process's pid; it runs with its user's own
/// environment, not this process's.
pub fn start_unelevated(command_line: &str) -> crate::Result<u32> {
    use windows::Win32::System::Threading::{
        CREATE_NEW_CONSOLE, CreateProcessWithTokenW, LOGON_WITH_PROFILE, PROCESS_INFORMATION,
        STARTUPINFOW,
    };
    use windows::core::PWSTR;

    let primary = shell_token()?;
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    let mut line: Vec<u16> = command_line.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the command line is writable and NUL-terminated, and outlives
    // the call; the handles returned are closed below.
    let started = unsafe {
        CreateProcessWithTokenW(
            primary,
            LOGON_WITH_PROFILE,
            None,
            Some(PWSTR(line.as_mut_ptr())),
            CREATE_NEW_CONSOLE,
            None,
            None,
            &startup,
            &mut info,
        )
    };
    // SAFETY: ours and open.
    unsafe { CloseHandle(primary) }.ok();
    started.map_err(|e| format!("starting {command_line:?} unelevated: {e}"))?;
    // SAFETY: the process's handles are ours.
    unsafe {
        CloseHandle(info.hThread).ok();
        CloseHandle(info.hProcess).ok();
    }
    Ok(info.dwProcessId)
}

/// A process [`start_without_stdin`] started; its handle is closed on drop.
pub struct Started {
    pub pid: u32,
    process: HANDLE,
}

impl Started {
    /// Its exit code once it has exited, `None` while it runs.
    pub fn exit_code(&self) -> Option<u32> {
        use windows::Win32::Foundation::STILL_ACTIVE;
        use windows::Win32::System::Threading::GetExitCodeProcess;
        let mut code = 0;
        // SAFETY: our open handle to the process.
        unsafe { GetExitCodeProcess(self.process, &mut code) }.ok()?;
        (code != STILL_ACTIVE.0 as u32).then_some(code)
    }

    /// Ends it at once.
    pub fn kill(&self) {
        // SAFETY: our open handle, which has every right to the process.
        unsafe { TerminateProcess(self.process, 1) }.ok();
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: this handle is ours and open.
        unsafe { CloseHandle(self.process) }.ok();
    }
}

/// `arg` quoted for a Windows command line, as the C runtime and Rust
/// split one: as it is when it has no space, tab or quote and isn't empty,
/// else in quotes, with the backslashes before a quote (or the closing
/// one) doubled and each quote escaped.
pub fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
            continue;
        }
        let escaped = if c == '"' {
            2 * backslashes + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n('\\', escaped));
        out.push(c);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', 2 * backslashes));
    out.push('"');
    out
}

/// The environment `command` gives its program, as a `CreateProcessW`
/// block: this process's, with the command's additions and removals,
/// names compared without case, sorted.
fn environment_block(command: &std::process::Command) -> Vec<u16> {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStrExt as _;
    let key = |name: &std::ffi::OsStr| name.to_string_lossy().to_uppercase();
    let mut vars: BTreeMap<String, (OsString, OsString)> = std::env::vars_os()
        .map(|(name, value)| (key(&name), (name, value)))
        .collect();
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => vars.insert(key(name), (name.to_owned(), value.to_owned())),
            None => vars.remove(&key(name)),
        };
    }
    let mut block = Vec::new();
    for (name, value) in vars.values() {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// Starts `command` (its program, arguments and environment) with no
/// standard input or output handle at all and `stderr` as its standard
/// error, as a GUI program started from a console with nothing redirected
/// can be: `STARTF_USESTDHANDLES` with null handles, which `std::process`
/// can't give (its `Stdio::null` is the `NUL` device). Arguments with a
/// quote in them aren't needed, so they are refused.
pub fn start_without_stdin(
    command: &std::process::Command,
    stderr: &std::fs::File,
) -> crate::Result<Started> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
        STARTUPINFOW,
    };
    use windows::core::PWSTR;

    let words: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    if let Some(word) = words.iter().find(|word| word.contains('"')) {
        return Err(format!("start_without_stdin: {word:?} has a quote in it"));
    }
    let command_line = words
        .iter()
        .map(|word| quote_argument(word))
        .collect::<Vec<_>>()
        .join(" ");
    let mut line: Vec<u16> = command_line.encode_utf16().chain(Some(0)).collect();
    let environment = environment_block(command);
    // An inheritable copy of `stderr`'s handle, open until the child has it.
    let stderr = stderr
        .try_clone()
        .map_err(|e| format!("copying the standard error handle: {e}"))?;
    let stderr_handle = HANDLE(stderr.as_raw_handle());
    // SAFETY: an open handle of ours, made inheritable.
    unsafe { SetHandleInformation(stderr_handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|e| format!("making the standard error handle inheritable: {e}"))?;
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: HANDLE::default(),
        hStdOutput: HANDLE::default(),
        hStdError: stderr_handle,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: the command line is writable and NUL-terminated, the
    // environment block is a UTF-16 one ending in two NULs, and both
    // outlive the call; the handles returned are ours.
    unsafe {
        CreateProcessW(
            None,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_UNICODE_ENVIRONMENT,
            Some(environment.as_ptr().cast()),
            None,
            &startup,
            &mut info,
        )
    }
    .map_err(|e| format!("starting {command_line}: {e}"))?;
    drop(stderr);
    // SAFETY: the thread's handle is ours and not needed.
    unsafe { CloseHandle(info.hThread) }.ok();
    Ok(Started {
        pid: info.dwProcessId,
        process: info.hProcess,
    })
}

pub fn self_test() -> crate::Result {
    use crate::ensure;
    for (arg, want) in [
        ("plain", "plain"),
        ("", "\"\""),
        ("two words", "\"two words\""),
        (r"C:\a b\brindle.exe", r#""C:\a b\brindle.exe""#),
        (r"ends in a slash\", r#""ends in a slash\\""#),
        (r#"say "hi""#, r#""say \"hi\"""#),
        (r#"a\"b c"#, r#""a\\\"b c""#),
        (r"no\spaces", r"no\spaces"),
    ] {
        ensure!(
            quote_argument(arg) == want,
            "{arg:?} quoted as {}, not {want}",
            quote_argument(arg)
        );
    }
    for (line, want) in [
        (
            r#""C:\a b\brindle-remote.exe" hold --ready-handle 5"#,
            Some("hold"),
        ),
        (r"C:\a\brindle-remote.exe serve", Some("serve")),
        (r#""C:\a b\brindle-remote.exe""#, None),
        (r"brindle-remote.exe", None),
    ] {
        ensure!(
            first_argument(line) == want,
            "{line:?}: {:?}",
            first_argument(line)
        );
    }
    let own = command_line(std::process::id()).ok_or("no command line for this process")?;
    ensure!(own.contains("--self-test"), "own command line: {own:?}");
    let me = all()
        .map_err(|e| format!("listing processes: {e}"))?
        .into_iter()
        .find(|p| p.pid == std::process::id())
        .ok_or("this process isn't listed")?;
    ensure!(
        image(me.pid).is_some_and(|path| path.file_name().is_some_and(|n| *n == *me.name)),
        "image of {}",
        me.name
    );
    ensure!(alive(me.pid), "this process isn't alive");
    let parent_of_me = parent(me.pid).map_err(|e| format!("parent of this process: {e}"))?;
    ensure!(
        parent_of_me == Some(me.parent),
        "parent of this process: {parent_of_me:?}"
    );
    let mut ended = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "exit"])
        .spawn()
        .map_err(|e| format!("starting cmd: {e}"))?;
    let pid = ended.id();
    ended.wait().map_err(|e| e.to_string())?;
    // Its handle is still open here, so the pid isn't reused yet.
    ensure!(!alive(pid), "cmd {pid} is alive after exiting");
    Ok(())
}
