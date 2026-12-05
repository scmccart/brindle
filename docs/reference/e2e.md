# End-to-end suite and the other opt-in tests

Repeatable checks of what only the launched app shows (pixels, the window manager, another program, more than one launch, a real shell, the debug hooks) live in `tests/e2e/` as named cases; GUI behaviour a GPUI test window can show is a view or `Workspace` test in `src/` (`testing R13`). The suite is an opt-in `harness = false` test target, so plain `cargo test` skips it. The cases drive Brindle through its debug hooks ([`debug-hooks.md`](debug-hooks.md)); the rules a test must keep are in `docs/architecture/testing-architecture.md`. The CI jobs that run the suite are in [`ci.md`](ci.md), the Windows cases in [`windows.md`](windows.md), and what no case can reach in [`../manual-checks/README.md`](../manual-checks/README.md).

```sh
BRINDLE_E2E=1 cargo test --test e2e                  # every case (opens windows: ask first)
BRINDLE_E2E=1 cargo test --test e2e -- titles palette  # cases whose names contain a filter
BRINDLE_E2E=1 cargo test --test e2e -- --list        # the selected cases' names (filters and --shard apply); "(no display)" ones open no windows
BRINDLE_E2E=1 cargo test --test e2e -- --self-test   # the harness's own parser tests
BRINDLE_E2E=1 cargo test --test e2e -- --shard 2/3   # every 3rd selected case, from the 2nd
```

## How a case runs

