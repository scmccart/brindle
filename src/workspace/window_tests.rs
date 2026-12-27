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
use crate::terminal::Sink;

/// The window's accessibility tree (`ui-accessibility`, tasks 3.1 to 3.5).
mod a11y;
/// The window's agent zones, over fake requests or a real core (task 4.2).
mod agents;
/// A start that waits while the Windows environment can't be read
/// (`windows-env-from-registry` 2.3).
mod base_env;
/// The window's fed terminals: program output through a session's sink
/// (task 5.2).
mod fed;
/// Tabs whose terminals are real sessions on a real core, started
/// through the window's `Starts` (task 6.4).
#[cfg(any(target_os = "linux", windows))]
mod live;
/// Fed tabs whose output a real core's sessions send (task 5.5).
mod served;
/// The secrets' window warning and Unlock Secrets (`env-secrets` 5.3).
mod secrets;
/// The settings dialog over the window's own config file (tasks 7.2 and
/// 7.3).
mod settings;
/// Tabs and splits started through the window's `Starts`, their
/// terminals fed (tasks 6.1 and 6.2).
mod started;

/// A window of one message-terminal tab, under a config of its own.
struct Window {
    ws: Entity<Workspace>,
    cx: &'static mut VisualTestContext,
    /// What the window's notifications wrote to the notify log.
    notices: notify::TestLog,
    /// The directory of the app's config file, `config.toml`, which holds
    /// the test's config and is the one the app's settings name (design
    /// D6): the settings dialog reads and writes it, never the user's.
    config_dir: crate::test_support::TempDir,
}

impl Window {
    /// The window, its app's config `toml` (bound as the app binds it: the
    /// default keys, then the config's), its one tab's terminal focused.
    /// The config's findings are reported as a loaded file's are
    /// (`Config::load_or_default`): the parse's, then its themes'.
    fn new(toml: &str) -> Self {
        Self::with_starts(toml, Starts::Server)
    }

    /// As [`Window::new`], its zones starting their agents through
    /// `starts`. The app has a session store that owns no state file, so
    /// the title tick a test's clock reaches records nothing.
    fn with_starts(toml: &str, starts: Starts) -> Self {
        let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
        Self::launched(toml, launch, starts)
    }

    /// As [`Window::with_starts`], the window opening `launch` as `main`
    /// opens its first window's: a launch request's tab, or a recorded
    /// window, starting its sessions through `starts`. `toml` is written to
    /// the window's own config file ([`Window::config_path`]), which the
    /// app's settings name.
    fn launched(toml: &str, launch: Launch, starts: Starts) -> Self {
        Self::launched_on(toml, launch, starts, LocalServer::unused())
    }

    /// As [`Window::launched`], this machine's terminal server being
    /// `local` (what `main` reads once and keeps as a global, design D8):
    /// the server the window's own starts, attaches and listings on this
    /// machine reach. [`Window::launched`]'s is a server no connection
    /// reaches, so a test window never reaches the user's.
    fn launched_on(toml: &str, launch: Launch, starts: Starts, local: LocalServer) -> Self {
        Self::launched_with(toml, launch, starts, local, None)
    }

    /// As [`Window::launched_on`], with the app's secrets installed over
    /// `secrets` (the test stand-in, OpenSpec change `env-secrets`) when
    /// given, before the window opens, as `main` installs them.
    fn launched_with(
        toml: &str,
        launch: Launch,
        starts: Starts,
        local: LocalServer,
        secrets: Option<crate::secrets::store::Store>,
    ) -> Self {
        let app = gpui::TestAppContext::single();
        let config_dir = crate::test_support::TempDir::new("window-config");
        let config_path = config_dir.join("config.toml");
        std::fs::write(&config_path, toml).expect("writing the test config");
        let loaded = Config::parse(toml).expect("the test config");
        let mut findings = loaded.findings;
        findings.extend(loaded.config.findings());
        let report = crate::config::ConfigReport { error: None, findings, rule_warnings: loaded.rule_warnings };
        let config = loaded.config;
        let notices = app.update(|cx| {
            brindle_ui::init(cx);
            Settings::set_ui_theme(&Theme::default(), cx);
            cx.set_global(Settings::new(config, report, Vec::new(), config_path));
            cx.set_global(local);
            // `main`'s: the keys, and the config's keybindings it couldn't
            // bind on the config line.
            crate::bind_keys(cx);
            let (_, notices) = notify::Notifier::init_for_test_logged(cx);
            cx.set_global(SessionStore::new(None));
            cx.set_global(crate::session::RecentStore::default());
            cx.set_global(crate::session::AgentOptionsStore::default());
            // The config reload worker and Reload Config, as `main` starts
            // them: a reload reads the window's config file
            // ([`Window::rewrite_config`]) and applies it to the window. The
            // endpoints it keeps connected are the config's, none here.
            cx.set_global(crate::server::hosts::Hosts::default());
            crate::start_config_reloads(cx);
            cx.on_action(|_: &crate::actions::ReloadConfig, cx| crate::request_config_reload(Vec::new(), cx));
            if let Some(store) = secrets {
                crate::secrets::Secrets::install(store, futures::channel::mpsc::unbounded().1, cx);
            }
            notices
        });
        let mut app = app;
        let (ws, cx) = app.add_window_view(|window, cx| Workspace::new(launch, "test".into(), starts, window, cx));
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        let mut this = Self { ws, cx, notices, config_dir };
        this.focus_terminal();
        this
    }

    /// The window's config file, which holds the test's config.
    fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// The text of the window's config file now.
    fn config_text(&self) -> String {
        std::fs::read_to_string(self.config_path()).expect("reading the test config")
    }

    /// Rewrites the window's config file with `toml` while the window
    /// runs, then reloads it as Reload Config does (`reload_config`): the
    /// app's reload worker reads the file and applies it to the window.
    /// (The file watcher, which asks for the same reload when the file
    /// changes, is `reload-theme-attached`'s, in e2e.)
    fn rewrite_config(&mut self, toml: &str) {
        std::fs::write(self.config_path(), toml).expect("rewriting the test config");
        self.action("reload_config");
    }

    /// The window with `count` message-terminal tabs, the last active and
    /// its terminal focused.
    fn with_tabs(toml: &str, count: u32) -> Self {
        let mut this = Self::new(toml);
        for session in 2..=count {
            this.ws.update_in(this.cx, |ws, window, cx| ws.launch_attach(session, Err(format!("tab {session}")), window, cx));
        }
        this.settle();
        this.focus_terminal();
        this
    }

    /// The window with a second tab, active and focused, inserted as a
    /// launch inserts one (`Workspace::insert_zone_tab`, with every
    /// subscription a session's tab has, which a message tab lacks), its
    /// zone a message terminal in place of a session: what a tab's zones
    /// send the window (a refused link's notice) reaches it from this one.
    fn with_zone_tab(toml: &str) -> Self {
        let mut this = Self::new(toml);
        this.ws.update_in(this.cx, |ws, window, cx| {
            let config = Workspace::settings(cx).clone();
            let profile = config.profiles[config.default_profile_index()].clone();
            let terminal = cx.new(|cx| Terminal::message("", config.profile_theme(&profile), &config, cx));
            let host = Host::of(&config, &profile).unwrap_or(Host::Local);
            ws.insert_zone_tab(profile, host, ZoneStart::Terminal(terminal), true, window, cx);
        });
        this.settle();
        this.focus_terminal();
        this
    }

