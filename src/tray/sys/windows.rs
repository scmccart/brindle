//! The background indicator on Windows: an icon in the taskbar's
//! notification area (`Shell_NotifyIconW`, `NOTIFYICON_VERSION_4`) owned by
//! a hidden top-level window, its menu (`TrackPopupMenu`), failure
//! balloons, the glyph that follows the taskbar's theme; the tray's stable
//! copy of `brindle.exe` and its detached start.
//!
//! The window is top-level, not message-only, because `TaskbarCreated`
//! (Explorer restarted) and `WM_SETTINGCHANGE` (the theme changed) are
//! broadcast, and a message-only window gets no broadcasts. The poll
//! thread wakes the loop with a posted `WM_APP`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use brindle_remote_protocol::{build_id, server_dir, win};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_ERROR, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, HICON, HMENU,
    IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_NULL,
    WM_SETTINGCHANGE, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

use super::Event;
use crate::tray::model::{Mnemonic, Pick, Row, View, menu_text};
use crate::tray::start::{self, CopyPlan, PanelTheme, TRAY_IMAGE};

/// This platform shows an indicator.
pub const SUPPORTED: bool = true;

/// The icon's callback message, and the poll thread's wake.
const ICON_MESSAGE: u32 = WM_APP + 1;
const WAKE_MESSAGE: u32 = WM_APP + 2;
/// The icon's id under the window: no `NIF_GUID`, which Windows binds to
/// one executable path.
const ICON_ID: u32 = 1;
/// A keyboard selection of the icon (Enter or Space on it).
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// What the window procedure saw, for [`Indicator::next`].
enum Inner {
    Woken,
    Open,
    Menu,
    TaskbarCreated,
    ThemeChanged,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Inner>> = const { RefCell::new(VecDeque::new()) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn push(inner: Inner) {
    QUEUE.with(|queue| queue.borrow_mut().push_back(inner));
}

/// Wakes the tray's loop from the poll thread, by the window's handle.
#[derive(Clone)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(&self) {
        let hwnd = HWND(self.0 as *mut c_void);
        // SAFETY: posting to a window handle, which may have gone: an error.
        unsafe { PostMessageW(Some(hwnd), WAKE_MESSAGE, WPARAM(0), LPARAM(0)) }.ok();
    }
}

/// The icon and its hidden window.
pub struct Indicator {
    hwnd: HWND,
    instance: HINSTANCE,
    theme: PanelTheme,
    shown: View,
    /// Whether the icon is in the notification area.
    added: bool,
    icon: Option<HICON>,
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        ICON_MESSAGE => {
            // NOTIFYICON_VERSION_4: the event is lParam's low word.
            let event = (lparam.0 as u32) & 0xffff;
            if event == NIN_SELECT || event == NIN_KEYSELECT {
                push(Inner::Open);
            } else if event == WM_CONTEXTMENU {
                push(Inner::Menu);
            }
            LRESULT(0)
        }
        WAKE_MESSAGE => {
            push(Inner::Woken);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // lParam names the setting: `ImmersiveColorSet` for the theme.
            let named = (lparam.0 != 0).then(|| {
                // SAFETY: for WM_SETTINGCHANGE a non-null lParam is a NUL-terminated string.
                unsafe { PCWSTR(lparam.0 as *const u16).to_string() }.unwrap_or_default()
            });
            if named.as_deref() == Some("ImmersiveColorSet") {
                push(Inner::ThemeChanged);
            }
            // SAFETY: the arguments as given.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        _ if message != 0 && message == TASKBAR_CREATED.with(std::cell::Cell::get) => {
            push(Inner::TaskbarCreated);
            LRESULT(0)
        }
        // SAFETY: the arguments as given.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn os(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

/// The taskbar's theme: `SystemUsesLightTheme` under the user's
/// `Themes\Personalize` key.
fn panel_theme() -> PanelTheme {
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `data` has `size` bytes for a DWORD.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast::<c_void>()),
            Some(&raw mut size),
        )
    };
    start::panel_theme_of(read.is_ok().then_some(data))
}

