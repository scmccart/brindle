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

use crate::catalogue::Page;
use crate::nav::OpenPage;
pub(crate) use super::Gallery;
use brindle_ui::SidebarState;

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

    /// Opens `page` as a press on its sidebar item does: by dispatching the
    /// action that item dispatches.
    pub(crate) async fn open_page(&mut self, page: Page) -> Result<(), Failure> {
        self.with(move |gallery, window, cx| {
            // The action's handler is on the gallery's root: with nothing
            // focused, the dispatch path would not reach it.
            if window.focused(cx).is_none() {
                window.focus(&gallery.focus, cx);
            }
            window.dispatch_action(Box::new(OpenPage(page)), cx);
        })?;
        self.tick().await;
        self.tick().await;
        ensure!(self.with(|gallery, _, _| gallery.page)? == page, "OpenPage({}) didn't open the page", page.slug());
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

    /// The bounds the primitives' hit targets recorded under `name` (a
    /// control given `hit_name`), when it is drawn and not scrolled away.
    pub(crate) fn hit_target(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
        let records = self.with(|_, window, cx| brindle_ui::primitives::hit_targets(window, cx))?;
        let Some(record) = records.iter().find(|record| record.name == name) else {
            fail!("{name:?} recorded no hit-target bounds");
        };
        ensure!(!record.hidden, "{name:?} is scrolled out of view ({:?})", record.bounds);
        Ok(record.bounds)
    }

    /// The bounds of the control called `name` once it is in view: the
    /// page scrolls under the inset's header, so a control is in view when
    /// it lies inside the scrolling area, which the header and the window's
    /// edge bound. A press needs the control on screen; a press below the
    /// window, or on the header, would hit nothing and pass for nothing.
    pub(crate) async fn reveal(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
        let in_view = |bounds: Bounds<Pixels>, area: Bounds<Pixels>| bounds.top() >= area.top() && bounds.bottom() <= area.bottom();
        let bounds = self.recorded(name)?;
        let area = self.with(|gallery, _, _| gallery.scroll.bounds())?;
        if in_view(bounds, area) {
            return Ok(bounds);
        }
        self.with(move |gallery, window, _| {
            let offset = gallery.scroll.offset();
            gallery.scroll.set_offset(point(offset.x, offset.y - (bounds.top() - area.top() - px(24.))));
            window.refresh();
        })?;
        self.tick().await;
        self.tick().await;
        let bounds = self.recorded(name)?;
        ensure!(in_view(bounds, area), "{name} is still out of view at {bounds:?} after scrolling (in {area:?})");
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
            gallery.nav = SidebarState::default();
            gallery.closed_groups.clear();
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


/// Runs every check (with `only`, the checks of that page) and exits with 0
/// when all passed or were skipped.
pub async fn run(window: WindowHandle<Gallery>, title: SharedString, only: Option<Page>, cx: AsyncApp) {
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
    for case in crate::registry::cases() {
        if only.is_some_and(|page| Some(page) != case.page) {
            continue;
        }
        // Each check finds its page open, as a press on its sidebar item
        // leaves it; a check of the whole gallery opens its own.
        let opened = match case.page {
            Some(page) => c.open_page(page).await,
            None => Ok(()),
        };
        let check = match opened {
            Ok(()) => (case.run)(&mut c).await,
            Err(failure) => Err(failure),
        };
        c.run_check(case.name, check).await;
    }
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
    ensure!(
        c.focused_name("nav-group-components")?,
        "Tab with no control focused didn't focus the first control (the sidebar's first group)"
    );
    c.key("tab").await?;
    ensure!(c.focused_name("nav-alert")?, "a second Tab didn't reach the sidebar's first page");
    ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring would show)");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("nav-group-components")?, "shift-Tab didn't go back to the first group");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("behind")?, "shift-Tab from the first control didn't wrap to the page's last");
    Ok(())
}

/// The controls whose ring [`ring_paints`] reads, by recorded name, in
/// Tab order.
pub(crate) const RING_CONTROLS: [(&str, &str, Page); 6] = [
    ("theme", "a switch", Page::Alert),
    ("open-dialog", "a button", Page::Dialog),
    ("command-popover", "a popover trigger", Page::Command),
    ("shell", "a select trigger", Page::Select),
    ("name-input", "an input", Page::Input),
    ("checkbox", "a checkbox", Page::Checkbox),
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
    for (name, what, page) in RING_CONTROLS {
        c.open_page(page).await?;
        // The Dark switch is in the sidebar's footer, on the sidebar's
        // background; the rest are on the page's.
        let (background, ring) = c.with(move |_, _, cx| {
            let t = &cx.ui_theme();
            let ground = if name == "theme" { t.sidebar } else { t.background };
            (over(ground, ground), over(brindle_ui::focus_ring(t), ground))
        })?;
        let handle = c.with(move |gallery, _, cx| match name {
            "shell" => gallery.shell.focus_handle(cx),
            "name-input" => gallery.name.focus_handle(cx),
            _ => gallery.handle(name),
        })?;
        // Tab from the sidebar's last page: the walk to a control on the
        // page is the sidebar's 40-odd stops otherwise.
        c.focus(&crate::nav::page_handle(Page::ThemeScope)).await?;
        let mut tabs = 0;
        while !c.focused(&handle)? {
            ensure!(tabs < 80, "Tab never reached {what} ({name})");
            c.key("tab").await?;
            tabs += 1;
        }
        ensure!(c.modality()? == Modality::Keyboard, "tabbing to {what} left the pointer modality");
        // The Dark switch is in the sidebar, which doesn't scroll.
        let bounds = if name == "theme" { c.recorded(name)? } else { c.reveal(name).await? };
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