    /// As [`Window::with_zone_tab`], its zone a terminal fed as a session's
    /// is ([`Terminal::fed`], design D5): what the test writes to the
    /// returned sink ([`Window::output`]) is scanned and parsed as a
    /// session's output is, so OSC finds (status, progress, contexts, the
    /// 133 prompt start) reach the terminal and its tab, and what the
    /// terminal answers is in [`Window::written`].
    fn with_fed_tab(toml: &str) -> (Self, Sink) {
        let mut this = Self::new(toml);
        let sink = this.add_fed_tab();
        (this, sink)
    }

    /// Adds a tab as [`Window::with_fed_tab`] does, active and focused,
    /// and returns its terminal's sink.
    fn add_fed_tab(&mut self) -> Sink {
        let sink = self.ws.update_in(self.cx, |ws, window, cx| {
            let config = Workspace::settings(cx).clone();
            let profile = config.profiles[config.default_profile_index()].clone();
            let (terminal, sink) = Terminal::fed(config.profile_theme(&profile), &config, cx);
            let host = Host::of(&config, &profile).unwrap_or(Host::Local);
            ws.insert_zone_tab(profile, host, ZoneStart::Terminal(terminal), true, window, cx);
            sink
        });
        self.settle();
        self.focus_terminal();
        sink
    }

    /// Program output into a fed tab's terminal, through its sink as a
    /// session's connection writes it, then the window until it has taken
    /// it.
    fn output(&mut self, sink: &mut Sink, bytes: &[u8]) {
        use crate::server::SessionSink as _;
        sink.output(bytes);
        self.settle();
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
    }

    /// The tabs' count, and which is active (from 0), from the dump's
    /// `--- tab N "TITLE" (active)` lines.
    fn tabs(&mut self) -> (usize, Option<usize>) {
        let dump = self.dump();
        let tabs: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- tab ")).collect();
        (tabs.len(), tabs.iter().position(|line| line.ends_with(" (active)")))
    }