- Cases run Brindle with the debug hooks and compare its dump with the expected screen text, sample colors in window captures, or read OSC 10/11 replies.
- Local Linux tabs run in the terminal server, so the cases that open windows need `brindle-remote`: plain `cargo build` builds it (every crate is a default member), but `cargo test --test e2e` doesn't, so the suite stops with a message when the helper beside the binary (or `BRINDLE_REMOTE_AGENT`) is missing or older than its sources (for a `BRINDLE_E2E_BIN` outside this build, of another release than the binary's).
- Each case gets its own `BRINDLE_SERVER_DIR`, `/tmp/brindle-e2e-<pid>-<n>` (holder socket paths under `target/` exceed the 108-byte `sun_path` limit). After the case the harness runs `brindle-remote stop`, copies the core's log to `server-core.log` in the case directory and removes the server directory; a `serve` or `hold` still running then fails the case, and is killed, and so does one that ran in a systemd scope (`brindle-serve-…`/`brindle-hold-….scope`, read from `/proc/<pid>/cgroup` before the stop), the sign of a launch that missed the isolation.
- The isolation (`isolate`: `BRINDLE_CONFIG`, `BRINDLE_STATE_DIR`, `BRINDLE_SERVER_DIR`, `BRINDLE_CACHE_DIR` (`common::server::cache_dir`, the server directory's `cache`, where agent sessions keep attached text), `BRINDLE_NO_SCOPE=1`, `DISPLAY`, no `WAYLAND_DISPLAY`), the server directories, the helper check and the stop step live in `tests/common/server.rs`, shared with the perf suite; every Brindle a case launches goes through `isolate` (`Run::run`, the `instance-*` cases' `Launcher` and the Windows cases' `run_with`), with the case's own variables after it. The Windows process queries (`winproc`) are in `tests/common/` too.
- Expected colors come from the `e2e` theme in the generated test config (`tests/e2e/brindle.rs`), not from built-in themes.
- Each case's config, dumps, logs, captures (`.ppm`) and transcripts are kept in `target/tmp/e2e/<case>/`.
- Every run has its own `BRINDLE_STATE_DIR` (`<case>/state`), so nothing touches the real saved session. Quitting leaves local tabs detached in the server, and every launch attaches detached sessions, so when a run exits the harness hangs up the sessions it left detached; `Run::keep_detached()` (the `local-server-*` cases) keeps them for the case or the next run. The Windows cases' `run_with` hangs them up the same way, and `run_keeping` (the restore checks in `windows-pwsh-integration` and `windows-zones`) keeps them. `Run` passes `terminal PROFILE --no-restore` first (`terminal` alone on a restoring run with a command), and `Run::command` passes `-e`, placed last.
- When a change adds a GUI check that only the launched app can show, add it as a case here instead of a one-off script; one a GPUI test window can show is a view or `Workspace` test (`testing R13`). The composed-path holders `testing R19` names stay. A case function marked `// Holds the join for: …` runs the join of cases deleted as covered in parts; its entry in [`e2e-audit-ledger.md`](e2e-audit-ledger.md) names them, and moving or deleting it means judging those joins again. A case moved down to a lower-tier test goes with its ledger entry; when a Windows case still registers its function (`command_completion`, `images.rs`'s `attach`, `permission_detail`), the function stays with `#[cfg_attr(not(windows), allow(dead_code))]`, and its doc names the test that replaced the Linux case.

## The `Workspace` test window

A case whose behaviour a GPUI test window can show moves to `src/workspace/window_tests.rs` (OpenSpec change `e2e-move-down`). Its `Window` fixture is a `Workspace` in a `VisualTestContext` with one message-terminal tab (`Launch::Attach` with an error, so `Terminal::message`), its config bound as `main` binds it (`actions::bind_keys`: the default keys, then the config's `[keybindings]`). A test reads the same lines `--dump-screen-after` prints (`Workspace::dump_active_screen`), presses keys through the keymap and focus (`simulate_keystrokes`, as `--key` does), dispatches an action to the focused element (`dispatch_action`, as `--action` does), types with `send_to_active` (as `--send` does), and reads what a message terminal was given to write (`Terminal::written`, `cfg(test)`).

What it was found to show (task 2.2's spike, `a_test_window_lays_out_the_terminal_and_a_press_reaches_its_cell`):

- **The terminal is laid out.** GPUI's test platform draws a window whenever it is dirty, with `NoopTextSystem`, whose every glyph advances 0.6 em and whose font metrics are fixed. A tab's `TerminalView` is painted at once: the grid's origin is 13,55 (as in a headless e2e run) and its cell 8.4x18 at the default font size, in a 225x56 grid on the test display's maximized window at scale 2, and the terminal is resized to that grid. A zoom lays it out again in wider or narrower cells, so a test can tell which font-size command ran.
- **A simulated press reaches a cell.** `simulate_mouse_down` and `simulate_mouse_up` at `GridLayout::cell_center(col, row)` go through the frame's hitboxes to `TerminalView::mouse_down` and `mouse_up`: with SGR mouse reports on (fed as output), the press at column 5, row 2 writes `\e[<0;6;3M` and its release `\e[<0;6;3m`.

What it can't show, so those cases stay in e2e: pixels (nothing is rasterized and the glyph widths are synthetic, so a real font's metrics, fallback and wide glyphs aren't there), the window manager and real window sizes, the system clipboard and the X primary selection of another program (GPUI's test clipboard is the window's own), IME, more than one launch, a real shell or session (a message terminal has no program, and its `feed` bypasses the scanner's OSC finds), and the debug hooks themselves.

## Variables

- `BRINDLE_E2E_BIN` tests another binary (default: this build's), such as an installed or unpacked release: the harness finds the helper beside it as Brindle does (on Linux an archive's `brindle-remote-linux-x86_64` first, for local tabs and the `remote-*` cases, which then leave Brindle to find it), and since that helper has no sources here, it must report the binary's version instead (`common::server::check_helper`).
- `BRINDLE_E2E_SLOW=2` doubles every delay, Brindle's step spacing included (through `--step-interval`).
- `BRINDLE_E2E_DISPLAY` picks the X display (default `:0`).
- `BRINDLE_REMOTE_E2E_REQUIRED=1`, `BRINDLE_E2E_SWITCHES_REQUIRED=1`, `BRINDLE_FAKE_ACP_AGENT`: below.

## Waits

Every wait a case makes goes through `tests/e2e/wait.rs`'s `Scale` (`ctx.scale()`, `Copy` so a `call_at` closure can carry it: `secs`, `poll`, `eventually`, `observe_for`), so its limit stretches with `BRINDLE_E2E_SLOW` and a passing run never reaches it; a delay in a pane's shell waits for a file the case creates (`Gate` in `cases/mod.rs`) rather than sleeping. An offset measured against one of Brindle's own unscaled limits isn't a test delay: it is written unscaled, through `Run::dump_after_last_step`, with the limit named beside it. `Scale::poll` and `eventually`, a run's wait for Brindle's exit, the capture's window waits and the server stop's wait for its roles check at once, then after 10 ms, doubling to every 100 ms (`common::Backoff`); `observe_for` samples every 100 ms for its whole window.

### Ready-paced runs

A run whose checks are all of a state that, once reached, stays, ends on `Run::dump_when(TEXT)` (`--dump-when`, repeatable, OpenSpec change `e2e-wait-backoff`): Brindle dumps as soon as the dump holds every text after the last step, and the run's `dump_at` stays its deadline, never raised. A text that didn't show by the deadline fails the run, naming it and the dump file (`dump_when_failure`; a case expecting that reads `<label>.dump` itself). `dump_when` makes the run ready-paced: a wait, and the step after a wait, run at once, so every wait must name a text only the step before it produces (Brindle logs `already showed` for one that doesn't). `Run::wait_for_dump(TEXT)` (`--wait-for-dump`) waits for any line of the dump (focus, palette, menu, zones, settings), where `wait_for` sees only the active zone's screen or agent lines.

`Run::run` refuses, before anything is spawned (`ready_conflicts`), a `dump_when` beside `call_at`, `theme_at`, `capture_at`, `dump_after_last_step`, `expect_exit` or `expect_killed`: each needs the fixed clock or expects no dump. The Windows cases' `run_with` takes `--dump-when` in its arguments and fails a timeout the same way.

A run moves to `dump_when` only when (1) every check on its dump, and on files read after it (the fake agent's received prompts, `BRINDLE_NOTIFY_LOG`), is of a state that stays, none an absence; (2) its `dump_when` texts are what the last steps produce, usually the last `wait_for` moved there, with the strongest check beside it; (3) every wait names a text that can't show before the step it follows; (4) it keeps its `dump_at` as the deadline; (5) it has none of the settings above. Others stay on the fixed schedule. A migrated run that flakes is fixed at its cause (usually a stale or missing wait) or put back on the fixed schedule, never padded. `grep 'already showed'` and `grep -- '--dump-when: dumped' target/tmp/e2e/*/*.log` show stale waits and how near each run came to its deadline.

## The fake ACP agent

`brindle-fake-acp-agent` is a test binary: `brindle-remote-agent`'s second `[[bin]]` (`remote-agent/src/fake_acp/`), a scripted ACP agent (`expect`, `send`, `respond`, `wait-file`, … steps, and `pace MS`, which spaces each later write `MS` after the previous one on a monotonic deadline, for the perf suite only; the parser is pure, `fake_acp/script.rs`). The helper's real-role tests (`remote-agent/tests/agents.rs` and the agent cases of `upgrade.rs`, `manage.rs` and `relay.rs`) run it in place of a real agent, through `CARGO_BIN_EXE_brindle-fake-acp-agent`. Every `cargo build` puts it in `target/<profile>/` beside `brindle-remote`, but nothing packages it, and the archives' listing checks ([`ci.md`](ci.md)) fail if it slips in. Its parser's tests run with `cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent`.

The agent cases (`tests/e2e/cases/agent.rs`, each `Case::needs_fake_agent()`) play an agent with it, from a script each writes into its case directory, gating the agent's steps on files the case creates (a Shell tab's `touch`, so they follow Brindle's steps) rather than sleeps. The harness finds it through `tests/common/fake_agent.rs`: `BRINDLE_FAKE_ACP_AGENT` when set, else `brindle-fake-acp-agent` beside the suite's own build (never beside `BRINDLE_E2E_BIN`), and stops when it is missing or older than `remote-agent/src/fake_acp/`, naming the command to build it: `cargo build -p brindle-remote-agent --bin brindle-fake-acp-agent` (with `--release` for a release build; plain `cargo build` builds it too). `agent-broken` needs the `SinkPanic` fault switch, so it skips on a release build, and so do `agent-first-prompt-before-the-session-runs` and `agent-prompt-before-the-attached-session-runs`, which need `SessionStartDelay` (`BRINDLE_TEST_SESSION_START_DELAY`: the session's thread sleeps that many milliseconds between the core's answer and the running session, while the reader folds the agent's `Ready`).

## Fault switches

A case that sets a fault switch declares it (`Case::needs`, `tests/e2e/switches.rs`). The runner asks each binary once (`--list-fault-switches`) and skips a case whose binary lacks one, saying which binary and why (a `--release` run, or `BRINDLE_E2E_BIN` naming a release build). `BRINDLE_E2E_SWITCHES_REQUIRED=1` makes that a failure, and `Run::env` refuses an undeclared `BRINDLE_TEST_*` variable.

## Remote cases

The `remote-*` cases (`tests/e2e/cases/remote.rs`) run Brindle against disposable Docker containers built from `tests/fixtures/remote` (an SSH server) and deploy the sibling `brindle-remote` helper (`cargo build -p brindle-remote-agent`). Without a Docker daemon or the helper they skip; `BRINDLE_REMOTE_E2E_REQUIRED=1` turns that into an error. They read the container's server with the deployed helper's `list` through `docker exec`.

- `remote-ssh-network` puts its container on a Docker network of its own (`brindle-e2e-net-*`, at a fixed address, removed with it) and cuts it with `docker network disconnect`, so it takes about a minute.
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
