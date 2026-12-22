//! The checks: the Verify clauses of tasks 4.x and 5.1–5.7, driven from
//! inside the app. The checker, the helpers more than one page's checks use
//! and the run order are here; each page's checks are in its own module.

pub(crate) use std::time::Duration;

pub(crate) use brindle_ui::{
    ActiveTheme, ButtonSize, ButtonVariant, CARD_BORDER, CARD_HEADER_HEIGHT, ConfirmationState, Follow, Menu,
    MenuAnchor, Modality, PageDirection, PromptStatus, Queued, Resend, Select, Tokens, card_style,
    modality, primitives::layer, set_modality,
};
pub(crate) use gpui::{
    App, AppContext, AsyncApp, Bounds, Context, Entity, FocusHandle, Focusable, Keystroke, MouseButton, Pixels,
    Point, SharedString, Window, WindowHandle, point, px,
};

use crate::pages::*;
pub(crate) use super::Gallery;

/// The window messages the checks post, and the user32 calls for them.
/// Declared here so the example adds no dependency.
#[cfg(windows)]
mod win {
    pub const WM_MOUSEMOVE: u32 = 0x0200;
    pub const WM_LBUTTONDOWN: u32 = 0x0201;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_RBUTTONDOWN: u32 = 0x0204;
    pub const WM_RBUTTONUP: u32 = 0x0205;
    pub const WM_MBUTTONDOWN: u32 = 0x0207;
    pub const WM_MBUTTONUP: u32 = 0x0208;
    pub const WM_KEYUP: u32 = 0x0101;
    pub const MK_LBUTTON: usize = 0x0001;
    pub const MK_RBUTTON: usize = 0x0002;
    pub const MK_MBUTTON: usize = 0x0010;
    /// A key-up's lparam: repeat count 1, previous state down, transition up.
    pub const KEYUP_LPARAM: isize = 0xC000_0001u32 as isize;

    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        pub fn GetActiveWindow() -> isize;
        pub fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    /// The top-level window titled `title`, else this thread's active
    /// window, else 0.
    pub fn find_window(title: &str) -> isize {
        let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        match unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) } {
            0 => unsafe { GetActiveWindow() },
            hwnd => hwnd,
        }
    }

    pub fn post(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> bool {
        unsafe { PostMessageW(hwnd, msg, wparam, lparam) != 0 }
    }

    /// What the window shows, as `PrintWindow` renders it: its client
    /// area in physical pixels, BGRA, top row first.
    pub struct Capture {
        pub width: usize,
        pub height: usize,
        bgra: Vec<u8>,
    }

    impl Capture {
        /// The colour at `(x, y)`, as RGB.
        pub fn rgb(&self, x: usize, y: usize) -> Option<[u8; 3]> {
            if x >= self.width || y >= self.height {
                return None;
            }
            let at = (y * self.width + x) * 4;
            Some([self.bgra[at + 2], self.bgra[at + 1], self.bgra[at]])
        }
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    /// A `BITMAPINFO` for 32-bit pixels, with room for the colour masks
    /// `GetDIBits` may write after the header.
    #[repr(C)]
    struct BitmapInfo {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels_per_meter: i32,
        y_pels_per_meter: i32,
        clr_used: u32,
        clr_important: u32,
        colors: [u32; 3],
    }

    /// `PW_CLIENTONLY | PW_RENDERFULLCONTENT`: the client area, with
    /// what DirectComposition shows (gpui's swap chain) included.
    const PRINT_FLAGS: u32 = 0x1 | 0x2;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
        fn PrintWindow(hwnd: isize, dc: isize, flags: u32) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(dc: isize) -> isize;
        fn CreateCompatibleBitmap(dc: isize, width: i32, height: i32) -> isize;
        fn SelectObject(dc: isize, object: isize) -> isize;
        fn GetDIBits(dc: isize, bitmap: isize, start: u32, lines: u32, bits: *mut u8, info: *mut BitmapInfo, usage: u32) -> i32;
        fn DeleteObject(object: isize) -> i32;
        fn DeleteDC(dc: isize) -> i32;
    }

    /// Renders the window `hwnd` into memory: the gallery reading its
    /// own pixels. Call it off the window's thread, which must keep
    /// handling messages meanwhile.
    pub fn capture(hwnd: isize) -> Option<Capture> {
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(0);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(dc, bitmap);
            let printed = PrintWindow(hwnd, dc, PRINT_FLAGS) != 0;
            SelectObject(dc, previous);
            let mut info = BitmapInfo {
                size: 40,
                width,
                // Negative: top row first.
                height: -height,
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                clr_used: 0,
                clr_important: 0,
                colors: [0; 3],
            };
            let mut bgra = vec![0u8; width as usize * height as usize * 4];
            let lines = GetDIBits(dc, bitmap, 0, height as u32, bgra.as_mut_ptr(), &mut info, 0);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(0, screen);
            (printed && lines == height).then_some(Capture { width: width as usize, height: height as usize, bgra })
        }
    }

    /// The virtual-key code of a key the checks release.
    pub fn virtual_key(key: &str) -> Option<usize> {
        Some(match key {
            "enter" => 0x0D,
            "space" => 0x20,
            "escape" => 0x1B,
            "tab" => 0x09,
            _ => return None,
        })
    }
}

/// A mouse button's down and up messages, and its flag in a message's
/// wparam while it is held.
#[cfg(windows)]
pub(crate) fn button_messages(button: MouseButton) -> (u32, u32, usize) {
    match button {
        MouseButton::Right => (win::WM_RBUTTONDOWN, win::WM_RBUTTONUP, win::MK_RBUTTON),
        MouseButton::Middle => (win::WM_MBUTTONDOWN, win::WM_MBUTTONUP, win::MK_MBUTTON),
        _ => (win::WM_LBUTTONDOWN, win::WM_LBUTTONUP, win::MK_LBUTTON),
    }
}

/// Why the pointer checks can't run on this platform.
#[cfg(not(windows))]
pub(crate) const NO_MESSAGES: &str = "needs a real pointer: the gallery posts presses as window messages on Windows only";

/// Why a check of what the window shows can't run on this platform.
#[cfg(not(windows))]
pub(crate) const NO_PIXELS: &str = "reads the window's pixels, which the gallery does on Windows only";

/// Why a check about a key's release can't run on this platform.
pub(crate) const NO_KEY_UP: &str = "needs a real key release: the gallery posts those as window messages on Windows only";