    /// Gives focus to the active tab's terminal, as a launch does.
    fn focus_terminal(&mut self) {
        let handle = self.ws.read_with(self.cx, |ws, cx| ws.active_tab().expect("a tab").focus_handle(cx));
        self.cx.update(|window, cx| window.focus(&handle, cx));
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

    /// The active tab's terminal; with the settings tab active, the first
    /// terminal tab's, the one behind it.
    fn terminal(&mut self) -> Entity<Terminal> {
        self.ws.read_with(self.cx, |ws, cx| {
            let active = ws.active_tab().and_then(|t| t.active_terminal(cx));
            active.or_else(|| ws.tabs.iter().find_map(|t| t.active_terminal(cx))).expect("a terminal")
        })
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

    /// A press and release of `button` with `modifiers` at the centre of the
    /// active terminal's cell at `col`, `row`, through the frame's hitboxes.
    fn click(&mut self, col: usize, row: usize, button: MouseButton, modifiers: Modifiers) {
        let at = self.grid().expect("the terminal was painted").cell_center(col, row);
        self.cx.simulate_mouse_down(at, button, modifiers);
        self.cx.simulate_mouse_up(at, button, modifiers);
        self.settle();
    }

    /// Records the window's named elements from now on, as `main` does for
    /// a run with an `@` step (`brindle_ui::enable_hit_targets`), and draws
    /// a frame that records them.
    fn record_hits(&mut self) {
        self.cx.update(|window, cx| {
            brindle_ui::enable_hit_targets(cx);
            window.refresh();
        });
        self.settle();
    }

    /// Where a pointer step naming `name` (`[ZONE/]NAME[+FX,FY]`, without
    /// the `@`) presses in a frame drawn now: resolved as the runner
    /// resolves it (`pointer_hook::resolve`), from the frame's records
    /// and the active zone.
    fn hit(&mut self, name: &str) -> Result<Point<Pixels>, pointer_hook::Miss> {
        let step = pointer_hook::PointerStep::parse(&format!("@{name}"), pointer_hook::PointerAction::Hover)
            .unwrap_or_else(|why| panic!("@{name}: {why}"));
        self.record_hits();
        let ws = self.ws.clone();
        self.cx.update(|window, cx| {
            let records: Vec<pointer_hook::Recorded> = brindle_ui::hit_targets(window, cx)
                .iter()
                .filter_map(|record| pointer_hook::Recorded::new(&record.name, record.bounds, record.hidden))
                .collect();
            let (zone, point) = ws.read(cx).pointer_context(None, cx);
            pointer_hook::resolve(&records, &step.target, zone, point)
        })
    }

    /// [`Window::hit`], or a panic naming the miss and the frame's
    /// records.
    fn hit_or_panic(&mut self, name: &str) -> Point<Pixels> {
        match self.hit(name) {
            Ok(at) => at,
            Err(miss) => {
                let names: Vec<String> =
                    self.cx.update(|window, cx| brindle_ui::hit_targets(window, cx).iter().map(|r| r.name.to_string()).collect());
                panic!("@{name} missed ({}); recorded: {names:?}", miss.word())
            }
        }
    }

    /// A `--hover @NAME` step: the pointer moves over the element.
    fn hover(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
    }

    /// A `--click @NAME` step: a move to the element, then a press and
    /// release of the left button there.
    fn press(&mut self, name: &str) {
        self.click_named(name, MouseButton::Left);
    }

    /// A `--right-click @NAME` step.
    fn right_click(&mut self, name: &str) {
        self.click_named(name, MouseButton::Right);
    }

    fn click_named(&mut self, name: &str, button: MouseButton) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_mouse_down(at, button, Modifiers::none());
        self.cx.simulate_mouse_up(at, button, Modifiers::none());
        self.settle();
    }

    /// A `--double-click @NAME` step: a click, then a second press and
    /// release with a click count of 2.
    fn double_click(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        self.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        let modifiers = Modifiers::none();
        self.cx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: at, modifiers, click_count: 2, first_mouse: false });
        self.cx.simulate_event(gpui::MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: 2 });
        self.settle();
    }

    /// A `--press @NAME` step: a move to the element, then the left button
    /// held down there.
    fn hold(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        self.settle();
    }

    /// A `--hover @NAME` step while a `--press` holds the button: a drag
    /// onto the element.
    fn drag_to(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        self.settle();
    }

    /// A `--release @NAME` step: a move there with the button held, and
    /// its release there.
    fn release(&mut self, name: &str) {
        let at = self.hit_or_panic(name);
        self.cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        self.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        self.settle();
    }

    /// The dump's `--- hit NAME` lines' names, in the dump's order.
    fn hit_names(&mut self) -> Vec<String> {
        self.dump()
            .lines()
            .filter_map(|line| line.strip_prefix("--- hit "))
            .map(|rest| rest.split(" rect=").next().unwrap_or(rest).to_string())
            .collect()
    }

    /// The kind of the label the active terminal's last mouse copy or paste
    /// showed, read without the clock the label fades by.
    fn feedback(&mut self) -> Option<crate::terminal::feedback::FeedbackKind> {
        let view = self.ws.read_with(self.cx, |ws, cx| ws.active_tab().and_then(|t| t.active_view(cx)).expect("a terminal view"));
        view.read_with(self.cx, |view, _| view.feedback_kind())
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

// ---- the command palette (e2e `palette-*`) ----

/// A palette row's label, before its two-space gap and keys.
fn label(row: &str) -> &str {
    row.split("  ").next().unwrap_or(row)
}

/// `palette-lists-for-tab`: a terminal tab's command palette lists the
/// zone commands with their default keys and the tab's own commands, and
/// neither tmux commands nor, with no agent profile, the agent splits.
#[test]
fn a_terminal_tabs_palette_lists_its_commands_with_their_keys() {
    let mut w = Window::new(SHELL);
    w.action("open_command_palette");
    let (header, rows) = w.block("palette").expect("the palette is open");
    assert!(header.starts_with("list query=\"\" highlighted="), "palette {header:?}");
    let has = |row: &str| rows.iter().any(|r| r == row);
    let labelled = |name: &str| rows.iter().any(|r| label(r) == name);
    assert!(has("Split Terminal Right  [ctrl-shift-e]"), "rows: {rows:?}");
    assert!(has("Split Terminal Down  [ctrl-shift-o]"), "rows: {rows:?}");
    assert!(has("Split Right With Profile…"), "rows: {rows:?}");
    assert!(has("Close Zone  [ctrl-shift-x]"), "rows: {rows:?}");
    assert!(labelled("Focus Zone Left") && labelled("Clear Scrollback") && labelled("Rename Tab"), "rows: {rows:?}");
    let tmux: Vec<&str> = rows.iter().map(|r| label(r)).filter(|l| l.starts_with("tmux: ")).collect();
    assert_eq!(tmux, Vec::<&str>::new(), "tmux commands in a terminal tab");
    assert!(!rows.iter().any(|r| label(r).starts_with("Split Agent")), "agent splits with no agent profile: {rows:?}");
}

/// `palette-tab-stays`: tab and shift-tab in the palette keep focus in its
/// filter, with its text, and nothing reaches the terminal.
#[test]
fn tab_and_shift_tab_stay_in_the_palettes_filter() {
    let mut w = Window::new(SHELL);
    w.keys("ctrl-shift-p");
    w.send("split");
    w.keys("tab shift-tab tab");
    assert_eq!(w.focus(), "palette");
    assert_eq!(w.input().as_deref(), Some("text=\"split\" cursor=5 selection=5..5"));
    let (header, _) = w.block("palette").expect("the palette is open");
    assert!(header.starts_with("list query=\"split\" highlighted="), "palette {header:?}");
    assert_eq!(w.written(), b"", "typed into the terminal");
}

/// The font-size commands, which the filter `font size` lists in this order.
const FONT_SIZE: [&str; 3] = ["Increase Font Size", "Decrease Font Size", "Reset Font Size"];

/// A window with the command palette open on `font size`, and its cell
/// width before any of those commands ran.
fn font_size_palette() -> (Window, Pixels) {
    let mut w = Window::new(SHELL);
    let before = w.grid().expect("drawn").cell_width;
    w.keys("ctrl-shift-p");
    w.send("font size");
    let (_, rows) = w.block("palette").expect("the palette is open");
    assert_eq!(rows.iter().map(|r| label(r)).collect::<Vec<_>>(), FONT_SIZE, "rows for \"font size\"");
    (w, before)
}

/// `palette-wrap`: up from the first row highlights the last and down from
/// the last the first, shown by what enter then runs: up twice from
/// Increase is Decrease (without wrapping it would stay on Increase), and
/// down three times is Increase again (without wrapping it would stop on
/// Reset, which changes nothing). Home and end move the filter's caret, so
/// Increase, the first row, still runs after them.
#[test]
fn the_palettes_highlight_wraps_and_home_and_end_leave_it() {
    let (mut w, before) = font_size_palette();
    w.keys("up up enter");
    assert_eq!(w.block("palette"), None, "the palette is still open after enter");
    assert_eq!(w.focus(), "terminal");
    let after = w.grid().expect("drawn").cell_width;
    assert!(after < before, "up, up from the first row didn't run Decrease Font Size: {before:?} then {after:?}");

    let (mut w, before) = font_size_palette();
    w.keys("down down down enter");
    let after = w.grid().expect("drawn").cell_width;
    assert!(after > before, "down past the last row didn't run Increase Font Size: {before:?} then {after:?}");

    let (mut w, before) = font_size_palette();
    w.keys("home end enter");
    let after = w.grid().expect("drawn").cell_width;
    assert!(after > before, "home, end moved the highlight off the first row: {before:?} then {after:?}");
}

/// `palette-home-end`: home and end in the palette move its filter's
/// caret.
#[test]
fn home_and_end_move_the_palettes_caret() {
    let mut w = Window::new(SHELL);
    w.keys("ctrl-shift-p");
    w.send("split");
    w.keys("home");
    w.send("x");
    assert_eq!(w.input().as_deref(), Some("text=\"xsplit\" cursor=1 selection=1..1"), "after home");
    assert_eq!(w.focus(), "palette");
    w.keys("end");
    assert_eq!(w.input().as_deref(), Some("text=\"xsplit\" cursor=6 selection=6..6"), "after end");
}

/// `palette-prompt-focus`: Rename Tab chosen in the palette opens its
/// prompt with focus in its input; enter submits it, closing the prompt
/// with focus back on the terminal and the tab renamed.
#[test]
fn a_prompt_chosen_in_the_palette_takes_focus_and_gives_it_back() {
    let mut w = Window::new(SHELL);
    w.keys("ctrl-shift-p");
    w.send("rename tab");
    w.keys("enter");
    let (header, _) = w.block("palette").expect("the prompt is open");
    assert!(header.starts_with("prompt \"Rename tab\""), "palette {header:?}");
    assert_eq!(w.focus(), "palette");
    assert!(w.input().is_some(), "the prompt's input has no focus");

    w.send("renamed");
    w.keys("enter");
    assert_eq!(w.block("palette"), None, "the prompt is still open");
    assert_eq!(w.line("settings"), None);
    assert_eq!(w.focus(), "terminal");
    assert_eq!(w.line("tab 1").as_deref(), Some("\"renamed\" (active)"));
}

/// No palette, menu, or settings dialog is open, and focus is back on the
/// tab's terminal.
fn assert_no_overlay(w: &mut Window, what: &str) {
    assert_eq!(w.block("palette"), None, "{what}: a palette is open");
    assert_eq!(w.block("menu"), None, "{what}: a menu is open");
    assert_eq!(w.line("settings"), None, "{what}: the settings dialog is open");
    assert_eq!(w.focus(), "terminal", "{what}: focus");
}

/// `palette-escape`, by keys through the keymap: ctrl-shift-p opens the
/// command palette with focus in it and escape closes it, focus back on the
/// terminal; a palette opens over the settings tab, which stays the active
/// tab, and escape gives focus back to the dialog; the settings
/// (ctrl-shift-,) replace an open palette, and escape in them closes
/// nothing.
#[test]
fn escape_closes_the_palette_and_the_settings_tab_replaces_it() {
    let mut w = Window::new(SHELL);
    w.keys("ctrl-shift-p");
    let (header, _) = w.block("palette").expect("ctrl-shift-p opened no palette");
    assert!(header.starts_with("list query=\"\" highlighted="), "palette {header:?}");
    assert_eq!(w.focus(), "palette", "with the palette open");
    w.keys("escape");
    assert_no_overlay(&mut w, "after escape");

    let mut w = Window::new(SHELL);
    w.action("open_settings");
    w.keys("ctrl-shift-p");
    assert!(w.line("settings").is_some(), "the settings tab stays under the palette");
    assert!(w.block("palette").is_some(), "the palette didn't open over the settings");
    assert_eq!(w.focus(), "palette", "the palette over the settings");
    w.keys("escape");
    assert_eq!(w.block("palette"), None, "escape left the palette open");
    assert_eq!(w.focus(), "settings stop=\"list\"", "escape from the palette gives the settings tab its focus back");

    let mut w = Window::new(SHELL);
    w.keys("ctrl-shift-p ctrl-shift-,");
    assert_eq!(w.block("palette"), None, "the palette stayed open over the settings");
    assert!(w.line("settings").is_some(), "ctrl-shift-, opened no settings tab over the palette");
    w.keys("escape");
    assert!(w.line("settings").is_some(), "escape closed the settings tab");
    w.action("close_tab");
    assert_no_overlay(&mut w, "after closing the settings tab");
}

// ---- the tab strip (e2e `tabs-strip-keys`) ----

/// `tabs-strip-keys`, with three tabs, the third active: `focus_tab_strip`
/// puts focus on the strip without changing the tab; right from the last
/// tab wraps to the first with focus staying on the strip; home goes to the
/// first and escape gives focus back to its terminal; left goes to the
/// previous and enter gives focus back.
#[test]
fn the_strips_keys_switch_tabs_and_enter_or_escape_leave_it() {
    let mut w = Window::with_tabs(SHELL, 3);
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(2)), "terminal"), "three tabs, the third active");
    w.action("focus_tab_strip");
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(2)), "tabs"), "after focus_tab_strip");
    w.keys("right");
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(0)), "tabs"), "after right from the last tab");

    let mut w = Window::with_tabs(SHELL, 3);
    w.action("focus_tab_strip");
    w.keys("home escape");
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(0)), "terminal"), "after home and escape");

    let mut w = Window::with_tabs(SHELL, 3);
    w.action("focus_tab_strip");
    w.keys("left enter");
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(1)), "terminal"), "after left and enter");
}

