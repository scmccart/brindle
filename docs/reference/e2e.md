# End-to-end suite and the other opt-in tests

Repeatable checks of what only the launched app shows (pixels, the window manager, another program, more than one launch, a real shell, the debug hooks) live in `tests/e2e/` as named cases; GUI behaviour a GPUI test window can show is a view or `Workspace` test in `src/` (`testing R13`). The suite is an opt-in `harness = false` test target, so plain `cargo test` skips it. The cases drive Brindle through its debug hooks ([`debug-hooks.md`](debug-hooks.md)); the rules a test must keep are in `docs/architecture/testing-architecture.md`. The CI jobs that run the suite are in [`ci.md`](ci.md), the Windows cases in [`windows.md`](windows.md), and what no case can reach in [`../manual-checks/README.md`](../manual-checks/README.md).

```sh
BRINDLE_E2E=1 cargo test --test e2e                  # every case (opens windows: ask first)
BRINDLE_E2E=1 cargo test --test e2e -- titles palette  # cases whose names contain a filter
BRINDLE_E2E=1 cargo test --test e2e -- --list        # the selected cases' names (filters and --shard apply); "(no display)" marks one that opens no window (none now: tests/cli.rs runs those)
BRINDLE_E2E=1 cargo test --test e2e -- --self-test   # the harness's own parser tests
BRINDLE_E2E=1 cargo test --test e2e -- --shard 2/3   # every 3rd selected case, from the 2nd
```

## How a case runs

- Cases run Brindle with the debug hooks and compare its dump with the expected screen text, sample colors in window captures, or read OSC 10/11 replies.
- Local Linux tabs run in the terminal server, so the cases that open windows need `brindle-remote`: plain `cargo build` builds it (every crate is a default member), but `cargo test --test e2e` doesn't, so the suite stops with a message when the helper beside the binary (or `BRINDLE_REMOTE_AGENT`) is missing or older than its sources (for a `BRINDLE_E2E_BIN` outside this build, of another release than the binary's).
- Each case gets its own `BRINDLE_SERVER_DIR`, `/tmp/brindle-e2e-<pid>-<n>` (holder socket paths under `target/` exceed the 108-byte `sun_path` limit).
  After the case the harness runs `brindle-remote stop`, copies the core's log to `server-core.log` in the case directory and removes the server directory;
  a `serve` or `hold` still running then fails the case, and is killed, and so does one that ran in a systemd scope (`brindle-serve-…`/`brindle-hold-….scope`, read from `/proc/<pid>/cgroup` before the stop), the sign of a launch that missed the isolation.
  The background indicator (`brindle --tray`, OpenSpec change `server-tray-indicator`) counts as a role: the generated configs set `[server] tray = false`, so only the `tray-*` cases start one (`Run::tray`), each in its case's directory, and the stop step gives a case's tray 25 s to notice the server is gone (it exits after 15 s without a core) and fails it when one is left or ran in a `brindle-tray-….scope`;
  its `tray.log` is kept as `server-tray.log`.
  The `tray-*` cases (`cases/tray.rs`) read what the tray would show from its stand-in file (`BRINDLE_TRAY_LOG`), so they need no StatusNotifierItem host.
  The `secrets-locked-restore` case (`cases/secrets.rs`, OpenSpec change `env-secrets`) writes a fixture file for the secret store's stand-in (`BRINDLE_TEST_SECRET_STORE`, `TestSwitch::SecretStore`) so it needs no keyring: a profile mapping a variable starts after the stand-in's accepted unlock with it set, and after a dismissed prompt without it, its tab and the window saying so (`Dump::secrets`, the `--- secrets` line).