/// Why a check didn't pass.
pub enum Failure {
    Fail(String),
    Skip(String),
}

pub(crate) type Check = Result<(), Failure>;

macro_rules! fail {
    ($($arg:tt)*) => { return Err(Failure::Fail(format!($($arg)*))) };
}

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => { if !$cond { fail!($($arg)*) } };
}

/// A frame's worth of waiting: gpui draws dirty windows on the next
/// vsync, and deferred effects run between.
pub(crate) const TICK: Duration = Duration::from_millis(60);

/// Long enough for a posted mouse move to be handled.
pub(crate) const HOVER_TICK: Duration = Duration::from_millis(12);

/// Longer than the typeahead's accumulation window.
pub(crate) const TYPEAHEAD_GAP: Duration = Duration::from_millis(1200);

/// The run can't hang: the process dies after this.
pub(crate) const DEADLINE: Duration = Duration::from_secs(150);

/// A panic anywhere ends the run as a failure, and a hung run ends.
pub fn install_guards() {
    std::panic::set_hook(Box::new(|info| {
        println!("FAIL panic: {info}");
        println!("{}", std::backtrace::Backtrace::force_capture());
        let _ = std::io::stdout().flush();
        std::process::exit(2);
    }));
    std::thread::spawn(|| {
        std::thread::sleep(DEADLINE);
        println!("FAIL timeout: the checks didn't finish within {}s", DEADLINE.as_secs());
        let _ = std::io::stdout().flush();
        std::process::exit(3);
    });
}

use std::io::Write as _;

pub struct Checker {
    pub(crate) window: WindowHandle<Gallery>,
    pub(crate) cx: AsyncApp,
    /// The platform window the messages go to (Windows), else 0.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) hwnd: isize,
    /// Physical pixels per logical pixel, for the messages' coordinates.
    pub(crate) scale: f32,
    pub(crate) ok: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
}

impl Checker {
    pub(crate) async fn tick(&self) {
        self.cx.background_executor().timer(TICK).await;
    }

    /// Posts a message to the gallery's window. The platform handles it
    /// on the main thread before the next tick's continuation runs.
    #[cfg(windows)]
    pub(crate) fn post(&mut self, msg: u32, wparam: usize, lparam: isize) -> Result<(), Failure> {
        if self.hwnd == 0 {
            return Err(Failure::Skip("the gallery window wasn't found by its title".to_string()));
        }
        if win::post(self.hwnd, msg, wparam, lparam) { Ok(()) } else { fail!("PostMessageW failed") }
    }

    #[cfg(not(windows))]
    pub(crate) fn post(&mut self, _msg: u32, _wparam: usize, _lparam: isize) -> Result<(), Failure> {
        Err(Failure::Skip(NO_MESSAGES.to_string()))
    }

    /// A point in the window as a mouse message's lparam: client
    /// coordinates in physical pixels, y in the high word.
    pub(crate) fn mouse_lparam(&self, at: Point<Pixels>) -> isize {
        let x = (f32::from(at.x) * self.scale).round() as i32;
        let y = (f32::from(at.y) * self.scale).round() as i32;
        (((y as u32) << 16) | (x as u32 & 0xffff)) as i32 as isize
    }