// ---- the strip's profile menu, and the tab menu (e2e `profile-menu-*`,
// `tab-menu-*`) ----

/// The `Shell` profile, then `Other`, a plain `sh`.
const TWO_PROFILES: &str = "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Other\"\ncommand = \"sh\"\n";

/// `TOML` with the config key `keys` bound to the action `action`.
fn bound(toml: &str, keys: &str, action: &str) -> String {
    format!("{toml}\n[keybindings]\n\"{keys}\" = \"{action}\"\n")
}

/// `profile-menu-items`: the menu lists the profiles in config order with
/// the picker's descriptions and ctrl-alt-N, a separator, and Settings with
/// its key; down highlights the first, and focus is in the menu. Escape
/// closes it, and so does `open_profile_menu` again, focus back on the
/// terminal; a key the config binds to the action opens it.
#[test]
fn the_profile_menu_lists_the_profiles_and_settings_and_toggles() {
    let mut w = Window::new(TWO_PROFILES);
    w.action("open_profile_menu");
    w.keys("down");
    let (header, rows) = w.block("menu").expect("the menu is open");
    assert_eq!(header, "items=Shell|Other|-|Settings highlighted=0");
    assert!(rows[0].starts_with("Shell  ") && rows[0].ends_with("  [ctrl-alt-1]"), "Shell item: {rows:?}");
    assert!(rows[1].starts_with("Other  sh") && rows[1].ends_with("  [ctrl-alt-2]"), "Other item: {rows:?}");
    assert!(rows[2].starts_with("Settings") && rows[2].ends_with("  [ctrl-shift-,]"), "Settings item: {rows:?}");
    assert_eq!(w.block("palette"), None, "a palette is open");
    assert_eq!((w.tabs().0, w.focus().as_str()), (1, "menu"), "after open_profile_menu");
    w.keys("escape");
    assert_eq!(w.block("menu"), None, "the menu is open after escape");
    assert_eq!((w.tabs().0, w.focus().as_str()), (1, "terminal"), "after escape");

    w.action("open_profile_menu");
    w.action("open_profile_menu");
    assert_eq!(w.block("menu"), None, "the menu is open after open_profile_menu twice");
    assert_eq!(w.focus(), "terminal", "after open_profile_menu twice");

    let mut w = Window::new(&bound(TWO_PROFILES, "ctrl-shift-m", "open_profile_menu"));
    w.keys("ctrl-shift-m");
    let (header, _) = w.block("menu").expect("the bound key opened the menu");
    assert!(header.starts_with("items=Shell|Other|-|Settings "), "menu {header:?}");
    assert_eq!(w.focus(), "menu", "after the bound key");
}

/// `profile-menu-settings`: end and enter in the profile menu choose
/// Settings, which opens the settings in a tab after the one tab, with
/// focus in it; escape leaves it open, and closing the tab puts focus back
/// on the terminal.
#[test]
fn settings_chosen_in_the_profile_menu_opens_the_tab_and_closing_it_returns_to_the_terminal() {
    let mut w = Window::new(TWO_PROFILES);
    w.action("open_profile_menu");
    w.keys("end enter");
    assert_eq!(w.block("menu"), None, "the menu is open after choosing Settings");
    assert!(w.line("settings").is_some(), "no settings dialog");
    assert_eq!((w.tabs().0, w.focus().as_str()), (2, "settings stop=\"list\""), "after choosing Settings");
    w.keys("escape");
    assert_eq!((w.tabs().0, w.focus().as_str()), (2, "settings stop=\"list\""), "after escape");
    w.action("close_tab");
    assert_no_overlay(&mut w, "after closing the settings tab");
    assert_eq!(w.tabs().0, 1, "tabs after closing");
}

/// `profile-menu-palette-exclusive`: the profile menu and a palette replace
/// each other in either order, the command palette opened again over the
/// menu that replaced it replaces it in turn, and the settings dialog
/// replaces the menu, each with focus in what is open; escape from the
/// palette that replaced the menu gives focus back to the terminal.
#[test]
fn the_profile_menu_and_the_palettes_and_dialog_replace_each_other() {
    let opened = |actions: &[&str]| {
        let mut w = Window::new(TWO_PROFILES);
        for action in actions {
            w.action(action);
        }
        w
    };
    let mut w = opened(&["open_profile_menu", "open_profile_picker"]);
    assert_eq!(w.block("menu"), None, "menu, then the picker: the menu is open");
    assert!(w.block("palette").is_some(), "menu, then the picker: no palette");
    assert_eq!(w.focus(), "palette", "menu, then the picker");

    let mut w = opened(&["open_profile_picker", "open_profile_menu"]);
    assert_eq!(w.block("palette"), None, "picker, then the menu: the palette is open");
    assert!(w.block("menu").is_some(), "picker, then the menu: no menu");
    assert_eq!(w.focus(), "menu", "picker, then the menu");

    let mut w = opened(&["open_command_palette", "open_profile_menu", "open_command_palette"]);
    assert_eq!(w.block("menu"), None, "command palette, menu, command palette: the menu is open");
    assert!(w.block("palette").is_some(), "command palette, menu, command palette: no palette");
    assert_eq!(w.focus(), "palette", "command palette, menu, command palette");

    let mut w = opened(&["open_profile_menu", "open_settings"]);
    assert_eq!(w.block("menu"), None, "menu, then settings: the menu is open");
    assert!(w.line("settings").is_some(), "menu, then settings: no dialog");
    assert_eq!(w.focus(), "settings stop=\"list\"", "menu, then settings");

    let mut w = opened(&["open_profile_menu", "open_profile_picker"]);
    w.keys("escape");
    assert_no_overlay(&mut w, "escape from the palette that replaced the menu");
}