- The isolation (`isolate`: `BRINDLE_CONFIG`, `BRINDLE_STATE_DIR`, `BRINDLE_SERVER_DIR`, `BRINDLE_CACHE_DIR` (`common::server::cache_dir`, the server directory's `cache`, where agent sessions keep attached text), `BRINDLE_TEST_DESKTOP_DIR` (the case's `desktop`, `brindle::desktop_dir`, in place of the launchers' directories), `BRINDLE_NO_SCOPE=1`, `DISPLAY`, no `WAYLAND_DISPLAY`), the server directories, the helper check and the stop step live in `tests/common/server.rs`, shared with the perf suite; every Brindle a case launches goes through `isolate` (`Run::run`, the `instance-*` cases' `Launcher` and the Windows cases' `run_with`), with the case's own variables after it. The Windows process queries (`winproc`) are in `tests/common/` too.
- Expected colors come from the `e2e` theme in the generated test config (`tests/e2e/brindle.rs`), not from built-in themes.
- Each case's config, dumps, logs, captures (`.ppm`) and transcripts are kept in `target/tmp/e2e/<case>/`.
- Every run has its own `BRINDLE_STATE_DIR` (`<case>/state`), so nothing touches the real saved session. Quitting leaves local tabs detached in the server, and every launch attaches detached sessions, so when a run exits the harness hangs up the sessions it left detached; `Run::keep_detached()` (the `local-server-*` cases) keeps them for the case or the next run. The Windows cases' `run_with` hangs them up the same way, and `run_keeping` (the restore check in `windows-pwsh-integration`) keeps them. `Run` passes `terminal PROFILE --no-restore` first (`terminal` alone on a restoring run with a command), and `Run::command` passes `-e`, placed last.
- When a change adds a GUI check that only the launched app can show, add it as a case here instead of a one-off script;
  one a GPUI test window can show is a view or `Workspace` test (`testing R13`).
  The composed-path holders `testing R19` names stay.
  A case function marked `// Holds the join for: …` runs the join of cases deleted as covered in parts, or moved down with a join no lower test runs (`restore-local-tabs` restores the window that `restore-merge-windows`' and `tmux-legacy-config`'s unit tests read from a state file);
  its entry in [`e2e-audit-ledger.md`](e2e-audit-ledger.md) names them, and moving or deleting it means judging those joins again.
  A case moved down to a lower-tier test goes with its ledger entry;
  when a Windows case still registers its function after its Linux case has moved, the function stays with `#[cfg_attr(not(windows), allow(dead_code))]`, and its doc names the test that replaced the Linux case.
  No case function is in that state now;
  the helpers only `win.rs`'s cases use (`attach.rs`'s `answering`, `attach_file`, and `parts_of`, for `windows-agent-attach`) carry the same attribute.

## The `Workspace` test window

A case whose behaviour a GPUI test window can show moves to `src/workspace/window_tests.rs` (OpenSpec change `e2e-move-down`).
Its `Window` fixture is a `Workspace` in a `VisualTestContext` with one message-terminal tab (`Launch::Attach` with an error, so `Terminal::message`), its config bound as `main` binds it (`main.rs`'s `bind_keys`: the default keys, then the config's `[keybindings]`, those it couldn't bind named on the config line), and written to a `config.toml` in a directory of the window's own, which the app's `Settings` name as `main`'s name the user's (`Window::config_path`, `Window::config_text`; design D6), so whatever reads or writes the config file reads or writes the test's.
The app's config reload worker runs as `main` starts it (`start_config_reloads`, with Reload Config's handler): `Window::rewrite_config` writes the file and dispatches `reload_config`, and the worker reads it and applies it to the window (`main.rs`'s `apply_config`), as does a write from the settings dialog;
the file watcher isn't started (`reload-theme-attached` holds it in e2e).
A test reads the same lines `--dump-screen-after` prints (`Workspace::dump_active_screen`), presses keys through the keymap and focus (`simulate_keystrokes`, as `--key` does), dispatches an action to the focused element (`dispatch_action`, as `--action` does), types with `send_to_active` (as `--send` does), and reads what a message terminal was given to write (`Terminal::written`, `cfg(test)`).
The right-click paste tests put text on GPUI's test clipboard (`write_to_clipboard`), press with `simulate_mouse_down`, and read the label a press set with `TerminalView::feedback_kind` (`cfg(test)`), which ignores the label's real-time fade.
A press on a tab face goes where the strip last drew it, from `Workspace::tab_bounds` (which `TabList::on_trigger_bounds` records).
A message tab lacks the subscriptions a session's tab has, so what a zone sends the window (a refused link's notice) is tested in `Window::with_zone_tab`, which adds a second tab through `Workspace::insert_zone_tab` with a message terminal as its zone;
its link tests ctrl-click only links Brindle refuses, which no opener runs for.
A zone tree alone is tested the same way in `src/zone_view.rs`'s tests, restored in a test window with `ZoneTreeView::from_restored` and laid out there (`the_smallest_zone_of_a_deep_split_can_only_be_closed`).

**Agent zones** (task 4.2, design D4) are in `src/workspace/window_tests/agents.rs`.
`Window::with_starts` gives the `Workspace` a test's `Starts` (`zone_view::TestStarts`), which records each start's `NewAgent` (`take_agents`: the kind, with the profile, directory, and first prompt the window's code decided) and makes the zone the test's way;
a test opens an agent tab as a launch does (`Window::launch_profile`, through `Workspace::launch`) and reads the window's dump lines as above.
`FakeAgents` makes each zone over `FakeRequests` (`agent::test_support::Zone::started`, its session running; `FakeAgents::linked` makes it with `Zone::linked`, through `Agent::linked` as a spawn does, in a directory of the test's, so the command a terminal login runs is the profile's): `FakeAgents::feed` folds transcript events into a zone's sink, `replay` folds them as a replay does, `calls` takes the requests the zone made, and `sent` answers its last request, as a core answers a prompt it took.
`RealAgents` makes each over the `RealCore` fixture (below): one connection, a session per start running the fake agent on the test's script (`RealAgents::scripted` gives each start its own, the last one for any start after them), its transcript going to the zone's own sink and its requests through the session, the zone made through `Agent::linked` (`test_support::linked`), as a spawn makes it.
Each start is shaped as its kind shapes `Agent`'s own (`shaped`: a chooser's request and model for `NewAgent::Choosing`, a listed conversation's for `NewAgent::Continuing`), in the directory `agent::spawn::directory` gives with no home directory, so with no `-d` and no profile `cwd` the agent runs where the core does.
What a zone starts itself (a continue, New conversation, a listed conversation a stopped zone takes) runs the config's profile on the same connection (`connect_on`), so a test that needs it builds the config with `RealAgents::configured`, its profile `Fake` running the fake agent on a script of the test's (`fake_on`).
`RealAgents::until` settles until a condition holds, within the scaled limit, `until_listed` until the core's listing (`Connection::list`) does, and `RealAgents::stop` closes the window and stops the core, failing on a role left.
The window keeps the notification log's lines (`Window::notices`, over `notify::Notifier::init_for_test_logged`'s `TestLog`, the lines `BRINDLE_NOTIFY_LOG` would hold), and `Window::activate` makes the test window the active one, which GPUI's test window isn't at first, so a notice for the active tab is held back as it is on a desktop.
A test that needs a terminal beside its agent zones adds a fed tab (below) to the same window with `Window::add_fed_tab`, as the Send Last Command Output to Agent tests do (task 5.5: the palette asking which zone, the notice when there is none or no output to send, and an output over the attachment limit).
`FakeAgents::with_terminal_tab` opens a tab of the config's default profile as a launch does, its terminal fed through `Starts::terminal`, so a split from it asks with a palette and says why it refused as a session's tab does (the message tab has neither subscription), and `RealAgents::in_shells` (Linux) opens the window on such a tab with every terminal a real session on the same connection (`TestStarts::both`, `Terminal::spawn_with`), so a typed `cd` moves a real shell.
Task 6.3's tests there hold the split keys of both kinds from a terminal zone and from an agent zone, the palette a split of a kind with two profiles asks with, the refusal with no agent profile, and the directory each kind of split starts in;
and a terminal login's zone, which `ZoneTreeView::open_login_zone` starts through `Starts::terminal`, so the test reads its `NewTerminal` (the profile's program with the method's arguments, the agent's directory, the method's variables over the profile's) and ends its program through the fed terminal's sink: its place and focus, the splits it refuses, its exit 1 offering the methods again, and its exit 0 restarting the agent, over fake requests and, on a real core, taking up the conversation with `session/resume`.
The app has a session store that owns no state file, so the title tick a settle's clock reaches records nothing.
For example:

```rust
let mut f = FakeAgents::new(FAKE_PROFILE);
f.w.launch_profile("Fake");
assert_one_fake_spawn(&f.starts.take_agents());
f.feed(0, &[ready(), titled("Hello.txt file creation")]);
assert_eq!(f.w.active_title().as_deref(), Some("\"Hello.txt file creation\""));
```

