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
    App, AppContext, AsyncApp, Bounds, Context, Entity, FocusHandle, Focusable, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, SharedString, Window, WindowHandle, point, px,
};

use crate::catalogue::Page;
use crate::nav::OpenPage;
pub(crate) use super::Gallery;
use brindle_ui::SidebarState;

/// The window's pixels on Linux, from the X server (`x11.rs`).
#[cfg(target_os = "linux")]
use crate::x11;

/// The user32 and gdi32 calls that read the window's pixels on Windows.
/// Declared here so the example adds no dependency.
#[cfg(windows)]
mod win {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        pub fn GetActiveWindow() -> isize;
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
}

/// Why a check of what the window shows can't run on this platform.
#[cfg(not(any(windows, target_os = "linux")))]
pub(crate) const NO_PIXELS: &str = "reads the window's pixels, which the gallery does on Windows and Linux (X11) only";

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

/// The frames a [`Checker::tick`] waits for: the first draws what the last
/// event changed (gpui draws a dirty window on its next frame, and the
/// effects it deferred run before it), and the second draws what that
/// frame's own callbacks changed.
pub(crate) const TICK_FRAMES: usize = 2;

/// Longer than the typeahead's accumulation window.
pub(crate) const TYPEAHEAD_GAP: Duration = brindle_ui::TYPEAHEAD_TIMEOUT.saturating_add(Duration::from_millis(200));

/// The run can't hang: the process dies after this. It is a guard, and no
/// check is held to it: a run takes 55 to 100 seconds in a debug build on a
/// 16-core machine, the longer ones with the machine's load average at 60 or
/// more, and a CI runner (4 cores, a software renderer) is slower. A check
/// waits for frames, so a window that draws none is what this ends.
pub(crate) const DEADLINE: Duration = Duration::from_secs(300);

/// The capability a machine has when it can give the window's pixels (an X
/// server to read, on Linux). `BRINDLE_TEST_REQUIRE` lists it where the
/// checks that read pixels must run, as it lists the capabilities of the
/// workspace's tests ([`docs/reference/ci.md`]).
pub(crate) const PIXELS_CAPABILITY: &str = "gallery-pixels";

/// Whether the comma-separated `list` names `capability`.
pub(crate) fn requires(list: &str, capability: &str) -> bool {
    list.split(',').any(|item| item.trim() == capability)
}

/// The colours at `points` (logical pixels) from a capture of physical
/// pixels, read through `rgb`.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn sample(
    points: &[Point<Pixels>],
    scale: f32,
    rgb: impl Fn(usize, usize) -> Option<[u8; 3]>,
) -> Result<Vec<[u8; 3]>, Failure> {
    points
        .iter()
        .map(|at| {
            let (x, y) = ((f32::from(at.x) * scale).floor(), (f32::from(at.y) * scale).floor());
            let inside = if x >= 0. && y >= 0. { rgb(x as usize, y as usize) } else { None };
            inside.ok_or_else(|| Failure::Fail(format!("{at:?} is outside the window")))
        })
        .collect()
}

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
    /// The platform window whose pixels are read (Windows).
    #[cfg(windows)]
    pub(crate) hwnd: isize,
    /// The window's title, which is how its pixels are found on an X server
    /// (Linux).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) title: String,
    /// Whether a machine that can't give the window's pixels fails the
    /// checks that read them, not skips them (`BRINDLE_TEST_REQUIRE`).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) require_pixels: bool,
    /// Physical pixels per logical pixel, for the pixels' coordinates.
    pub(crate) scale: f32,
    pub(crate) ok: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
}

impl Checker {
    /// Waits for the window to draw [`TICK_FRAMES`] frames: what the last
    /// event changed is on screen, and recorded, when this returns. It waits
    /// for the frames and not for a time, so a slow renderer or a busy
    /// machine makes it longer and never makes a check read a frame early.
    pub(crate) async fn tick(&self) {
        for _ in 0..TICK_FRAMES {
            self.next_frame().await;
        }
    }

    /// Waits for what just opened to be fully drawn: an overlay fades in over
    /// [`brindle_ui::ENTER_DURATION`] of real time (gpui's animations run on
    /// the clock, not on frames), so a pixel read before it ends sees the
    /// layer part way between the window and its own colour. The first
    /// frames start the fade, and one more draws its end.
    pub(crate) async fn faded_in(&self) {
        self.tick().await;
        self.cx.background_executor().timer(brindle_ui::ENTER_DURATION).await;
        self.tick().await;
    }