/// A lone tab's menu: neither move is enabled.
const LONE_TAB_MENU: &str = "items=Rename Tab|[Move Tab Left]|[Move Tab Right]|-|Close Tab highlighted=none";

/// `tab-menu-items`: the last of three tabs' menu has Move Tab Right
/// disabled and the default keys, and focus; the first tab's has Move Tab
/// Left disabled, and a lone tab's both. Escape closes it with focus back
/// on the terminal, and a key the config binds to `open_tab_menu` opens it.
#[test]
fn a_tabs_menu_disables_the_moves_past_its_ends() {
    let mut w = Window::with_tabs(SHELL, 3);
    w.action("open_tab_menu");
    let (header, rows) = w.block("menu").expect("the last tab's menu is open");
    assert_eq!(header, "items=Rename Tab|Move Tab Left|[Move Tab Right]|-|Close Tab highlighted=none", "the last tab");
    assert_eq!(
        rows,
        ["Rename Tab", "Move Tab Left  [ctrl-shift-pageup]", "Move Tab Right  [ctrl-shift-pagedown]", "Close Tab  [ctrl-shift-w]"],
        "the last tab's rows"
    );
    assert_eq!((w.tabs(), w.focus().as_str()), ((3, Some(2)), "menu"), "after open_tab_menu");
    w.keys("escape");
    w.action("activate_tab_1");
    w.action("open_tab_menu");
    let (header, _) = w.block("menu").expect("the first tab's menu is open");
    assert_eq!(header, "items=Rename Tab|[Move Tab Left]|Move Tab Right|-|Close Tab highlighted=none", "the first tab");

    let mut w = Window::new(SHELL);
    w.action("open_tab_menu");
    assert_eq!(w.block("menu").map(|(header, _)| header).as_deref(), Some(LONE_TAB_MENU), "a lone tab");
    w.keys("down escape");
    assert_eq!(w.block("menu"), None, "the menu is open after escape");
    assert_eq!(w.block("palette"), None, "a palette is open after escape");
    assert_eq!(w.focus(), "terminal", "after escape");

    let mut w = Window::new(&bound(SHELL, "ctrl-shift-m", "open_tab_menu"));
    w.keys("ctrl-shift-m");
    assert_eq!(w.block("menu").map(|(header, _)| header).as_deref(), Some(LONE_TAB_MENU), "after the bound key");
    assert_eq!(w.focus(), "menu", "after the bound key");
}

/// `tab-menu-exclusive`: the tab menu and the profile menu replace each
/// other either way, with focus in the menu, and escape from a tab menu
/// opened over the command palette closes everything, focus back on the
/// terminal.
#[test]
fn the_tab_menu_and_the_other_overlays_replace_each_other() {
    let mut w = Window::new(SHELL);
    w.action("open_tab_menu");
    w.action("open_profile_menu");
    let (header, _) = w.block("menu").expect("the profile menu is open");
    assert!(header.starts_with("items=Shell|-|Settings "), "tab menu, then the profile menu: {header:?}");
    assert_eq!(w.focus(), "menu", "tab menu, then the profile menu");

    let mut w = Window::new(SHELL);
    w.action("open_profile_menu");
    w.action("open_tab_menu");
    assert_eq!(w.block("menu").map(|(header, _)| header).as_deref(), Some(LONE_TAB_MENU), "profile menu, then the tab menu");
    assert_eq!(w.focus(), "menu", "profile menu, then the tab menu");

    let mut w = Window::new(SHELL);
    w.action("open_command_palette");
    w.action("open_tab_menu");
    w.keys("escape");
    assert_eq!(w.block("menu"), None, "command palette, tab menu, escape: a menu is open");
    assert_eq!(w.block("palette"), None, "command palette, tab menu, escape: the palette is open");
    assert_eq!(w.focus(), "terminal", "command palette, tab menu, escape");
}

/// `windows-tab-menu-background`: with the second of two tabs active, a
/// right press and release on the first tab's face, where the strip drew
/// it, opens the first tab's menu (Move Tab Left disabled) and leaves the
/// second tab active.
#[test]
fn a_right_click_on_a_background_tab_opens_its_menu_without_activating_it() {
    let mut w = Window::with_tabs(SHELL, 2);
    assert_eq!(w.tabs(), (2, Some(1)), "before the right-click");
    let face = w.ws.read_with(w.cx, |ws, _| ws.tab_bounds.borrow().first().copied()).expect("the strip drew the first tab");
    w.cx.simulate_mouse_down(face.center(), MouseButton::Right, Modifiers::none());
    w.cx.simulate_mouse_up(face.center(), MouseButton::Right, Modifiers::none());
    w.settle();
    assert_eq!(w.tabs(), (2, Some(1)), "after the right-click");
    let (header, _) = w.block("menu").expect("no menu open after the right-click");
    assert_eq!(header, "items=Rename Tab|[Move Tab Left]|Move Tab Right|-|Close Tab highlighted=none", "not the first tab's menu");
}

// ---- named elements (`debug-pointer-hook`, tasks 3.3 and 4.1) ----

/// Task 3.3: a dump with recording off (a run with no `@` step) has no
/// `--- hit` line; with it on, the strip's tab lines each have a `--- hit
/// tab:N` line, numbered by place from 0, before `--- motion`, and the
/// strip's buttons theirs.
#[test]
fn the_dump_has_hit_lines_only_while_recording_and_before_motion() {
    let mut w = Window::with_tabs(SHELL, 2);
    let dump = w.dump();
    assert!(!dump.contains("--- hit "), "hit lines with recording off:\n{dump}");
    w.record_hits();
    let dump = w.dump();
    let at = |line: &str| dump.lines().position(|l| l.starts_with(line)).unwrap_or_else(|| panic!("no {line:?} in:\n{dump}"));
    let tab_lines = dump.lines().filter(|line| line.starts_with("--- tab ")).count();
    assert_eq!(tab_lines, 2, "{dump}");
    for n in 0..tab_lines {
        assert!(at(&format!("--- hit tab:{n} rect=")) < at("--- motion"), "tab {n}'s hit line after motion:\n{dump}");
    }
    let names = w.hit_names();
    for name in ["new-tab", "profile-menu", "tab:0", "tab:1"] {
        assert!(names.iter().any(|n| n == name), "no --- hit {name}: {names:?}");
    }
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "the hit lines are sorted");
}

/// `@tab:0` (task 4.1): with the second of two tabs active, a press on the
/// first tab's face activates it.
#[test]
fn a_press_on_a_tabs_face_activates_it() {
    let mut w = Window::with_tabs(SHELL, 2);
    assert_eq!(w.tabs(), (2, Some(1)), "before the press");
    w.press("tab:0");
    assert_eq!(w.tabs(), (2, Some(0)), "after @tab:0");
}

