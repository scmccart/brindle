//! The checks: the Verify clauses of tasks 4.x and 5.1–5.7, driven from
//! inside the app.

use std::time::Duration;

use brindle_ui::{ActiveTheme, Menu, MenuAnchor, Modality, modality, primitives::layer};
use gpui::{
    App, AppContext, AsyncApp, Bounds, Context, Entity, FocusHandle, Focusable, Keystroke, MouseButton, Pixels,
    Point, SharedString, Window, WindowHandle, point, px,
};

use super::Gallery;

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
fn button_messages(button: MouseButton) -> (u32, u32, usize) {
    match button {
        MouseButton::Right => (win::WM_RBUTTONDOWN, win::WM_RBUTTONUP, win::MK_RBUTTON),
        MouseButton::Middle => (win::WM_MBUTTONDOWN, win::WM_MBUTTONUP, win::MK_MBUTTON),
        _ => (win::WM_LBUTTONDOWN, win::WM_LBUTTONUP, win::MK_LBUTTON),
    }
}

/// Why the pointer checks can't run on this platform.
#[cfg(not(windows))]
const NO_MESSAGES: &str = "needs a real pointer: the gallery posts presses as window messages on Windows only";

/// Why a check of what the window shows can't run on this platform.
#[cfg(not(windows))]
const NO_PIXELS: &str = "reads the window's pixels, which the gallery does on Windows only";

/// Why a check about a key's release can't run on this platform.
const NO_KEY_UP: &str = "needs a real key release: the gallery posts those as window messages on Windows only";

/// Why a check didn't pass.
pub enum Failure {
    Fail(String),
    Skip(String),
}

type Check = Result<(), Failure>;

macro_rules! fail {
    ($($arg:tt)*) => { return Err(Failure::Fail(format!($($arg)*))) };
}

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => { if !$cond { fail!($($arg)*) } };
}

/// A frame's worth of waiting: gpui draws dirty windows on the next
/// vsync, and deferred effects run between.
const TICK: Duration = Duration::from_millis(60);

/// Long enough for a posted mouse move to be handled.
const HOVER_TICK: Duration = Duration::from_millis(12);

/// Longer than the typeahead's accumulation window.
const TYPEAHEAD_GAP: Duration = Duration::from_millis(1200);

/// The run can't hang: the process dies after this.
const DEADLINE: Duration = Duration::from_secs(150);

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
    window: WindowHandle<Gallery>,
    cx: AsyncApp,
    /// The platform window the messages go to (Windows), else 0.
    #[cfg_attr(not(windows), allow(dead_code))]
    hwnd: isize,
    /// Physical pixels per logical pixel, for the messages' coordinates.
    scale: f32,
    ok: usize,
    skipped: usize,
    failed: usize,
}

impl Checker {
    async fn tick(&self) {
        self.cx.background_executor().timer(TICK).await;
    }

    /// Posts a message to the gallery's window. The platform handles it
    /// on the main thread before the next tick's continuation runs.
    #[cfg(windows)]
    fn post(&mut self, msg: u32, wparam: usize, lparam: isize) -> Result<(), Failure> {
        if self.hwnd == 0 {
            return Err(Failure::Skip("the gallery window wasn't found by its title".to_string()));
        }
        if win::post(self.hwnd, msg, wparam, lparam) { Ok(()) } else { fail!("PostMessageW failed") }
    }

    #[cfg(not(windows))]
    fn post(&mut self, _msg: u32, _wparam: usize, _lparam: isize) -> Result<(), Failure> {
        Err(Failure::Skip(NO_MESSAGES.to_string()))
    }

    /// A point in the window as a mouse message's lparam: client
    /// coordinates in physical pixels, y in the high word.
    fn mouse_lparam(&self, at: Point<Pixels>) -> isize {
        let x = (f32::from(at.x) * self.scale).round() as i32;
        let y = (f32::from(at.y) * self.scale).round() as i32;
        (((y as u32) << 16) | (x as u32 & 0xffff)) as i32 as isize
    }

    /// Reads or changes the gallery. Events are never dispatched from
    /// here: a key the gallery itself handles would re-enter it.
    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>) -> R,
    ) -> Result<R, Failure> {
        self.window.update(&mut self.cx, f).map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
    }

    /// Reads an entity.
    fn read<T: 'static, R>(&mut self, entity: &Entity<T>, f: impl FnOnce(&T, &App) -> R) -> Result<R, Failure> {
        let entity = entity.clone();
        self.with(move |_, _, cx| f(entity.read(cx), cx))
    }

    /// Dispatches an event through the window, holding no entity.
    fn dispatch(&mut self, f: impl FnOnce(&mut Window, &mut App)) -> Result<(), Failure> {
        self.cx
            .update_window(self.window.into(), |_, window, cx| f(window, cx))
            .map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
    }

    /// A key press, through gpui's own key dispatch (bindings, key
    /// listeners, then the input handler for a character), then a frame.
    async fn key(&mut self, key: &str) -> Result<(), Failure> {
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
    async fn key_up(&mut self, key: &str) -> Result<bool, Failure> {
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
    async fn press(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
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
    async fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<(), Failure> {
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
    async fn hover(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
        let lparam = self.mouse_lparam(at);
        #[cfg(windows)]
        self.post(win::WM_MOUSEMOVE, 0, lparam)?;
        #[cfg(not(windows))]
        self.post(0, 0, lparam)?;
        self.cx.background_executor().timer(HOVER_TICK).await;
        Ok(())
    }

    /// `button` goes down at `at` (and stays down), then a frame.
    async fn button_down(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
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
    async fn button_move(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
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
    async fn button_up(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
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
    async fn focus(&mut self, name: &str) -> Result<(), Failure> {
        self.with(|gallery, window, cx| window.focus(&gallery.handle(name), cx))?;
        self.tick().await;
        Ok(())
    }

    async fn focus_handle(&mut self, handle: &FocusHandle) -> Result<(), Failure> {
        let handle = handle.clone();
        self.with(move |_, window, cx| window.focus(&handle, cx))?;
        self.tick().await;
        Ok(())
    }

    fn focused(&mut self, handle: &FocusHandle) -> Result<bool, Failure> {
        let handle = handle.clone();
        self.with(move |_, window, _| handle.is_focused(window))
    }

    fn focused_name(&mut self, name: &str) -> Result<bool, Failure> {
        let name = name.to_string();
        self.with(move |gallery, window, _| gallery.handle(&name).is_focused(window))
    }

    fn layers(&mut self) -> Result<usize, Failure> {
        self.with(|_, window, cx| layer::stack(window, cx).map_or(0, |stack| stack.len()))
    }

    fn modality(&mut self) -> Result<Modality, Failure> {
        self.with(|_, window, cx| modality(window, cx))
    }

    fn clicks(&mut self, name: &str) -> Result<usize, Failure> {
        let name = name.to_string();
        self.with(move |gallery, _, _| gallery.clicks(&name))
    }

    fn recorded(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
        let key = name.to_string();
        self.with(move |gallery, _, _| gallery.recorded(&key))?
            .ok_or_else(|| Failure::Fail(format!("no painted bounds recorded for {name:?}")))
    }

    /// The bounds of the control called `name` once it is in view: the
    /// gallery is taller than the window, so a control below the fold
    /// is scrolled to first. A press needs the control on screen; a
    /// press below the window would hit nothing and pass for nothing.
    async fn reveal(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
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
    async fn pixel(&mut self, at: Point<Pixels>) -> Result<[u8; 3], Failure> {
        Ok(self.pixels(&[at]).await?[0])
    }

    /// The colours at each of `points`, from one rendering of the window.
    #[cfg(windows)]
    async fn pixels(&mut self, points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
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
    async fn pixels(&mut self, _points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
        Err(Failure::Skip(NO_PIXELS.to_string()))
    }

    fn viewport(&mut self) -> Result<gpui::Size<Pixels>, Failure> {
        self.with(|_, window, _| window.viewport_size())
    }

    fn handle(&mut self, name: &str) -> Result<FocusHandle, Failure> {
        let name = name.to_string();
        self.with(move |gallery, _, _| gallery.handle(&name))
    }

    /// Finds a point on the row of option `target` in `select`'s open
    /// menu by moving the pointer down the menu (and up above the
    /// trigger, for a flipped menu) until the highlight lands on it.
    /// The highlight is first moved off the target with the keys, so
    /// only the pointer can bring it there.
    async fn option_row(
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
    async fn reset(&mut self) -> Result<(), Failure> {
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

    async fn run_check(&mut self, name: &str, check: Check) {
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

use brindle_ui::Select;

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

fn center(bounds: Bounds<Pixels>) -> Point<Pixels> {
    bounds.center()
}

/// A point on the backdrop above the centred dialog.
fn backdrop_point(viewport: gpui::Size<Pixels>) -> Point<Pixels> {
    point(viewport.width / 2., px(24.))
}

// ---- tokens and controls ----

async fn theme_switch(c: &mut Checker) -> Check {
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

use brindle_ui::Tokens;
use crate::Phase;

/// The theme scope section's probes: inside the scope every phase reads
/// the scope's set, beside and after it the window's, and no scope is
/// left set once the frame is drawn.
async fn theme_scope_phases(c: &mut Checker) -> Check {
    c.tick().await;
    let (window, left, readings) =
        c.with(|gallery, _, cx| (cx.window_theme(), cx.scoped_theme(), gallery.scope_readings.borrow().clone()))?;
    ensure!(left.is_none(), "a scope's set was left active after the frame: {left:?}");
    let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
    for (name, bg) in [("unscoped", window.background), ("scoped", scoped.background), ("after", window.background)] {
        let expected = vec![(Phase::Layout, bg), (Phase::Prepaint, bg), (Phase::Paint, bg)];
        let read = readings.get(name).cloned().unwrap_or_default();
        ensure!(read == expected, "the {name} probe read {read:?}, not {expected:?}");
    }
    Ok(())
}

/// The spec's "Menu with a token set": the context menu opened with the
/// other neutral set is drawn on that set's popover surface, and opened
/// without one on the window's.
async fn theme_scope_menu(c: &mut Checker) -> Check {
    let check = theme_scope_menu_open(c).await;
    // Closed whatever the outcome (a skipped pixel read leaves it open).
    c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
    c.tick().await;
    check
}

async fn theme_scope_menu_open(c: &mut Checker) -> Check {
    let window = c.with(|_, _, cx| cx.window_theme())?;
    let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
    let at = point(px(200.), px(40.));
    for (tokens, surface) in [(Some(scoped), scoped.popover), (None, window.popover)] {
        c.with(move |gallery, window, cx| gallery.open_context_menu_in(at, tokens, window, cx))?;
        c.tick().await;
        c.tick().await;
        let set = c.with(|gallery, _, cx| gallery.context_menu.read(cx).token_set().copied())?;
        ensure!(set == tokens, "the context menu holds {set:?}, not {tokens:?}");
        let bounds = menu_bounds(c, Which::Context)?;
        // Inside the border, in the padding beside the first item.
        let sample = point(bounds.left() + px(2.5), bounds.top() + px(8.));
        let shown = c.pixel(sample).await?;
        let expected = over(surface, surface);
        ensure!(near(shown, expected), "the menu's surface at {sample:?} is {shown:?}, not {expected:?}");
        c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
        c.tick().await;
    }
    Ok(())
}

async fn button_mouse_click(c: &mut Checker) -> Check {
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    let after = c.clicks("behind")?;
    ensure!(after == before + 1, "a press and release ran the click {} times", after - before);
    ensure!(c.focused_name("behind")?, "the clicked button isn't focused");
    ensure!(c.modality()? == Modality::Pointer, "a pointer press left the modality on the keyboard (a ring would show)");
    Ok(())
}

async fn button_space_activates_once(c: &mut Checker) -> Check {
    // A pointer press first, so the key has a modality to change.
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
    let name = Gallery::button_name(ButtonVariant::Default, ButtonSize::Default);
    c.focus(&name).await?;
    let before = c.clicks(&name)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.clicks(&name)?;
    ensure!(after == before + 1, "space ran the action {} times", after - before);
    ensure!(c.modality()? == Modality::Keyboard, "space on a button didn't count as keyboard input (no ring would show)");
    c.key("enter").await?;
    c.key_up("enter").await?;
    let after_enter = c.clicks(&name)?;
    ensure!(after_enter == after + 1, "enter ran the action {} times", after_enter - after);
    Ok(())
}

/// Space on a select's trigger and in its menu goes through the
/// select's own key handling, which must count as keyboard input too.
async fn select_space_keyboard_modality(c: &mut Checker) -> Check {
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    let shell = shell_focused(c).await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(is_open(c, &shell)?, "space didn't open the menu");
    ensure!(c.modality()? == Modality::Keyboard, "space on the trigger didn't count as keyboard input");
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    ensure!(c.modality()? == Modality::Pointer, "the outside press didn't set the pointer modality");
    c.key("down").await?;
    c.press(at).await?;
    // Opened by key, closed by the pointer; now a pick by space.
    c.key("space").await?;
    c.key_up("space").await?;
    c.key("down").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!is_open(c, &shell)?, "space in the menu didn't pick");
    ensure!(selected(c, &shell)? == Some(1), "space didn't pick fish");
    ensure!(c.modality()? == Modality::Keyboard, "a pick by space didn't count as keyboard input");
    Ok(())
}

use brindle_ui::{ButtonSize, ButtonVariant};

async fn button_disabled_inert(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("disabled").await?);
    c.press(at).await?;
    ensure!(c.clicks("disabled")? == 0, "a disabled button ran its action");
    ensure!(c.focused_name("behind")?, "pressing a disabled button moved focus");
    Ok(())
}

/// The icon-only sizes paint as shadcn's `size-9`, `size-8` and `size-6`
/// squares: 2.25, 2 and 1.5 rem.
async fn icon_button_sizes(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    for (size, rems) in [(ButtonSize::Icon, 2.25), (ButtonSize::IconSm, 2.), (ButtonSize::IconXs, 1.5)] {
        let bounds = c.reveal(&format!("size:{size:?}")).await?;
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let side = rems * rem;
        ensure!(
            (width - side).abs() < 0.5 && (height - side).abs() < 0.5,
            "{size:?} paints {width}x{height}, not {side}x{side} ({rems}rem)"
        );
    }
    Ok(())
}

async fn focus_visible(c: &mut Checker) -> Check {
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(c.modality()? == Modality::Pointer, "a press didn't set the pointer modality");
    c.key("tab").await?;
    ensure!(c.modality()? == Modality::Keyboard, "a key didn't set the keyboard modality");
    // Tab moved on, to the control after the pressed button.
    let shell = c.with(|gallery, _, cx| gallery.shell.focus_handle(cx))?;
    ensure!(c.focused(&shell)?, "Tab after pressing a button didn't move focus to the next control");
    Ok(())
}

/// Tab from nothing focused reaches the first control and goes on;
/// shift-Tab goes back and wraps from the first to the last. Without a
/// focus scope over the gallery Tab moved nothing, so no control could
/// show a ring for it.
async fn tab_moves_focus(c: &mut Checker) -> Check {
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
const RING_CONTROLS: [(&str, &str); 6] = [
    ("theme", "a switch"),
    ("open-dialog", "a button"),
    ("command-popover", "a popover trigger"),
    ("shell", "a select trigger"),
    ("name-input", "an input"),
    ("checkbox", "a checkbox"),
];

/// `fg` drawn over `bg`, as 8-bit RGB.
fn over(fg: gpui::Hsla, bg: gpui::Hsla) -> [u8; 3] {
    let (fg, bg): (gpui::Rgba, gpui::Rgba) = (fg.into(), bg.into());
    let mix = |f: f32, b: f32| ((f * fg.a + b * (1. - fg.a)) * 255.).round() as u8;
    [mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b)]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
}

/// Tab to each kind of control and read the window just outside its top
/// edge: the ring's colour while it has focus, the background once Tab
/// moves on. A ring the platform's renderer doesn't draw (as a box
/// shadow with no blur wasn't, on Windows) fails here, where reading
/// the modality alone passed.
async fn ring_paints(c: &mut Checker) -> Check {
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

async fn input_frame_press(c: &mut Checker) -> Check {
    let frame = c.reveal("name-input").await?;
    let input_focused =
        |c: &mut Checker| c.with(|gallery, window, cx| gallery.name.read(cx).focus_handle(cx).is_focused(window));
    // On the text input itself first.
    c.press(frame.center()).await?;
    if !input_focused(c)? {
        let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
        fail!("a press on the text input at {:?} in {frame:?} didn't focus it (focused: {focused:?})", frame.center());
    }
    c.with(|_, window, cx| window.blur(cx))?;
    c.tick().await;
    // Then in the frame's right padding, past the text input.
    let at = point(frame.right() - px(6.), frame.center().y);
    c.press(at).await?;
    if !input_focused(c)? {
        let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
        fail!("a press in the frame's padding at {at:?} in {frame:?} didn't focus the text input (focused: {focused:?})");
    }
    c.key("a").await?;
    let text = c.with(|gallery, _, cx| gallery.name.read(cx).text().to_string())?;
    ensure!(text == "a", "typing after the press gave {text:?}");
    c.with(|gallery, _, cx| gallery.name.update(cx, |input, cx| input.set_text("", cx)))?;
    Ok(())
}

async fn checkbox_space(c: &mut Checker) -> Check {
    c.focus("checkbox").await?;
    let before = c.with(|gallery, _, _| gallery.checked)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(after == !before, "space didn't ask the owner to flip the checkbox");
    c.key("enter").await?;
    c.key_up("enter").await?;
    let after_enter = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(after_enter == after, "enter toggled the checkbox");
    c.key("space").await?;
    c.key_up("space").await?;
    let back = c.with(|gallery, _, _| gallery.checked)?;
    ensure!(back == before, "space again didn't flip it back");
    Ok(())
}

async fn switch_space_and_enter(c: &mut Checker) -> Check {
    c.focus("switch").await?;
    let before = c.with(|gallery, _, _| gallery.switched)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.with(|gallery, _, _| gallery.switched)?;
    ensure!(after == !before, "space didn't ask the owner to flip the switch");
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "space again didn't flip it back");
    // Enter too, as Radix's switch (a plain button) takes it, unlike a
    // checkbox.
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == !before, "enter didn't ask the owner to flip the switch");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "enter again didn't flip it back (or flipped twice)");
    Ok(())
}

async fn label_click_runs_the_switch(c: &mut Checker) -> Check {
    let before = c.with(|gallery, _, _| gallery.airplane)?;
    let at = center(c.reveal("airplane-label").await?);
    c.press(at).await?;
    ensure!(c.with(|gallery, _, _| gallery.airplane)? == !before, "a press on the label didn't run the switch's toggle");
    ensure!(c.focused_name("airplane")?, "a press on the label didn't focus its switch");
    c.press(at).await?;
    ensure!(c.with(|gallery, _, _| gallery.airplane)? == before, "a second press on the label didn't flip it back");
    Ok(())
}

async fn checkbox_disabled(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("checkbox-off").await?);
    c.press(at).await?;
    ensure!(c.clicks("checkbox-off")? == 0, "a disabled checkbox asked for a change");
    ensure!(c.focused_name("behind")?, "pressing a disabled checkbox moved focus");
    Ok(())
}

// ---- toggle and tooltip ----

fn pressed(c: &mut Checker, name: &str) -> Result<bool, Failure> {
    let name = name.to_string();
    c.with(move |gallery, _, _| gallery.is_pressed(&name))
}

/// Space and enter on a focused toggle each ask the owner to flip it
/// (Radix's toggle is a button), once per key, as keyboard input.
async fn toggle_space_and_enter(c: &mut Checker) -> Check {
    c.focus("toggle").await?;
    let before = pressed(c, "toggle")?;
    let asked = c.clicks("toggle")?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(pressed(c, "toggle")? == !before, "space didn't ask the owner to flip the toggle");
    ensure!(c.modality()? == Modality::Keyboard, "space on a toggle didn't count as keyboard input");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(pressed(c, "toggle")? == before, "enter didn't flip it back (or flipped it twice)");
    let asked = c.clicks("toggle")? - asked;
    ensure!(asked == 2, "two keys asked {asked} times");
    Ok(())
}

/// A click flips the toggle and focuses it as a pointer does. A click on
/// a toggle without a focus handle flips it and leaves focus where it
/// was, not on the gallery around it.
async fn toggle_click(c: &mut Checker) -> Check {
    let at = center(c.reveal("toggle").await?);
    let before = pressed(c, "toggle")?;
    c.press(at).await?;
    ensure!(pressed(c, "toggle")? == !before, "a click didn't flip the toggle");
    ensure!(c.focused_name("toggle")?, "the clicked toggle isn't focused");
    ensure!(c.modality()? == Modality::Pointer, "a click left the keyboard modality (a ring would show)");
    let name = format!("toggle:{:?}:{:?}", ToggleVariant::Outline, ToggleSize::Sm);
    let at = center(c.reveal(&name).await?);
    let before = pressed(c, &name)?;
    c.press(at).await?;
    ensure!(pressed(c, &name)? == !before, "a click didn't flip the toggle without a focus handle");
    ensure!(c.focused_name("toggle")?, "a press on a toggle without a focus handle moved focus");
    Ok(())
}

/// A disabled toggle tracks no focus and has no key handler: space with
/// its handle focused asks nothing.
async fn toggle_disabled_keys(c: &mut Checker) -> Check {
    c.focus("toggle-off").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change from a key");
    Ok(())
}

async fn toggle_disabled_press(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("toggle-off").await?);
    c.press(at).await?;
    ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change");
    ensure!(c.focused_name("behind")?, "pressing a disabled toggle moved focus");
    Ok(())
}

/// Longer than gpui's 500 ms hover delay.
const TOOLTIP_WAIT: Duration = Duration::from_millis(800);

/// Where a tooltip shown for a pointer at `at` is sure to paint its
/// background: gpui places it 1px below and right of the pointer, and
/// this is inside its padding.
fn tooltip_point(at: Point<Pixels>) -> Point<Pixels> {
    point(at.x + px(6.), at.y + px(4.))
}

/// The tooltip's background as the window shows it.
fn tooltip_colour(c: &mut Checker) -> Result<[u8; 3], Failure> {
    c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        over(brindle_ui::tooltip_style(t).background, t.background)
    })
}

/// Rests the pointer at `at` past the hover delay.
async fn rest(c: &mut Checker, at: Point<Pixels>) -> Result<(), Failure> {
    c.hover(at).await?;
    c.cx.background_executor().timer(TOOLTIP_WAIT).await;
    c.tick().await;
    Ok(())
}

/// Moves the pointer to blank space, so no tooltip stays up for the
/// next check's samples.
async fn pointer_away(c: &mut Checker) -> Result<(), Failure> {
    let viewport = c.viewport()?;
    c.hover(point(viewport.width - px(40.), viewport.height / 2.)).await?;
    c.tick().await;
    Ok(())
}

/// [`pointer_away`] after a tooltip check, whatever its result; the
/// check's own failure or skip wins over the move's.
async fn pointer_away_after(c: &mut Checker, check: Check) -> Check {
    let away = pointer_away(c).await;
    check.and(away)
}

async fn tooltip_hover_and_press(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-new").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour {tooltip:?} shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the button showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    let clicks = c.clicks("tip-new")?;
    c.press(at).await?;
    ensure!(c.clicks("tip-new")? == clicks + 1, "the press under the tooltip didn't click the button");
    let after = c.pixel(sample).await?;
    ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
    Ok(())
}

/// The trigger asks the owner for the toggled state on space and on
/// enter, and the owner's state is what the sidebar draws.
async fn sidebar_trigger_toggles(c: &mut Checker) -> Check {
    ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "the sidebar doesn't start open");
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-trigger").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar.open)?, "space on the trigger didn't ask to collapse the sidebar");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "enter on the trigger didn't ask to open it again");
    Ok(())
}

/// Tab walks the menu's buttons and the action beside the first, and
/// activates none; the arrow keys do nothing on a button.
async fn sidebar_tab_walks_the_menu(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-item-a").await?;
    for next in ["sidebar-item-a-action", "sidebar-item-b", "sidebar-item-sub"] {
        c.key("tab").await?;
        ensure!(c.focused_name(next)?, "Tab didn't reach {next}");
    }
    c.key("down").await?;
    ensure!(c.focused_name("sidebar-item-sub")?, "down moved focus off a menu button");
    for name in ["sidebar-item-a", "sidebar-item-a-action", "sidebar-item-b"] {
        ensure!(c.clicks(name)? == 0, "tabbing activated {name}");
    }
    c.key("shift-tab").await?;
    ensure!(c.focused_name("sidebar-item-b")?, "shift-Tab didn't go back to the second item");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.clicks("sidebar-item-b")? == 1, "enter on a menu button didn't activate it once");
    Ok(())
}

/// Enter and space on the group's label and on the settings menu
/// button ask their collapsibles to open and close, and the stops
/// follow what the owner shows.
async fn sidebar_collapsibles_open_by_keyboard(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-group-label").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar_group_open)?, "enter on the group label didn't open its group");
    c.key("tab").await?;
    ensure!(c.focused_name("sidebar-project")?, "Tab didn't reach the opened group's first item");
    c.focus("sidebar-group-label").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar_group_open)?, "space on the group label didn't close its group");
    c.focus("sidebar-item-sub").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "enter on the menu button didn't open its sub-menu");
    c.key("tab").await?;
    ensure!(c.focused_name("sidebar-sub-a")?, "Tab didn't reach the opened sub-menu's first link");
    c.focus("sidebar-item-sub").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "space on the menu button didn't close its sub-menu");
    Ok(())
}

