//! Workstation locks on Windows: `WTS_SESSION_LOCK`, delivered to a
//! message-only window of the seam's own thread once it is registered
//! with `WTSRegisterSessionNotification` (OpenSpec change `env-secrets`,
//! decision 5).

use std::cell::RefCell;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RegisterClassW, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK,
};
use windows::core::w;

thread_local! {
    /// Where the window's procedure sends each lock: the thread's own.
    static LOCKS: RefCell<Option<UnboundedSender<()>>> = const { RefCell::new(None) };
}

pub fn watch() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    let started = std::thread::Builder::new().name("workstation-lock".into()).spawn(move || {
        if let Err(error) = run(tx) {
            log::warn!("not watching for workstation locks: {error}");
        }
    });
    if let Err(error) = started {
        log::warn!("not watching for workstation locks: starting a thread: {error}");
    }
    rx
}

/// Makes the message-only window, registers it for this session's
/// changes and pumps its messages for as long as the program runs.
fn run(tx: UnboundedSender<()>) -> windows::core::Result<()> {
    LOCKS.with(|locks| *locks.borrow_mut() = Some(tx));
    // SAFETY: plain Win32 calls with valid arguments; the window lives on
    // this thread, which never returns while it pumps.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: w!("BrindleWorkstationLock"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32());
        }
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BrindleWorkstationLock"),
            w!("Brindle workstation lock"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )?;
        WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION)?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_WTSSESSION_CHANGE && wparam.0 == WTS_SESSION_LOCK as usize {
        LOCKS.with(|locks| {
            if let Some(tx) = locks.borrow().as_ref() {
                let _ = tx.unbounded_send(());
            }
        });
        return LRESULT(0);
    }
    // SAFETY: the default procedure for every other message.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