/// `text` as UTF-16 in `buffer`, cut to fit with its NUL.
fn fill(buffer: &mut [u16], text: &str) {
    let units: Vec<u16> = text.encode_utf16().take(buffer.len().saturating_sub(1)).collect();
    buffer[..units.len()].copy_from_slice(&units);
    buffer[units.len()] = 0;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Indicator {
    /// Makes the hidden window that owns the icon. The icon is added only
    /// when something is in the background.
    pub fn new(_icons: &Path) -> io::Result<Indicator> {
        // SAFETY: plain calls; the class and window live for the process.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).map_err(os)?.into();
            TASKBAR_CREATED.with(|cell| cell.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: w!("BrindleTray"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(io::Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BrindleTray"),
                w!("Brindle"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(os)?;
            Ok(Indicator { hwnd, instance, theme: panel_theme(), shown: View::Hidden, added: false, icon: None })
        }
    }

    pub fn waker(&self) -> Waker {
        Waker(self.hwnd.0 as isize)
    }

    /// Adds, changes or removes the icon for `view`.
    pub fn show(&mut self, view: &View) {
        self.shown = view.clone();
        match view {
            View::Hidden => self.remove(),
            View::Shown(_) => self.put(),
        }
    }

    /// The notification data for the icon, its glyph and tooltip set.
    fn data(&mut self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: ICON_MESSAGE,
            ..Default::default()
        };
        let glyph = start::glyph(self.theme, self.shown.attention());
        // SAFETY: loading an icon resource of this executable at the small
        // icon size; the old one is destroyed once replaced.
        let loaded = unsafe {
            LoadImageW(
                Some(self.instance),
                PCWSTR(usize::from(glyph.resource()) as *const u16),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            )
        };
        match loaded {
            Ok(handle) => {
                if let Some(old) = self.icon.replace(HICON(handle.0)) {
                    // SAFETY: an icon this indicator loaded; the shell copies it.
                    unsafe { DestroyIcon(old) }.ok();
                }
            }
            Err(error) => log::warn!("can't load the tray glyph {}: {error}", glyph.resource()),
        }
        data.hIcon = self.icon.unwrap_or_default();
        fill(&mut data.szTip, &self.shown.tooltip().unwrap_or_default());
        data
    }

    fn put(&mut self) {
        let data = self.data();
        let message = if self.added { NIM_MODIFY } else { NIM_ADD };
        // SAFETY: `data` is filled in for this window's icon.
        if !unsafe { Shell_NotifyIconW(message, &data) }.as_bool() {
            log::warn!("the notification area refused the icon");
            return;
        }
        if !self.added {
            let mut version = data;
            version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            // SAFETY: as above.
            let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &version) };
            self.added = true;
        }
    }

    fn remove(&mut self) {
        if !self.added {
            return;
        }
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        // SAFETY: the icon this window added.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        self.added = false;
    }

    /// Tells the user an action failed, in a balloon from the icon.
    pub fn fail(&mut self, text: &str) {
        if !self.added {
            self.put();
        }
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        fill(&mut data.szInfoTitle, "Brindle");
        fill(&mut data.szInfo, text);
        data.dwInfoFlags = NIIF_ERROR;
        // SAFETY: as in `put`.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        if matches!(self.shown, View::Hidden) {
            self.remove();
        }
    }

    /// Removes the icon and the window: done explicitly at every exit
    /// (`process R16`).
    pub fn close(&mut self) {
        self.remove();
        if let Some(icon) = self.icon.take() {
            // SAFETY: an icon this indicator loaded.
            unsafe { DestroyIcon(icon) }.ok();
        }
        // SAFETY: this thread's window.
        unsafe { DestroyWindow(self.hwnd) }.ok();
    }

    /// Runs the message loop until a wake or a pick.
    pub fn next(&mut self) -> Event {
        loop {
            while let Some(inner) = QUEUE.with(|queue| queue.borrow_mut().pop_front()) {
                match inner {
                    Inner::Woken => return Event::Woken,
                    Inner::Open => return Event::Pick { pick: Pick::Open, token: None },
                    Inner::Menu => {
                        if let Some(pick) = self.menu() {
                            return Event::Pick { pick, token: None };
                        }
                    }
                    Inner::TaskbarCreated => {
                        // Explorer restarted: the icon is gone with it.
                        self.added = false;
                        if matches!(self.shown, View::Shown(_)) {
                            self.put();
                        }
                    }
                    Inner::ThemeChanged => {
                        let theme = panel_theme();
                        if theme != self.theme {
                            self.theme = theme;
                            if self.added {
                                self.put();
                            }
                        }
                    }
                }
            }
            let mut message = MSG::default();
            // SAFETY: this thread's queue.
            let got = unsafe { GetMessageW(&mut message, None, 0, 0) };
            if got.0 <= 0 {
                return Event::Woken;
            }
            // SAFETY: a message just taken from the queue.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Shows the menu at the pointer and returns what was picked.
    fn menu(&self) -> Option<Pick> {
        let View::Shown(shown) = &self.shown else {
            return None;
        };
        let mut picks: Vec<Pick> = Vec::new();
        // SAFETY: menus made, shown and destroyed here, on the window's thread.
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let mut add = |menu: HMENU, label: &str, pick: Option<Pick>| {
                let text = wide(&menu_text(label, Mnemonic::Ampersand));
                match pick {
                    Some(pick) => {
                        picks.push(pick);
                        AppendMenuW(menu, MF_STRING, picks.len(), PCWSTR(text.as_ptr())).ok();
                    }
                    None => {
                        AppendMenuW(menu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, PCWSTR(text.as_ptr())).ok();
                    }
                }
            };
            for row in shown.rows() {
                match &row {
                    Row::Header(text) => add(menu, text, None),
                    Row::Open => add(menu, &row.label(), Some(Pick::Open)),
                    Row::Separator => {
                        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).ok();
                    }
                    Row::Session(item) => add(menu, &item.label, Some(Pick::Session { id: item.id, key: item.key.clone() })),
                    Row::More(_) => add(menu, &row.label(), Some(Pick::More)),
                    Row::End(end) => {
                        let Ok(submenu) = CreatePopupMenu() else { continue };
                        add(submenu, &end.confirm_label(), Some(Pick::ConfirmEnd));
                        let text = wide(&menu_text(&end.label(), Mnemonic::Ampersand));
                        AppendMenuW(menu, MF_POPUP, submenu.0 as usize, PCWSTR(text.as_ptr())).ok();
                    }
                }
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point).ok();
            // The menu closes when the user clicks elsewhere only while its
            // window is in front.
            let _ = SetForegroundWindow(self.hwnd);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                point.x,
                point.y,
                None,
                self.hwnd,
                None,
            );
            PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0)).ok();
            DestroyMenu(menu).ok();
            let chosen = usize::try_from(chosen.0).ok()?;
            chosen.checked_sub(1).and_then(|index| picks.get(index).cloned())
        }
    }
}