/// Resting on the expanded sidebar's rail shows the `Toggle Sidebar`
/// tooltip (drawn, so read from the window's pixels), and a press under
/// it hides it and still asks to collapse the sidebar.
async fn sidebar_rail_tooltip(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = true;
        cx.notify();
    })?;
    c.tick().await;
    let frame = c.reveal("sidebar-frame").await?;
    // The frame's border, then the sidebar's 16rem: the rail is centred on that edge.
    let at = point(frame.left() + px(1. + 256.), frame.center().y);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the rail showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    c.press(at).await?;
    let collapsed = c.with(|gallery, _, _| !gallery.sidebar.open)?;
    let after = c.pixel(sample).await?;
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = true;
        cx.notify();
    })?;
    ensure!(collapsed, "the press under the tooltip didn't ask to collapse the sidebar");
    ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
    Ok(())
}

/// Collapsed to icons, resting on a menu button shows its tooltip
/// (drawn, so read from the window's pixels).
async fn sidebar_icon_tooltip(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = false;
        cx.notify();
    })?;
    c.tick().await;
    let frame = c.reveal("sidebar-frame").await?;
    // The frame's border, the group's padding, then the middle of the
    // first 2rem button (the label and the action are hidden collapsed).
    let at = point(frame.left() + px(1. + 8. + 16.), frame.top() + px(1. + 8. + 16.));
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the icon button showed {shown:?}, not the tooltip {tooltip:?}");
    Ok(())
}

async fn tooltip_escape(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-find").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the button showed {shown:?}, not the tooltip {tooltip:?}");
    c.key("escape").await?;
    let after = c.pixel(sample).await?;
    ensure!(!near(after, tooltip), "the tooltip stayed up after Escape ({after:?})");
    Ok(())
}

async fn tooltip_disabled(c: &mut Checker) -> Check {
    let at = center(c.reveal("tip-disabled").await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(!near(shown, tooltip), "a disabled button showed a tooltip ({shown:?})");
    Ok(())
}

use brindle_ui::{ToggleSize, ToggleVariant};

// ---- dialog ----

/// Opens the demo dialog from its button with the keyboard and returns
/// the view.
async fn open_dialog(c: &mut Checker, stubborn: bool) -> Result<Entity<super::DemoDialog>, Failure> {
    let opener = if stubborn { "open-stubborn" } else { "open-dialog" };
    c.focus(opener).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let view = c.with(|gallery, _, _| gallery.dialog.view().cloned())?;
    let Some(view) = view else { fail!("enter on {opener} didn't open the dialog") };
    ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
    Ok(view)
}

async fn dialog_opens_focusing_input(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let name = c.read(&dialog, |dialog, _| dialog.name.clone())?;
    let input = c.read(&name, |input, cx| input.focus_handle(cx))?;
    ensure!(c.focused(&input)?, "the dialog's input isn't focused on open");
    c.key("a").await?;
    c.key("b").await?;
    let text = c.with(move |_, _, cx| name.read(cx).text().to_string())?;
    ensure!(text == "ab", "typing into the opened dialog gave {text:?}");
    Ok(())
}

async fn dialog_tab_cycles(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let stops = c.with({
        let dialog = dialog.clone();
        move |_, _, cx| {
            let d = dialog.read(cx);
            vec![
                ("name", d.name.focus_handle(cx)),
                ("shell", d.shell.focus_handle(cx)),
                ("cancel", d.cancel.clone()),
                ("save", d.save.clone()),
                ("close", d.close.clone()),
            ]
        }
    })?;
    ensure!(c.focused(&stops[0].1)?, "focus doesn't start on the input");
    for (ix, (name, handle)) in stops.iter().enumerate().skip(1) {
        c.key("tab").await?;
        ensure!(c.focused(handle)?, "tab {ix} didn't reach {name}");
    }
    c.key("tab").await?;
    ensure!(c.focused(&stops[0].1)?, "tab from the last stop didn't wrap to the input");
    c.key("shift-tab").await?;
    ensure!(c.focused(&stops[4].1)?, "shift-tab from the first stop didn't wrap to the close button");
    c.key("shift-tab").await?;
    ensure!(c.focused(&stops[3].1)?, "shift-tab didn't move back to save");
    ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring)");
    Ok(())
}

async fn dialog_escape_returns_focus(c: &mut Checker) -> Check {
    open_dialog(c, false).await?;
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape didn't close the dialog");
    ensure!(c.layers()? == 0, "a layer is still open");
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
    Ok(())
}

async fn dialog_backdrop_returns_focus(c: &mut Checker) -> Check {
    open_dialog(c, false).await?;
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a backdrop press didn't close the dialog");
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
    Ok(())
}

async fn dialog_blocks_press_beneath(c: &mut Checker) -> Check {
    let behind = c.recorded("behind")?;
    let before = c.clicks("behind")?;
    let dialog = open_dialog(c, true).await?;
    c.press(center(behind)).await?;
    ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
    let (open, requests) = c.with({
        let dialog = dialog.clone();
        move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).dismiss_requests)
    })?;
    ensure!(open, "the stubborn dialog closed on a backdrop press");
    ensure!(requests == 1, "the dialog was asked to dismiss {requests} times, not once");
    Ok(())
}

/// Opens the sticky dialog (its slot ignores backdrop presses) from its
/// button with the keyboard and returns the view.
async fn open_sticky(c: &mut Checker) -> Result<Entity<super::DemoDialog>, Failure> {
    c.focus("open-sticky").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let view = c.with(|gallery, _, _| gallery.sticky_dialog.view().cloned())?;
    let Some(view) = view else { fail!("enter on open-sticky didn't open the dialog") };
    ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
    Ok(view)
}

async fn sticky_backdrop_press_keeps_it_open(c: &mut Checker) -> Check {
    let behind = c.recorded("behind")?;
    let before = c.clicks("behind")?;
    open_sticky(c).await?;
    let focus = c.with(|_, window, cx| window.focused(cx))?;
    ensure!(focus.is_some(), "nothing has focus in the open dialog");
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "a backdrop press closed the dialog");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    // Focus stays where it was.
    ensure!(c.with(|_, window, cx| window.focused(cx))? == focus, "the backdrop press moved focus");
    // The backdrop still blocks the pointer.
    c.press(center(behind)).await?;
    ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed");
    Ok(())
}

async fn sticky_escape_still_closes(c: &mut Checker) -> Check {
    open_sticky(c).await?;
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "escape didn't close the dialog");
    ensure!(c.layers()? == 0, "a layer is still open");
    ensure!(c.focused_name("open-sticky")?, "focus didn't return to the opener");
    Ok(())
}

async fn sticky_menu_outside_press_closes_menu_only(c: &mut Checker) -> Check {
    let dialog = open_sticky(c).await?;
    let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
    let Some(trigger) = bounds else { fail!("the dialog's select recorded no painted bounds") };
    c.key("tab").await?;
    c.key("down").await?;
    ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
    // The dialog's own body, in the name row above the select.
    let in_body = Point { x: trigger.origin.x + px(8.), y: trigger.origin.y - px(30.) };
    c.press(in_body).await?;
    ensure!(!is_open(c, &shell)?, "the press in the dialog's body didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed with the menu");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    Ok(())
}