**Fed terminals** (task 5.2, design D5) are in `src/workspace/window_tests/fed.rs`.
`Window::with_fed_tab` adds a second tab, active and focused, as `Window::with_zone_tab` does, but its zone's terminal is `Terminal::fed` (`cfg(test)`): a terminal with no program whose output comes from the test through the `server::Sink` a session's connection feeds, returned with the window.
`Window::output` writes bytes to that sink (`SessionSink::output`) and settles, so they are scanned, parsed and sent through the event gate as a session's output is: OSC 7501 status records and their notifications, OSC 9;4 progress (a report split across two writes meets the sink's one scanner), OSC 3008 contexts, OSC 133 and 633 prompt marks, OSC 2 titles, OSC 52 clipboard writes, bells, and OSC 9, 777, and 99 notifications reach the terminal and its tab as they do from a session, what the terminal answers (the 7501 query's reply, OSC 10, 11, and 4 colour queries' from its theme, OSC 22 pointer queries', a mouse report, OSC 99's query, `p=alive`, and close replies, DA1's) is in `Window::written`, and what the tab notifies is in `Window::notices`, the lines `BRINDLE_NOTIFY_LOG` would hold (task 5.3: titles, bodies, OSC 99's flags and closes, and what the occasion, the `when` setting, the active tab, and the rate limits hold back).
`Window::add_fed_tab` adds another, for a test that needs a fed tab behind a newer one, or several tabs titled by their programs' OSC 2 (task 5.4's tab menu test closes the window's first, message tab).
A reload is the `Workspace`'s share of one: the test sets a new `Settings` global and calls `Workspace::apply_config`, as `main.rs`'s `apply_config` does after the reload worker reads the file, and the colour queries after it are answered from the restyled tab's theme.
The find bar counts its matches on a timer after an edit, so a test advances the test executor's clock past it (`advance_clock`) rather than waiting.
The tests write the bytes a shell would print (`command` and `prompt` give a command marked as Brindle's bash script marks it), so the real scripts stay with the cases that load them (`shell-failed-mark`, `shell-script-line-*`).
A zone tree of fed terminals is tested the same way in `src/zone_view.rs` (`two_fed_zones`), for a tab's progress and badge across its zones.
For example:

```rust
let (mut w, mut sink) = Window::with_fed_tab(SHELL);
w.output(&mut sink, b"\x1b]9;4;1;3");
w.output(&mut sink, b"0\x1b\\");
assert_eq!(w.line("progress tab=2").as_deref(), Some("state=normal percent=30"));
```

**Started terminals** (task 6.1, design D4) are in `src/workspace/window_tests/started.rs`.
A terminal zone starts through the window's `Starts` too (`Starts::terminal`, from a launch, a new tab, a restored tab or zone with no session, and a split), so a test's `TestStarts` records each start's `NewTerminal` (`take_terminals`: the profile, host, command, and directory the window's code decided;
`NewTerminal::spawn_request` gives the request `Terminal::spawn` would send for it, environment included) and makes the zone's terminal: by default a fed one, whose sink it keeps (`take_sinks`).
`Window::launched` opens the window with a `Launch` of the test's (a profile's tab, a recorded window) in place of the message tab.
`Started` holds such a window over `TestStarts::fed()`, keeps each started terminal's sink in start order, feeds start `n`'s terminal (`Started::output`) or ends its program (`Started::exits`, `SessionSink::exited`), reads the `--- zones` and `--- zone` lines, and finds which terminal a typed key reached (`Started::typed_into`), which is where focus is.
Task 6.2's tests there hold a split from the command palette, splitting and directional focus, closing a zone, an ended zone, and a split tab, the zone menu's items and choices, New Tab and Close Tab keeping focus, a profile chosen from the profile menu, a split's colour replies from its profile's theme, and a restored window's fallbacks for a gone profile and directory.
Two of them start real sessions on a `RealCore` (Linux): `TestStarts::terminals` makes each terminal with `Terminal::spawn_with` (the body `Terminal::spawn` runs, its request, sink, and backend, given the test's connection where `spawn` gives the process's connection to the host's server, `client::shared`), so a typed `cd` moves a real shell and a split asks for the directory the window reads from its process, and a tab whose host is a remote endpoint (its session still on the local core) takes the directory its program reported with OSC 633 for a new tab there.
For example:

```rust
let mut s = Started::new(SHELL);
s.action("split_zone_right");
assert_eq!(s.zones().as_deref(), Some("count=2 active=2"));
assert_eq!(s.starts.take_terminals().len(), 2, "the tab's and the split's");
```

**The settings tab** (task 7.2, design D6, and OpenSpec change `settings-in-a-tab`) is in `src/workspace/window_tests/settings.rs`.
The window hosts it as Brindle does: the `open_settings` action runs `Workspace::open_settings`, which builds the dialog's model from the window's own config file (`Window::config_path`) and opens it as the body of a tab of its own (`TabContent::Settings`), so what it reads, previews, and writes is the test's file and never the user's.
A test drives it with its actions (`settings_edit`, `settings_next_field`, `settings_section_next`, …, as `--action` does) and with keys through the keymap and focus (`simulate_keystrokes`: tab and shift-tab through its `FocusStops`, a list's `e` and `d`, escape), and reads the dump's `--- settings` line (`Window::settings`, `SettingsDialog::describe`), the focused stop from `--- focus settings stop="…"` (`Window::stop`: a field's or button's label, `list`, `sections`, or `close` for the `X`), and the file (`Window::config_text`).
Task 7.3's tests there hold the dialog opening on Profiles and the section-next action stepping through the sections to each one's first stop (`settings-sections`), shift-tab wrapping from the profile editor to Save and back (`settings-tab-wrap`), escape closing an open select's menu before the editor (`settings-escape-menu`), a list's keys and tab on to the first button (`settings-list-stop`, whose ring stays with `settings-focus-rings`), the ssh remote's Connect at launch switch and space on it (`settings-editor-connect-at-launch`, in the Remotes section since `remotes-named`, whose other test there takes a remote through New, the in-use refusal, a rename's warning and the profile editor's Edit remote), a built-in theme's refusals of `e` and `d` (`settings-builtin-theme`), and the window's tab keys (ctrl-tab, ctrl-shift-tab, ctrl-pagedown and ctrl-pageup) switching tabs from every kind of stop, through the keymap, with the section as it was (`settings-tab-keys`), and the section list changing sections by up, down and end.
Task 7.4's read the theme the tab's terminal view draws in (`Window::background`, from `Terminal::theme`) where the cases captured the tab, and the grid's laid-out line height (`Window::line_height`): a theme previewed from the list, cancel ending it, apply writing the theme line and the reload showing it (`settings-preview`, `-cancel`, `-apply`), a profile's theme previewed, saved after its last key, and followed through a rename (`settings-profile-preview`, `-save`, `-rename`), enter on a focused Discard or Cancel and closing the tab from an editor and the delete question (`settings-enter-on-button`, `-close-button`), the section list's keys, its hold, and the preview dropped on leaving Theme (`settings-section-list`, whose ring stays in e2e), a config whose `themes` isn't a table (`settings-themes-not-a-table`), and a font size previewed, cancelled, and applied (`settings-fonts`);
that a restyle repaints the tab is `reload-theme-attached`'s.
Task 7.5's edit an agent profile and save only what changed, with its option rows' problems marked (`agent-settings-profile-edit`, `-invalid`), the Clipboard section's switches, apply, and the right-click paste after its reload (`settings-clipboard`), and text typed into a theme editor's focused field (`input-settings-tab`);
in `window_tests.rs`, a right-click pasting once a reloaded config says so (`clipboard-right-click-reload`), escape and the one-overlay rule by key (`palette-escape`), Settings from the profile menu and the menu replaced by the palettes and the dialog (`profile-menu-settings`, `profile-menu-palette-exclusive`), and a config's findings on the config line going after a reload of the fixed file (`reload-config-findings`, whose captures stay in e2e);
in `window_tests/agents.rs`, an agent zone's tool rows following a reloaded `[agent]` table and its continue taken away when a reload drops its profile (`agent-tool-settings`, `agent-continue-profile-gone`);
and in `window_tests/started.rs`, Open Config editing the file on this machine under a remote default profile (`reload-config-editor-local`).
For example:

```rust
let mut w = Window::new(CONFIG);
w.action("open_settings");
assert_eq!(w.stop().as_deref(), Some("list"));
w.keys("escape");
assert_eq!((w.settings(), w.focus().as_str()), (None, "terminal"));
```

What it was found to show (task 2.2's spike, `a_test_window_lays_out_the_terminal_and_a_press_reaches_its_cell`):

- **The terminal is laid out.** GPUI's test platform draws a window whenever it is dirty, with `NoopTextSystem`, whose every glyph advances 0.6 em and whose font metrics are fixed. A tab's `TerminalView` is painted at once: the grid's origin is 13,55 (as in a headless e2e run) and its cell 8.4x18 at the default font size, in a 225x56 grid on the test display's maximized window at scale 2, and the terminal is resized to that grid. A zoom lays it out again in wider or narrower cells, so a test can tell which font-size command ran.
- **A simulated press reaches a cell.** `simulate_mouse_down` and `simulate_mouse_up` at `GridLayout::cell_center(col, row)` go through the frame's hitboxes to `TerminalView::mouse_down` and `mouse_up`: with SGR mouse reports on (fed as output), the press at column 5, row 2 writes `\e[<0;6;3M` and its release `\e[<0;6;3m`.
- **A simulated drag selects, and each press and release that changes the grid's pointer draws a frame** (task 5.4). `simulate_mouse_move` with the left button pressed, between a press and a release, drags a selection over laid-out cells; a drag meant to take a cell's text starts in that cell's left half (a press at its centre starts the selection after it). The window is drawn after each event that dirties it, so the dump's `--- grid-pointer`, the last drawn frame's choice, shows the text beam while the button is held and the program's pointer again after the release (`a_selection_drag_over_a_programs_crosshair_shows_the_text_beam_while_held`).

What it can't show, so those cases stay in e2e: pixels (nothing is rasterized and the glyph widths are synthetic, so a real font's metrics, fallback and wide glyphs aren't there), the window manager and real window sizes, the system clipboard and the X primary selection of another program (GPUI's test clipboard is the window's own), IME, more than one launch, a real shell or session (a message or fed terminal has no program: a fed one runs the session's sink, but the bytes are the test's, not a shell's), and the debug hooks themselves.

## Variables

- `BRINDLE_E2E_BIN` tests another binary (default: this build's), such as an installed or unpacked release: the harness finds the helper beside it as Brindle does (on Linux an archive's `brindle-remote-linux-x86_64` first, for local tabs and the `remote-*` cases, which then leave Brindle to find it), and since that helper has no sources here, it must report the binary's version instead (`common::server::check_helper`).
- `BRINDLE_E2E_SLOW=2` doubles every delay, Brindle's step spacing included (through `--step-interval`).
- `BRINDLE_E2E_DISPLAY` picks the X display (default `:0`).
- `BRINDLE_REMOTE_E2E_REQUIRED=1`, `BRINDLE_E2E_SWITCHES_REQUIRED=1`, `BRINDLE_FAKE_ACP_AGENT`: below.

## Pointer steps

A case presses through Brindle's pointer steps (`docs/reference/debug-hooks.md`; OpenSpec change `debug-pointer-hook`), never OS input. `Run::hover`, `press`, `release`, `click`, `right_click` and `double_click` take either position form, a cell (`ctrl-3,0`) or an element (`@tab:1`); `Run::hover_element`, `click_element`, `right_click_element`, `press_element` and `release_element` add the `@` after any modifiers (`click_element("ctrl-link:2.0.0")` is `--click ctrl-@link:2.0.0`, through `element_pos`). A run with an element step gets `--- hit` lines in its dump: `Dump::hit(NAME)` is the named element's rectangle when it shows. A pointer step that pressed nothing fails the run, naming it and the dump file (`pointer_miss_failure`), unless the run called `Run::expect_miss()`; the case then reads `Dump::pointer_misses()` (`(POS, reason)` pairs). The parsers and `element_pos` are checked by the self-test's `pointer steps`.

The cases that press by name (OpenSpec change `debug-pointer-hook`, design decision 7) hold the hook itself and what only the launched app shows;
what a press on each element does is a view or `Workspace` test.
`pointer-element` (`cases/pointer.rs`): `@tab:0` with two tabs, the pointer modality a press sets with no `--modality`, a hover that changes nothing, the `--- hit` lines, the profile menu's item by two presses and by one press dragged and released, a right-click on a tab opening its menu, a cell's double-click selecting a word, and an unpainted `@confirm:cancel` missing as `absent`.
`agent-pointer-copy`: a code block's and a message's copy buttons, pasted back through the system clipboard Brindle owns (no `xclip`).
`agent-select-copy` (OpenSpec change `agents-chat-selection`): a paragraph selected by `--press @text:2.0.0` and `--release`, a word by `--double-click`, and both of a reply's paragraphs by a press on `@text:2.0.0` and a release on `@text:2.1.0`, each checked through `--- agent-selection` and then copied by `--action copy` and pasted back into the prompt.
`agent-pointer-links`: links opened by a ctrl-press through a recording `BRINDLE_LINK_OPENER`, none by a plain press, and the `mailto:` link's confirmation closed by Cancel, the backdrop and enter,
then opened.
`agent-pointer-turn`: two agent zones' permission requests answered and their turns stopped by name (`@1/stop`, `@stop`).
`agent-question-answered` (OpenSpec change `agents-form-elicitation`): the fake agent's form (a single-select with previews and an `Other` answer, a required text field and a boolean) answered by presses on its card's controls (`@question:2:option:question_0=tracing`, `@question:2:note:question_0`, `@question:2:field:name`, `@question:2:submit`) and `--key`s typed into its inputs, the agent's `expect-response` reading the `accept`; `agent-question-withdrawn`: a form outliving its turn, withdrawn by the agent's `$/cancel_request` once the next prompt reaches it, its row reading `no-longer-needed`.
`windows-agent-pointer` (`win.rs`): a copy pasted, a link's confirmation and a permission's option, on Windows.

## Waits

Every wait a case makes goes through `tests/e2e/wait.rs`'s `Scale` (`ctx.scale()`, `Copy` so a `call_at` closure can carry it: `secs`, `poll`, `eventually`, `observe_for`), so its limit stretches with `BRINDLE_E2E_SLOW` and a passing run never reaches it; a delay in a pane's shell waits for a file the case creates (`Gate` in `cases/mod.rs`) rather than sleeping. An offset measured against one of Brindle's own unscaled limits isn't a test delay: it is written unscaled, through `Run::dump_after_last_step`, with the limit named beside it. `Scale::poll` and `eventually`, a run's wait for Brindle's exit, the capture's window waits and the server stop's wait for its roles check at once, then after 10 ms, doubling to every 100 ms (`common::Backoff`); `observe_for` samples every 100 ms for its whole window.

### Ready-paced runs

A run whose checks are all of a state that, once reached, stays, ends on `Run::dump_when(TEXT)` (`--dump-when`, repeatable, OpenSpec change `e2e-wait-backoff`): Brindle dumps as soon as the dump holds every text after the last step, and the run's `dump_at` stays its deadline, never raised. A text that didn't show by the deadline fails the run, naming it and the dump file (`dump_when_failure`; a case expecting that reads `<label>.dump` itself). `dump_when` makes the run ready-paced: a wait, and the step after a wait, run at once, so every wait must name a text only the step before it produces (Brindle logs `already showed` for one that doesn't). `Run::wait_for_dump(TEXT)` (`--wait-for-dump`) waits for any line of the dump (focus, palette, menu, zones, settings), where `wait_for` sees only the active zone's screen or agent lines.

`Run::run` refuses, before anything is spawned (`ready_conflicts`), a `dump_when` beside `call_at`, `theme_at`, `capture_at`, `dump_after_last_step`, `expect_exit` or `expect_killed`: each needs the fixed clock or expects no dump. The Windows cases' `run_with` takes `--dump-when` in its arguments and fails a timeout the same way.

A run moves to `dump_when` only when (1) every check on its dump, and on files read after it (the fake agent's received prompts, `BRINDLE_NOTIFY_LOG`), is of a state that stays, none an absence; (2) its `dump_when` texts are what the last steps produce, usually the last `wait_for` moved there, with the strongest check beside it; (3) every wait names a text that can't show before the step it follows; (4) it keeps its `dump_at` as the deadline; (5) it has none of the settings above. Others stay on the fixed schedule. A migrated run that flakes is fixed at its cause (usually a stale or missing wait) or put back on the fixed schedule, never padded. `grep 'already showed'` and `grep -- '--dump-when: dumped' target/tmp/e2e/*/*.log` show stale waits and how near each run came to its deadline.

## The fake ACP agent

`brindle-fake-acp-agent` is a test binary: `brindle-remote-agent`'s second `[[bin]]` (`remote-agent/src/fake_acp/`), a scripted ACP agent (`expect`, `send`, `respond`, `wait-file`, … steps, and `pace MS`, which spaces each later write `MS` after the previous one on a monotonic deadline, for the perf suite only; the parser is pure, `fake_acp/script.rs`). The helper's real-role tests (`remote-agent/tests/agents.rs` and the agent cases of `upgrade.rs`, `manage.rs` and `relay.rs`) run it in place of a real agent, through `CARGO_BIN_EXE_brindle-fake-acp-agent`, and so do Brindle's client tests on a real core, which find it beside their executable (below). Every `cargo build` puts it in `target/<profile>/` beside `brindle-remote`, but nothing packages it, and the archives' listing checks ([`ci.md`](ci.md)) fail if it slips in. Its parser's tests run with `cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent`.

Every `session/update` a script plays is a `send` of the whole line, so a new kind of update needs no new step. The OpenSpec change `agents-ui-reference-gaps` plays three (its parser test `send_plays_relayed_text_a_link_and_a_pending_tool_call` holds them whole): relayed text is a `user_message_chunk` sent between the `expect session/prompt` and its `respond`, while the turn runs (`{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"[Request interrupted by user]"}}`); a citation is an `agent_message_chunk` whose content is a `resource_link` (`{"type":"resource_link","uri":"https://docs.rs/serde","name":"serde","title":"serde - Rust"}`), cited where it comes in the message; and a pending call is a `tool_call` with `"status":"pending"`, left so behind a `wait-file` gate until a `tool_call_update` sends `"completed"`. No script sets an option's `default`: the change's tests of it feed transcript events.

One agent process serving several zones (OpenSpec change `agents-shared-process`) is played with `expect-in SESSION METHOD` and `respond-in SESSION JSON`: `expect-in` reads until a message with that method whose `params.sessionId` is `SESSION` comes, and keeps the lines it skips, which every later `expect`, `expect-in` and `expect-response` looks through first, oldest first; `respond-in` answers the last request an `expect-in` of that session matched. The script answers each `session/new` with its own `sessionId` (`expect session/new` and `respond {"sessionId":"a"}`, then again for `b`), and serves the two sessions' prompts in whatever order they come. The parser test is `expect_in_and_respond_in_name_their_session`.

A clear (OpenSpec change `agents-clear-rename`) needs nothing new for a second conversation on one process: the script expects a second `session/new` and answers it, then `session/close`. An agent that holds one conversation a process is played with `once PATH` … `again`: on the script's first run (no file at `PATH`) the agent creates the file and plays the steps up to `again`, then idles; a later run of the same script (the clear's restart runs the same command) skips to the steps after `again`, so `respond-error` on the second `session/new` before `again` and a fresh `initialize` and `session/new` after it play the restart, and `respond-error` on `initialize` after it plays a restart that fails. An agent with its own `rename` command and no title is a script whose `initialize` leaves out `sessionCapabilities.title` and whose `available_commands_update` lists `rename`. The cases are in `tests/e2e/cases/agent_clear_rename.rs`.

AIR's records (the OpenSpec change `agents-air-extensions`) need no step of their own either: a script `send`s a line a real agent wrote in an AIR capture (`remote-agent/tests/fixtures/acp/*-air-*.log`, its `a>c` lines), whole, with its `params.sessionId` made the script's `s1` and nothing else changed (the captures keep their key order, and so does the rewrite). The helper's tests pick the lines with `support::fake_agent::captured(name, pick)` and the real-core view tests with `real_core::air`'s `captured(log, pick)`. The first `compaction_update` of claude-agent-acp's `/compact`, which `air_a_captured_compaction_is_one_entry_with_its_facts` (`remote-agent/tests/agents/air_extensions.rs`) sends after its `expect session/prompt`, is:

```
send {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"compaction_update","compactionId":"cec64e63-1169-4a48-b348-44a2c1576c36","status":"in_progress","_meta":{"jetbrains":{"air":{"version":1,"contextCompaction":{"version":1}}}}}}}
```

The captures hold no failure, no load, no permission reason and no standard `prompt_suggestions_update`, so those tests build such records from the AIR doc's shapes, as a `send` or, for a failure that ends a turn, a `respond` whose answer carries `_meta.jetbrains.air.sessionFailure` beside `"stopReason":"end_turn"`.

Managing conversations (the OpenSpec change `agents-air-session-management`) needs no step either. An agent that declares AIR's index, archive, rename and rewind answers `initialize` with them in the answer's own `_meta` (`support::fake_agent::declaring` with `MANAGES_AIR`, and `MANAGES` offering `fork` and `close`); its message ids and cursors are `send`s of `agent_message_chunk`s with a `messageId` and of `cursor_update`s (`said_as`, `cursor_after`); and `_session/rewind`, `session/fork`, `_session/archive`, `_session/unarchive`, `_session/rename` and the index's `session/list` are methods an `expect` names, answered with `respond` (`{"rewound":true}`, `{"rewound":false,"reason":"backgroundWork"}`, `{"sessionId":"f1"}`, `{}`) or `respond-error` with its `data` (`{"cursorId":…}`, `{"reason":"archived"}`, `{"details":…}`), as the captures hold them. The parser test `steps_play_an_agent_that_manages_its_conversations` holds those lines, and the real-role tests are `remote-agent/tests/agents/session_management.rs`. The cases are in `tests/e2e/cases/agent_air_sessions.rs`: a rewind by `@rewind:N` and the restored draft sent again (`agent-rewind`), its refusals (`agent-rewind-refused`), a fork from `@fork:N` into a split and the whole conversation's into a new tab, each zone loading the fork on a later run of the same script (`once` … `again`; `agent-fork-message`, `agent-fork-whole`), and on a `-r` launch's chooser the archived stage (`agent-conversations-archived`) and the row menu by shift-F10 and by `--right-click @palette-row:0`, archiving and renaming (`agent-conversations-archive-rename`); the rows' `cwd` is the suite's directory, where a launch with no `-d` lists.

Background work (the OpenSpec change `agents-air-background-work`) needs no step either. An agent that declares it answers `initialize` with async tasks, native and background subagents and a goal control in the answer's own `_meta` (`support::fake_agent::declaring` with `BACKGROUND_AIR`); a subagent is a `send` of `subagent_spawned` on `s1`, then its own updates and its permission request (a `send` with an id, then `expect-response`) on its child session, then `subagent_state_update` on `s1` (`subagent`, `update_on`, `child_said`, `child_ask`, `subagent_ended`); a task is `async_task_spawned` and `async_task_state_update` (`task_spawned`, `task_state`); a goal is a `session_info_update` snapshot or its `null` (`goal`); and `_session/async_task/stop` and `_session/goal` are methods an `expect` names, answered with `respond` (`{"stopped":true}`, `{"stopped":false}`, `{}`), each in the captures' shapes (B2, B3, B10, B12). The parser test `steps_play_an_agent_with_background_work` holds those lines, and the real-role tests are `remote-agent/tests/agents/background_work.rs`. The cases are in `tests/e2e/cases/agent_background.rs`, each reading the dump's `--- shown`, `--- child`, `--- task` and `--- background` lines: a subagent's line, `@tool:N` on the call its first tool call names as its parent tool use, showing its conversation, and `agent_back_to_main` the main one again (`agent-subagent-open`); a subagent's permission request marking the menu's trigger and row, `@background` then `@background-item:N` showing it, and the request answered there (`agent-subagent-attention`); and a backgrounded call's line and the menu's task row each opening the call's sheet, whose `@sheet:stop` has the agent stop the task (`agent-background-task-stop`). The first two hold the turn with a `wait-file` never created, so the subagent runs all through.

The agent cases (`tests/e2e/cases/agent.rs`, each `Case::needs_fake_agent()`) play an agent with it, from a script each writes into its case directory, gating the agent's steps on files the case creates (a Shell tab's `touch`, so they follow Brindle's steps) rather than sleeps.
The harness finds it through `tests/common/fake_agent.rs`: `BRINDLE_FAKE_ACP_AGENT` when set, else `brindle-fake-acp-agent` beside the suite's own build (never beside `BRINDLE_E2E_BIN`), and stops when it is missing or older than `remote-agent/src/fake_acp/`, naming the command to build it: `cargo build -p brindle-remote-agent --bin brindle-fake-acp-agent` (with `--release` for a release build;
plain `cargo build` builds it too).
No case uses the `SessionStartDelay` fault switch now (`BRINDLE_TEST_SESSION_START_DELAY`: the session's thread sleeps that many milliseconds between the core's answer and the running session, while the reader folds the agent's `Ready`): the two cases that did moved to the real-core tests `a_first_prompt_waits_for_a_held_session_and_goes_once` and `an_attached_zone_held_in_its_set_up_takes_no_prompt_until_it_runs` (`src/agent/view/tests/real_core/sessions.rs`), which pass the delay to the session's thread (`Session::start_agent_delayed`, `Session::attach_delayed`).

## Brindle's client against a real core

What a case needed only to see Brindle's own client meet a real core and the fake agent moves to a unit test on the `RealCore` fixture (`src/server/client/real_core.rs`, OpenSpec change `e2e-move-down`, design D3), which plain `cargo test --workspace` runs on Linux and Windows.
It starts a real core and holders from the `brindle-remote` built beside the test executable, in a directory of the test's own under the system temporary directory (no systemd scope, its own attachment cache), dials them with `client::Session` and `Connection`, and runs `brindle-fake-acp-agent` from a script the test writes.
Its guard runs `brindle-remote stop` and fails the test when a process of the server is left, as a case's stop step does.
At most four fixtures live at once in one test process, which keeps the cores a binary starts at once few;
a fixture that waits longer than the scaled `PLACE_LIMIT` for a place fails, naming its tag, rather than hanging the binary.
Its dial starts the core through the client's own start path, but waits for the core's ready signal within a `BRINDLE_TEST_SLOW`-scaled 10 s of its own rather than Brindle's 2 s, which no test here checks.
How it works is in [`../code-map.md`](../code-map.md), under Brindle's client.

The agent cases that only needed the zone to hear a real core through the client (task 3.4) are `src/agent/view/tests/real_core.rs`: each runs an `AgentView` in a GPUI test window over an `Agent` whose sink the session delivers to and whose requests go through the session, plays the case's script, types, presses keys and dispatches actions in the view as the case did, opens the script's gates by writing their files, and asserts the zone's dump lines (the same lines `--dump-screen-after` prints), what the agent recorded it was sent, and which transcript event kinds the client delivered.
They hold a turn, thoughts and Markdown (streamed, and a long table), the tool calls (a call's sheet opened by Previous Tool Call and kept through its completion, streamed command output, an agent's terminal run by the core, a Guardian review approved and one escape aborted, the output and item bounds), a missing agent command, and the logins (demanded at the start and by a prompt, a method chosen by keys, failed, cancelled, a held prompt sent again, and a first prompt waiting through one).
Task 3.5's are in its `sessions` and `usage` modules: the prompt queue (a waiting prompt removed or sent at the turn's end, one held at `max_tokens` or by a stop and sent again or discarded from its row, and a held prompt held again when a second client attaches the session), an agent refusing ACP 1 or speaking 2, an agent exiting mid-turn, a sink that breaks on an event (`agent::sink::Sink::with_fault`, the fault switch's own path) leaving the session listed detached, and usage, session info, and rate limits, live and after a second client attaches.
Its `continues` module continues a conversation through the client: an exited agent restarted from its button by `session/resume`, one offering only `session/load` with its replay muted, a prompt held at the exit and sent again to the new agent, a continue the agent refuses, and, on Linux (`cfg(unix)`, as the cases ran), a holder killed under the agent (continued on the same session) and a core killed under an exited one (continued in a new session once the client, reconnecting, finds the session gone: a wait whose limit adds the client's own `RECONNECT_LIMIT`, unscaled, to its scaled one, `test_support::wait::eventually_past`).
A restart runs the config's `Fake` profile, which there runs the fake agent on the test's second script.
Task 3.6's `options` module holds the agent's commands listed on `/` and a chosen one sent as a prompt, Brindle's option commands typed (`/model so`, ` /mode plan`, a refused `/model gpt`, one during a turn, and an agent command named `model` shadowing Brindle's), Next Agent Mode stepping and wrapping, both lists again after a second client attaches, the lists gone at an exit and back after a continue with the mode set back, and a profile's starting values set before the first prompt goes, held, in order, or refused.
Its `plans` module holds a plan's line following each update, the same plan and items after a second client attaches mid-turn, and a named Markdown plan opened by its action and gone when the agent removes it.
Its `attach` module holds an `@` word's files found by the core in the session's directory and the chosen one sent as a link, a command's output attached to a prompt that waits, is held and sent again, or is discarded with its kept text, and the config's attachments directory and a keep time of 0 reaching the core.
Its `images` module holds a PNG dropped on the zone reaching the agent as image content of its type and hash, kept by the core, the motion clock let go, and an image waiting with its prompt, sent at the turn's end or removed with the discarded prompt.
`agent-tool-diff` stays an e2e case for its capture of the diff's colours.
The agent terminal's test is `cfg(unix)`, its command being `sh`.

Task 3.7's terminal tests are `src/server/client/real_core/sessions.rs`, a terminal session's tab (the fixture's `Terminal`) against the real core: a core started with `FOO=1` (`RealCore::set_role_env`) runs a request's program with the request's `FOO=2`, on Linux and Windows (`local-server-env`);
the session's holder killed (`RealCore::kill`) tells the tab the session was lost, never that it exited, with nothing written after, on both platforms too (`local-server-holder-lost`);
and on Linux the holder's fault switch (`BRINDLE_TEST_HOLDER_PANIC` on the roles, skipped as `fault-switches` by a helper that doesn't list it) failing one input is one note in the tab while later input runs (`local-server-session-error`).
Task 8.2 adds, on Linux, a session's core and holder killed while the server directory is mode 000, so no core comes back: the client's connection is started with a clock of the test's (`Connection::start_clocked`, whose app value `Connection::start` passes is `Instant::now`), which reads 3 s later at each look, so the reconnect gives up past `RECONNECT_LIMIT` at once and the tab is told the session was lost naming the system's `Permission denied` (`local-server-no-core-back`).

Task 5.5's are `src/workspace/window_tests/served.rs`: `Served` holds a `Workspace` test window and one connection to a `RealCore`, and `Served::tab` adds a fed tab (`Window::add_fed_tab`) whose session (`Session::start_with`, `sh -c` on Linux and `pwsh -Command` on Windows, 80 by 24) delivers to the fed terminal's sink through a `Watched` wrapper.
The wrapper notes the links that went down, the replays that ended, and why the connection let the session go;
at a link's loss it writes a full reset and `stale-screen` to the terminal, so what the tab shows after the reconnect is the replay's, not what it kept;
and it panics on output holding a marker, as `BRINDLE_TEST_SINK_PANIC` makes the app's sink panic.
`Served::restart_core` kills the core (its pid from a probe dial's `WELCOME`) and waits, within the client's `RECONNECT_LIMIT`, for the link's loss and one replay;
a holder starts the next core 3 s after it lost its own.
The tests: a full-screen program back on the alternate screen after a core restart, keeping its pid and answering a key (`local-server-core-restart`);
a bell, an OSC 9, and a `blocked` record notifying once live and nothing after the restart, the record brought back by the replay (`local-server-replay-quiet`; the restarted core's replay is rendered, so it holds no bell or OSC 9);
and a sink failing on one tab's output, its broken line shown, its session listed detached and still listed after the quit, while the other tab's session on the same connection runs on (`local-server-sink-panic`).
The Windows job runs them too.

Task 6.4's are `src/workspace/window_tests/live.rs`: `Live` opens a `Workspace` test window whose every terminal start (the launch's tab, a new tab, a split) is `Terminal::spawn_with` on one connection to a `RealCore` (`TestStarts::terminals`), so Close Zone, Close Tab, Close Window, typed input, and the layouts the recorder sends reach real sessions through each terminal's own backend, and the test reads the core's listing (`Live::listed`, `Live::info`).
The window's local server is the core too (`Window::launched_on` with `RealCore::local_server()`, the `LocalServer` global `main` sets from its one read of the environment, design D8), so what the window reaches through the process's own connection to this machine's server (an attach, the sessions palette's listing and kill) reaches the test's core;
`Live::stop` cuts that connection before the core stops.
Every other test window's local server is `LocalServer::unused()`, which reaches no server.
`Connection::sever` (`cfg(test)`) ends the connection as a killed Brindle's ends: the link closes with nothing sent, and it never reconnects.
The tests, on Linux (`/bin/sh`) and on Windows (PowerShell, a program's end read from the process list): Close Zone ending that zone's program and Close Window then leaving the other zone's session detached (`local-server-close-zone`);
a command tab's program ending with the window, no session left (`local-server-close-command`);
one tick of `Workspace::send_layouts` and a cut connection leaving both of a split's sessions detached with the tab's layout (`local-server-layout-live`);
and the core and then its holder killed, the lost tab's input and Close Tab reaching nothing once a new tab's session on the reconnected connection has its id (`local-server-reused-id`).
Through the window's local server, on both platforms: the sessions palette over four sessions left detached on the core, down and the kill ending the second row's and passing the highlight to the row that was third, which enter attaches (`local-server-palette-highlight`);
a local server whose helper variable names a missing file, with no core, giving this machine's `could not list sessions` row and no "No detached sessions" note (`local-server-palette-unlisted`);
and `Live::helperless`, a window on Brindle's own starts (`Starts::Server`) whose local server looks for the helper beside a Brindle in an empty directory, so the launch's tab shows the missing-helper error and a new tab, once the helper is put there, runs in the core under a holder (`local-server-no-helper`: the lookup is made at each connection, not kept from the failed start).
`remote-palette-slow-host` stays an e2e case: a test window runs each listing on its test thread, so a listing that never answers ends at `LIST_LIMIT` before the test clock reaches `OPEN_GRACE` (its ledger entry).
Its two `cfg(windows)` tests advance the test clock (`Live::tick`) to run the title tick against a real PowerShell session: a tab under the console's default title named `PING` while ping runs and `pwsh` after (`windows-title-child`; its rename half is `fed.rs`'s `a_renamed_tab_keeps_its_title_until_cleared`), and the privileged badge on an elevated program's tab and none on an unelevated one's (`windows-elevation-badge`).
`windows-zones`' record and restore is `started.rs`'s `a_split_tab_recorded_and_restored_keeps_its_three_zones_and_its_active_one`, on both platforms.
The Windows job runs all of them;
their cases are gone from `win.rs`.

```sh
cargo test --workspace a_real_core                     # the real-core tests, the helpers built first
cargo test --workspace agent::view::tests::real_core   # the agent zone's tests on a real core
cargo test --workspace server::client::real_core::sessions   # a terminal session's tab on a real core
cargo test --workspace workspace::window_tests::served       # fed tabs on a real core: restarts, a failing sink
cargo build -p brindle-remote-agent --bins && cargo test -p brindle server::client::real_core   # the fixture's own tests
```

`cargo test -p brindle` alone doesn't build the helpers: a test that finds one missing, or older than its sources (by its cargo dep-info), skips as `built-helpers`, naming the build command, and fails instead where `BRINDLE_TEST_REQUIRE` lists `built-helpers`, as CI's unit jobs do ([`ci.md`](ci.md)).

## The binary with no display

A run of Brindle that ends before any window opens is `tests/cli.rs`'s (OpenSpec change `e2e-move-down`, design D7), a plain integration test that plain `cargo test` runs on Linux and Windows.
It runs the built binary (`CARGO_BIN_EXE_brindle`) with a config, state, server and cache directory of its own in a temporary directory (`src/test_support/dir.rs`'s `TempDir`, included by `#[path]` with `wait.rs`, so its waits are scaled by `BRINDLE_TEST_SLOW`), `BRINDLE_TEST_DESKTOP_DIR` (the temporary directory's `desktop`), `BRINDLE_NO_SCOPE=1`, and `DISPLAY` and `WAYLAND_DISPLAY` removed from the child's `Command` (never from the test process, `testing R7`), and asserts the exit status, stdout and stderr: the usage errors (removed options, bad debug-hook values, an unknown profile under a good and a broken config), `--list-fault-switches`, an agent or terminal launch naming a profile of the other kind, `agent -c -r`, and `-p -` refusing a standard input (a real file) over 256 KiB, empty, or not UTF-8, and on Linux what `--install-desktop` writes (the config theme's icon, the shipped one into a `--prefix`) and `--uninstall-desktop` removes (`themed-app-icon`).
A launch handed to a running Brindle, or one that goes on to open a window, stays an e2e case.

```sh
env -u DISPLAY -u WAYLAND_DISPLAY cargo test -p brindle --test cli
```

## Fault switches

A case that sets a fault switch declares it (`Case::needs`, `tests/e2e/switches.rs`). The runner asks each binary once (`--list-fault-switches`) and skips a case whose binary lacks one, saying which binary and why (a `--release` run, or `BRINDLE_E2E_BIN` naming a release build). `BRINDLE_E2E_SWITCHES_REQUIRED=1` makes that a failure, and `Run::env` refuses an undeclared `BRINDLE_TEST_*` variable.

## Remote cases

The `remote-*` cases (`tests/e2e/cases/remote.rs`) run Brindle against disposable Docker containers built from `tests/fixtures/remote` (an SSH server) and deploy the sibling `brindle-remote` helper (`cargo build -p brindle-remote-agent`). Without a Docker daemon or the helper they skip; `BRINDLE_REMOTE_E2E_REQUIRED=1` turns that into an error. They read the container's server with the deployed helper's `list` through `docker exec`.

- `remote-ssh-network` puts its container on a Docker network of its own (`brindle-e2e-net-*`, at a fixed address, removed with it) and cuts it with `docker network disconnect`, so it takes about a minute.
- `remote-ssh-home-directory` opens a terminal profile over SSH three times, with no directory anywhere (`pwd` prints root's home, not `/`), with the remote's `cwd = "/srv"`, and with the profile's `cwd = "/tmp"` as well (`remotes-default-directory`).
- `remote-ssh-terminal-directory-gone` opens an SSH terminal profile with `ask_cwd = true` and a `cwd` the container doesn't have from the window's local shell tab, takes the palette's highlighted `profile directory` row, and reads the tab's refusal naming the remote by its name (`ssh-fixture`, not its SSH target), with no shell started (`profiles-ask-directory`).
- `remote-agent-directory` copies the static fake agent in too, gives the remote `cwd = "/srv/brindle-e2e/beta"`, and checks that `brindle agent` starts the agent there and that the directory palette lists it as a `remote directory` row, beside its folder lookups (`remotes-default-directory`).
- `remote-agent-ssh` opens an agent profile over SSH, runs a turn, lets the agent exit and continues it by resume (swapping the agent's script in the container first), copying the static fake ACP agent (`target/x86_64-unknown-linux-musl/release/brindle-fake-acp-agent`, which README.md's static helper build also builds) into its container; it skips when that is missing, an error with `BRINDLE_REMOTE_E2E_REQUIRED=1`, and stops when it is older than its sources.
- `remote-agent-login-terminal` copies it in the same way and runs an SSH agent profile's terminal login in the container: the login program exits 0, and the agent is started again there.
- `remote-agent-attach` copies it too and sends a local terminal's output to an SSH agent zone: the text is kept in the container user's cache directory, and with the remote's `attachments_dir` in that directory.

## Headless runs

`scripts/with-xvfb <command>` runs it headless: a private Xvfb on a free display, openbox, lavapipe (`VK_DRIVER_FILES`), `LC_ALL=C.UTF-8` and a private session bus (`dbus-run-session`). Runs under it open no windows on the desktop, so they don't need asking first, unlike runs on `:0`. The suite needs the window manager (palette and multi-window cases). The locale keeps programs in panes consistent.

## Docker transport test

`BRINDLE_REMOTE_DOCKER_TEST=1 cargo test -p brindle --locked server::transport` is an opt-in transport test with no GUI, against real `docker exec` and OpenSSH containers (`transport.rs`'s `docker` module). Remote tabs' sessions go through the relay as `Terminal::spawn` starts them (`Session::start_with` on the profile's `Host`, through `client::shared_with`), and the relay's link through the production dial (`relay::dial_with`):

- `docker_transport_scenarios`: sessions that exit, a missing container, a container killed under a session, a round trip with resize and the host's `PROCESS`, the login shell and the home fallback for a missing directory, a program that doesn't get `/root/.profile`'s variables, a helper that isn't one, Alpine's busybox, and one root-owned helper kept.
- `ssh_transport_scenarios`: the login environment first (a program gets `~/.profile`'s and `~/.bashrc`'s variables and `PATH`, a session with no command gets `PATH`'s directory once); then a round trip, Ctrl-C during a flood, a wrong key, noisy `~/.profile` and `~/.bashrc`, with and without the login environment still read.
- `relay_launch_scenarios`: a warm SSH launch is one `ssh` process, a container's helper is deployed once and reused by root and by another user, and a directory another user made where the helper goes is refused with nothing run from it.

It runs the static helper at `target/x86_64-unknown-linux-musl/release/brindle-remote`, built with the Docker command in README.md; rebuild it after changing helper code, or the test runs a stale one. The tests pass that helper to the relay's dial (`relay::dial_with`, `client::shared_with`), never through the environment, so they set no `BRINDLE_REMOTE_AGENT` and need no filter; they take turns only because two of them build and run the SSH fixture's image.