    /// Returns once the window has drawn a frame after this call. A window
    /// that draws none (minimised, say) leaves it waiting, until
    /// [`DEADLINE`] ends the run.
    async fn next_frame(&self) {
        use std::cell::RefCell;
        use std::rc::Rc;
        use std::task::{Poll, Waker};
        let shared: Rc<RefCell<(bool, Option<Waker>)>> = Rc::default();
        let signal = shared.clone();
        let mut cx = self.cx.clone();
        let scheduled = self.window.update(&mut cx, move |_, window, _| {
            window.on_next_frame(move |_, _| {
                let mut shared = signal.borrow_mut();
                shared.0 = true;
                if let Some(waker) = shared.1.take() {
                    waker.wake();
                }
            });
        });
        if scheduled.is_err() {
            return;
        }
        std::future::poll_fn(move |task| {
            let mut shared = shared.borrow_mut();
            if shared.0 {
                Poll::Ready(())
            } else {
                shared.1 = Some(task.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }

    /// Waits frame by frame until `done` holds of the gallery, for at most
    /// `patience`; whether it did. For what a timer of the component's own
    /// brings about, which no event of the check's causes.
    pub(crate) async fn until(&mut self, patience: Duration, done: impl Fn(&Gallery) -> bool) -> Result<bool, Failure> {
        let start = std::time::Instant::now();
        loop {
            if self.with(|gallery, _, _| done(gallery))? {
                return Ok(true);
            }
            if start.elapsed() >= patience {
                return Ok(false);
            }
            self.next_frame().await;
        }
    }

    /// Hands `event` to the gallery's window, as its platform window does for
    /// what the platform delivers: `Window::dispatch_event`, in this
    /// process, to this window and no other. The handlers run before this
    /// returns, and the next frame shows what they changed.
    pub(crate) fn send(&mut self, event: PlatformInput) -> Result<(), Failure> {
        self.dispatch(move |window, cx| {
            window.dispatch_event(event, cx);
        })
    }

    /// The pointer moves to `position`, with `pressed_button` held.
    fn moved(&mut self, pressed_button: Option<MouseButton>, position: Point<Pixels>) -> Result<(), Failure> {
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button, modifiers: Modifiers::default() }))
    }

    /// `button` goes down or comes up at `position`, after the pointer's
    /// move there, as a pointer's events arrive.
    fn mouse(&mut self, button: MouseButton, down: bool, position: Point<Pixels>) -> Result<(), Failure> {
        self.moved(if down { None } else { Some(button) }, position)?;
        self.send(if down {
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers: Modifiers::default(), click_count: 1 })
        })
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
    /// the focused control, then a frame.
    pub(crate) async fn key_up(&mut self, key: &str) -> Result<(), Failure> {
        let os = self.cx.update(|cx| cx.platform_info().os);
        let keystroke = Keystroke::parse_with_os(key, os).map_err(|err| Failure::Fail(format!("bad keystroke {key:?}: {err:?}")))?;
        self.send(PlatformInput::KeyUp(KeyUpEvent { keystroke }))?;
        self.tick().await;
        Ok(())
    }

    /// A press and release of the primary button at `at`, a frame apart.
    pub(crate) async fn press(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
        self.mouse(MouseButton::Left, true, at)?;
        self.tick().await;
        self.mouse(MouseButton::Left, false, at)?;
        self.tick().await;
        Ok(())
    }