async fn dialog_stubborn(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, true).await?;
    c.key("escape").await?;
    let (open, warned) = c.with({
        let dialog = dialog.clone();
        move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).warned)
    })?;
    ensure!(open, "escape closed a dialog that handles Dismiss itself");
    ensure!(warned, "the dialog didn't show its warning");
    // Discard is now a stop; it closes the dialog.
    let discard = c.with({
        let dialog = dialog.clone();
        move |_, _, cx| dialog.read(cx).discard.clone()
    })?;
    c.focus_handle(&discard).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "Discard didn't close the dialog");
    ensure!(c.focused_name("open-stubborn")?, "focus didn't return to the opener");
    Ok(())
}

// ---- select ----

/// Focuses the gallery's shell select, with `bash` selected.
async fn shell_focused(c: &mut Checker) -> Result<Entity<Select>, Failure> {
    let shell = c.with(|gallery, _, cx| {
        gallery.shell.update(cx, |select, cx| select.set_selected(Some(0), cx));
        gallery.shell.clone()
    })?;
    let handle = trigger_handle(c, &shell)?;
    c.focus_handle(&handle).await?;
    Ok(shell)
}

fn trigger_handle(c: &mut Checker, select: &Entity<Select>) -> Result<FocusHandle, Failure> {
    c.read(select, |select, cx| select.focus_handle(cx))
}

fn highlighted(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).highlighted(cx))
}

fn selected(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).selected())
}

fn is_open(c: &mut Checker, select: &Entity<Select>) -> Result<bool, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).is_open())
}

fn changes(c: &mut Checker) -> Result<Vec<usize>, Failure> {
    c.with(|gallery, _, _| gallery.shell_changes.clone())
}

async fn select_opens_on_down(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu");
    ensure!(c.layers()? == 1, "the menu isn't a layer");
    ensure!(highlighted(c, &shell)? == Some(0), "the selection (bash) isn't highlighted");
    Ok(())
}

/// The closed trigger's key table, as in Radix: enter, space, up and
/// down open the menu on the selected option; left, right, home and end
/// do nothing (no menu, no change, focus stays on the trigger). The
/// selection is fish, so "on the selected option" isn't the first one.
async fn select_closed_trigger_keys(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.with(|gallery, _, cx| gallery.shell.update(cx, |select, cx| select.set_selected(Some(1), cx)))?;
    let trigger = trigger_handle(c, &shell)?;
    let before = changes(c)?;
    for (key, opens) in [
        ("enter", true),
        ("space", true),
        ("up", true),
        ("down", true),
        ("left", false),
        ("right", false),
        ("home", false),
        ("end", false),
    ] {
        c.focus_handle(&trigger).await?;
        c.key(key).await?;
        let open = is_open(c, &shell)?;
        ensure!(open == opens, "{key}: the menu is {}", if open { "open" } else { "closed" });
        if opens {
            let highlight = highlighted(c, &shell)?;
            ensure!(highlight == Some(1), "{key}: the menu highlights {highlight:?}, not the selection (fish)");
            c.key("escape").await?;
            ensure!(!is_open(c, &shell)?, "escape after {key} didn't close the menu");
        } else {
            ensure!(c.focused(&trigger)?, "{key} moved focus off the trigger");
        }
        ensure!(selected(c, &shell)? == Some(1), "{key} changed the selection");
        ensure!(changes(c)? == before, "{key}: the owner heard {:?}", &changes(c)?[before.len()..]);
    }
    Ok(())
}

/// Radix's pointer: the trigger opens on the press, and a release that
/// didn't move (over the trigger) leaves the menu open on the selection.
/// A second press, on the trigger the menu's layer now covers, is an
/// outside press: it closes the menu and doesn't reopen it.
async fn select_press_opens_and_release_on_trigger_stays(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    let at = center(c.recorded("shell")?);
    c.press(at).await?;
    ensure!(is_open(c, &shell)?, "a press and release on the trigger didn't leave the menu open");
    ensure!(highlighted(c, &shell)? == Some(0), "the menu doesn't highlight the selection (bash)");
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "a press on the trigger of an open menu didn't close it");
    ensure!(c.layers()? == 0, "{} layers open after the second press", c.layers()?);
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the presses changed the selection");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}

/// One gesture: press on the trigger, drag onto foot, release. The
/// row is found first with the menu opened by key, since a search by
/// hovering would need the button up.
async fn select_press_drag_release_picks(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    let trigger = c.recorded("shell")?;
    c.key("down").await?;
    let row = c.option_row(&shell, trigger, 2).await?;
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu opened to find the row");
    c.drag(center(trigger), row).await?;
    ensure!(!is_open(c, &shell)?, "the release over foot didn't close the menu");
    ensure!(selected(c, &shell)? == Some(2), "the gesture didn't pick foot");
    let changes = changes(c)?;
    ensure!(changes[before..] == [2], "the owner heard {:?}", &changes[before..]);
    let handle = trigger_handle(c, &shell)?;
    ensure!(c.focused(&handle)?, "focus didn't return to the trigger");
    Ok(())
}

/// The gesture dragged off the menu onto a button and released there:
/// the menu closes without a change, and the button isn't clicked. As
/// in Radix, the same goes for a release over the trigger itself once
/// the pointer moved more than 10px.
async fn select_drag_off_and_release_closes(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    let clicks = c.clicks("behind")?;
    let bounds = c.recorded("shell")?;
    let behind = center(c.recorded("behind")?);
    c.drag(center(bounds), behind).await?;
    ensure!(!is_open(c, &shell)?, "the release away from the menu didn't close it");
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
    ensure!(c.clicks("behind")? == clicks, "the release clicked the button under it");
    // Along the trigger, well past 10px, and released on it.
    let y = bounds.center().y;
    let (from, to) = (point(bounds.left() + px(8.), y), point(bounds.right() - px(8.), y));
    ensure!(to.x - from.x > px(20.), "the trigger is too narrow to drag along");
    c.drag(from, to).await?;
    ensure!(!is_open(c, &shell)?, "a dragged release over the trigger didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
    Ok(())
}

/// While the menu is open its layer blocks the pointer outside it: a
/// press on a button only closes the menu (Radix's
/// `disableOutsidePointerEvents`).
async fn select_outside_press_reaches_nothing(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu");
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
    ensure!(c.clicks("behind")? == before, "the outside press clicked the button beneath");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    ensure!(!c.focused_name("behind")?, "the button beneath took focus");
    Ok(())
}

async fn select_nav_skips_disabled(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    // bash, fish, foot, zsh (disabled), nu
    for (key, expected) in [("down", 1), ("down", 2), ("down", 4), ("down", 4), ("home", 0), ("end", 4), ("up", 2)] {
        c.key(key).await?;
        let highlight = highlighted(c, &shell)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    Ok(())
}

async fn select_enter_picks(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    c.key("down").await?;
    c.key("down").await?;
    ensure!(highlighted(c, &shell)? == Some(1), "down didn't highlight fish");
    c.key("enter").await?;
    ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
    ensure!(selected(c, &shell)? == Some(1), "fish isn't selected");
    let changes = changes(c)?;
    ensure!(changes.len() == before + 1 && changes.last() == Some(&1), "the owner heard {:?}", &changes[before..]);
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "the trigger isn't focused after the pick");
    Ok(())
}

async fn select_enter_keyup(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
    if !c.key_up("enter").await? {
        return Err(Failure::Skip(NO_KEY_UP.to_string()));
    }
    ensure!(!is_open(c, &shell)?, "the enter key-up reopened the menu through a keyboard click");
    ensure!(c.layers()? == 0, "a layer is open after the key-up");
    Ok(())
}

async fn select_rechoose_same(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    c.key("down").await?;
    let trigger = c.recorded("shell")?;
    let at = c.option_row(&shell, trigger, 0).await?;
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "clicking the selected option didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0), "the selection changed");
    ensure!(changes(c)? == before, "the owner was told of a change");
    Ok(())
}

async fn select_escape(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    c.key("down").await?;
    c.key("down").await?;
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0), "escape changed the selection");
    ensure!(changes(c)? == before, "the owner was told of a change");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "the trigger isn't focused after escape");
    Ok(())
}

async fn select_typeahead_open(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    c.key("f").await?;
    ensure!(highlighted(c, &shell)? == Some(1), "f didn't highlight fish");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("f").await?;
    ensure!(highlighted(c, &shell)? == Some(2), "f again, later, didn't cycle to foot");
    c.key("escape").await?;
    Ok(())
}

async fn select_typeahead_closed(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    c.key("f").await?;
    ensure!(!is_open(c, &shell)?, "typing opened the menu");
    ensure!(selected(c, &shell)? == Some(1), "f didn't select fish");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("f").await?;
    ensure!(selected(c, &shell)? == Some(2), "f again, later, didn't select foot");
    let changes = changes(c)?;
    ensure!(changes[before..] == [1, 2], "the owner heard {:?}", &changes[before..]);
    Ok(())
}

async fn select_in_dialog_escape(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
    c.key("tab").await?;
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "tab didn't reach the dialog's select");
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu in the dialog");
    ensure!(c.layers()? == 2, "the menu isn't a second layer ({} open)", c.layers()?);
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape closed the dialog too");
    ensure!(c.layers()? == 1, "the dialog isn't the one layer left");
    ensure!(c.focused(&trigger)?, "focus didn't return to the select's trigger");
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a second escape didn't close the dialog");
    Ok(())
}

async fn select_in_dialog_backdrop(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
    c.key("tab").await?;
    c.key("down").await?;
    ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(!is_open(c, &shell)?, "the backdrop press didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the backdrop press closed the dialog too");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    Ok(())
}

async fn select_in_dialog_option_press(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
    let Some(trigger_bounds) = bounds else { fail!("the dialog's select recorded no painted bounds") };
    c.key("tab").await?;
    c.key("down").await?;
    let trigger = trigger_handle(c, &shell)?;
    let at = c.option_row(&shell, trigger_bounds, 2).await?;
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the press didn't close the menu");
    ensure!(selected(c, &shell)? == Some(2), "foot wasn't chosen");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the dialog closed");
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}

// ---- popover ----

async fn popover_corner(c: &mut Checker, corner: usize) -> Check {
    let name = format!("corner-{corner}");
    c.focus(&name).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "enter on the trigger didn't open the popover ({} layers)", c.layers()?);
    let panel = c.with(move |gallery, _, _| gallery.corners[corner].get())?;
    let Some(panel) = panel else { fail!("the popover's panel recorded no bounds") };
    let trigger = c.recorded(&name)?;
    let viewport = c.viewport()?;
    let margin = px(8.);
    ensure!(
        panel.left() >= margin
            && panel.top() >= margin
            && panel.right() <= viewport.width - margin
            && panel.bottom() <= viewport.height - margin,
        "the panel {panel:?} leaves the window less its margin ({viewport:?})"
    );
    if corner < 2 {
        ensure!(panel.top() >= trigger.bottom(), "a top-edge popover {panel:?} isn't below its trigger {trigger:?}");
    } else {
        ensure!(panel.bottom() <= trigger.top(), "a bottom-edge popover {panel:?} didn't flip above its trigger {trigger:?}");
    }
    ensure!(c.modality()? == Modality::Keyboard, "opening by key didn't keep the keyboard modality");
    c.key("escape").await?;
    ensure!(c.layers()? == 0, "escape didn't close the popover");
    ensure!(c.focused_name(&name)?, "focus didn't return to the trigger");
    Ok(())
}

async fn popover_outside_press(c: &mut Checker) -> Check {
    c.focus("corner-0").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "the popover didn't open");
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(c.layers()? == 0, "an outside press didn't close the popover");
    ensure!(c.clicks("behind")? == before + 1, "the pressed control didn't run its click");
    ensure!(c.focused_name("corner-0")?, "focus didn't return to the trigger (design.md: the restore is unconditional)");
    Ok(())
}

async fn popover_trigger_toggles(c: &mut Checker) -> Check {
    let at = center(c.recorded("corner-1")?);
    c.press(at).await?;
    ensure!(c.layers()? == 1, "a press on the trigger didn't open the popover");
    c.press(at).await?;
    ensure!(c.layers()? == 0, "a press on the trigger didn't close the open popover (or reopened it on release)");
    c.tick().await;
    ensure!(c.layers()? == 0, "the popover reopened after the release");
    c.press(at).await?;
    ensure!(c.layers()? == 1, "a third press didn't open it again");
    Ok(())
}

async fn popover_close_button(c: &mut Checker) -> Check {
    c.focus("corner-2").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "the popover didn't open");
    // The content's first stop, its Close button, has focus.
    let trigger = c.handle("corner-2")?;
    ensure!(!c.focused(&trigger)?, "focus stayed on the trigger instead of moving into the popover");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 0, "enter on the content's Close didn't close the popover, or the key-up reopened it");
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}

// ---- command ----

async fn command_focused(c: &mut Checker) -> Result<Entity<brindle_ui::Command>, Failure> {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    let handle = c.read(&command, |command, cx| command.focus_handle(cx))?;
    c.focus_handle(&handle).await?;
    Ok(command)
}

async fn command_filter(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    let (query, matches, highlighted) = c.with(move |_, _, cx| {
        let command = command.read(cx);
        (command.query(cx), command.rows().matches().to_vec(), command.highlighted())
    })?;
    ensure!(query == "spr", "the filter reads {query:?}");
    ensure!(matches == [2], "the matches are {matches:?}, expected Split Right alone");
    ensure!(highlighted == Some(2), "Split Right isn't highlighted");
    Ok(())
}

async fn command_nothing_matches(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    for key in ["z", "z", "z"] {
        c.key(key).await?;
    }
    let (empty, rows) = c.with(move |_, _, cx| {
        let rows = command.read(cx).rows();
        (rows.is_empty(), rows.rows().len())
    })?;
    ensure!(empty && rows == 0, "nothing should match, but {rows} rows are listed");
    Ok(())
}

async fn command_wraps(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let read = |c: &mut Checker| {
        let command = command.clone();
        c.with(move |_, _, cx| command.read(cx).highlighted())
    };
    ensure!(read(c)? == Some(0), "the first item isn't highlighted at the start");
    // 0 New Tab, 1 Close Tab, 2 Split Right, 3 Split Down, 4 Attach (disabled), 5 Reload Config.
    for (key, expected) in [("down", 1), ("down", 2), ("down", 3), ("down", 5), ("down", 0), ("up", 5), ("ctrl-p", 3), ("ctrl-n", 5)] {
        c.key(key).await?;
        let highlight = read(c)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    Ok(())
}

/// Replaces the inline command list's items, naming the item to keep
/// highlighted by its key (its label), and reads back the filter text
/// and the highlighted item.
fn command_replace(
    c: &mut Checker,
    command: &Entity<brindle_ui::Command>,
    items: &[&str],
    keep: Option<&str>,
) -> Result<(String, Option<usize>), Failure> {
    let groups = vec![brindle_ui::CommandGroup::unnamed(items.iter().copied())];
    let keep = keep.map(brindle_ui::ItemKey::from);
    let command = command.clone();
    c.with(move |_, _, cx| {
        command.update(cx, |command, cx| command.set_groups(groups, keep, cx));
        (command.read(cx).query(cx), command.read(cx).highlighted())
    })
}

/// The spec's "Items replaced": `alpha`, `beta` and `gamma` with `beta`
/// highlighted, replaced by `alpha`, `beta`, `delta` and `gamma` naming
/// `beta`: it is still highlighted and the filter text is unchanged.
async fn command_items_replaced(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let result = command_items_replaced_in(c, &command).await;
    let groups = super::command_groups();
    c.with(move |_, _, cx| command.update(cx, |command, cx| command.set_groups(groups, None, cx)))?;
    result
}

async fn command_items_replaced_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
    command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
    c.key("down").await?;
    let highlighted = c.read(command, |command, _| command.highlighted())?;
    ensure!(highlighted == Some(1), "down highlighted {highlighted:?}, expected beta (1)");
    let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
    ensure!(highlighted == Some(1), "beta isn't highlighted after the items were replaced: {highlighted:?}");
    ensure!(query.is_empty(), "the filter text changed to {query:?}");
    Ok(())
}