/// `@profile-menu` (`debug-pointer-hook`, task 5.4): a press on `⌄` opens
/// the profile menu and a second press closes it; then a press on its
/// Settings item (`@menu-item:N`, N as the menu line counts it) opens the
/// settings dialog.
#[test]
fn presses_on_the_profile_menu_open_and_close_it_and_its_settings_item_opens_the_dialog() {
    let mut w = Window::with_tabs(SHELL, 1);
    w.press("profile-menu");
    let (header, _) = w.block("menu").expect("the press on ⌄ opened the profile menu");
    w.press("profile-menu");
    assert_eq!(w.block("menu"), None, "the second press left the menu open");
    assert_eq!(w.line("settings"), None);

    w.press("profile-menu");
    let items = header.split(' ').next().and_then(|items| items.strip_prefix("items=")).expect("the menu's items");
    let settings = items.split('|').position(|item| item == "Settings").unwrap_or_else(|| panic!("no Settings item: {header}"));
    w.press(&format!("menu-item:{settings}"));
    assert_eq!(w.block("menu"), None, "the menu stayed open");
    assert!(w.line("settings").is_some(), "@menu-item:{settings} opened no settings dialog: {}", w.dump());
}

// ---- right-click paste (e2e `clipboard-right-click-*`) ----

use crate::terminal::feedback::FeedbackKind;

/// What the clipboard holds: a command the e2e cases' shell would run.
const CLIP: &str = "echo pasted-$((6*7))";

/// The `Shell` config with `right_click = "paste"` and `top` at its top.
fn right_click_pastes(top: &str) -> String {
    format!("right_click = \"paste\"\n{top}{SHELL}")
}

/// Puts `text` on the window's clipboard, GPUI's test clipboard.
fn copy(w: &mut Window, text: &str) {
    w.cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
}

/// A right press and release on the terminal's top-left cell.
fn right_click(w: &mut Window) {
    w.click(0, 0, MouseButton::Right, Modifiers::none());
}

/// `clipboard-right-click-paste`: with `right_click = "paste"` and nothing
/// selected, a right-click pastes the clipboard into the terminal and the
/// label says "pasted".
#[test]
fn a_right_click_set_to_paste_pastes_the_clipboard() {
    let mut w = Window::new(&right_click_pastes(""));
    copy(&mut w, CLIP);
    right_click(&mut w);
    assert_eq!(String::from_utf8_lossy(&w.written()), CLIP, "what the right-click wrote");
    assert_eq!(w.feedback(), Some(FeedbackKind::Pasted));
}

/// `clipboard-right-click-off`: with the default config a right-click
/// types nothing and shows no label, though the clipboard has text.
#[test]
fn a_right_click_types_nothing_by_default() {
    let mut w = Window::new(SHELL);
    copy(&mut w, CLIP);
    right_click(&mut w);
    assert_eq!(String::from_utf8_lossy(&w.written()), "", "the right-click wrote");
    assert_eq!(w.feedback(), None);
}

/// `clipboard-right-click-selection`: with `right_click = "paste"`, a
/// right-click over a selection (from `select_all`, which copies nothing)
/// clears it and pastes, with `copy_on_select` off and on, and says
/// "pasted".
#[test]
fn a_right_click_over_a_selection_clears_it_and_pastes() {
    for top in ["", "copy_on_select = true\n"] {
        let mut w = Window::new(&right_click_pastes(top));
        copy(&mut w, CLIP);
        w.action("select_all");
        assert!(w.line("selection").is_some(), "{top:?}: select_all selected nothing: {}", w.dump());
        right_click(&mut w);
        assert_eq!(w.line("selection"), None, "{top:?}: the selection is left");
        assert_eq!(String::from_utf8_lossy(&w.written()), CLIP, "{top:?}: what the right-click wrote");
        assert_eq!(w.feedback(), Some(FeedbackKind::Pasted), "{top:?}");
    }
}

/// `clipboard-right-click-empty`: with nothing on the clipboard, or an empty
/// text, a right-click over a selection pastes nothing, keeps the selection,
/// and says there was nothing to paste.
#[test]
fn a_right_click_with_an_empty_clipboard_keeps_the_selection() {
    for clipboard in [None, Some("")] {
        let mut w = Window::new(&right_click_pastes(""));
        if let Some(text) = clipboard {
            copy(&mut w, text);
        }
        w.action("select_all");
        let selected = w.line("selection");
        assert!(selected.is_some(), "{clipboard:?}: select_all selected nothing: {}", w.dump());
        right_click(&mut w);
        assert_eq!(w.line("selection"), selected, "{clipboard:?}: the selection changed");
        assert_eq!(String::from_utf8_lossy(&w.written()), "", "{clipboard:?}: the right-click wrote");
        assert_eq!(w.feedback(), Some(FeedbackKind::NothingToPaste), "{clipboard:?}");
    }
}

/// `clipboard-right-click-reload`: a tab open under the default config,
/// where a right-click pastes nothing, pastes the clipboard once the config
/// file says `right_click = "paste"` and Reload Config has run (the app's
/// reload worker reading the file).
#[test]
fn a_right_click_pastes_once_the_reloaded_config_says_so() {
    let mut w = Window::new(SHELL);
    copy(&mut w, CLIP);
    right_click(&mut w);
    assert_eq!(String::from_utf8_lossy(&w.written()), "", "the right-click before the reload wrote");
    w.rewrite_config(&right_click_pastes(""));
    right_click(&mut w);
    assert_eq!(String::from_utf8_lossy(&w.written()), CLIP, "what the right-click after the reload wrote");
    assert_eq!(w.feedback(), Some(FeedbackKind::Pasted));
}

// ---- a profile shortcut past the last profile (e2e
// `profile-shortcut-missing`) ----

/// `profile-shortcut-missing`: ctrl-alt-5 with a one-profile config opens a
/// second tab, active, a message tab saying there is no profile 5, and the
/// first tab is still there.
#[test]
fn a_profile_shortcut_past_the_last_profile_opens_a_tab_saying_so() {
    let mut w = Window::new(SHELL);
    w.keys("ctrl-alt-5");
    assert_eq!(w.tabs(), (2, Some(1)), "the tabs after ctrl-alt-5");
    let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    assert!(screen.contains("There is no profile 5: the config has 1 profile."), "the new tab says: {screen:?}");
}

// ---- refused links and their notices (e2e `links-refused`,
// `links-notice-dismissed`) ----

/// An OSC 8 link to `uri` showing `text`, on a line of its own.
fn osc8(uri: &str, text: &str) -> String {
    format!("\x1b]8;;{uri}\x1b\\{text}\x1b]8;;\x1b\\\r\n")
}

/// A link Brindle refuses on every platform: a `file:` link to another
/// host. Nothing runs an opener for it, so no program starts.
const OTHER_HOST: &str = "file://elsewhere.invalid/x.exe";

/// What the config line says of [`OTHER_HOST`].
const OTHER_HOST_SAYS: &str = "couldn't open file://elsewhere.invalid/x.exe: it names another host (elsewhere.invalid)";

/// Clears the active terminal and shows `links`, one per line from the top.
fn show_links(w: &mut Window, links: &[(&str, &str)]) {
    let lines: String = links.iter().map(|(uri, text)| osc8(uri, text)).collect();
    w.feed(format!("\x1b[2J\x1b[H{lines}").as_bytes());
}

/// A ctrl-click (press and release) on the active terminal's cell.
fn ctrl_click(w: &mut Window, col: usize, row: usize) {
    w.click(col, row, MouseButton::Left, Modifiers::control());
}