    /// Reads or changes the gallery. Events are never dispatched from
    /// here: a key the gallery itself handles would re-enter it.
    pub(crate) fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>) -> R,
    ) -> Result<R, Failure> {
        self.window.update(&mut self.cx, f).map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
    }

    /// Reads an entity.
    pub(crate) fn read<T: 'static, R>(&mut self, entity: &Entity<T>, f: impl FnOnce(&T, &App) -> R) -> Result<R, Failure> {
        let entity = entity.clone();
        self.with(move |_, _, cx| f(entity.read(cx), cx))
    }

    /// Dispatches an event through the window, holding no entity.
    pub(crate) fn dispatch(&mut self, f: impl FnOnce(&mut Window, &mut App)) -> Result<(), Failure> {
        self.cx
            .update_window(self.window.into(), |_, window, cx| f(window, cx))
            .map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
    }

    /// A key press, through gpui's own key dispatch (bindings, key
    /// listeners, then the input handler for a character), then a frame.
    pub(crate) async fn key(&mut self, key: &str) -> Result<(), Failure> {
        let os = self.cx.update(|cx| cx.platform_info().os);
        let keystroke = Keystroke::parse_with_os(key, os).map_err(|err| Failure::Fail(format!("bad keystroke {key:?}: {err:?}")))?;
        self.dispatch(|window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })?;
        self.tick().await;
        Ok(())
    }

    /// The release of `key`, which gpui turns into a keyboard click on
    /// the focused control: a `WM_KEYUP` to the window. Returns whether
    /// a release could be sent at all: where it can't, a check that
    /// needs the release itself skips, and the others go on without it
    /// (the controls act on the key-down).
    pub(crate) async fn key_up(&mut self, key: &str) -> Result<bool, Failure> {
        #[cfg(windows)]
        {
            let Some(vk) = win::virtual_key(key) else { fail!("no virtual key for {key:?}") };
            self.post(win::WM_KEYUP, vk, win::KEYUP_LPARAM)?;
            self.tick().await;
            Ok(true)
        }
        #[cfg(not(windows))]
        {
            let _ = key;
            Ok(false)
        }
    }

    /// A press and release of the primary button at `at`, a frame apart.
    pub(crate) async fn press(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        {
            self.post(win::WM_LBUTTONDOWN, win::MK_LBUTTON, lparam)?;
            self.tick().await;
            self.post(win::WM_LBUTTONUP, 0, lparam)?;
        }
        #[cfg(not(windows))]
        self.post(0, 0, lparam)?;
        self.tick().await;
        Ok(())
    }

    /// One press-drag-release gesture: the primary button goes down at
    /// `from`, the pointer moves to `to` with it held, and it comes up
    /// there, a frame (and a hover tick) apart.
    pub(crate) async fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<(), Failure> {
        let (down, up) = (self.mouse_lparam(from), self.mouse_lparam(to));
        #[cfg(windows)]
        {
            self.post(win::WM_LBUTTONDOWN, win::MK_LBUTTON, down)?;
            self.tick().await;
            self.post(win::WM_MOUSEMOVE, win::MK_LBUTTON, up)?;
            self.cx.background_executor().timer(HOVER_TICK).await;
            self.tick().await;
            self.post(win::WM_LBUTTONUP, 0, up)?;
        }
        #[cfg(not(windows))]
        {
            let _ = up;
            self.post(0, 0, down)?;
        }
        self.tick().await;
        Ok(())
    }

    /// Moves the pointer to `at`, and gives the message a moment.
    pub(crate) async fn hover(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        self.post(win::WM_MOUSEMOVE, 0, lparam)?;
        #[cfg(not(windows))]
        self.post(0, 0, lparam)?;
        self.cx.background_executor().timer(HOVER_TICK).await;
        Ok(())
    }

    /// `button` goes down at `at` (and stays down), then a frame.
    pub(crate) async fn button_down(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        {
            let (down, _, held) = button_messages(button);
            self.post(down, held, lparam)?;
        }
        #[cfg(not(windows))]
        {
            let _ = button;
            self.post(0, 0, lparam)?;
        }
        self.tick().await;
        Ok(())
    }

    /// The pointer moves to `at` with `button` held, then a frame.
    pub(crate) async fn button_move(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        {
            let (_, _, held) = button_messages(button);
            self.post(win::WM_MOUSEMOVE, held, lparam)?;
        }
        #[cfg(not(windows))]
        {
            let _ = button;
            self.post(0, 0, lparam)?;
        }
        self.cx.background_executor().timer(HOVER_TICK).await;
        self.tick().await;
        Ok(())
    }

    /// `button` comes up at `at`, then a frame.
    pub(crate) async fn button_up(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        {
            let (_, up, _) = button_messages(button);
            self.post(up, 0, lparam)?;
        }
        #[cfg(not(windows))]
        {
            let _ = button;
            self.post(0, 0, lparam)?;
        }
        self.tick().await;
        Ok(())
    }

    /// Focuses the control called `name`, as Tab would land on it.
    pub(crate) async fn focus(&mut self, name: &str) -> Result<(), Failure> {
        self.with(|gallery, window, cx| window.focus(&gallery.handle(name), cx))?;
        self.tick().await;
        Ok(())
    }

    pub(crate) async fn focus_handle(&mut self, handle: &FocusHandle) -> Result<(), Failure> {
        let handle = handle.clone();
        self.with(move |_, window, cx| window.focus(&handle, cx))?;
        self.tick().await;
        Ok(())
    }

    pub(crate) fn focused(&mut self, handle: &FocusHandle) -> Result<bool, Failure> {
        let handle = handle.clone();
        self.with(move |_, window, _| handle.is_focused(window))
    }

    pub(crate) fn focused_name(&mut self, name: &str) -> Result<bool, Failure> {
        let name = name.to_string();
        self.with(move |gallery, window, _| gallery.handle(&name).is_focused(window))
    }

    pub(crate) fn layers(&mut self) -> Result<usize, Failure> {
        self.with(|_, window, cx| layer::stack(window, cx).map_or(0, |stack| stack.len()))
    }

    pub(crate) fn modality(&mut self) -> Result<Modality, Failure> {
        self.with(|_, window, cx| modality(window, cx))
    }

    pub(crate) fn clicks(&mut self, name: &str) -> Result<usize, Failure> {
        let name = name.to_string();
        self.with(move |gallery, _, _| gallery.clicks(&name))
    }

    pub(crate) fn recorded(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
        let key = name.to_string();
        self.with(move |gallery, _, _| gallery.recorded(&key))?
            .ok_or_else(|| Failure::Fail(format!("no painted bounds recorded for {name:?}")))
    }

    /// The bounds of the control called `name` once it is in view: the
    /// gallery is taller than the window, so a control below the fold
    /// is scrolled to first. A press needs the control on screen; a
    /// press below the window would hit nothing and pass for nothing.
    pub(crate) async fn reveal(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
        let in_view = |bounds: Bounds<Pixels>, viewport: gpui::Size<Pixels>| {
            bounds.top() >= px(0.) && bounds.bottom() <= viewport.height
        };
        let bounds = self.recorded(name)?;
        let viewport = self.viewport()?;
        if in_view(bounds, viewport) {
            return Ok(bounds);
        }
        self.with(move |gallery, window, _| {
            let offset = gallery.scroll.offset();
            gallery.scroll.set_offset(point(offset.x, offset.y - (bounds.top() - px(120.))));
            window.refresh();
        })?;
        self.tick().await;
        self.tick().await;
        let bounds = self.recorded(name)?;
        ensure!(in_view(bounds, viewport), "{name} is still out of view at {bounds:?} after scrolling");
        Ok(bounds)
    }

    /// The colour the window shows at `at`, once the next frame is
    /// drawn: the gallery renders its own window with `PrintWindow`, off
    /// the main thread, which keeps handling messages meanwhile.
    pub(crate) async fn pixel(&mut self, at: Point<Pixels>) -> Result<[u8; 3], Failure> {
        Ok(self.pixels(&[at]).await?[0])
    }

    /// The colours at each of `points`, from one rendering of the window.
    #[cfg(windows)]
    pub(crate) async fn pixels(&mut self, points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
        if self.hwnd == 0 {
            return Err(Failure::Skip("the gallery window wasn't found by its title".to_string()));
        }
        self.tick().await;
        let hwnd = self.hwnd;
        let capture = self
            .cx
            .background_executor()
            .spawn(async move { win::capture(hwnd) })
            .await
            .ok_or_else(|| Failure::Skip("PrintWindow couldn't render the window".to_string()))?;
        let scale = self.scale;
        points
            .iter()
            .map(|at| {
                let x = (f32::from(at.x) * scale).floor() as usize;
                let y = (f32::from(at.y) * scale).floor() as usize;
                capture.rgb(x, y).ok_or_else(|| Failure::Fail(format!("{at:?} is outside the window")))
            })
            .collect()
    }

    #[cfg(not(windows))]
    pub(crate) async fn pixels(&mut self, _points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
        Err(Failure::Skip(NO_PIXELS.to_string()))
    }

    pub(crate) fn viewport(&mut self) -> Result<gpui::Size<Pixels>, Failure> {
        self.with(|_, window, _| window.viewport_size())
    }

    pub(crate) fn handle(&mut self, name: &str) -> Result<FocusHandle, Failure> {
        let name = name.to_string();
        self.with(move |gallery, _, _| gallery.handle(&name))
    }

    /// Finds a point on the row of option `target` in `select`'s open
    /// menu by moving the pointer down the menu (and up above the
    /// trigger, for a flipped menu) until the highlight lands on it.
    /// The highlight is first moved off the target with the keys, so
    /// only the pointer can bring it there.
    pub(crate) async fn option_row(
        &mut self,
        select: &Entity<Select>,
        trigger: Bounds<Pixels>,
        target: usize,
    ) -> Result<Point<Pixels>, Failure> {
        let highlighted = self.read(select, |select, cx| select.highlighted(cx))?;
        if highlighted == Some(target) {
            self.key(if target == 0 { "end" } else { "home" }).await?;
        }
        let x = trigger.left() + px(24.);
        let below = (0..70).map(|step| trigger.bottom() + px(6. + 6. * step as f32));
        let above = (0..70).map(|step| trigger.top() - px(6. + 6. * step as f32));
        for y in below.chain(above) {
            let at = point(x, y);
            self.hover(at).await?;
            let select = select.clone();
            if self.with(move |_, _, cx| select.read(cx).highlighted(cx))? == Some(target) {
                return Ok(at);
            }
        }
        Err(Failure::Skip(format!("the pointer found no menu row for option {target}")))
    }

    /// Closes whatever a check left open and puts focus back on the
    /// gallery itself, on no control.
    pub(crate) async fn reset(&mut self) -> Result<(), Failure> {
        for _ in 0..4 {
            if self.layers()? == 0 {
                break;
            }
            self.key("escape").await?;
        }
        self.with(|gallery, window, cx| {
            gallery.close_all(window, cx);
            gallery.reset_tabs(cx);
            gallery.reset_sidebar(cx);
            gallery.reset_ai(cx);
            gallery.scroll.set_offset(point(px(0.), px(0.)));
            // Back to the gallery itself, as a page's body.
            window.focus(&gallery.focus, cx);
            window.refresh();
        })?;
        self.tick().await;
        self.tick().await;
        Ok(())
    }

    pub(crate) async fn run_check(&mut self, name: &str, check: Check) {
        match check {
            Ok(()) => {
                self.ok += 1;
                println!("ok {name}");
            }
            Err(Failure::Skip(why)) => {
                self.skipped += 1;
                println!("SKIP {name}: {why}");
            }
            Err(Failure::Fail(why)) => {
                self.failed += 1;
                println!("FAIL {name}: {why}");
            }
        }
        let _ = std::io::stdout().flush();
        if let Err(Failure::Fail(why)) = self.reset().await {
            println!("FAIL reset after {name}: {why}");
            self.failed += 1;
        }
    }
}