/// The spec's "Named item filtered out": with the filter `ga`, replacing
/// the items and naming `beta`, which doesn't match, highlights the
/// first item matching `ga`.
async fn command_named_item_filtered_out(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let result = command_named_item_filtered_out_in(c, &command).await;
    let groups = super::command_groups();
    c.with(move |_, _, cx| {
        command.update(cx, |command, cx| {
            command.set_groups(groups, None, cx);
            command.set_query("", cx);
        })
    })?;
    result
}

async fn command_named_item_filtered_out_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
    command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
    for key in ["g", "a"] {
        c.key(key).await?;
    }
    let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
    ensure!(query == "ga", "the filter text changed to {query:?}");
    ensure!(highlighted == Some(3), "gamma (3) isn't highlighted under `ga`: {highlighted:?}");
    Ok(())
}

/// Reads the inline command list's pixels: the line under the filter
/// is drawn, and the highlighted row's background reaches across the
/// list to the group's padding at the right, not just past its text,
/// while the padding at the left stays clear.
async fn command_rows_fill_the_width(c: &mut Checker) -> Check {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
    let (popover, accent, border) = c.with(|_, _, cx| {
        let t = cx.ui_theme();
        (t.popover, t.accent, t.border)
    })?;
    let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
    let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    let frame = c.reveal("command").await?;
    // The frame's 1px border, then the filter row: h-9 with a 1px
    // border at its bottom.
    let under_filter = point(frame.center().x, frame.top() + px(1. + 35.5));
    let line = c.pixel(under_filter).await?;
    ensure!(close(line, border), "no border under the filter: {line:?} at {under_filter:?}, the border is {border:?}");
    // Down the list, near the right edge and inside the left padding.
    let (right, left) = (frame.right() - px(10.), frame.left() + px(3.));
    let ys: Vec<Pixels> = (0..40).map(|step| frame.top() + px(40. + 2. * step as f32)).collect();
    let points: Vec<_> = ys.iter().flat_map(|&y| [point(right, y), point(left, y)]).collect();
    let shown = c.pixels(&points).await?;
    for (at, colour) in points.iter().zip(&shown).skip(1).step_by(2) {
        ensure!(!close(*colour, accent) || accent == panel, "the highlight reaches into the group's padding at {at:?}");
    }
    let highlight_right = shown.iter().step_by(2).any(|colour| close(*colour, accent));
    ensure!(highlight_right, "the highlighted row's background doesn't reach the list's right side (x = {right:?})");
    Ok(())
}

/// Reads the inline command list's pixels: below the highlighted New
/// Tab, the separator between Tabs and Panes is a thin line in the
/// border colour that reaches into the groups' padding at both sides
/// (shadcn's `-mx-1`), where the highlight stops short.
async fn command_separator_spans_the_list(c: &mut Checker) -> Check {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    let rows = c.read(&command, |command, _| command.rows().rows().to_vec())?;
    ensure!(rows.contains(&brindle_ui::CommandRow::Separator(1)), "no separator is listed above Panes: {rows:?}");
    ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
    let (popover, accent, border) = c.with(|_, _, cx| {
        let t = cx.ui_theme();
        (t.popover, t.accent, t.border)
    })?;
    let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
    let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    let frame = c.reveal("command").await?;
    // Every device row from below the filter's line (the frame's 1px
    // border, then h-9 with its own border at the bottom), at the
    // list's centre and 3px in from each side of the frame: 2px into
    // the groups' 4px p-1.
    let scale = c.scale;
    let top = frame.top() + px(1. + 36. + 1.);
    let ys: Vec<Pixels> = (0..(200. * scale) as usize).map(|step| top + px(step as f32 / scale)).collect();
    let (left, centre, right) = (frame.left() + px(3.), frame.center().x, frame.right() - px(3.));
    let points: Vec<_> = ys.iter().flat_map(|&y| [point(left, y), point(centre, y), point(right, y)]).collect();
    let shown = c.pixels(&points).await?;
    let lines: Vec<&[[u8; 3]]> = shown.chunks(3).collect();
    let Some(highlight) = lines.iter().position(|line| close(line[1], accent)) else {
        fail!("the highlighted New Tab wasn't found at x = {centre:?} below {top:?}")
    };
    let border_across = |line: &&[[u8; 3]]| line.iter().all(|&colour| close(colour, border));
    let found = lines.iter().enumerate().skip(highlight).find(|(_, line)| border_across(line));
    let Some((at, _)) = found else {
        let seen: Vec<_> = lines[highlight..]
            .iter()
            .map(|line| line[1])
            .filter(|&colour| !close(colour, panel) && !close(colour, accent))
            .take(8)
            .collect();
        fail!(
            "below New Tab no device row is the border colour {border:?} at both sides and the centre; colours at the centre other than the panel's: {seen:?}"
        )
    };
    // A line, not a box: 2px above and below it, the groups' padding
    // shows the panel.
    let margin = (2. * scale).round() as usize;
    let (above, below) = (at.checked_sub(margin).and_then(|row| lines.get(row)), lines.get(at + margin));
    for (side, line) in [("above", above), ("below", below)] {
        let colour = line.map(|line| line[1]);
        ensure!(
            colour.is_some_and(|colour| close(colour, panel)),
            "2px {side} the separator at {:?} the centre is {colour:?}, not the panel {panel:?}",
            ys[at]
        );
    }
    Ok(())
}

async fn command_enter_and_escape_inline(c: &mut Checker) -> Check {
    command_focused(c).await?;
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("confirmed:Split Right"), "enter reported {:?}", log.last());
    c.key("escape").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("cancelled"), "escape reported {:?}", log.last());
    ensure!(c.layers()? == 0, "an inline command list opened a layer");
    Ok(())
}

/// G24: shift-F10 on the inline list's highlighted item (Close Tab,
/// one down) tells the gallery, which opens its context menu for it,
/// focused and highlighting nothing; escape closes it, and focus goes
/// back to the filter.
async fn command_item_menu_by_key(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    c.key("down").await?;
    c.key("shift-f10").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("menu:Close Tab"), "shift-f10 reported {:?}", log.last());
    let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
    ensure!(open, "the item's menu didn't open");
    c.key("escape").await?;
    let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
    ensure!(!open, "escape didn't close the item's menu");
    let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
    ensure!(c.focused(&filter)?, "focus didn't go back to the filter");
    Ok(())
}

async fn command_dialog(c: &mut Checker) -> Check {
    c.focus("open-command-dialog").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let host = c.with(|gallery, _, _| gallery.command_dialog.view().cloned())?;
    let Some(host) = host else { fail!("enter didn't open the command dialog") };
    let command = c.read(&host, |host, _| host.command.clone())?;
    let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
    ensure!(c.focused(&filter)?, "the command's filter isn't focused in the dialog");
    c.key("c").await?;
    c.key("l").await?;
    let query = c.with({
        let command = command.clone();
        move |_, _, cx| command.read(cx).query(cx)
    })?;
    ensure!(query == "cl", "typing gave {query:?}");
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "escape (Cancelled) didn't close the dialog");
    ensure!(c.focused_name("open-command-dialog")?, "focus didn't return to the opener");
    // Again, confirming this time.
    let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't reopen the command dialog");
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    c.key("enter").await?;
    ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't close the dialog");
    let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
    ensure!(confirmed.len() == before + 1 && confirmed.last().map(String::as_str) == Some("Split Right"), "the host recorded {confirmed:?}");
    if c.key_up("enter").await? {
        ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "the enter key-up reopened the dialog");
    }
    Ok(())
}

/// gpui's keyboard click fires on key-up for whatever is focused then.
/// Enter in the command (key-down) confirms, the host closes and focus
/// returns to the opener button; the key-up must not click it open again.
async fn command_popover_hazard(c: &mut Checker) -> Check {
    c.focus("command-popover").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "enter on the trigger didn't open the command popover ({} layers)", c.layers()?);
    ensure!(!c.focused_name("command-popover")?, "focus stayed on the trigger instead of the filter");
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
    c.key("enter").await?;
    let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
    ensure!(confirmed.len() == before + 1, "enter didn't confirm ({confirmed:?})");
    ensure!(c.layers()? == 0, "the host didn't close on Confirmed");
    ensure!(c.focused_name("command-popover")?, "focus didn't return to the trigger");
    if !c.key_up("enter").await? {
        return Err(Failure::Skip(NO_KEY_UP.to_string()));
    }
    c.tick().await;
    ensure!(c.layers()? == 0, "the enter key-up clicked the trigger and reopened the popover");
    Ok(())
}

// ---- menus ----

/// The gallery's menus.
#[derive(Clone, Copy, Debug)]
enum Which {
    Context,
    Dropdown,
    Long,
}

/// The open menu of `which`, if one is open.
fn open_menu(c: &mut Checker, which: Which) -> Result<Option<Entity<Menu>>, Failure> {
    c.with(move |gallery, _, cx| match which {
        Which::Context => gallery.context_menu.read(cx).menu().cloned(),
        Which::Dropdown => gallery.dropdown.read(cx).menu().cloned(),
        Which::Long => gallery.long_dropdown.read(cx).menu().cloned(),
    })
}

fn the_menu(c: &mut Checker, which: Which) -> Result<Entity<Menu>, Failure> {
    open_menu(c, which)?.ok_or_else(|| Failure::Fail(format!("the {which:?} menu isn't open")))
}

fn menu_highlight(c: &mut Checker, which: Which) -> Result<Option<usize>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, |menu, _| menu.highlighted())
}

/// The open menu's panel, as last painted.
fn menu_bounds(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, |menu, _| menu.bounds())?
        .ok_or_else(|| Failure::Fail(format!("the {which:?} menu painted no bounds")))
}

/// Where entry `ix` of the open menu was painted, scrolled as shown.
fn entry_bounds(c: &mut Checker, which: Which, ix: usize) -> Result<Bounds<Pixels>, Failure> {
    let menu = the_menu(c, which)?;
    c.read(&menu, move |menu, _| menu.entry_bounds(ix))?
        .ok_or_else(|| Failure::Fail(format!("entry {ix} of the {which:?} menu painted no bounds")))
}

fn menu_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
    c.with(|gallery, _, _| gallery.menu_log.clone())
}

/// The trigger bounds a dropdown places its menu against.
fn dropdown_trigger(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
    c.with(move |gallery, _, cx| match which {
        Which::Long => gallery.long_dropdown.read(cx).trigger_bounds(),
        _ => gallery.dropdown.read(cx).trigger_bounds(),
    })?
    .ok_or_else(|| Failure::Fail(format!("the {which:?} dropdown's trigger painted no bounds")))
}

/// Within a pixel, for positions that went through a message's whole
/// physical pixels.
fn close_to(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(1.)
}

fn inside(bounds: Bounds<Pixels>, viewport: gpui::Size<Pixels>, margin: Pixels) -> bool {
    bounds.left() >= margin - px(0.5)
        && bounds.top() >= margin - px(0.5)
        && bounds.right() <= viewport.width - margin + px(0.5)
        && bounds.bottom() <= viewport.height - margin + px(0.5)
}

/// Whether `inner` lies within `outer` vertically: a row in a menu's view.
fn in_view(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.top() >= outer.top() - px(0.5) && inner.bottom() <= outer.bottom() + px(0.5)
}

/// Opens the context menu at `at` from code, and lets it paint.
async fn open_context_at(c: &mut Checker, at: Point<Pixels>) -> Check {
    c.with(move |gallery, window, cx| gallery.open_context_menu(at, window, cx))?;
    c.tick().await;
    c.tick().await;
    ensure!(c.layers()? == 1, "the context menu isn't the one layer ({} open)", c.layers()?);
    Ok(())
}

/// The spec's scenario, with the press stood in for by code: the corner
/// lands on (200, 40), the menu has focus and highlights nothing, and
/// the first down highlights the first enabled item.
async fn context_menu_corner(c: &mut Checker) -> Check {
    let at = point(px(200.), px(40.));
    open_context_at(c, at).await?;
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not {at:?}",
        bounds.origin
    );
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight.is_none(), "the menu opened highlighting {highlight:?}");
    let menu = the_menu(c, Which::Context)?;
    let own = c.read(&menu, |menu, cx| menu.focus_handle(cx))?;
    ensure!(c.focused(&own)?, "the open menu doesn't have focus");
    c.key("down").await?;
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight == Some(0), "the first down highlighted {highlight:?}, not Rename Tab");
    Ok(())
}

/// Near the right edge the menu opens to the left of the pointer; near
/// the bottom it is shifted up; it stays inside the window less its
/// margin either way.
async fn context_menu_edges(c: &mut Checker) -> Check {
    let viewport = c.viewport()?;
    let margin = px(8.);
    let right = point(viewport.width - px(20.), px(100.));
    let bottom = point(px(100.), viewport.height - px(20.));
    let corner = point(viewport.width - px(20.), viewport.height - px(20.));
    for at in [right, bottom, corner] {
        open_context_at(c, at).await?;
        let bounds = menu_bounds(c, Which::Context)?;
        ensure!(inside(bounds, viewport, margin), "the menu opened at {at:?} leaves the window: {bounds:?} in {viewport:?}");
        if at.x == right.x {
            ensure!(
                close_to(bounds.right(), at.x),
                "near the right edge the menu {bounds:?} isn't just to the left of the pointer at {at:?}"
            );
        } else {
            ensure!(close_to(bounds.left(), at.x), "the menu {bounds:?} isn't at the pointer's x ({at:?})");
        }
        if at.y == right.y {
            ensure!(close_to(bounds.top(), at.y), "the menu {bounds:?} isn't at the pointer's y ({at:?})");
        } else {
            ensure!(bounds.top() < at.y, "near the bottom the menu {bounds:?} wasn't shifted up from {at:?}");
        }
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape didn't close the menu opened at {at:?}");
    }
    Ok(())
}

/// Up and down skip the disabled item and the separator and stop at
/// the ends; home, end, PageUp and PageDown go to the first and last;
/// typing goes by the labels and passes the disabled item. Nothing is
/// selected and the menu stays open.
async fn context_menu_keys(c: &mut Checker) -> Check {
    let before = menu_log(c)?;
    open_context_at(c, point(px(200.), px(40.))).await?;
    // Rename Tab 0, Move Tab Left 1 (disabled), Move Tab Right 2,
    // separator 3, Close Tab 4.
    let keys = [
        ("down", 0),
        ("down", 2),
        ("down", 4),
        ("down", 4),
        ("up", 2),
        ("up", 0),
        ("up", 0),
        ("end", 4),
        ("home", 0),
        ("pagedown", 4),
        ("pageup", 0),
        ("ctrl-n", 2),
        ("ctrl-p", 0),
    ];
    for (key, expected) in keys {
        c.key(key).await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    for (key, expected) in [("m", 2), ("c", 4), ("r", 0)] {
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key(key).await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(expected), "typing {key} highlighted {highlight:?}, expected {expected}");
    }
    ensure!(c.layers()? == 1, "a key closed the menu");
    ensure!(menu_log(c)? == before, "a key selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: down twice and enter select the second enabled
/// item, tell the owner and close the menu; focus goes back to the
/// button that had it, which the enter doesn't reach.
async fn context_menu_enter_selects(c: &mut Checker) -> Check {
    c.focus("open-dialog").await?;
    let before = menu_log(c)?.len();
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("down").await?;
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "enter didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the button that had it");
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "the enter reached the button and opened the dialog");
    Ok(())
}