/// `links-refused`: ctrl-clicks on an OSC 8 link whose scheme Brindle
/// doesn't open and on a `file:` link to another host put both refusals,
/// naming each link, on the window's config line, and write nothing into
/// the terminal: neither its program nor its screen gets them.
#[test]
fn ctrl_clicks_on_refused_links_say_why_on_the_config_line() {
    let mut w = Window::with_zone_tab(SHELL);
    show_links(&mut w, &[("ms-settings:privacy", "[settings]"), (OTHER_HOST, "[tool]")]);
    let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    assert_eq!(w.line("config"), None, "a config line before the clicks");
    ctrl_click(&mut w, 2, 0);
    ctrl_click(&mut w, 2, 1);
    let line = w.line("config").expect("no config line after the clicks");
    for says in ["couldn't open ms-settings:privacy: its scheme (ms-settings) isn't one Brindle opens", OTHER_HOST_SAYS] {
        assert!(line.contains(says), "the config line doesn't say {says:?}: {line}");
    }
    assert_eq!(String::from_utf8_lossy(&w.written()), "", "the clicks wrote");
    // The config line takes rows from the terminal, so compare its text.
    let after = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    assert_eq!(after.trim_end(), screen.trim_end(), "the screen's text changed");
}

/// `links-notice-expires`: a refused link's notice stays on the config
/// line until its lifetime has passed on the window's clock (GPUI's test
/// executor's, advanced here), then goes by itself; the click wrote
/// nothing.
#[test]
fn a_refused_links_notice_goes_once_its_lifetime_has_passed() {
    use crate::workspace::notices::NOTICE_LIFETIME;
    use std::time::Duration;
    let mut w = Window::with_zone_tab(SHELL);
    show_links(&mut w, &[(OTHER_HOST, OTHER_HOST)]);
    let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    ctrl_click(&mut w, 2, 0);
    let says = |w: &mut Window| w.line("config").is_some_and(|line| line.contains(OTHER_HOST_SAYS));
    assert!(says(&mut w), "no notice: {:?}", w.line("config"));
    w.cx.executor().advance_clock(NOTICE_LIFETIME - Duration::from_millis(1));
    w.settle();
    assert!(says(&mut w), "gone before its lifetime: {:?}", w.line("config"));
    w.cx.executor().advance_clock(Duration::from_millis(1));
    w.settle();
    assert!(w.line("config").is_none_or(|line| !line.contains("couldn't open")), "the notice outlived {NOTICE_LIFETIME:?}: {:?}", w.line("config"));
    assert_eq!(String::from_utf8_lossy(&w.written()), "", "the click wrote");
    // The config line took a row from the terminal and gave it back, so
    // the text may sit a row lower: compare it without its blank edges.
    let after = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    assert_eq!(after.trim(), screen.trim(), "the screen's text changed");
}

/// `links-notice-dismissed`: with an unknown theme's finding and a refused
/// link's notice both on the config line, `dismiss_notices` drops the
/// notice and keeps the finding; without it both stay.
#[test]
fn dismissing_notices_drops_a_links_notice_and_keeps_a_config_finding() {
    const FINDING: &str = "unknown theme \\\"no-such-theme\\\"";
    for dismiss in [false, true] {
        let mut w = Window::with_zone_tab(&format!("theme = \"no-such-theme\"\n{SHELL}"));
        show_links(&mut w, &[(OTHER_HOST, OTHER_HOST)]);
        ctrl_click(&mut w, 2, 0);
        if dismiss {
            w.action("dismiss_notices");
        }
        let line = w.line("config").expect("no config line");
        assert!(line.contains(FINDING), "dismissed {dismiss}: the config line lost the finding: {line}");
        assert_eq!(line.contains(OTHER_HOST_SAYS), !dismiss, "dismissed {dismiss}: the config line {line}");
    }
}

// ---- links opened with the settings' opener (e2e `links-local-click`,
// `links-mouse-mode`, `links-opener-fails`; task 8.3) ----

/// Makes `opener` the one the window's clicked links go to, as `main` puts
/// the one it read in the app's settings.
fn use_opener(w: &mut Window, opener: crate::settings::LinkOpener) {
    w.cx.update(|_, cx| cx.update_global::<Settings, _>(|settings, _| settings.set_link_opener(opener)));
}

