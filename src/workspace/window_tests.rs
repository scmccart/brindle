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

    /// The dump's `--- NAME` block: its first line's text after the name,
    /// and the lines under it up to the next `---` line (a palette's or a
    /// menu's rows).
    fn block(&mut self, name: &str) -> Option<(String, Vec<String>)> {
        let prefix = format!("--- {name} ");
        let dump = self.dump();
        let mut lines = dump.lines().skip_while(|line| !line.starts_with(&prefix));
        let header = lines.next()?.strip_prefix(&prefix)?.to_string();
        let rows = lines.take_while(|line| !line.starts_with("--- ")).map(str::to_string).collect();
        Some((header, rows))
    }

    /// Where focus is (the dump's `--- focus` line without its modality):
    /// `terminal`, `palette`, `menu`, `tabs`, `settings stop=…`, ….
    fn focus(&mut self) -> String {
        let line = self.line("focus").expect("a focus line");
        line.split(" modality=").next().unwrap_or_default().to_string()
    }

    /// The dump's `--- input` line: the focused text input's text, caret
    /// and selection.
    fn input(&mut self) -> Option<String> {
        self.line("input")
    }

    /// An `--action NAME` step: the action the config name stands for,
    /// dispatched to the focused element.
    fn action(&mut self, name: &str) {
        let action = crate::actions::action_by_name(name).unwrap_or_else(|| panic!("no action {name:?}"));
        self.cx.update(|window, cx| window.dispatch_action(action, cx));
        self.settle();
    }

    /// A `--send TEXT` step: types into the focused text input, else the
    /// active tab's terminal.
    fn send(&mut self, text: &str) {
        self.ws.update_in(self.cx, |ws, window, cx| ws.send_to_active(text.as_bytes(), window, cx));
        self.settle();
    }

    /// `--key` steps: keys pressed through the keymap and focus.
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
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

/// The test config: one bash profile, `Shell`, as the e2e cases' config has.
const SHELL: &str = "[[profiles]]\nname = \"Shell\"\n";

// ---- text inputs in the palettes (e2e `input-*`) ----

/// `input-palette`: in the open command palette, typed text goes into its
/// filter, an editing action moves the caret, and the next text goes in at
/// the caret: the filter reads `split`, the list is filtered by it, and
/// nothing was typed into the terminal.
#[test]
fn typing_in_the_command_palette_edits_its_filter_and_not_the_terminal() {
    let mut w = Window::new(SHELL);
    w.action("open_command_palette");
    w.send("splt");
    w.action("text_input_left");
    w.send("i");
    assert_eq!(w.input().as_deref(), Some("text=\"split\" cursor=4 selection=4..4"));
    let (header, rows) = w.block("palette").expect("the palette is open");
    assert!(header.starts_with("list query=\"split\" highlighted="), "palette {header:?}");
    assert!(rows.iter().any(|row| row.starts_with("Split Terminal Right")), "the filter's rows: {rows:?}");
    assert_eq!(w.focus(), "palette");
    assert_eq!(w.written(), b"", "typed into the terminal");
}

/// `input-palette-run`: `incfs` and confirm run Increase Font Size: the
/// palette closes, no input has focus, and the terminal is laid out again
/// in wider cells.
#[test]
fn a_command_confirmed_in_the_palette_runs_and_closes_it() {
    let mut w = Window::new(SHELL);
    let before = w.grid().expect("drawn").cell_width;
    w.action("open_command_palette");
    w.send("incfs");
    w.action("picker_confirm");
    assert_eq!(w.block("palette"), None, "the palette is still open");
    assert_eq!(w.input(), None, "an input still has focus");
    let after = w.grid().expect("drawn").cell_width;
    assert!(after > before, "Increase Font Size didn't run: cell width {before:?} before, {after:?} after");
}

/// `input-select-all`: select-all in the palette's filter, then typing,
/// replaces the filter.
#[test]
fn select_all_in_the_palettes_filter_then_typing_replaces_it() {
    let mut w = Window::new(SHELL);
    w.action("open_command_palette");
    w.send("splt");
    w.action("text_input_left");
    w.action("text_input_select_all");
    w.send("tab");
    assert_eq!(w.input().as_deref(), Some("text=\"tab\" cursor=3 selection=3..3"));
    assert_eq!(w.written(), b"", "typed into the terminal");
}

/// `input-prompt-preselected`: Rename Tab opens its prompt with the title
/// selected, so typing replaces it.
#[test]
fn the_rename_prompt_opens_with_its_title_selected() {
    let mut w = Window::new(SHELL);
    w.action("rename_tab");
    w.send("x");
    let (header, _) = w.block("palette").expect("a prompt is open");
    assert!(header.starts_with("prompt \"Rename tab\""), "palette {header:?}");
    assert_eq!(w.input().as_deref(), Some("text=\"x\" cursor=1 selection=1..1"));
}