/// Space selects the highlighted item, except while a typeahead search
/// is under way, when it is part of the search (Radix's rule).
async fn context_menu_space_selects(c: &mut Checker) -> Check {
    let before = menu_log(c)?.len();
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("m").await?;
    ensure!(menu_highlight(c, Which::Context)? == Some(2), "m didn't highlight Move Tab Right");
    c.key("space").await?;
    ensure!(c.layers()? == 1, "a space during the search closed the menu");
    ensure!(menu_log(c)?.len() == before, "a space during the search selected");
    ensure!(menu_highlight(c, Which::Context)? == Some(2), "a space during the search moved the highlight");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("space").await?;
    ensure!(c.layers()? == 0, "space didn't select and close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: Escape closes the menu and focus is where it
/// was before; nothing is selected.
async fn context_menu_escape(c: &mut Checker) -> Check {
    c.focus("open-dialog").await?;
    let before = menu_log(c)?;
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("down").await?;
    c.key("escape").await?;
    ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "escape didn't close the menu");
    ensure!(c.focused_name("open-dialog")?, "focus isn't back on the button that had it");
    ensure!(menu_log(c)? == before, "escape selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// Radix's trigger keys: enter, space and down open the menu below the
/// trigger, start-aligned and 4px away, highlighting nothing; Escape
/// gives focus back to the trigger. Up, left, right, home, end and
/// ctrl-n don't open it.
async fn dropdown_keys(c: &mut Checker) -> Check {
    // Room below the trigger for the whole menu: the sections above it
    // put it low enough in the window that the menu would flip above.
    let low = dropdown_trigger(c, Which::Dropdown)?;
    c.with(move |gallery, window, _| {
        let offset = gallery.scroll.offset();
        gallery.scroll.set_offset(point(offset.x, offset.y - (low.top() - px(120.))));
        window.refresh();
    })?;
    c.tick().await;
    c.tick().await;
    let trigger = dropdown_trigger(c, Which::Dropdown)?;
    let handle = c.handle("dropdown-trigger")?;
    for key in ["enter", "space", "down"] {
        c.focus("dropdown-trigger").await?;
        c.key(key).await?;
        ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "{key} on the trigger didn't open the menu");
        c.tick().await;
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight.is_none(), "{key}: the menu opened highlighting {highlight:?}");
        let bounds = menu_bounds(c, Which::Dropdown)?;
        ensure!(
            close_to(bounds.left(), trigger.left()) && close_to(bounds.top(), trigger.bottom() + px(4.)),
            "{key}: the menu {bounds:?} isn't 4px below the trigger {trigger:?}, aligned to its start"
        );
        ensure!(c.modality()? == Modality::Keyboard, "{key} didn't count as keyboard input");
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape after {key} didn't close the menu");
        ensure!(c.focused(&handle)?, "escape after {key} didn't give focus back to the trigger");
    }
    for key in ["up", "left", "right", "home", "end", "ctrl-n"] {
        c.focus("dropdown-trigger").await?;
        c.key(key).await?;
        ensure!(c.layers()? == 0, "{key} on the trigger opened the menu");
        ensure!(c.focused(&handle)?, "{key} moved focus off the trigger");
    }
    Ok(())
}

/// The spec's scenario: the toolbox item shows its description on a
/// second line, and `t` highlights it (bash's description starts with
/// `t`, its label doesn't). Typing passes the disabled zsh, and a letter
/// only a description starts with matches nothing.
async fn dropdown_description(c: &mut Checker) -> Check {
    c.focus("dropdown-trigger").await?;
    c.key("down").await?;
    c.key("t").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(2), "t highlighted {highlight:?}, not toolbox");
    let (bash, fish, toolbox) =
        (entry_bounds(c, Which::Dropdown, 0)?, entry_bounds(c, Which::Dropdown, 1)?, entry_bounds(c, Which::Dropdown, 2)?);
    ensure!(
        toolbox.size.height > fish.size.height + px(8.),
        "the toolbox row ({:?} tall) holds no second line beside fish's ({:?})",
        toolbox.size.height,
        fish.size.height
    );
    ensure!(close_to(bash.size.height, toolbox.size.height), "the described rows differ in height");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("s").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(5), "s highlighted {highlight:?}, not Settings… past the disabled zsh");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    // "not installed", zsh's description: no label starts with n.
    c.key("n").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(5), "n, which only a description starts with, moved the highlight to {highlight:?}");
    Ok(())
}

/// The spec's scenario: a menu with more items than fit is as tall as
/// the window allows below its trigger, and scrolls so the highlight
/// stays in view.
async fn dropdown_long_menu(c: &mut Checker) -> Check {
    c.reveal("long-dropdown").await?;
    let trigger = dropdown_trigger(c, Which::Long)?;
    let viewport = c.viewport()?;
    c.focus("long-dropdown-trigger").await?;
    c.key("down").await?;
    c.tick().await;
    let bounds = menu_bounds(c, Which::Long)?;
    let limit = MenuAnchor::below(trigger).max_height(viewport);
    ensure!(
        (bounds.size.height - limit).abs() <= px(1.),
        "the menu is {:?} tall, not the {limit:?} the window allows",
        bounds.size.height
    );
    ensure!(inside(bounds, viewport, px(8.)), "the menu {bounds:?} leaves the window {viewport:?}");
    c.key("down").await?;
    ensure!(menu_highlight(c, Which::Long)? == Some(0), "down didn't highlight the first profile");
    let last = entry_bounds(c, Which::Long, 39)?;
    ensure!(!in_view(last, bounds), "the last profile {last:?} is in view at the start: nothing to scroll");
    for (key, ix) in [("end", 39), ("home", 0), ("pagedown", 39), ("up", 38)] {
        c.key(key).await?;
        c.tick().await;
        let highlight = menu_highlight(c, Which::Long)?;
        ensure!(highlight == Some(ix), "{key} highlighted {highlight:?}, not {ix}");
        let row = entry_bounds(c, Which::Long, ix)?;
        ensure!(in_view(row, bounds), "after {key} the highlighted row {row:?} is outside the menu's view {bounds:?}");
    }
    Ok(())
}

/// The spec's scenarios: a secondary press on the target opens the menu
/// with its corner at the pointer, and its release 8px away, over the
/// first item, selects nothing and leaves the menu open.
async fn context_menu_press_and_near_release(c: &mut Checker) -> Check {
    let at = center(c.reveal("context-target").await?);
    let before = menu_log(c)?;
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not the pointer's {at:?}",
        bounds.origin
    );
    let release = point(at.x + px(8.), at.y + px(8.));
    c.button_up(MouseButton::Right, release).await?;
    ensure!(open_menu(c, Which::Context)?.is_some(), "the release within 10px closed the menu");
    ensure!(menu_log(c)? == before, "the release within 10px selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: secondary press, a move of more than 10px onto
/// an enabled item, and the release there select it.
async fn context_menu_one_gesture(c: &mut Checker) -> Check {
    let at = center(c.reveal("context-target").await?);
    let before = menu_log(c)?.len();
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let row = center(entry_bounds(c, Which::Context, 2)?);
    ensure!(row.y - at.y > px(10.), "Move Tab Right at {row:?} is within 10px of the press at {at:?}");
    c.button_move(MouseButton::Right, row).await?;
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight == Some(2), "moving onto Move Tab Right with the button held highlighted {highlight:?}");
    c.button_up(MouseButton::Right, row).await?;
    ensure!(c.layers()? == 0, "the release on Move Tab Right didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// Moving over an enabled item highlights it, over the disabled one
/// clears the highlight, and a primary click selects.
async fn context_menu_hover_and_click(c: &mut Checker) -> Check {
    open_context_at(c, point(px(200.), px(40.))).await?;
    let before = menu_log(c)?.len();
    let rows = [
        center(entry_bounds(c, Which::Context, 0)?),
        center(entry_bounds(c, Which::Context, 1)?),
        center(entry_bounds(c, Which::Context, 2)?),
    ];
    for (row, expected) in [(rows[0], Some(0)), (rows[1], None), (rows[2], Some(2))] {
        c.hover(row).await?;
        c.tick().await;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == expected, "the pointer at {row:?} highlighted {highlight:?}, expected {expected:?}");
    }
    c.press(rows[2]).await?;
    ensure!(c.layers()? == 0, "the click on Move Tab Right didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: a click on the disabled item (or the
/// separator) selects nothing and the menu stays open.
async fn context_menu_disabled_click(c: &mut Checker) -> Check {
    open_context_at(c, point(px(200.), px(40.))).await?;
    let before = menu_log(c)?;
    for (ix, what) in [(1, "the disabled Move Tab Left"), (3, "the separator")] {
        let at = center(entry_bounds(c, Which::Context, ix)?);
        c.press(at).await?;
        ensure!(open_menu(c, Which::Context)?.is_some(), "a click on {what} closed the menu");
        ensure!(menu_log(c)? == before, "a click on {what} selected {:?}", &menu_log(c)?[before.len()..]);
    }
    Ok(())
}

/// The spec's scenario: a press outside closes the menu and the button
/// pressed isn't activated; focus goes back. A secondary press outside,
/// on the menu's own target, closes it and opens nothing.
async fn context_menu_outside_press(c: &mut Checker) -> Check {
    let target = center(c.reveal("context-target").await?);
    let behind = center(c.recorded("behind")?);
    c.focus("open-dialog").await?;
    open_context_at(c, point(px(200.), px(40.))).await?;
    let clicks = c.clicks("behind")?;
    c.press(behind).await?;
    ensure!(c.layers()? == 0, "the outside press didn't close the menu");
    ensure!(c.clicks("behind")? == clicks, "the outside press clicked the button beneath");
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the button that had it");
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.button_down(MouseButton::Right, target).await?;
    c.button_up(MouseButton::Right, target).await?;
    ensure!(c.layers()? == 0, "the secondary press outside left {} layers open (it reached the target)", c.layers()?);
    ensure!(c.focused_name("open-dialog")?, "focus didn't return after the secondary press");
    Ok(())
}

/// The spec's scenario: a press on the trigger opens the menu (its
/// release, where it began, leaves it open), and a second press closes
/// it without reopening it on the release.
async fn dropdown_trigger_toggles(c: &mut Checker) -> Check {
    c.reveal("dropdown").await?;
    let at = center(dropdown_trigger(c, Which::Dropdown)?);
    let before = menu_log(c)?;
    c.press(at).await?;
    ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "the first press didn't leave the menu open");
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight.is_none(), "the press opened the menu highlighting {highlight:?}");
    c.press(at).await?;
    ensure!(c.layers()? == 0, "the second press didn't close the menu");
    c.tick().await;
    ensure!(c.layers()? == 0, "the menu reopened after the second press");
    ensure!(c.focused_name("dropdown-trigger")?, "focus isn't on the trigger after the menu closed");
    ensure!(menu_log(c)? == before, "the presses selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: press the trigger, move onto the third item and
/// release. The row is found first with the menu opened by key.
async fn dropdown_drag_selects(c: &mut Checker) -> Check {
    c.reveal("dropdown").await?;
    let trigger = dropdown_trigger(c, Which::Dropdown)?;
    c.focus("dropdown-trigger").await?;
    c.key("down").await?;
    let row = center(entry_bounds(c, Which::Dropdown, 2)?);
    c.key("escape").await?;
    ensure!(c.layers()? == 0, "escape didn't close the menu opened to find the row");
    let before = menu_log(c)?.len();
    c.drag(center(trigger), row).await?;
    ensure!(c.layers()? == 0, "the release on toolbox didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["dropdown:toolbox"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
    Ok(())
}

/// Enter opens the menu and enter selects; the key-up that follows,
/// with focus back on the trigger, doesn't open it again.
async fn dropdown_enter_keyup(c: &mut Checker) -> Check {
    let before = menu_log(c)?.len();
    c.focus("dropdown-trigger").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 1, "enter didn't open the menu");
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 0, "enter didn't select and close");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["dropdown:bash"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
    if !c.key_up("enter").await? {
        return Err(Failure::Skip(NO_KEY_UP.to_string()));
    }
    ensure!(c.layers()? == 0, "the enter key-up reopened the menu");
    Ok(())
}

// ---- tabs ----

use brindle_ui::set_modality;

fn tabs_of(c: &mut Checker, name: &'static str) -> Result<super::TabsDemo, Failure> {
    c.with(move |gallery, _, _| gallery.tabs_demo(name).clone())
}

fn tab_active(c: &mut Checker, name: &'static str) -> Result<usize, Failure> {
    Ok(tabs_of(c, name)?.active)
}

fn tab_labels(c: &mut Checker, name: &'static str) -> Result<Vec<String>, Failure> {
    Ok(tabs_of(c, name)?.tabs.iter().map(|tab| tab.label.to_string()).collect())
}

fn tab_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
    c.with(|gallery, _, _| gallery.tab_log.clone())
}

/// The check's precondition: trigger `ix` of `name` is the active one.
async fn set_tab_active(c: &mut Checker, name: &'static str, ix: usize) -> Check {
    c.with(move |gallery, _, cx| gallery.set_tab_active(name, ix, cx))?;
    c.tick().await;
    Ok(())
}

/// Where trigger `ix` of `name` is laid out, scrolled into view.
async fn trigger(c: &mut Checker, name: &str, ix: usize) -> Result<Bounds<Pixels>, Failure> {
    c.reveal(&format!("tab:{name}:{ix}")).await
}

/// The spec's scenario: focus on the second of four triggers, right
/// makes the third active, and focus stays on the list, which is focus
/// on the active trigger. The key counts as keyboard input, so the ring
/// shows.
async fn tabs_arrow_activates(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-plain").await?;
    c.with(|_, window, cx| set_modality(window, Modality::Pointer, cx))?;
    let before = tab_log(c)?.len();
    c.key("right").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 2, "right on the second of four made trigger {active} active, not the third");
    ensure!(c.focused_name("tabs-plain")?, "focus left the list");
    ensure!(c.modality()? == Modality::Keyboard, "right didn't count as keyboard input (no ring would show)");
    let log = tab_log(c)?;
    ensure!(log[before..] == ["plain:activate:2:keyboard"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: right on the last trigger comes round to the
/// first, and left goes back round to the last.
async fn tabs_wrap(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 3).await?;
    c.focus("tabs-plain").await?;
    c.key("right").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 0, "right on the last trigger made {active} active, not the first");
    ensure!(c.focused_name("tabs-plain")?, "focus left the list");
    c.key("left").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 3, "left on the first trigger made {active} active, not the last");
    Ok(())
}

/// The spec's scenario: the next trigger (Billing) is disabled, so
/// right makes the one after it active; left skips it on the way back.
async fn tabs_disabled_skipped(c: &mut Checker) -> Check {
    set_tab_active(c, "default", 1).await?;
    c.focus("tabs-default").await?;
    let before = tab_log(c)?.len();
    c.key("right").await?;
    let active = tab_active(c, "default")?;
    ensure!(active == 3, "right past the disabled Billing made {active} active, not Settings");
    c.key("left").await?;
    let active = tab_active(c, "default")?;
    ensure!(active == 1, "left past the disabled Billing made {active} active, not Password");
    let log = tab_log(c)?;
    ensure!(
        log[before..] == ["default:activate:3:keyboard", "default:activate:1:keyboard"],
        "the owner heard {:?}",
        &log[before..]
    );
    Ok(())
}

/// Home and PageUp go to the first trigger, end and PageDown to the
/// last (Radix's roving focus); up, down, modified arrows, enter, space
/// and escape change nothing and leave focus on the list.
async fn tabs_home_end(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-plain").await?;
    for (key, expected) in [("end", 3), ("home", 0), ("pagedown", 3), ("pageup", 0)] {
        c.key(key).await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == expected, "{key} made {active} active, not {expected}");
    }
    let before = tab_log(c)?.len();
    for key in ["up", "down", "shift-right", "ctrl-right", "alt-left", "shift-end", "enter", "space", "escape"] {
        c.key(key).await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 0, "{key} made {active} active");
        ensure!(c.focused_name("tabs-plain")?, "{key} moved focus off the list");
    }
    let log = tab_log(c)?;
    ensure!(log.len() == before, "the other keys asked for {:?}", &log[before..]);
    Ok(())
}

/// Each list is one keyboard stop: Tab goes from list to list (not from
/// trigger to trigger) and on past the last; shift-Tab comes back.
async fn tabs_one_stop(c: &mut Checker) -> Check {
    c.focus("toggle").await?;
    for name in ["tabs-default", "tabs-plain", "tabs-strip"] {
        c.key("tab").await?;
        ensure!(c.focused_name(name)?, "Tab didn't move on to {name}");
    }
    // Past the last list, on to the next stop: the sidebar demo's first.
    c.key("tab").await?;
    ensure!(c.focused_name("sidebar-group-action")?, "Tab didn't move on past the strip list to the sidebar demo");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("tabs-strip")?, "shift-Tab didn't come back to the strip list");
    Ok(())
}

/// The build tab's badge keeps its trigger as tall as the others, and
/// within the maximum width.
async fn tabs_badge(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let max = super::demo_tab_width().max().0 * rem;
    let (bash, build) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 3).await?);
    let (plain, badged) = (f32::from(bash.size.height), f32::from(build.size.height));
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let within = |a: f32, limit: f32| a < limit + 0.5;
    ensure!(close(plain, badged), "the badged trigger is {badged}px tall, the others {plain}px");
    let width = f32::from(build.size.width);
    ensure!(within(width, max), "the badged trigger is {width}px wide, past the {max}px maximum");
    Ok(())
}

