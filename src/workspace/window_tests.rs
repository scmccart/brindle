//! A `Workspace` in a GPUI test window, its tabs message terminals
//! (OpenSpec change `e2e-move-down`, task 2.2): what the window shows of
//! focus, keys, palettes, menus, and the terminal's laid-out grid, read
//! through the same dump lines `--dump-screen-after` prints.
//!
//! GPUI's test platform draws a window whenever it is dirty, with a text
//! system whose every glyph advances 0.6 em, so a terminal is laid out in
//! whole cells of a known size and simulated mouse events reach them.

use gpui::{Modifiers, MouseButton, VisualTestContext};

use super::*;

/// A window of one message-terminal tab, under a config of its own.
struct Window {
    ws: Entity<Workspace>,
    cx: &'static mut VisualTestContext,
}

impl Window {
    /// The window, its app's config `toml` (bound as the app binds it: the
    /// default keys, then the config's), its one tab's terminal focused.
    fn new(toml: &str) -> Self {
        let app = gpui::TestAppContext::single();
        let config = Config::parse(toml).expect("the test config").config;
        app.update(|cx| {
            brindle_ui::init(cx);
            Settings::set_ui_theme(&Theme::default(), cx);
            cx.set_global(Settings::new(config, crate::config::ConfigReport::default(), Vec::new()));
            crate::actions::bind_keys(cx);
            notify::Notifier::init_for_test(cx);
        });
        let mut app = app;
        let (ws, cx) = app.add_window_view(|window, cx| {
            Workspace::new(Launch::Attach { session: 1, target: Box::new(Err("first".into())) }, "test".into(), window, cx)
        });
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        let mut this = Self { ws, cx };
        this.focus_terminal();
        this
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
    }

    /// Gives focus to the active tab's terminal, as a launch does.
    fn focus_terminal(&mut self) {
        let handle = self.ws.read_with(self.cx, |ws, cx| ws.active_tab().expect("a tab").focus_handle(cx));
        self.cx.update(|window, _| window.focus(&handle));
        self.settle();
    }

    /// What `--dump-screen-after` would print now.
    fn dump(&mut self) -> String {
        let ws = self.ws.clone();
        self.cx.update(|window, cx| ws.read(cx).dump_active_screen(window, cx))
    }

    /// The dump's `--- NAME` line's text after its name, if there is one.
    fn line(&mut self, name: &str) -> Option<String> {
        let prefix = format!("--- {name} ");
        self.dump().lines().find_map(|line| line.strip_prefix(&prefix).map(str::to_string))
    }

    /// The active tab's terminal's laid-out grid, from its last frame.
    fn grid(&mut self) -> Option<GridLayout> {
        self.ws.read_with(self.cx, |ws, cx| ws.active_tab()?.active_grid(cx))
    }

    /// The active tab's terminal.
    fn terminal(&mut self) -> Entity<Terminal> {
        self.ws.read_with(self.cx, |ws, cx| ws.active_tab().and_then(|t| t.active_terminal(cx)).expect("a terminal"))
    }

    /// What the active tab's terminal has had written to its program.
    fn written(&mut self) -> Vec<u8> {
        self.terminal().read_with(self.cx, |t, _| t.written())
    }

    /// Program output into the active tab's terminal.
    fn feed(&mut self, bytes: &[u8]) {
        let terminal = self.terminal();
        self.cx.update(|_, cx| terminal.update(cx, |t, cx| t.feed(bytes, cx)));
        self.settle();
    }
}

/// The spike task 2.2 asks for: a test window lays out a `TerminalView`
/// with usable cell metrics (a cell of non-zero size, a grid of rows and
/// columns the terminal was resized to), and a simulated press at a cell's
/// position reaches that cell. The program asks for SGR mouse reports, so
/// the press is reported with the cell's own column and row.
#[test]
fn a_test_window_lays_out_the_terminal_and_a_press_reaches_its_cell() {
    let mut w = Window::new("[[profiles]]\nname = \"Shell\"\n");
    let grid = w.grid().expect("the terminal was painted");
    assert!(f32::from(grid.cell_width) > 0.0 && f32::from(grid.line_height) > 0.0, "cell {grid:?}");
    assert!(grid.cols > 2 && grid.rows > 2, "grid {grid:?}");
    let size = w.terminal().read_with(w.cx, |t, _| t.size());
    assert_eq!((size.cols as usize, size.rows as usize), (grid.cols, grid.rows), "the terminal fits its laid-out grid");
    assert!(w.line("grid").is_some_and(|l| l.starts_with("origin=")), "the dump's grid line: {}", w.dump());

    w.feed(b"\x1b[?1000h\x1b[?1006h");
    let at = grid.cell_center(5, 2);
    w.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    w.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(String::from_utf8_lossy(&w.written()), "\x1b[<0;6;3M\x1b[<0;6;3m", "the press and release at column 5, row 2");
}