/// Runs every check and exits with 0 when all passed or were skipped.
pub async fn run(window: WindowHandle<Gallery>, title: SharedString, cx: AsyncApp) {
    let mut c = Checker { window, cx, hwnd: 0, scale: 1., ok: 0, skipped: 0, failed: 0 };
    // Let the first frames paint, so every control has recorded bounds.
    for _ in 0..5 {
        c.tick().await;
    }
    #[cfg(windows)]
    {
        c.hwnd = win::find_window(&title);
        if c.hwnd == 0 {
            println!("FAIL setup: no window titled {title:?}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    let _ = title;
    c.scale = match c.with(|_, window, _| window.scale_factor()) {
        Ok(scale) => scale,
        Err(_) => {
            println!("FAIL setup: the window is gone");
            std::process::exit(1);
        }
    };
    // First, as the window opened: Tab must work from the start.
    let check = tab_moves_focus(&mut c).await;
    c.run_check("tab-moves-focus-through-the-gallery-and-wraps", check).await;
    let check = theme_switch(&mut c).await;
    c.run_check("theme-switch-redraws-in-dark-tokens", check).await;
    let check = theme_scope_phases(&mut c).await;
    c.run_check("theme-scope-phases", check).await;
    let check = theme_scope_menu(&mut c).await;
    c.run_check("theme-scope-menu-drawn-in-the-set-it-was-opened-with", check).await;
    let check = button_mouse_click(&mut c).await;
    c.run_check("button-click-counts-focuses-without-ring", check).await;
    let check = button_space_activates_once(&mut c).await;
    c.run_check("button-space-and-enter-activate-once", check).await;
    let check = button_disabled_inert(&mut c).await;
    c.run_check("button-disabled-runs-nothing-keeps-focus", check).await;
    let check = icon_button_sizes(&mut c).await;
    c.run_check("icon-button-sizes-are-two-and-a-quarter-two-and-one-and-a-half-rem", check).await;
    let check = focus_visible(&mut c).await;
    c.run_check("focus-visible-pointer-then-keyboard", check).await;
    let check = ring_paints(&mut c).await;
    c.run_check("focus-ring-paints-outside-each-tabbed-control", check).await;
    let check = input_frame_press(&mut c).await;
    c.run_check("input-press-in-frame-focuses-text-input", check).await;
    let check = checkbox_space(&mut c).await;
    c.run_check("checkbox-space-toggles-enter-does-not", check).await;
    let check = switch_space_and_enter(&mut c).await;
    c.run_check("switch-space-and-enter-toggle", check).await;
    let check = label_click_runs_the_switch(&mut c).await;
    c.run_check("label-press-runs-its-switch", check).await;
    let check = checkbox_disabled(&mut c).await;
    c.run_check("checkbox-disabled-asks-nothing", check).await;
    let check = toggle_space_and_enter(&mut c).await;
    c.run_check("toggle-space-and-enter-flip-it", check).await;
    let check = toggle_click(&mut c).await;
    c.run_check("toggle-click-flips-it-and-a-handleless-press-keeps-focus", check).await;
    let check = toggle_disabled_keys(&mut c).await;
    c.run_check("toggle-disabled-space-asks-nothing", check).await;
    let check = toggle_disabled_press(&mut c).await;
    c.run_check("toggle-disabled-press-asks-nothing-keeps-focus", check).await;
    // Each moves the pointer away after, passed or not, so no tooltip
    // stays up for the later checks' pixel samples.
    let check = tooltip_hover_and_press(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tooltip-hover-shows-it-press-hides-it-and-clicks", check).await;
    let check = tooltip_escape(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tooltip-escape-hides-it", check).await;
    let check = sidebar_trigger_toggles(&mut c).await;
    c.run_check("sidebar-trigger-asks-for-the-toggled-state-on-space-and-enter", check).await;
    let check = sidebar_tab_walks_the_menu(&mut c).await;
    c.run_check("sidebar-tab-walks-the-menu-and-activates-nothing", check).await;
    let check = sidebar_collapsibles_open_by_keyboard(&mut c).await;
    c.run_check("sidebar-group-label-and-menu-button-open-their-collapsibles-by-keyboard", check).await;
    let check = sidebar_rail_tooltip(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("sidebar-rail-shows-its-tooltip-and-a-press-under-it-still-toggles", check).await;
    let check = sidebar_icon_tooltip(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("sidebar-collapsed-to-icons-shows-a-menu-buttons-tooltip", check).await;
    let check = tooltip_disabled(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tooltip-not-shown-on-a-disabled-control", check).await;
    let check = dialog_opens_focusing_input(&mut c).await;
    c.run_check("dialog-opens-with-input-focused-and-typing-goes-there", check).await;
    let check = dialog_tab_cycles(&mut c).await;
    c.run_check("dialog-tab-cycles-every-stop-and-wraps", check).await;
    let check = dialog_escape_returns_focus(&mut c).await;
    c.run_check("dialog-escape-closes-and-focus-returns", check).await;
    let check = dialog_backdrop_returns_focus(&mut c).await;
    c.run_check("dialog-backdrop-press-closes-and-focus-returns", check).await;
    let check = dialog_blocks_press_beneath(&mut c).await;
    c.run_check("dialog-blocks-the-button-beneath-and-asks-to-dismiss", check).await;
    let check = dialog_stubborn(&mut c).await;
    c.run_check("dialog-handling-dismiss-stays-open-until-discard", check).await;
    let check = sticky_backdrop_press_keeps_it_open(&mut c).await;
    c.run_check("sticky-dialog-backdrop-press-keeps-it-open-and-blocks-beneath", check).await;
    let check = sticky_escape_still_closes(&mut c).await;
    c.run_check("sticky-dialog-escape-still-closes", check).await;
    let check = sticky_menu_outside_press_closes_menu_only(&mut c).await;
    c.run_check("sticky-dialog-menu-outside-press-closes-menu-only", check).await;
    let check = select_opens_on_down(&mut c).await;
    c.run_check("select-down-opens-highlighting-the-selection", check).await;
    let check = select_closed_trigger_keys(&mut c).await;
    c.run_check("select-closed-trigger-keys-match-radix", check).await;
    let check = select_press_opens_and_release_on_trigger_stays(&mut c).await;
    c.run_check("select-press-opens-release-on-trigger-stays-open", check).await;
    let check = select_press_drag_release_picks(&mut c).await;
    c.run_check("select-press-drag-release-picks-foot", check).await;
    let check = select_drag_off_and_release_closes(&mut c).await;
    c.run_check("select-dragged-release-outside-or-on-trigger-closes", check).await;
    let check = select_outside_press_reaches_nothing(&mut c).await;
    c.run_check("select-outside-press-closes-menu-only-reaches-nothing", check).await;
    let check = select_nav_skips_disabled(&mut c).await;
    c.run_check("select-nav-skips-disabled-and-does-not-wrap", check).await;
    let check = select_enter_picks(&mut c).await;
    c.run_check("select-enter-picks-fish-tells-owner-refocuses-trigger", check).await;
    let check = select_enter_keyup(&mut c).await;
    c.run_check("select-enter-key-up-does-not-reopen", check).await;
    let check = select_rechoose_same(&mut c).await;
    c.run_check("select-clicking-the-selected-option-tells-nobody", check).await;
    let check = select_escape(&mut c).await;
    c.run_check("select-escape-closes-without-change-refocuses-trigger", check).await;
    let check = select_space_keyboard_modality(&mut c).await;
    c.run_check("select-space-opens-and-picks-as-keyboard-input", check).await;
    let check = select_typeahead_open(&mut c).await;
    c.run_check("select-open-typeahead-f-f-cycles-to-foot", check).await;
    let check = select_typeahead_closed(&mut c).await;
    c.run_check("select-closed-typeahead-moves-the-selection", check).await;
    let check = select_in_dialog_escape(&mut c).await;
    c.run_check("select-in-dialog-escape-closes-menu-only", check).await;
    let check = select_in_dialog_backdrop(&mut c).await;
    c.run_check("select-in-dialog-backdrop-closes-menu-only", check).await;
    let check = select_in_dialog_option_press(&mut c).await;
    c.run_check("select-in-dialog-option-press-picks-and-dialog-stays", check).await;
    for corner in 0..4 {
        let check = popover_corner(&mut c, corner).await;
        c.run_check(&format!("popover-corner-{corner}-fits-and-focus-returns"), check).await;
    }
    let check = popover_outside_press(&mut c).await;
    c.run_check("popover-outside-press-closes-clicks-run-focus-stays", check).await;
    let check = popover_trigger_toggles(&mut c).await;
    c.run_check("popover-trigger-press-toggles", check).await;
    let check = popover_close_button(&mut c).await;
    c.run_check("popover-content-closes-itself", check).await;
    let check = command_filter(&mut c).await;
    c.run_check("command-spr-lists-split-right-highlighted", check).await;
    let check = command_nothing_matches(&mut c).await;
    c.run_check("command-nothing-matches-hides-headings", check).await;
    let check = command_wraps(&mut c).await;
    c.run_check("command-navigation-skips-disabled-and-wraps", check).await;
    let check = command_items_replaced(&mut c).await;
    c.run_check("command-items-replaced-keeps-the-named-highlight", check).await;
    let check = command_named_item_filtered_out(&mut c).await;
    c.run_check("command-named-item-filtered-out-falls-back-to-the-first-match", check).await;
    let check = command_rows_fill_the_width(&mut c).await;
    c.run_check("command-rows-fill-the-group-width-under-a-filter-border", check).await;
    let check = command_separator_spans_the_list(&mut c).await;
    c.run_check("command-separator-spans-the-list-between-groups", check).await;
    let check = command_enter_and_escape_inline(&mut c).await;
    c.run_check("command-inline-enter-confirms-escape-cancels", check).await;
    let check = command_item_menu_by_key(&mut c).await;
    c.run_check("command-shift-f10-opens-the-highlighted-items-menu-and-escape-gives-focus-back", check).await;
    let check = command_dialog(&mut c).await;
    c.run_check("command-in-dialog-escape-and-enter", check).await;
    let check = command_popover_hazard(&mut c).await;
    c.run_check("command-in-popover-enter-key-up-does-not-reopen", check).await;
    // Menus: everywhere, opened by key or from code.
    let check = context_menu_corner(&mut c).await;
    c.run_check("context-menu-opens-with-its-corner-at-200-40-highlighting-nothing", check).await;
    let check = context_menu_edges(&mut c).await;
    c.run_check("context-menu-near-the-edges-opens-left-of-the-pointer-and-stays-inside", check).await;
    let check = context_menu_keys(&mut c).await;
    c.run_check("context-menu-keys-skip-disabled-and-separators-without-wrapping", check).await;
    let check = context_menu_enter_selects(&mut c).await;
    c.run_check("context-menu-down-down-enter-selects-the-second-enabled-item", check).await;
    let check = context_menu_space_selects(&mut c).await;
    c.run_check("context-menu-space-selects-and-continues-a-typeahead-search", check).await;
    let check = context_menu_escape(&mut c).await;
    c.run_check("context-menu-escape-closes-and-focus-returns", check).await;
    let check = dropdown_keys(&mut c).await;
    c.run_check("dropdown-enter-space-down-open-below-the-trigger-other-keys-do-not", check).await;
    let check = dropdown_description(&mut c).await;
    c.run_check("dropdown-description-under-the-label-and-t-highlights-toolbox", check).await;
    let check = dropdown_long_menu(&mut c).await;
    c.run_check("dropdown-long-menu-fits-the-window-scrolls-and-keeps-the-highlight-in-view", check).await;
    // Menus: the pointer (Windows only).
    let check = context_menu_press_and_near_release(&mut c).await;
    c.run_check("context-menu-secondary-press-opens-at-the-pointer-release-within-10px-stays", check).await;
    let check = context_menu_one_gesture(&mut c).await;
    c.run_check("context-menu-press-drag-release-selects-the-item", check).await;
    let check = context_menu_hover_and_click(&mut c).await;
    c.run_check("context-menu-hover-highlights-click-selects", check).await;
    let check = context_menu_disabled_click(&mut c).await;
    c.run_check("context-menu-disabled-item-click-selects-nothing-stays-open", check).await;
    let check = context_menu_outside_press(&mut c).await;
    c.run_check("context-menu-outside-press-closes-reaches-nothing-focus-returns", check).await;
    let check = dropdown_trigger_toggles(&mut c).await;
    c.run_check("dropdown-trigger-press-opens-second-press-closes", check).await;
    let check = dropdown_drag_selects(&mut c).await;
    c.run_check("dropdown-press-drag-release-selects-the-third-item", check).await;
    let check = dropdown_enter_keyup(&mut c).await;
    c.run_check("dropdown-enter-key-up-does-not-reopen", check).await;
    // Tabs: the keys, everywhere.
    let check = tabs_arrow_activates(&mut c).await;
    c.run_check("tabs-right-on-the-second-of-four-activates-the-third-and-focus-follows", check).await;
    let check = tabs_wrap(&mut c).await;
    c.run_check("tabs-right-on-the-last-wraps-to-the-first-and-left-back", check).await;
    let check = tabs_disabled_skipped(&mut c).await;
    c.run_check("tabs-right-skips-a-disabled-trigger", check).await;
    let check = tabs_home_end(&mut c).await;
    c.run_check("tabs-home-end-pageup-pagedown-go-to-the-ends-other-keys-do-nothing", check).await;
    let check = tabs_one_stop(&mut c).await;
    c.run_check("tabs-each-list-is-one-tab-stop", check).await;
    let check = tabs_widths(&mut c).await;
    c.run_check("tabs-triggers-keep-between-their-min-and-max-width", check).await;
    let check = tabs_badge(&mut c).await;
    c.run_check("tabs-a-badge-keeps-the-trigger-height", check).await;
    // Tabs: what is drawn and the pointer (Windows only).
    let check = tabs_ring(&mut c).await;
    c.run_check("tabs-ring-paints-around-the-active-trigger-only", check).await;
    let check = tabs_owner_colours(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tabs-owner-colours-apply-to-active-and-inactive-triggers", check).await;
    let check = tabs_press_activates(&mut c).await;
    c.run_check("tabs-press-activates-and-moves-no-focus", check).await;
    let check = tabs_disabled_press(&mut c).await;
    c.run_check("tabs-press-on-a-disabled-trigger-does-nothing", check).await;
    let check = tabs_close_button(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tabs-close-button-closes-without-activating", check).await;
    let check = tabs_middle_click(&mut c).await;
    c.run_check("tabs-middle-press-asks-to-close-a-closable-trigger", check).await;
    let check = tabs_context_menu(&mut c).await;
    c.run_check("tabs-secondary-press-asks-for-the-trigger-menu", check).await;
    let check = tabs_drag(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tabs-drag-first-onto-third-moves-it-with-a-drop-bar", check).await;
    let check = tabs_tooltip(&mut c).await;
    let check = pointer_away_after(&mut c, check).await;
    c.run_check("tabs-trigger-tooltip-shows-on-hover", check).await;
    // Cards: the layout everywhere, what is drawn on Windows only.
    let check = card_headerless_fills(&mut c).await;
    c.run_check("card-without-a-header-content-fills-inside-the-border", check).await;
    let check = card_header_above_content(&mut c).await;
    c.run_check("card-header-row-along-the-top-inside-the-border", check).await;
    let check = card_default_colours(&mut c).await;
    c.run_check("card-default-colours-are-the-card-foreground-and-border-tokens", check).await;
    let check = card_owner_colours(&mut c).await;
    c.run_check("card-owner-colours-draw-card-and-header-whatever-the-tokens", check).await;
    let check = card_ring(&mut c).await;
    c.run_check("card-ring-is-a-band-outside-the-border-taking-no-room", check).await;
    let check = card_corners(&mut c).await;
    c.run_check("card-corners-show-the-surround-over-square-content", check).await;
    let check = textarea_line_keys(&mut c).await;
    c.run_check("textarea-shift-enter-breaks-the-line-and-up-down-keep-the-column", check).await;
    let check = prompt_enter_submits_and_blank_asks_nothing(&mut c).await;
    c.run_check("prompt-input-blank-enter-asks-nothing-then-enter-submits", check).await;
    let check = prompt_stop_while_streaming(&mut c).await;
    c.run_check("prompt-input-escape-and-the-stop-button-stop-while-streaming", check).await;
    let check = prompt_queue_row(&mut c).await;
    c.run_check("prompt-input-queue-row-buttons-are-stops-asking-the-owner", check).await;
    let check = prompt_reason_action(&mut c).await;
    c.run_check("prompt-input-reason-action-is-a-stop-asking-the-owner", check).await;
    let check = prompt_suggestions_and_footer(&mut c).await;
    c.run_check("prompt-input-suggestions-take-their-keys-and-the-footer-is-no-stop", check).await;
    let check = prompt_attachments_add_no_stops(&mut c).await;
    c.run_check("prompt-input-attachments-add-no-stops", check).await;
    let check = confirmation_space_on_reject(&mut c).await;
    c.run_check("confirmation-space-on-reject-asks-for-it-then-shows-the-outcome", check).await;
    let check = radio_group_login(&mut c).await;
    c.run_check("confirmation-described-actions-stack-and-a-disabled-one-is-no-stop", check).await;
    let check = confirmation_destructive_answered(&mut c).await;
    c.run_check("confirmation-destructive-answered-draws-in-the-default-tone", check).await;
    let check = alert_actions_ask_by_key(&mut c).await;
    c.run_check("alert-action-enter-asks-the-owner-by-key", check).await;
    let check = suggestion_after_the_prompt_input(&mut c).await;
    c.run_check("suggestion-is-the-stop-after-the-prompt-input-and-enter-asks-the-owner", check).await;
    let check = scroller_keeps_the_view_while_away(&mut c).await;
    c.run_check("message-scroller-item-added-while-away-keeps-the-view", check).await;
    let check = scroller_top_item_grows(&mut c).await;
    c.run_check("message-scroller-top-item-that-grows-keeps-the-view", check).await;
    let check = scroller_pages_up_to_the_top_row(&mut c).await;
    c.run_check("message-scroller-page-up-reaches-the-top-row", check).await;
    let check = response_paints(&mut c).await;
    c.run_check("response-and-code-block-paint-every-block-kind", check).await;
    let check = response_selects(&mut c).await;
    c.run_check("response-texts-record-for-selection-and-a-drag-selects", check).await;
    let check = code_block_copy_press(&mut c).await;
    c.run_check("code-block-copy-press-reports-the-text-and-keeps-focus", check).await;
    let check = table_pieces_join(&mut c).await;
    c.run_check("table-pieces-join-as-one-table", check).await;
    let check = message_parts_line_up(&mut c).await;
    c.run_check("message-parts-line-up", check).await;
    let check = code_block_label_one_line(&mut c).await;
    c.run_check("code-block-label-one-line", check).await;
    let check = text_paints_inside_its_box(&mut c).await;
    c.run_check("text-paints-inside-its-box", check).await;
    let check = prompt_reason_wraps(&mut c).await;
    c.run_check("prompt-reason-wraps", check).await;
    let check = tab_trigger_long_label_at_maximum_width(&mut c).await;
    c.run_check("tab-trigger-long-label-at-maximum-width", check).await;

    println!("--- {} ok, {} skipped, {} failed", c.ok, c.skipped, c.failed);
    let _ = std::io::stdout().flush();
    std::process::exit(if c.failed > 0 { 1 } else { 0 });
}

pub(crate) fn center(bounds: Bounds<Pixels>) -> Point<Pixels> {
    bounds.center()
}

/// A point on the backdrop above the centred dialog.
pub(crate) fn backdrop_point(viewport: gpui::Size<Pixels>) -> Point<Pixels> {
    point(viewport.width / 2., px(24.))
}


pub(crate) async fn theme_switch(c: &mut Checker) -> Check {
    c.focus("theme").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    let dark = c.with(|_, _, cx| cx.ui_theme().dark)?;
    ensure!(dark, "space on the Dark switch didn't make the dark set active");
    let primary = c.with(|_, _, cx| cx.ui_theme().primary)?;
    ensure!(primary == Tokens::neutral_dark().primary, "the dark set's primary isn't active");
    c.key("space").await?;
    c.key_up("space").await?;
    let dark = c.with(|_, _, cx| cx.ui_theme().dark)?;
    ensure!(!dark, "space again didn't bring the light set back");
    Ok(())
}












/// Tab from nothing focused reaches the first control and goes on;
/// shift-Tab goes back and wraps from the first to the last. Without a
/// focus scope over the gallery Tab moved nothing, so no control could
/// show a ring for it.
pub(crate) async fn tab_moves_focus(c: &mut Checker) -> Check {
    c.key("tab").await?;
    ensure!(c.focused_name("theme")?, "Tab with no control focused didn't focus the first control (the Dark switch)");
    c.key("tab").await?;
    ensure!(c.focused_name("open-dialog")?, "a second Tab didn't reach the Open dialog button");
    ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring would show)");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("theme")?, "shift-Tab didn't go back to the Dark switch");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("corner-3")?, "shift-Tab from the first control didn't wrap to the last");
    Ok(())
}

/// The controls whose ring [`ring_paints`] reads, by recorded name, in
/// Tab order.
pub(crate) const RING_CONTROLS: [(&str, &str); 6] = [
    ("theme", "a switch"),
    ("open-dialog", "a button"),
    ("command-popover", "a popover trigger"),
    ("shell", "a select trigger"),
    ("name-input", "an input"),
    ("checkbox", "a checkbox"),
];

/// `fg` drawn over `bg`, as 8-bit RGB.
pub(crate) fn over(fg: gpui::Hsla, bg: gpui::Hsla) -> [u8; 3] {
    let (fg, bg): (gpui::Rgba, gpui::Rgba) = (fg.into(), bg.into());
    let mix = |f: f32, b: f32| ((f * fg.a + b * (1. - fg.a)) * 255.).round() as u8;
    [mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b)]
}

pub(crate) fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
}

/// Tab to each kind of control and read the window just outside its top
/// edge: the ring's colour while it has focus, the background once Tab
/// moves on. A ring the platform's renderer doesn't draw (as a box
/// shadow with no blur wasn't, on Windows) fails here, where reading
/// the modality alone passed.
pub(crate) async fn ring_paints(c: &mut Checker) -> Check {
    let (background, ring) = c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        (t.background, brindle_ui::focus_ring(t))
    })?;
    let (background, ring) = (over(background, background), over(ring, background));
    for (name, what) in RING_CONTROLS {
        let handle = c.with(move |gallery, _, cx| match name {
            "shell" => gallery.shell.focus_handle(cx),
            "name-input" => gallery.name.focus_handle(cx),
            _ => gallery.handle(name),
        })?;
        let mut tabs = 0;
        while !c.focused(&handle)? {
            ensure!(tabs < 80, "Tab never reached {what} ({name})");
            c.key("tab").await?;
            tabs += 1;
        }
        ensure!(c.modality()? == Modality::Keyboard, "tabbing to {what} left the pointer modality");
        let bounds = c.reveal(name).await?;
        let at = point(bounds.center().x, bounds.top() - px(1.5));
        let shown = c.pixel(at).await?;
        ensure!(
            near(shown, ring),
            "{what} ({name}) focused by Tab shows {shown:?} just above it at {at:?}, not the ring {ring:?} (background {background:?})"
        );
        c.key("tab").await?;
        let after = c.pixel(at).await?;
        ensure!(near(after, background), "the ring stayed on {what} ({name}) after Tab moved on: {after:?}");
    }
    Ok(())
}












/// Longer than gpui's 500 ms hover delay.
pub(crate) const TOOLTIP_WAIT: Duration = Duration::from_millis(800);

/// Where a tooltip shown for a pointer at `at` is sure to paint its
/// background: gpui places it 1px below and right of the pointer, and
/// this is inside its padding.
pub(crate) fn tooltip_point(at: Point<Pixels>) -> Point<Pixels> {
    point(at.x + px(6.), at.y + px(4.))
}

/// The tooltip's background as the window shows it.
pub(crate) fn tooltip_colour(c: &mut Checker) -> Result<[u8; 3], Failure> {
    c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        over(brindle_ui::tooltip_style(t).background, t.background)
    })
}

/// Rests the pointer at `at` past the hover delay.
pub(crate) async fn rest(c: &mut Checker, at: Point<Pixels>) -> Result<(), Failure> {
    c.hover(at).await?;
    c.cx.background_executor().timer(TOOLTIP_WAIT).await;
    c.tick().await;
    Ok(())
}

/// Moves the pointer to blank space, so no tooltip stays up for the
/// next check's samples.
pub(crate) async fn pointer_away(c: &mut Checker) -> Result<(), Failure> {
    let viewport = c.viewport()?;
    c.hover(point(viewport.width - px(40.), viewport.height / 2.)).await?;
    c.tick().await;
    Ok(())
}

/// [`pointer_away`] after a tooltip check, whatever its result; the
/// check's own failure or skip wins over the move's.
pub(crate) async fn pointer_away_after(c: &mut Checker, check: Check) -> Check {
    let away = pointer_away(c).await;
    check.and(away)
}











/// Opens the demo dialog from its button with the keyboard and returns
/// the view.
pub(crate) async fn open_dialog(c: &mut Checker, stubborn: bool) -> Result<Entity<super::DemoDialog>, Failure> {
    let opener = if stubborn { "open-stubborn" } else { "open-dialog" };
    c.focus(opener).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let view = c.with(|gallery, _, _| gallery.dialog.view().cloned())?;
    let Some(view) = view else { fail!("enter on {opener} didn't open the dialog") };
    ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
    Ok(view)
}














pub(crate) fn highlighted(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).highlighted(cx))
}


pub(crate) fn is_open(c: &mut Checker, select: &Entity<Select>) -> Result<bool, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).is_open())
}








