/// The long nvim title is cut at the 15rem maximum, the ssh tab keeps
/// its own width between the limits, and the crowded list's triggers
/// shrink to the 5rem minimum.
async fn tabs_widths(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let limits = super::demo_tab_width();
    let (min, max) = (limits.min().0 * rem, limits.max().0 * rem);
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let long = f32::from(trigger(c, "strip", 1).await?.size.width);
    ensure!(close(long, max), "the long title's trigger is {long}px wide, not the {max}px maximum");
    let ssh = f32::from(trigger(c, "strip", 2).await?.size.width);
    ensure!(ssh > min + 0.5 && ssh < max - 0.5, "the ssh trigger is {ssh}px wide, not its own width within {min}..{max}");
    for ix in 0..6 {
        let width = f32::from(trigger(c, "crowded", ix).await?.size.width);
        ensure!(close(width, min), "crowded trigger {ix} is {width}px wide, not the {min}px minimum");
    }
    Ok(())
}

/// Tabbed to, the list rings its active trigger, and nothing else; the
/// ring goes when Tab moves on. Round the triggers is the pill's muted
/// padding.
async fn tabs_ring(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-default").await?;
    c.key("tab").await?;
    ensure!(c.focused_name("tabs-plain")?, "Tab didn't reach the plain list");
    let (background, ring) = c.with(|_, _, cx| {
        // The muted token is opaque.
        let t = &cx.ui_theme();
        (over(t.muted, t.background), over(brindle_ui::focus_ring(t), t.muted))
    })?;
    let (active, other) = (trigger(c, "plain", 1).await?, trigger(c, "plain", 0).await?);
    let above = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() - px(1.5));
    let shown = c.pixels(&[above(active), above(other)]).await?;
    ensure!(near(shown[0], ring), "above the active trigger shows {:?}, not the ring {ring:?}", shown[0]);
    ensure!(near(shown[1], background), "an inactive trigger shows a ring ({:?})", shown[1]);
    c.key("tab").await?;
    let after = c.pixel(above(active)).await?;
    ensure!(near(after, background), "the ring stayed after Tab moved on ({after:?})");
    Ok(())
}

/// The spec's scenarios: a trigger given owner colours is drawn on its
/// surface in its text colour whether active or not (bash `#c0caf5` on
/// `#1a1b26`), with no line along its top; a trigger without colours of
/// its own is active on the pill's raised background and inactive on
/// the muted list; the first, no longer active, keeps its surface and
/// its text colour (at 60%).
async fn tabs_owner_colours(c: &mut Checker) -> Check {
    pointer_away(c).await?;
    set_tab_active(c, "strip", 0).await?;
    let (raised, muted, primary) = c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        let tab = brindle_ui::tab_style(true, Default::default(), t);
        let raised = tab.background.map_or(over(t.muted, t.background), |b| over(b, t.muted));
        (raised, over(t.muted, t.background), over(t.primary, t.background))
    })?;
    let (bash_surface, bash_text, nvim_surface) = ([0x1a, 0x1b, 0x26], [0xc0, 0xca, 0xf5], [0xfd, 0xf6, 0xe3]);
    // How light a pixel is, and the lightest a label's glyphs get: the
    // text colour where they cover a pixel, 60% of it over the surface
    // while inactive. Edges blend towards the surface, so the label is
    // judged by its lightest pixel.
    let light = |p: [u8; 3]| p.iter().map(|&c| c as u32).sum::<u32>();
    let dim = (light(bash_text) as f32 * 0.6 + light(bash_surface) as f32 * 0.4) as u32;
    let lightest = |row: &[[u8; 3]]| row.iter().copied().map(light).max().unwrap_or(0);
    let inside = |bounds: Bounds<Pixels>| point(bounds.left() + px(6.), bounds.bottom() - px(4.));
    let top = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() + px(1.5));
    // The label's pixels: a row through the text's middle, from the left
    // padding to the trigger's middle.
    let label_row = |bounds: Bounds<Pixels>| -> Vec<Point<Pixels>> {
        let (left, right) = (f32::from(bounds.left()) + 8., f32::from(bounds.center().x));
        (0..((right - left) as usize)).map(|dx| point(px(left + dx as f32), bounds.center().y)).collect()
    };
    let (bash, nvim) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 1).await?);
    let shown = c.pixels(&[inside(bash), top(bash), inside(nvim), top(nvim)]).await?;
    ensure!(near(shown[0], bash_surface), "the active trigger's surface is {:?}, not #1a1b26", shown[0]);
    ensure!(near(shown[1], bash_surface), "the active trigger's top edge is {:?}, not its surface (a line?)", shown[1]);
    ensure!(near(shown[2], nvim_surface), "an inactive trigger with a surface is drawn on {:?}, not #fdf6e3", shown[2]);
    ensure!(!near(shown[3], primary) && near(shown[3], nvim_surface), "an inactive trigger's top edge is {:?}", shown[3]);
    let text = lightest(&c.pixels(&label_row(bash)).await?);
    ensure!(text > dim + 24, "the active bash label is at most {text} light, not #c0caf5 at full opacity (60% is {dim})");
    // The close button's X crosses at its centre, in the text colour:
    // judged by the lightest pixel of the 3x3 round the centre, since
    // where the centre falls on the pixel grid depends on the display
    // scale and the strokes' edges blend towards the surface (Windows
    // measured a 75% blend on the one pixel this used to read).
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let centre = close_button(bash, rem);
    let around: Vec<Point<Pixels>> =
        (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| point(centre.x + px(dx as f32), centre.y + px(dy as f32)))).collect();
    let x = lightest(&c.pixels(&around).await?);
    ensure!(
        x > dim + 24,
        "the active bash close button's X is at most {x} light, not #c0caf5 at full opacity (60% is {dim})"
    );
    set_tab_active(c, "strip", 2).await?;
    let (bash, ssh) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 2).await?);
    let shown = c.pixels(&[inside(ssh), top(ssh), inside(bash), top(bash)]).await?;
    ensure!(near(shown[0], raised), "a trigger without colours is active on {:?}, not the raised pill {raised:?}", shown[0]);
    ensure!(near(shown[1], raised), "its top edge is {:?}, not the raised pill (a line?)", shown[1]);
    ensure!(near(shown[2], bash_surface), "the inactive bash trigger lost its surface ({:?})", shown[2]);
    ensure!(near(shown[3], bash_surface), "the inactive bash trigger's top edge is {:?}", shown[3]);
    let text = lightest(&c.pixels(&label_row(bash)).await?);
    ensure!(
        text <= dim + 12 && text > light(bash_surface) + 120,
        "the inactive bash label is at most {text} light, not #c0caf5 at 60% ({dim})"
    );
    let below = c.pixel(point(bash.center().x, bash.bottom() + px(1.5))).await?;
    ensure!(near(below, muted), "the list round the triggers is {below:?}, not the muted pill {muted:?}");
    Ok(())
}

/// A primary press activates the trigger (and tells the owner it was the
/// pointer) without moving focus: not to the list, not to the gallery
/// around it. A press in the list's padding does nothing.
async fn tabs_press_activates(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    let at = center(trigger(c, "plain", 3).await?);
    c.focus("toggle").await?;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 3, "a press on Notifications made {active} active");
    let log = tab_log(c)?;
    ensure!(log[before..] == ["plain:activate:3:pointer"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("toggle")?, "the press moved focus off the toggle");
    ensure!(!c.focused_name("tabs-plain")?, "the press focused the list");
    ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
    let list = c.recorded("tabs:plain")?;
    c.press(point(list.left() + px(1.5), list.center().y)).await?;
    ensure!(tab_active(c, "plain")? == 3, "a press in the list's padding changed the active trigger");
    ensure!(tab_log(c)?.len() == before + 1, "a press in the list's padding asked for something");
    ensure!(c.focused_name("toggle")?, "a press in the list's padding moved focus");
    Ok(())
}

async fn tabs_disabled_press(c: &mut Checker) -> Check {
    set_tab_active(c, "default", 1).await?;
    let at = center(trigger(c, "default", 2).await?);
    c.focus("toggle").await?;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    ensure!(tab_active(c, "default")? == 1, "a press on the disabled Billing activated it");
    ensure!(tab_log(c)?.len() == before, "a press on a disabled trigger asked for something");
    ensure!(c.focused_name("toggle")?, "a press on a disabled trigger moved focus");
    Ok(())
}

/// The centre of the close button of trigger `bounds`: an `IconXs`
/// button (1.5rem) against the trigger's 0.25rem right padding.
fn close_button(bounds: Bounds<Pixels>, rem: f32) -> Point<Pixels> {
    point(bounds.right() - px(rem), bounds.center().y)
}

/// The spec's scenario: a press on an inactive trigger's close button
/// (shown under the pointer) asks to close it and doesn't activate it;
/// the active trigger's button closes it too.
async fn tabs_close_button(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let labels = tab_labels(c, "strip")?;
    let at = close_button(trigger(c, "strip", 1).await?, rem);
    c.hover(at).await?;
    c.tick().await;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:close:1"], "the close button's press made the owner hear {:?}", &log[before..]);
    let mut expected = labels.clone();
    expected.remove(1);
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after closing the second", tab_labels(c, "strip")?);
    ensure!(tab_active(c, "strip")? == 0, "closing the second tab changed the active one");
    let at = close_button(trigger(c, "strip", 0).await?, rem);
    c.press(at).await?;
    let log = tab_log(c)?;
    ensure!(log[before + 1..] == ["strip:close:0"], "the active trigger's close button made the owner hear {:?}", &log[before + 1..]);
    Ok(())
}

/// The spec's scenario: a middle press on a closable trigger asks to
/// close it; on a trigger that doesn't close it does nothing, and
/// neither moves focus.
async fn tabs_middle_click(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let labels = tab_labels(c, "strip")?;
    let at = center(trigger(c, "strip", 2).await?);
    c.focus("toggle").await?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Middle, at).await?;
    c.button_up(MouseButton::Middle, at).await?;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:close:2"], "the middle press made the owner hear {:?}", &log[before..]);
    let mut expected = labels.clone();
    expected.remove(2);
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the middle press", tab_labels(c, "strip")?);
    ensure!(c.focused_name("toggle")?, "the middle press moved focus");
    let at = center(trigger(c, "plain", 0).await?);
    c.button_down(MouseButton::Middle, at).await?;
    c.button_up(MouseButton::Middle, at).await?;
    ensure!(tab_log(c)?.len() == before + 1, "a middle press on a trigger that doesn't close asked for something");
    ensure!(tabs_of(c, "plain")?.tabs.len() == 4, "a middle press closed a trigger that doesn't close");
    ensure!(c.focused_name("toggle")?, "the middle press on the plain list moved focus");
    Ok(())
}

/// A secondary press on a trigger of a list with `on_context_menu` asks
/// its owner for that trigger's menu, which the gallery opens at the
/// pointer: nothing is activated or closed, the release within 10px
/// leaves the menu open, and escape gives focus back. On a list without
/// the handler the press asks for nothing.
async fn tabs_context_menu(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let at = center(trigger(c, "strip", 2).await?);
    c.focus("toggle").await?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:menu:2"], "the secondary press made the owner hear {:?}", &log[before..]);
    ensure!(open_menu(c, Which::Context)?.is_some(), "the secondary press opened no menu");
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not the pointer's {at:?}",
        bounds.origin
    );
    c.button_up(MouseButton::Right, at).await?;
    ensure!(open_menu(c, Which::Context)?.is_some(), "the release of the opening press closed the menu");
    ensure!(tab_active(c, "strip")? == 0, "the secondary press activated a trigger");
    c.key("escape").await?;
    ensure!(open_menu(c, Which::Context)?.is_none(), "escape left the menu open");
    ensure!(c.focused_name("toggle")?, "escape didn't give focus back to the toggle");
    let at = center(trigger(c, "plain", 0).await?);
    c.button_down(MouseButton::Right, at).await?;
    c.button_up(MouseButton::Right, at).await?;
    ensure!(tab_log(c)?.len() == before + 1, "a secondary press on a list without a menu asked for something");
    ensure!(open_menu(c, Which::Context)?.is_none(), "a secondary press on a list without a menu opened one");
    Ok(())
}

/// The spec's scenario: the first trigger dragged onto the third asks
/// to move it to the third place, and while it is over the third a
/// primary bar on that trigger's right marks where it will land.
async fn tabs_drag(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let labels = tab_labels(c, "strip")?;
    let from = center(trigger(c, "strip", 0).await?);
    // Near the third trigger's left edge, so the preview, which keeps the
    // pointer where it pressed the first trigger, is clear of the bar on
    // its right.
    let target = trigger(c, "strip", 2).await?;
    let to = point(target.left() + px(12.), target.center().y);
    let primary = c.with(|_, _, cx| over(cx.ui_theme().primary, cx.ui_theme().primary))?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Left, from).await?;
    c.button_move(MouseButton::Left, point(from.x + px(8.), from.y)).await?;
    c.button_move(MouseButton::Left, to).await?;
    let dragging = c.with(|_, _, cx| cx.has_active_drag())?;
    // As the target is drawn now, with the bar.
    let target = c.recorded("tab:strip:2")?;
    let bar = c.pixel(point(target.right() - px(1.), target.center().y)).await;
    c.button_up(MouseButton::Left, to).await?;
    ensure!(dragging, "pressing the first trigger and moving onto the third started no drag");
    let bar = bar?;
    ensure!(near(bar, primary), "the third trigger's right edge shows {bar:?} while dragged over, not the primary bar");
    let log = tab_log(c)?;
    ensure!(
        log[before..] == ["strip:activate:0:pointer", "strip:move:0->2"],
        "the owner heard {:?}",
        &log[before..]
    );
    let expected = vec![labels[1].clone(), labels[2].clone(), labels[0].clone(), labels[3].clone()];
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the drop", tab_labels(c, "strip")?);
    ensure!(tab_active(c, "strip")? == 2, "the moved tab didn't stay active");
    Ok(())
}