/// Makes sure the tray's stable copy of `own` (this `brindle.exe`) is
/// this build, and returns its path: `tray\brindle.exe` in the server
/// directory `BRINDLE_SERVER_DIR` names, else under `%LOCALAPPDATA%`. A
/// copy of another build is renamed aside, which Windows allows while it
/// runs, and copies set aside earlier are removed where nothing runs them.
fn prepare_copy(own: &Path) -> io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let named = std::env::var("BRINDLE_SERVER_DIR").ok().filter(|dir| !dir.is_empty());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let dir = PathBuf::from(start::tray_dir(named.as_deref(), &local));
    std::fs::create_dir_all(&dir)?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_str().is_some_and(start::is_set_aside) {
                // Refused while a tray of another build still runs from it.
                std::fs::remove_file(entry.path()).ok();
            }
        }
    }
    let copy = dir.join(TRAY_IMAGE);
    let own_build = build_id::of_binary(&std::fs::read(own)?);
    let existing = match std::fs::read(&copy) {
        Ok(bytes) => Some(Some(build_id::of_binary(&bytes))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(None),
    };
    let n = || NEXT.fetch_add(1, Ordering::Relaxed);
    match start::copy_plan(existing.as_ref().map(Option::as_deref), &own_build) {
        CopyPlan::Use => return Ok(copy),
        CopyPlan::Place => {}
        CopyPlan::Replace => {
            let aside = dir.join(start::set_aside_name(std::process::id(), n()));
            match std::fs::rename(&copy, &aside) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    let temp = dir.join(server_dir::image_temp_name(TRAY_IMAGE, std::process::id(), n()));
    let placed = win::place_copy(own, &temp, &copy, &own_build);
    if placed.is_err() {
        std::fs::remove_file(&temp).ok();
    }
    placed.map(|()| copy)
}

/// Creates `image` with the command line `"image" TAIL`, inheriting no
/// handle, and returns its process handle. `std::process::Command` always
/// creates with handle inheritance on, so a child gets every inheritable
/// handle of this process even with null stdio: Brindle's standard output
/// when a script pipes it, say, which the long-lived tray would then hold
/// open, the script never seeing its end. Paths hold no `"`, so quoting the
/// image is enough. The child has no standard handles; the tray writes to
/// its log (`daemonize`).
fn create_inheriting_nothing(image: &Path, tail: &str, flags: u32) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::FromRawHandle as _;
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
    use windows::Win32::System::Threading::{CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW};
    use windows::core::PWSTR;
    let image_wide: Vec<u16> = image.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut line = wide(&format!("\"{}\" {tail}", image.display()));
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call and the line writable.
    let created = unsafe {
        CreateProcessW(
            PCWSTR(image_wide.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(flags),
            None,
            PCWSTR::null(),
            &startup,
            &mut info,
        )
    };
    if let Err(error) = created {
        return Err(if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
            io::Error::new(io::ErrorKind::PermissionDenied, error.to_string())
        } else {
            os(error)
        });
    }
    // SAFETY: both handles are new and this process's own.
    unsafe {
        CloseHandle(info.hThread).ok();
        Ok(std::os::windows::io::OwnedHandle::from_raw_handle(info.hProcess.0))
    }
}

/// Starts the tray for this machine's server from its stable copy:
/// `copy --tray-launch --app APP`, which starts the tray detached and
/// exits, so no live process is the tray's parent.
pub fn start_detached(exe: &Path, app: &Path) -> io::Result<()> {
    use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    let copy = prepare_copy(exe)?;
    let process = create_inheriting_nothing(&copy, &format!("--tray-launch --app \"{}\"", app.display()), crate::win::CREATE_NO_WINDOW)?;
    let handle = HANDLE(process.as_raw_handle());
    let mut code = 0;
    // SAFETY: waits on, then reads, a process handle this function owns.
    unsafe {
        WaitForSingleObject(handle, INFINITE);
        GetExitCodeProcess(handle, &mut code).map_err(os)?;
    }
    if code == 0 { Ok(()) } else { Err(io::Error::other(format!("{} --tray-launch exited with {code}", copy.display()))) }
}

/// `--tray-launch`: starts `exe --tray --app APP` out of this process's
/// job and console, inheriting no handle, then returns. A job that forbids
/// breaking away gets a tray inside it, logged once.
pub fn launch_step(exe: &Path, app: &Path) -> io::Result<()> {
    use windows::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS,
    };
    static WARNED: AtomicBool = AtomicBool::new(false);
    let flags = DETACHED_PROCESS.0 | CREATE_NEW_PROCESS_GROUP.0 | CREATE_NO_WINDOW.0;
    let tail = format!("--tray --app \"{}\"", app.display());
    let start = |flags: u32| create_inheriting_nothing(exe, &tail, flags);
    match start(flags | CREATE_BREAKAWAY_FROM_JOB.0) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            if !WARNED.swap(true, Ordering::Relaxed) {
                eprintln!("brindle --tray-launch: the job refuses breakaway; the tray runs inside it");
            }
            start(flags).map(|_| ())
        }
        Err(error) => Err(error),
    }
}