/// An opener that appends each link it is given to a log, `opened.txt` in
/// `dir`: a real program, which the click runs as Brindle runs one. Gives
/// the opener and the log.
#[cfg(unix)]
fn recording_opener(dir: &std::path::Path) -> (crate::settings::LinkOpener, PathBuf) {
    let log = dir.join("opened.txt");
    let opener = dir.join("opener");
    crate::test_support::write_executable(&opener, &format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{}'\n", log.display()));
    (crate::settings::LinkOpener::Program(opener.display().to_string()), log)
}

/// The links the recording opener was given, in order, once it has been
/// given `count`: openers run on threads of their own, so the window takes
/// their answers as they come.
#[cfg(unix)]
fn until_opened(w: &mut Window, log: &std::path::Path, count: usize) -> Vec<String> {
    let what = format!("{count} links opened");
    crate::test_support::wait::until(&what, std::time::Duration::from_secs(10), || {
        w.settle();
        let opened: Vec<String> = std::fs::read_to_string(log).unwrap_or_default().lines().map(str::to_string).collect();
        (opened.len() >= count).then_some(opened)
    })
}

/// `links-local-click`'s moved share: ctrl-clicks hand the opener a plain
/// URL without its full stop, an OSC 8 link, and a URL long enough to wrap
/// (clicked on its second row), each once and in turn; a click without
/// ctrl, made first, opens nothing; and ctrl over the OSC 8 link makes it
/// the hovered one (the dump's `--- link`). (The underline drawn under the
/// hovered link stays in e2e.)
#[cfg(unix)]
#[test]
fn ctrl_clicks_hand_plain_osc8_and_wrapped_links_to_the_opener() {
    let dir = crate::test_support::TempDir::new("links-click");
    let (opener, log) = recording_opener(&dir);
    let mut w = Window::new(SHELL);
    use_opener(&mut w, opener);
    let cols = w.grid().expect("the terminal was painted").cols;
    let long = format!("https://example.com/{}/end", "a".repeat(cols + 10));
    let shown = format!(
        "\x1b[2J\x1b[Hsee https://example.com/plain.\r\n{}{}{long}\r\n",
        osc8("https://example.com/osc8", "go  here"),
        osc8("https://example.com/other", "a  b")
    );
    w.feed(shown.as_bytes());
    assert!(w.dump().contains("see https://example.com/plain."), "not shown: {}", w.dump());

    w.click(10, 0, MouseButton::Left, Modifiers::none());
    ctrl_click(&mut w, 10, 0);
    assert_eq!(until_opened(&mut w, &log, 1), ["https://example.com/plain"], "the plain URL");
    ctrl_click(&mut w, 0, 1);
    assert_eq!(until_opened(&mut w, &log, 2)[1..], ["https://example.com/osc8"], "the OSC 8 link");
    // The long URL's second row: the rows are joined into one link.
    ctrl_click(&mut w, 5, 4);
    let want = ["https://example.com/plain".to_string(), "https://example.com/osc8".to_string(), long];
    assert_eq!(until_opened(&mut w, &log, 3), want, "the opened links");

    let at = w.grid().expect("drawn").cell_center(0, 1);
    w.cx.simulate_mouse_move(at, None, Modifiers::control());
    w.settle();
    assert_eq!(w.line("link").as_deref(), Some("https://example.com/osc8"), "the hovered link");
}

/// `links-mouse-mode`: with SGR mouse reporting on, a ctrl-click on a link
/// opens it and isn't reported, while a plain click and a ctrl-click off
/// the link are: the terminal writes exactly their two presses and
/// releases.
#[cfg(unix)]
#[test]
fn a_ctrl_click_on_a_link_opens_it_unreported_while_other_clicks_are_reported() {
    let dir = crate::test_support::TempDir::new("links-mouse");
    let (opener, log) = recording_opener(&dir);
    let mut w = Window::new(SHELL);
    use_opener(&mut w, opener);
    w.feed(b"\x1b[2J\x1b[Hhttps://example.com/mouse\r\n\r\n\r\n\x1b[?1000h\x1b[?1006h");
    assert!(w.line("screen").is_some_and(|line| line.contains("MOUSE_REPORT_CLICK")), "reporting is off: {}", w.dump());
    ctrl_click(&mut w, 5, 0);
    w.click(5, 1, MouseButton::Left, Modifiers::none());
    ctrl_click(&mut w, 5, 2);
    assert_eq!(until_opened(&mut w, &log, 1), ["https://example.com/mouse"], "the opened links");
    assert_eq!(
        String::from_utf8_lossy(&w.written()),
        "\x1b[<0;6;2M\x1b[<0;6;2m\x1b[<16;6;3M\x1b[<16;6;3m",
        "the reported clicks"
    );
}

/// `links-opener-fails`: with an opener that doesn't exist, a ctrl-click on
/// a URL puts `couldn't open` with the link and the opener's path on the
/// window's config line, and nothing in the terminal: neither its program
/// nor its screen gets it.
#[test]
fn an_opener_that_cannot_run_says_so_on_the_config_line() {
    let dir = crate::test_support::TempDir::new("links-fails");
    let missing = dir.join("no-such-opener");
    let mut w = Window::with_zone_tab(SHELL);
    use_opener(&mut w, crate::settings::LinkOpener::Program(missing.display().to_string()));
    w.feed(b"\x1b[2J\x1b[Hsee https://example.com/fails\r\n");
    let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    ctrl_click(&mut w, 10, 0);
    let line = crate::test_support::wait::until("the opener's failure on the config line", std::time::Duration::from_secs(10), || {
        w.settle();
        w.line("config").filter(|line| line.contains("couldn't open https://example.com/fails"))
    });
    assert!(line.contains("no-such-opener"), "the config line doesn't name the opener: {line}");
    assert_eq!(String::from_utf8_lossy(&w.written()), "", "the click wrote");
    let after = w.terminal().read_with(w.cx, |t, _| t.screen_text());
    assert_eq!(after.trim(), screen.trim(), "the screen's text changed");
}

// ---- the find bar's input (e2e `search-input-selection`) ----

/// `search-input-selection`'s moved share: reopening the find bar selects
/// the query it kept, and end, left and `z` then edit the input to `fozo`
/// with the caret after the `z`, and the bar searches for the edited query:
/// its focused match moves from `foo`'s row to `fozo`'s. (The find line's
/// `query` is the input's text, so the match shows the search.)
#[test]
fn reopening_the_find_bar_selects_its_query_and_an_edit_searches_again() {
    let mut w = Window::new(SHELL);
    w.feed(b"\x1b[2J\x1b[Hfoo here\r\nfozo there\r\n");
    let focused = |w: &mut Window| {
        let find = w.line("find").expect("no find line");
        find.split(' ').find_map(|field| field.strip_prefix("focused=")).map(str::to_string).unwrap_or_default()
    };
    w.action("find");
    w.send("foo");
    assert_eq!(w.input().as_deref(), Some("text=\"foo\" cursor=3 selection=3..3"), "typed into the bar");
    assert_eq!(focused(&mut w), "0,0", "foo's match");
    w.action("find_close");
    w.action("find");
    assert_eq!(w.input().as_deref(), Some("text=\"foo\" cursor=3 selection=0..3"), "reopened");
    w.action("text_input_end");
    w.action("text_input_left");
    w.send("z");
    assert_eq!(w.input().as_deref(), Some("text=\"fozo\" cursor=3 selection=3..3"), "after end, left and z");
    assert_eq!(focused(&mut w), "1,0", "the search didn't follow the edit to fozo");
}

// ---- the config line (e2e `tmux-legacy-config`) ----

/// `tmux-legacy-config`: a config a version with tmux support left behind,
/// with its `tmux` and `tmux (classic)` profiles and `tmux_session_end`,
/// loads with no error, and the window's config line names each removed
/// key. (Its state file is `main.rs`'s
/// `a_state_file_with_a_tmux_entry_restores_its_local_tabs`.)
#[test]
fn the_removed_tmux_keys_are_named_on_the_config_line() {
    let legacy = format!(
        "tmux_session_end = \"ask\"\n{SHELL}\n[[profiles]]\nname = \"tmux\"\ntmux = \"control\"\ntmux_session = \"main\"\n\n\
         [[profiles]]\nname = \"tmux (classic)\"\ntmux = \"plain\"\ntmux_session = \"main\"\n"
    );
    let mut w = Window::new(&legacy);
    let line = w.line("config").expect("no config line");
    assert!(line.starts_with("\"Config: "), "the config didn't load: {line}");
    for want in [
        "tmux_session_end is ignored",
        "profile \\\"tmux\\\": tmux is ignored",
        "profile \\\"tmux\\\": tmux_session is ignored",
        "profile \\\"tmux (classic)\\\": tmux is ignored",
        "profile \\\"tmux (classic)\\\": tmux_session is ignored",
    ] {
        assert!(line.contains(want), "the config line doesn't name {want:?}: {line}");
    }
    assert_eq!(w.tabs(), (1, Some(0)), "the window's tabs");
}

/// `reload-config-findings`' moved share: a config Brindle doesn't use as
/// written (an unknown theme, a font size out of range, and a binding to an
/// action that doesn't exist) names all three on the config line, the
/// keybinding's from `main`'s `bind_keys`, and the tab's terminal draws in
/// the built-in `brindle-dark`; the file fixed and reloaded (Reload Config,
/// the app's reload worker) takes the line away and the tab takes the
/// file's theme. (The captured backgrounds stay in e2e.)
#[test]
fn a_reload_of_the_fixed_file_takes_the_config_lines_findings_away() {
    let findings = format!(
        "theme = \"tokyonight\"\n{SHELL}\n[font]\nsize = 200\n\n[keybindings]\n\"ctrl-shift-y\" = \"split_zone_rihgt\"\n"
    );
    let mut w = Window::new(&findings);
    let line = w.line("config").expect("no config line");
    for (what, text) in [
        ("the unknown theme", "tokyonight"),
        ("the theme used instead", "brindle-dark"),
        ("the clamped size", "font.size 200 is out of range, using 96"),
        ("the binding's keys", "ctrl-shift-y"),
        ("the binding's action", "split_zone_rihgt"),
    ] {
        assert!(line.contains(text), "the config line doesn't name {what} ({text:?}): {line}");
    }
    let background = |w: &mut Window| w.terminal().read_with(w.cx, |t, _| t.theme.background);
    let dark = crate::theme::builtin_theme("brindle-dark").expect("brindle-dark").background;
    assert_eq!(background(&mut w), dark, "the tab's theme");

    w.rewrite_config(&format!("theme = \"fixed\"\n{SHELL}\n[themes.fixed]\nbackground = \"#101418\"\n"));
    assert_eq!(w.line("config"), None, "the config line after the fix");
    assert_eq!(background(&mut w).to_string(), "#101418", "the tab's theme after the fix");
}