/// A trigger's tooltip shows after the pointer rests on it.
async fn tabs_tooltip(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let at = center(trigger(c, "strip", 1).await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on a trigger showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    Ok(())
}

// ---- cards ----

use brindle_ui::{CARD_BORDER, CARD_HEADER_HEIGHT, CardColors, card_style};

/// Whether two laid-out boxes match, within a pixel on each edge.
fn same_box(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    close_to(a.left(), b.left()) && close_to(a.top(), b.top()) && close_to(a.right(), b.right()) && close_to(a.bottom(), b.bottom())
}

/// `bounds` less `inset` on every side.
fn inset(bounds: Bounds<Pixels>, inset: Pixels) -> Bounds<Pixels> {
    Bounds {
        origin: point(bounds.left() + inset, bounds.top() + inset),
        size: gpui::size(bounds.size.width - inset * 2., bounds.size.height - inset * 2.),
    }
}

/// Within `tolerance` on every channel.
fn within(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// The colour of the text drawn across `row` over `surface`: per
/// channel, the value farthest from the surface's, as
/// `tests/e2e/capture.rs`'s `Image::ink` reads it. Subpixel
/// antialiasing gives each channel its own coverage, so few pixels have
/// the text's colour on all three at once, but each channel reaches it
/// where a stroke covers its subpixel.
fn ink(row: &[[u8; 3]], surface: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| row.iter().map(|p| p[i]).max_by_key(|v| v.abs_diff(surface[i])).unwrap_or(surface[i]))
}

/// The points across a header's title, through its middle: from past
/// the leading dot to the header's middle.
fn title_row(header: Bounds<Pixels>) -> Vec<Point<Pixels>> {
    let (left, right) = (f32::from(header.left()) + 24., f32::from(header.center().x));
    (0..((right - left) as usize)).map(|dx| point(px(left + dx as f32), header.center().y)).collect()
}

/// The spec's "Header optional": a card drawn without a header has its
/// content fill the whole card inside its border.
async fn card_headerless_fills(c: &mut Checker) -> Check {
    let card = c.reveal("card:plain").await?;
    let content = c.recorded("card:plain:content")?;
    let inner = inset(card, CARD_BORDER);
    ensure!(same_box(content, inner), "the headerless card's content is laid out at {content:?}, not {inner:?} (inside the border)");
    Ok(())
}

/// The card's header row: inside the border at the card's top, the
/// header's height, and the content below it.
async fn card_header_above_content(c: &mut Checker) -> Check {
    let card = c.reveal("card:default").await?;
    let header = c.recorded("card:default:header")?;
    let inner = inset(card, CARD_BORDER);
    ensure!(
        close_to(header.top(), inner.top()) && close_to(header.left(), inner.left()) && close_to(header.right(), inner.right()),
        "the header is at {header:?}, not along the top of {inner:?}"
    );
    ensure!(
        close_to(header.size.height, CARD_HEADER_HEIGHT),
        "the header is {:?} tall, not {CARD_HEADER_HEIGHT:?}",
        header.size.height
    );
    Ok(())
}

/// The spec's "Default colours" (surface, title and border from the
/// card, foreground and border tokens, the line under the header in the
/// border token), and the corners on the background.
async fn card_default_colours(c: &mut Checker) -> Check {
    let card = c.reveal("card:default").await?;
    let header = c.recorded("card:default:header")?;
    let s = c.with(|_, _, cx| card_style(&cx.ui_theme()))?;
    card_colours(c, card, header, s, "default").await
}

/// The spec's "Owner colours": a card given a terminal's colours is
/// drawn in them, header included, whichever token set is active; an
/// inactive header's title is in the owner's muted colour.
async fn card_owner_colours(c: &mut Checker) -> Check {
    let owner = super::owner_card_colors();
    let result = card_owner_colours_in_both_sets(c, owner).await;
    c.with(|gallery, _, cx| gallery.set_dark(false, cx))?;
    c.tick().await;
    result
}

async fn card_owner_colours_in_both_sets(c: &mut Checker, owner: CardColors) -> Check {
    for dark in [false, true] {
        c.with(move |gallery, _, cx| gallery.set_dark(dark, cx))?;
        c.tick().await;
        let card = c.reveal("card:owner").await?;
        let header = c.recorded("card:owner:header")?;
        let s = c.with(move |_, _, cx| card_style(&cx.ui_theme()).with_colors(owner))?;
        card_colours(c, card, header, s, if dark { "owner (dark set)" } else { "owner (light set)" }).await?;
        // The inactive card's title is muted, not in the text colour.
        let inactive = c.recorded("card:owner-inactive")?;
        let inactive_header = Bounds {
            origin: point(inactive.left() + CARD_BORDER, inactive.top() + CARD_BORDER),
            size: gpui::size(inactive.size.width - CARD_BORDER * 2., CARD_HEADER_HEIGHT),
        };
        let (surface, text, muted) = (over(s.surface, s.surface), over(s.text, s.surface), over(s.muted, s.surface));
        let shown = ink(&c.pixels(&title_row(inactive_header)).await?, surface);
        ensure!(
            within(shown, muted, 32) && !within(shown, text, 32),
            "the muted title's ink is {shown:?}, not the muted {muted:?} (text {text:?})"
        );
    }
    Ok(())
}

/// Reads one card's surface, title, border, header line and corner.
async fn card_colours(
    c: &mut Checker,
    card: Bounds<Pixels>,
    header: Bounds<Pixels>,
    s: brindle_ui::CardStyle,
    which: &str,
) -> Check {
    // The surfaces are opaque, in the tokens and the owner's colours.
    let surface = over(s.surface, s.surround);
    let (text, border, surround) = (over(s.text, s.surface), over(s.border, s.surface), over(s.surround, s.surround));
    let samples = [
        // The content's empty bottom middle.
        point(card.center().x, card.bottom() - px(8.)),
        // The left border, half way down.
        point(card.left() + px(0.5), card.center().y),
        // The line under the header.
        point(card.center().x, header.bottom() - px(0.5)),
        // Just inside the top left corner's square, outside its arc.
        point(card.left() + px(1.5), card.top() + px(1.5)),
    ];
    let shown = c.pixels(&samples).await?;
    ensure!(near(shown[0], surface), "the {which} card's surface is {:?}, not {surface:?}", shown[0]);
    ensure!(near(shown[1], border), "the {which} card's border is {:?}, not {border:?}", shown[1]);
    ensure!(near(shown[2], border), "the {which} card's header line is {:?}, not {border:?}", shown[2]);
    ensure!(near(shown[3], surround), "the {which} card's corner is {:?}, not the surround {surround:?}", shown[3]);
    let title = ink(&c.pixels(&title_row(header)).await?, surface);
    ensure!(within(title, text, 32), "the {which} card's title ink is {title:?}, not the text {text:?}");
    Ok(())
}

/// The spec's "Ring outside the border": the ringed card is laid out as
/// the plain one is, and a band in the ring colour shows just above its
/// border, where the plain card shows the background.
async fn card_ring(c: &mut Checker) -> Check {
    let off = c.reveal("card:ring-off").await?;
    let on = c.recorded("card:ring-on")?;
    ensure!(
        close_to(on.size.width, off.size.width) && close_to(on.size.height, off.size.height) && close_to(on.top(), off.top()),
        "the ringed card is laid out at {on:?}, the plain one at {off:?}: the ring took room"
    );
    let (background, ring) = c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        (over(t.background, t.background), over(brindle_ui::focus_ring(t), t.background))
    })?;
    let above = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() - px(1.5));
    let shown = c.pixels(&[above(on), above(off)]).await?;
    ensure!(near(shown[0], ring), "above the ringed card shows {:?}, not the ring {ring:?}", shown[0]);
    ensure!(near(shown[1], background), "above the plain card shows {:?}, not the background {background:?}", shown[1]);
    Ok(())
}

/// The spec's "Content with a square background": each corner of the
/// headerless card, whose content paints a square to its box, shows the
/// surround outside the rounded border, and the content shows inside.
async fn card_corners(c: &mut Checker) -> Check {
    let card = c.reveal("card:plain").await?;
    let (surround, border) = c.with(|_, _, cx| {
        let s = card_style(&cx.ui_theme());
        (over(s.surround, s.surround), over(s.border, s.surround))
    })?;
    let square = {
        let rgb = gpui::rgb(super::CARD_SQUARE);
        [(rgb.r * 255.).round() as u8, (rgb.g * 255.).round() as u8, (rgb.b * 255.).round() as u8]
    };
    let d = px(1.5);
    let corners = [
        point(card.left() + d, card.top() + d),
        point(card.right() - d, card.top() + d),
        point(card.right() - d, card.bottom() - d),
        point(card.left() + d, card.bottom() - d),
    ];
    let mut samples = corners.to_vec();
    samples.push(card.center());
    samples.push(point(card.left() + px(0.5), card.center().y));
    let shown = c.pixels(&samples).await?;
    for (ix, at) in corners.iter().enumerate() {
        ensure!(
            near(shown[ix], surround),
            "corner {ix} at {at:?} shows {:?}, not the surround {surround:?} (the content is {square:?})",
            shown[ix]
        );
    }
    ensure!(near(shown[4], square), "the content shows {:?}, not its square {square:?}", shown[4]);
    ensure!(near(shown[5], border), "the border over the content is {:?}, not {border:?}", shown[5]);
    Ok(())
}

// ---- the AI elements ----------------------------------------------------

use brindle_ui::{ConfirmationState, Follow, PageDirection, PromptStatus, Queued, Resend};

/// The prompt input's text, cursor and what it asked the gallery.
fn prompt_state(c: &mut Checker) -> Result<(String, usize, Vec<String>), Failure> {
    c.with(|gallery, _, cx| {
        let area = gallery.prompt.read(cx).area().read(cx);
        (area.text().to_string(), area.cursor(), gallery.prompt_log.clone())
    })
}

async fn focus_prompt(c: &mut Checker) -> Result<(), Failure> {
    let handle = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
    c.focus_handle(&handle).await
}

async fn type_text(c: &mut Checker, text: &str) -> Result<(), Failure> {
    for ch in text.chars() {
        c.key(&ch.to_string()).await?;
    }
    Ok(())
}

/// The `text-input` scenarios keys drive in a text area, through the
/// app's keymap: shift-enter breaks the line, up and down keep the
/// column, and enter goes on to the owner.
async fn textarea_line_keys(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "abc").await?;
    c.key("shift-enter").await?;
    type_text(c, "d").await?;
    let (text, cursor, _) = prompt_state(c)?;
    ensure!(text == "abc\nd" && cursor == 5, "shift-enter and d gave {text:?} at {cursor}");
    c.key("up").await?;
    let (_, cursor, _) = prompt_state(c)?;
    ensure!(cursor == 1, "up from the second line's column 1 went to {cursor}, not 1");
    c.key("end").await?;
    c.key("down").await?;
    let (_, cursor, _) = prompt_state(c)?;
    ensure!(cursor == 5, "down from the end of `abc` went to {cursor}, not the end of `d` (5)");
    Ok(())
}

/// The spec's "Blank text", then enter with text submits it, and the
/// gallery, as owner, clears the draft.
async fn prompt_enter_submits_and_blank_asks_nothing(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    c.key("enter").await?;
    c.key("space").await?;
    c.key("enter").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log.is_empty(), "enter in a blank prompt asked {log:?}");
    ensure!(text == " ", "the blank prompt's text is {text:?}");
    let items = c.with(|gallery, _, _| gallery.conversation_items.borrow().len())?;
    type_text(c, "hi").await?;
    c.key("enter").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == [" hi"].map(|t| format!("submit:{t}")), "enter with text asked {log:?}");
    ensure!(text.is_empty(), "the owner's clear left {text:?}");
    let after = c.with(|gallery, _, cx| (gallery.conversation_items.borrow().len(), gallery.conversation.read(cx).follow()))?;
    ensure!(after == (items + 1, Follow::AtEnd), "the conversation is {after:?}, not one longer and at its end");
    Ok(())
}

/// The spec's "Stop while streaming", by its keys: escape in the text
/// area and enter on the stop button ask to stop; ready, escape asks
/// nothing.
async fn prompt_stop_while_streaming(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Streaming, cx)))?;
    focus_prompt(c).await?;
    c.key("escape").await?;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).stop_button())?;
    let Some(stop) = stop else { fail!("streaming, the prompt input has no stop button") };
    // The stop button is the last stop before the corners: Tab from the
    // permission's last button lands on it.
    c.focus("confirm-reject").await?;
    c.key("tab").await?;
    ensure!(c.focused(&stop)?, "Tab from the permission's last button didn't reach the stop button");
    c.key("enter").await?;
    let (_, _, log) = prompt_state(c)?;
    ensure!(log == ["stop", "stop"], "escape and enter on the stop button asked {log:?}");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Ready, cx)))?;
    focus_prompt(c).await?;
    c.key("escape").await?;
    let (_, _, log) = prompt_state(c)?;
    ensure!(log.len() == 2, "escape while ready asked {log:?}");
    Ok(())
}

/// The spec's "Queued row" and "Held row", by keys: the row's buttons
/// follow the text area in Tab order, each asks the owner, and the
/// draft is untouched.
async fn prompt_queue_row(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "draft").await?;
    let held = Queued::Held { text: "next".into(), reason: "the turn was stopped".into(), resend: Resend::Available };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(held), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.len() == 2, "a held row has {} stops, not send again and discard", stops.len());
    c.key("tab").await?;
    ensure!(c.focused(&stops[0])?, "Tab from the text area didn't reach send again");
    c.key("space").await?;
    c.key("tab").await?;
    ensure!(c.focused(&stops[1])?, "Tab from send again didn't reach discard");
    c.key("enter").await?;
    let waiting = Queued::waiting("next");
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(waiting), cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
    ensure!(stops.len() == 1, "a waiting row has {} stops, not its remove button", stops.len());
    c.focus_handle(&stops[0]).await?;
    c.key("space").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == ["resend", "remove", "remove"], "the row's buttons asked {log:?}");
    ensure!(text == "draft", "the row changed the draft to {text:?}");
    Ok(())
}

/// The spec's "Action after the reason", by keys: disabled with a reason
/// and an action, Tab from the text area reaches the action, enter and
/// space on it ask the owner, and the draft is untouched; taken away,
/// it is no stop.
async fn prompt_reason_action(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "draft").await?;
    c.with(|gallery, _, cx| {
        gallery.prompt.update(cx, |prompt, cx| {
            prompt.set_status(PromptStatus::Disabled, cx);
            prompt.set_reason(Some("the agent has exited".into()), cx);
            prompt.set_action(Some("Continue conversation".into()), cx);
        })
    })?;
    c.tick().await;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
    let Some(stop) = stop else { fail!("with an action, the prompt input has no action stop") };
    c.key("tab").await?;
    ensure!(c.focused(&stop)?, "Tab from the text area didn't reach the action");
    c.key("enter").await?;
    c.key("space").await?;
    let (text, _, log) = prompt_state(c)?;
    ensure!(log == ["action", "action"], "enter and space on the action asked {log:?}");
    ensure!(text == "draft", "the action changed the draft to {text:?}");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_action(None, cx)))?;
    c.tick().await;
    let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
    ensure!(stop.is_none(), "the action taken away is still a stop");
    Ok(())
}

/// The spec's "Prompt input suggestions" and "Prompt input footer
/// items", by keys: while suggestions show, down, tab, enter and escape
/// ask the owner and leave the text and focus alone; taken away, Tab
/// from the text area passes the footer by.
async fn prompt_suggestions_and_footer(c: &mut Checker) -> Check {
    focus_prompt(c).await?;
    type_text(c, "/co").await?;
    let row = |key: &str| brindle_ui::Suggestion {
        key: key.to_string().into(),
        label: format!("/{key}").into(),
        hint: None,
        description: Some("a command".into()),
        badge: (key == "context").then(|| "Brindle".into()),
    };
    // Grouped under headings (Command's `CommandGroup`), the
    // highlight moving across them by the owner's keys.
    let rows = brindle_ui::Suggestions {
        rows: vec![row("compact"), row("context")],
        highlighted: 0,
        headings: vec![("Commands".into(), 0), ("Skills".into(), 1)],
    };
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(Some(rows), cx)))?;
    c.tick().await;
    for key in ["down", "tab", "enter", "escape"] {
        c.key(key).await?;
    }
    let (text, _, log) = prompt_state(c)?;
    let asked = ["Down", "Tab", "Enter", "Escape"].map(|key| format!("suggestion-key:{key}"));
    ensure!(log == asked, "the keys asked {log:?}");
    ensure!(text == "/co", "the keys changed the text to {text:?}");
    let area = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
    ensure!(c.focused(&area)?, "the text area lost focus to the suggestions");
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(None, cx)))?;
    c.tick().await;
    let stops = c.with(|gallery, _, cx| {
        let prompt = gallery.prompt.read(cx);
        (prompt.row_stops().len(), prompt.action_stops().len(), prompt.footer().len())
    })?;
    ensure!(stops == (0, 0, 4), "the footer's items are {stops:?}, not four items and no stops");
    Ok(())
}

/// The spec's "Prompt input attachments", "Tab skips them": the
/// gallery's prompt shows its three attachments (a command's output, a
/// file and a pasted image with its picture), and the window's focus
/// stops are the same with them as without.
async fn prompt_attachments_add_no_stops(c: &mut Checker) -> Check {
    use brindle_ui::FocusStops as _;
    let (shown, with) = c.with(|gallery, _, cx| (gallery.prompt.read(cx).attachments().to_vec(), gallery.stops(cx)))?;
    ensure!(shown.len() == 3, "the prompt shows {} attachments, not 3", shown.len());
    let pictures = shown.iter().filter(|item| item.picture.is_some()).count();
    ensure!(pictures == 1, "the prompt's attachments carry {pictures} pictures, not the pasted image's one");
    let restore = shown.clone();
    c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(Vec::new(), cx)))?;
    c.tick().await;
    let without = c.with(|gallery, _, cx| gallery.stops(cx))?;
    c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(restore, cx)))?;
    c.tick().await;
    ensure!(with == without, "the attachments changed the stops: {} with, {} without", with.len(), without.len());
    Ok(())
}

/// The spec's "Requested" and "Answered": space on the focused Reject
/// asks for it; answered, the outcome shows and the buttons are no
/// stops.
async fn confirmation_space_on_reject(c: &mut Checker) -> Check {
    c.focus("confirm-reject").await?;
    c.key("space").await?;
    let (log, state) = c.with(|gallery, _, _| (gallery.permission_log.clone(), gallery.permission.clone()))?;
    ensure!(log == ["Reject"], "space on Reject asked {log:?}");
    ensure!(
        state == ConfirmationState::Rejected { label: "Reject".into() },
        "the permission is {state:?}, not rejected with Reject"
    );
    let reject = c.handle("confirm-reject")?;
    let listed = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        gallery.stops(cx).contains(&reject)
    })?;
    ensure!(!listed, "an answered permission's button is still a stop");
    Ok(())
}