/// The tray's standard error goes to `log`.
pub fn daemonize(log: &std::fs::File) -> io::Result<()> {
    // SAFETY: the handle stays open for the process's life (the tray holds
    // `log` until it exits).
    unsafe { SetStdHandle(STD_ERROR_HANDLE, HANDLE(log.as_raw_handle())) }.map_err(os)
}

/// Starts Brindle (`app args`) for a pick. The shell gave the tray the
/// foreground with the click; it passes it on to the Brindle it starts.
pub fn launch(app: &Path, args: &[String], _token: Option<&str>) -> io::Result<()> {
    // SAFETY: a plain call.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) }.ok();
    let mut child = std::process::Command::new(app).args(args).spawn()?;
    std::thread::Builder::new().name("tray-launched".into()).spawn(move || child.wait())?;
    Ok(())
}

/// Whether this process is elevated: an elevated Brindle's server has no
/// indicator.
pub fn elevated() -> bool {
    win::is_elevated().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::os::windows::io::AsRawHandle as _;
    use std::time::Duration;

    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};

    /// A child started for the tray holds none of this process's
    /// inheritable handles: with the only other write end of a pipe made
    /// inheritable, the pipe ends as soon as this process closes its own,
    /// while the child still runs. (A child inheriting it would keep the
    /// pipe open until it exits, as the tray kept a script's pipe of
    /// Brindle's output.)
    #[test]
    fn a_tray_child_inherits_no_handle() {
        let (mut reader, writer) = std::io::pipe().expect("a pipe");
        // SAFETY: this process's own open handle.
        unsafe { SetHandleInformation(HANDLE(writer.as_raw_handle()), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
            .expect("making the write end inheritable");
        let root = std::env::var_os("SystemRoot").expect("SystemRoot");
        let cmd = std::path::Path::new(&root).join("System32").join("cmd.exe");
        let child = super::create_inheriting_nothing(&cmd, "/d /c ping -n 30 127.0.0.1 > nul", crate::win::CREATE_NO_WINDOW)
            .expect("starting cmd");
        drop(writer);
        let (sent, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || sent.send(reader.read_to_end(&mut Vec::new()).map(drop)).ok());
        let outcome = ended.recv_timeout(Duration::from_secs(10));
        let process = HANDLE(child.as_raw_handle());
        // SAFETY: a process handle this test owns.
        let running = unsafe { WaitForSingleObject(process, 0) } == WAIT_TIMEOUT;
        // SAFETY: as above.
        unsafe { TerminateProcess(process, 1) }.ok();
        assert!(matches!(outcome, Ok(Ok(()))), "the pipe stayed open: the child inherited its write end ({outcome:?})");
        assert!(running, "the child had exited before the pipe ended, so the check proves nothing");
    }
}