/// The gallery's menus.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Which {
    Context,
    Dropdown,
    Long,
}

/// The open menu of `which`, if one is open.
pub(crate) fn open_menu(c: &mut Checker, which: Which) -> Result<Option<Entity<Menu>>, Failure> {
    c.with(move |gallery, _, cx| match which {
        Which::Context => gallery.context_menu.read(cx).menu().cloned(),
        Which::Dropdown => gallery.dropdown.read(cx).menu().cloned(),
        Which::Long => gallery.long_dropdown.read(cx).menu().cloned(),
    })
}

pub(crate) fn the_menu(c: &mut Checker, which: Which) -> Result<Entity<Menu>, Failure> {
    open_menu(c, which)?.ok_or_else(|| Failure::Fail(format!("the {which:?} menu isn't open")))
}

pub(crate) fn menu_highlight(c: &mut Checker, which: Which) -> Result<Option<usize>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, |menu, _| menu.highlighted())
}

/// The open menu's panel, as last painted.
pub(crate) fn menu_bounds(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, |menu, _| menu.bounds())?
        .ok_or_else(|| Failure::Fail(format!("the {which:?} menu painted no bounds")))
}

/// Where entry `ix` of the open menu was painted, scrolled as shown.
pub(crate) fn entry_bounds(c: &mut Checker, which: Which, ix: usize) -> Result<Bounds<Pixels>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, move |menu, _| menu.entry_bounds(ix))?
        .ok_or_else(|| Failure::Fail(format!("entry {ix} of the {which:?} menu painted no bounds")))
}

pub(crate) fn menu_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
    c.with(|gallery, _, _| gallery.menu_log.clone())
}


/// Within a pixel, for positions that went through a message's whole
/// physical pixels.
pub(crate) fn close_to(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(1.)
}

pub(crate) fn inside(bounds: Bounds<Pixels>, viewport: gpui::Size<Pixels>, margin: Pixels) -> bool {
    bounds.left() >= margin - px(0.5)
        && bounds.top() >= margin - px(0.5)
        && bounds.right() <= viewport.width - margin + px(0.5)
        && bounds.bottom() <= viewport.height - margin + px(0.5)
}

/// Whether `inner` lies within `outer` vertically: a row in a menu's view.
pub(crate) fn in_view(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.top() >= outer.top() - px(0.5) && inner.bottom() <= outer.bottom() + px(0.5)
}
















































/// Within `tolerance` on every channel.
pub(crate) fn within(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}



































/// Half a pixel, for bounds laid out to the half pixel.
pub(crate) const HALF: Pixels = px(0.5);

/// A pixel: two boxes of one layout at different places can paint a
/// pixel apart once snapped. A label's wrapped line adds far more.
pub(crate) const SNAPPED: Pixels = px(1.);