/// The spec's "Alert actions": enter on the focused Retry asks the
/// owner for `retry`, and it is a stop of the gallery's.
async fn alert_actions_ask_by_key(c: &mut Checker) -> Check {
    c.with(|gallery, _, _| gallery.permission_log.clear())?;
    c.focus("alert-retry").await?;
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["alert:retry"], "enter on Retry asked {log:?}");
    let retry = c.handle("alert-retry")?;
    let listed = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        gallery.stops(cx).contains(&retry)
    })?;
    ensure!(listed, "the alert's Retry is no stop");
    Ok(())
}

/// The spec's "Suggestion": the button is the stop right after the
/// prompt input, and enter on it asks the owner with its key.
async fn suggestion_after_the_prompt_input(c: &mut Checker) -> Check {
    let suggestion = c.handle("suggestion")?;
    let after = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        let stops = gallery.stops(cx);
        let prompt = gallery.prompt.read(cx).focus_handle(cx);
        stops.iter().position(|stop| *stop == prompt).map(|at| stops.get(at + 1) == Some(&suggestion))
    })?;
    ensure!(after == Some(true), "the suggestion isn't the stop after the prompt input ({after:?})");
    c.focus("suggestion").await?;
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.prompt_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("suggest:tests"), "enter on the suggestion asked {log:?}");
    Ok(())
}

/// The spec's "Destructive tone": requested, the frame is the tint with
/// the destructive border and the warning icon; answered, it is the
/// default tone's, and the answered demo row reads the card colour
/// inside its border (a pixel read, on Windows).
async fn confirmation_destructive_answered(c: &mut Checker) -> Check {
    use brindle_ui::{ConfirmationState, ConfirmationTone, confirmation_frame};
    let tokens = c.with(|_, _, cx| cx.window_theme())?;
    let requested = confirmation_frame(ConfirmationTone::Destructive, &ConfirmationState::Requested, &tokens);
    ensure!(
        requested.warning && requested.background == tokens.destructive_tint && requested.border == tokens.destructive,
        "a requested destructive confirmation draws {requested:?}"
    );
    let answered = ConfirmationState::Accepted { label: "Allow once".into() };
    let frame = confirmation_frame(ConfirmationTone::Destructive, &answered, &tokens);
    let plain = confirmation_frame(ConfirmationTone::Default, &answered, &tokens);
    ensure!(frame == plain, "an answered destructive confirmation draws {frame:?}, not the default {plain:?}");
    let bounds = c.reveal("permission-answered").await?;
    // Inside the border, in the padding left of the title.
    let sample = point(bounds.left() + px(4.), bounds.top() + bounds.size.height / 2.);
    match c.pixel(sample).await {
        Ok(shown) => {
            let expected = over(tokens.card, tokens.background);
            ensure!(near(shown, expected), "the answered row at {sample:?} is {shown:?}, not the card {expected:?}");
            Ok(())
        }
        // No pixel reads on Linux: the frame's decision is checked.
        Err(Failure::Skip(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}

/// The spec's "Radio groups": the login questionnaire's group is one
/// stop; down chooses API Key, up wraps past the disabled row to Log in
/// with Google, down again to API Key; tab reaches `Log in`, and enter
/// asks for the chosen method.
async fn radio_group_login(c: &mut Checker) -> Check {
    c.focus("login-group").await?;
    c.key("down").await?;
    let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
    ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "down chose {chosen:?}");
    c.key("up").await?;
    c.key("up").await?;
    let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
    ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "up twice wrapped past the disabled row to {chosen:?}");
    c.key("tab").await?;
    let submit = c.handle("login-submit")?;
    let focused = c.with(move |_, window, _| submit.is_focused(window))?;
    ensure!(focused, "tab from the group didn't reach Log in");
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["login:key"], "enter on Log in asked {log:?}");
    Ok(())
}

/// The spec's "Scrolled away": paged up, an item added at the end
/// leaves the list's position alone; the end follows again after.
async fn scroller_keeps_the_view_while_away(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
    c.tick().await;
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let before = top(c)?;
    ensure!(before.0 == Follow::Away, "a page up left the scroller following its end");
    c.with(|gallery, _, cx| {
        let count = {
            let mut items = gallery.conversation_items.borrow_mut();
            items.push(super::DemoItem::Message(
                brindle_ui::MessageFrom::Assistant,
                brindle_ui::BubblePart::Whole,
                "A late answer.".into(),
            ));
            items.len()
        };
        gallery.conversation.update(cx, |s, cx| s.splice(count - 1..count - 1, 1, cx));
    })?;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "an item added while away moved the list from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    let end = top(c)?;
    ensure!(end.0 == Follow::AtEnd, "scrolling to the end didn't follow it ({end:?})");
    Ok(())
}

/// The spec's "The item at the top grows": scrolled away with an item's
/// middle at the view's top, that item replaced by a longer one keeps
/// the view where it was (the same item, the same offset into it).
async fn scroller_top_item_grows(c: &mut Checker) -> Check {
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let mut before = top(c)?;
    for _ in 0..20 {
        if before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0 {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
        before = top(c)?;
    }
    ensure!(before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0, "no item's middle at the top: {before:?}");
    c.with(|gallery, _, cx| {
        // The list's item 0 is the top row: the owner's index is one less.
        let ix = before.1 - 1;
        gallery.conversation_items.borrow_mut()[ix] = super::DemoItem::Message(
            brindle_ui::MessageFrom::Assistant,
            brindle_ui::BubblePart::Whole,
            "A message that grew while it was read, ".repeat(40).into(),
        );
        gallery.conversation.update(cx, |s, cx| s.splice(ix..ix + 1, 1, cx));
    })?;
    c.tick().await;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "the item at the top grew and the view moved from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    Ok(())
}

/// Paging up from the end reaches the top row ("Earlier messages"),
/// which says so; scrolling to the end takes it out of view again.
async fn scroller_pages_up_to_the_top_row(c: &mut Checker) -> Check {
    let in_view = |c: &mut Checker| c.with(|gallery, _, cx| gallery.conversation.read(cx).top_row_in_view());
    ensure!(!in_view(c)?, "the top row is in view at the conversation's end");
    for _ in 0..20 {
        if in_view(c)? {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
    }
    ensure!(in_view(c)?, "paging up never brought the top row into view");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    c.tick().await;
    ensure!(!in_view(c)?, "the top row stayed in view at the end");
    Ok(())
}

/// The response with every block kind paints in its bubble (the
/// components' own tests check the layout of each), taller than the
/// lone code block beside it, which keeps its width.
async fn response_paints(c: &mut Checker) -> Check {
    // Taller than the window, so not revealed: painted is enough.
    let response = c.recorded("response")?;
    let block = c.recorded("code-block")?;
    ensure!(response.size.width > px(500.), "the response's bubble is {response:?}, narrower than its row");
    ensure!(
        response.size.height > block.size.height * 4.,
        "the response ({response:?}) isn't much taller than one code block ({block:?})"
    );
    ensure!(block.size.width <= px(320.), "the code block ({block:?}) outgrew its 320px column");
    Ok(())
}

/// OpenSpec change `agents-chat-selection`: the demo response records
/// every text it draws for its owner's hit tests, a point over a text
/// lands in it, and a drag over the first paragraph (where the platform
/// lets the checks post a pointer) selects within it.
async fn response_selects(c: &mut Checker) -> Check {
    // Taller than the window: scrolled until its top shows, which is
    // as far as a reveal goes.
    let _ = c.reveal("response").await;
    c.with(|gallery, _, cx| {
        gallery.response_selection = Some((1, 0, 3));
        cx.notify();
    })?;
    c.tick().await;
    let texts = c.with(|gallery, _, _| gallery.response_frame.texts())?;
    let leaves = c.with(|gallery, _, _| brindle_ui::text_leaves(gallery.response.iter().map(|block| block.as_ref())).len())?;
    ensure!(!texts.is_empty() && texts.len() <= leaves, "{} texts recorded of {leaves}", texts.len());
    let Some((_, first)) = texts.iter().find(|(key, _)| *key == 1).copied() else { fail!("the first paragraph wasn't drawn") };
    let hit = c.with(move |gallery, _, _| gallery.response_frame.hit(first.center(), |_| true))?;
    ensure!(hit.map(|(key, _)| key) == Some(1), "a point over the first paragraph landed at {hit:?}");
    c.with(|gallery, _, cx| {
        gallery.response_selection = None;
        cx.notify();
    })?;
    c.tick().await;
    let from = point(first.left() + px(1.), first.top() + px(4.));
    let to = point(first.left() + px(60.), first.top() + px(4.));
    c.drag(from, to).await?;
    let selection = c.with(|gallery, _, _| gallery.response_selection)?;
    ensure!(
        matches!(selection, Some((1, 0, head)) if head > 0),
        "a drag over the first paragraph selected {selection:?}"
    );
    Ok(())
}

/// The spec's "Copy button": a press on the lone code block's copy
/// button reports its text, and focus stays where it was.
async fn code_block_copy_press(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let block = c.reveal("code-block").await?;
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    // The ghost IconXs button (1.5rem) at the header's end, inside the
    // 1px border, `pr-1` and `py-1`.
    let at = point(block.right() - px(1. + rem), block.top() + px(1. + rem));
    c.press(at).await?;
    let log = c.with(|gallery, _, _| gallery.response_log.clone())?;
    ensure!(
        log == ["copy:cargo run -p brindle-ui --example gallery\n"],
        "the copy button told the gallery {log:?}"
    );
    ensure!(c.focused_name("behind")?, "the press on the copy button moved focus");
    Ok(())
}

/// A long table's pieces, each its own block, one under another: they
/// meet with no gap, at the same edges, the first (with the head)
/// taller than the last, which has as many rows and no head.
async fn table_pieces_join(c: &mut Checker) -> Check {
    c.reveal("table-piece:last").await?;
    let first = c.recorded("table-piece:first")?;
    let middle = c.recorded("table-piece:middle")?;
    let last = c.recorded("table-piece:last")?;
    for (above, below) in [(first, middle), (middle, last)] {
        // Snapped where the reveal leaves them, two pieces can meet a
        // pixel apart.
        ensure!((below.top() - above.bottom()).abs() <= SNAPPED, "a gap between pieces: {above:?} {below:?}");
        ensure!((below.left() - above.left()).abs() <= HALF, "the pieces' edges differ: {above:?} {below:?}");
        ensure!((below.size.width - above.size.width).abs() <= HALF, "the pieces' widths differ: {above:?} {below:?}");
    }
    ensure!(first.size.height > last.size.height, "the first piece ({first:?}) has no head over the last's ({last:?}) rows");
    Ok(())
}

/// Half a pixel, for bounds laid out to the half pixel.
const HALF: Pixels = px(0.5);

/// A pixel: two boxes of one layout at different places can paint a
/// pixel apart once snapped. A label's wrapped line adds far more.
const SNAPPED: Pixels = px(1.);

/// The spec's "Parts of different lengths", "The other side fills the
/// row" and "The person's bubble fits its text", with the platform's
/// fonts: an agent's two parts (`Short.` and a paragraph wider than the
/// row) have the row's width and the same edges; the person's `ok` is
/// narrower than half the row, at its end.
async fn message_parts_line_up(c: &mut Checker) -> Check {
    let short = c.recorded("parts:short")?;
    let long = c.recorded("parts:long")?;
    let user = c.recorded("parts:user")?;
    // An agent's ghost bubble has no border and no padding: its text
    // is as wide as the row.
    let inside = px(super::LAYOUT_ROW);
    ensure!((short.size.width - inside).abs() <= HALF, "the short part is {short:?}, not the row's width");
    ensure!(
        (short.left() - long.left()).abs() <= HALF && (short.right() - long.right()).abs() <= HALF,
        "the parts' edges don't line up: {short:?} over {long:?}"
    );
    ensure!(long.size.height > short.size.height, "the long part ({long:?}) didn't wrap");
    ensure!(user.size.width < px(super::LAYOUT_ROW / 2.), "the person's ok is {user:?}, wider than half the row");
    // The person's muted bubble pads its text px-3, at the row's end.
    ensure!(
        (user.right() - (short.right() - px(12.))).abs() <= HALF,
        "the person's ok ({user:?}) isn't at the row's end ({short:?}) inside its bubble's px-3"
    );
    Ok(())
}

/// Short trails placed straight in a flex column, and the login
/// choices: their text is painted where their boxes are, on one line,
/// not a letter a line spilling below. Reads painted pixels: a box can
/// be right while its text was laid out at another width.
async fn text_paints_inside_its_box(c: &mut Checker) -> Check {
    for name in ["breadcrumb:alone", "breadcrumb:link", "breadcrumb:deep", "breadcrumb:waiting", "login-choices"] {
        c.reveal(name).await?;
        let bounds = c.recorded(name)?;
        // The row just below the box, in the column's 12px gap: ink
        // there is text that spilled out of the box.
        let below = bounds.bottom() + px(6.);
        let bg = c.pixel(point(bounds.right() - px(2.), below)).await?;
        let row: Vec<_> = (0..100).map(|i| point(bounds.left() + px(2. + i as f32 * 3.), below)).collect();
        let spilled = c.pixels(&row).await?.into_iter().filter(|p| *p != bg).count();
        ensure!(spilled == 0, "{name} {bounds:?}: {spilled} inked pixels just below its box, its text spilled out");
        if name.starts_with("breadcrumb") {
            // Its first item's text reaches across, not down: ink 40px
            // in from its start on the middle line.
            let middle = bounds.top() + bounds.size.height / 2.;
            let across: Vec<_> = (0..12).map(|i| point(bounds.left() + px(28. + i as f32 * 2.), middle)).collect();
            let inked = c.pixels(&across).await?.into_iter().filter(|p| *p != bg).count();
            ensure!(inked > 0, "{name} {bounds:?}: no ink 28-50px along its middle line, its text isn't across");
        }
    }
    Ok(())
}

/// The spec's "A short label inside a message" and "A label too long
/// for its row": a block labelled `rust` in an agent's message, and one
/// whose label is wider than its 240px column, are each as tall as a
/// block of the same code with no label beside them (whose header is the
/// copy button's row), so each label is one line; the long one stays in
/// its column.
async fn code_block_label_one_line(c: &mut Checker) -> Check {
    let rust = c.recorded("label:rust")?;
    let none = c.recorded("label:none")?;
    let long = c.recorded("label:long")?;
    let none_narrow = c.recorded("label:none-narrow")?;
    ensure!(
        (rust.size.height - none.size.height).abs() <= SNAPPED,
        "labelled rust it is {rust:?}, unlabelled {none:?}: the label wrapped"
    );
    ensure!(
        (long.size.height - none_narrow.size.height).abs() <= SNAPPED,
        "with a long label it is {long:?}, unlabelled {none_narrow:?}: the label wrapped"
    );
    ensure!(long.size.width <= px(super::LAYOUT_NARROW) + HALF, "the long label pushed the block to {long:?}");
    Ok(())
}

/// The spec's "Reason line in a narrow input", with the platform's
/// fonts: a 240px prompt input's `connecting to the terminal server` is
/// at most a line taller than a one-letter reason's input (so on at
/// most two lines), and the input stays in its column.
async fn prompt_reason_wraps(c: &mut Checker) -> Check {
    let long = c.recorded("reason:long")?;
    let short = c.recorded("reason:x")?;
    let line = c.recorded("line:xs")?;
    ensure!(
        long.size.height <= short.size.height + line.size.height + HALF,
        "the reason's input is {long:?}, more than a line ({line:?}) taller than a one-letter reason's ({short:?})"
    );
    ensure!(long.size.width <= px(super::LAYOUT_NARROW) + HALF, "the reason pushed its input to {long:?}");
    Ok(())
}

/// The spec's "Label longer than the maximum", in real fonts: the long
/// nvim title's trigger, alone in its list, holds the list at exactly
/// the 15rem maximum and the list's padding on each side.
async fn tab_trigger_long_label_at_maximum_width(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let padding = brindle_ui::style::TAB_LIST_PADDING * 2.;
    let expected = px(super::demo_tab_width().max().0 * rem) + padding;
    let list = c.recorded("tabs:long")?;
    ensure!(
        (list.size.width - expected).abs() <= HALF,
        "the long title's list is {list:?}, not the {expected:?} of the maximum and the padding"
    );
    Ok(())
}