    /// Click `count` of a run of clicks at `at` (2 is a double click's
    /// second), a press and a release in one frame, then a frame.
    pub(crate) async fn click(&mut self, at: Point<Pixels>, count: usize) -> Result<(), Failure> {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.moved(None, at)?;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: count, first_mouse: false }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: count }))?;
        self.tick().await;
        Ok(())
    }

    /// One press-drag-release gesture: the primary button goes down at
    /// `from`, the pointer moves to `to` with it held, and it comes up
    /// there, a frame apart.
    pub(crate) async fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<(), Failure> {
        self.mouse(MouseButton::Left, true, from)?;
        self.tick().await;
        self.moved(Some(MouseButton::Left), to)?;
        self.tick().await;
        self.mouse(MouseButton::Left, false, to)?;
        self.tick().await;
        Ok(())
    }

    /// Moves the pointer to `at`. The handlers have run when this returns;
    /// a check that reads what the move drew waits a frame itself.
    pub(crate) async fn hover(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
        self.moved(None, at)
    }

    /// `button` goes down at `at` (and stays down), then a frame.
    pub(crate) async fn button_down(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        self.mouse(button, true, at)?;
        self.tick().await;
        Ok(())
    }

    /// The pointer moves to `at` with `button` held, then a frame.
    pub(crate) async fn button_move(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        self.moved(Some(button), at)?;
        self.tick().await;
        Ok(())
    }

    /// `button` comes up at `at`, then a frame.
    pub(crate) async fn button_up(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
        self.mouse(button, false, at)?;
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
        ensure!(self.with(|gallery, _, _| gallery.page)? == page, "OpenPage({}) didn't open the page", page.slug());
        Ok(())
    }

    /// The page the gallery shows.
    pub(crate) fn page(&mut self) -> Result<Page, Failure> {
        self.with(|gallery, _, _| gallery.page)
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
        sample(points, self.scale, |x, y| capture.rgb(x, y))
    }

    /// The colours at each of `points`, from one read of the window's
    /// contents off the X server. A machine with no server to read from
    /// skips these checks, unless `BRINDLE_TEST_REQUIRE` lists
    /// `gallery-pixels`, as CI's gallery step does.
    #[cfg(target_os = "linux")]
    pub(crate) async fn pixels(&mut self, points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
        self.tick().await;
        let title = self.title.clone();
        let capture = self
            .cx
            .background_executor()
            .spawn(async move { x11::capture(&title) })
            .await
            .map_err(|why| {
                if self.require_pixels {
                    Failure::Fail(format!("{why} (BRINDLE_TEST_REQUIRE lists {PIXELS_CAPABILITY})"))
                } else {
                    Failure::Skip(why)
                }
            })?;
        sample(points, self.scale, |x, y| capture.rgb(x, y))
    }

    #[cfg(not(any(windows, target_os = "linux")))]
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
    let require_pixels = requires(std::env::var("BRINDLE_TEST_REQUIRE").as_deref().unwrap_or(""), PIXELS_CAPABILITY);
    let mut c = Checker {
        window,
        cx,
        #[cfg(windows)]
        hwnd: 0,
        title: title.to_string(),
        require_pixels,
        scale: 1.,
        ok: 0,
        skipped: 0,
        failed: 0,
    };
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
        // leaves it; a check of the whole gallery opens its own. The check
        // before this one reset the page it left open, so one of the same
        // page is run on it as it stands: opening it again would change
        // nothing but the time.
        let opened = match (case.page, c.page()) {
            (Some(page), Ok(open)) if open != page => c.open_page(page).await,
            (_, Err(failure)) => Err(failure),
            _ => Ok(()),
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
    /// The breadcrumb page's menu item.
    Crumb,
}

/// The open menu of `which`, if one is open.
pub(crate) fn open_menu(c: &mut Checker, which: Which) -> Result<Option<Entity<Menu>>, Failure> {
    c.with(move |gallery, _, cx| match which {
        Which::Context => gallery.context_menu.read(cx).menu().cloned(),
        Which::Dropdown => gallery.dropdown.read(cx).menu().cloned(),
        Which::Long => gallery.long_dropdown.read(cx).menu().cloned(),
        Which::Crumb => gallery.crumb_menu.read(cx).menu().cloned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capability_is_required_when_the_list_names_it() {
        assert!(requires("fault-switches,gallery-pixels,git", PIXELS_CAPABILITY));
        assert!(requires(" gallery-pixels ", PIXELS_CAPABILITY));
        assert!(!requires("", PIXELS_CAPABILITY));
        assert!(!requires("fault-switches,gallery-pixels-more", PIXELS_CAPABILITY));
    }

    #[test]
    fn a_sample_scales_floors_and_stays_inside_the_capture() {
        let rgb = |x: usize, y: usize| (x < 4 && y < 2).then_some([x as u8, y as u8, 7]);
        let at = |x: f32, y: f32| point(px(x), px(y));
        // At 1.5 a point of (1.4, 0.9) is device pixel (2, 1).
        assert_eq!(sample(&[at(1.4, 0.9)], 1.5, rgb).ok(), Some(vec![[2, 1, 7]]));
        assert!(sample(&[at(4., 0.)], 1., rgb).is_err(), "past the right edge");
        assert!(sample(&[at(0., 2.)], 1., rgb).is_err(), "past the bottom edge");
        assert!(sample(&[at(-0.5, 0.)], 1., rgb).is_err(), "left of the window, not clamped to its first column");
    }
}
