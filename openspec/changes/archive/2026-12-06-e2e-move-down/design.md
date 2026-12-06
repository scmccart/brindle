# Design

## Context

See `proposal.md` for the motivation. The verdicts this design acts on are in `docs/reference/e2e-audit-ledger.md`; `cases.md` groups the cases by the harness each waits on.

What the lower tiers can run today:

- **Pure and model code:** unit tests in every crate.
- **A real holder and core with the fake ACP agent:** `remote-agent/tests/`, driven by the protocol crate's test client, on Linux and Windows.
- **Brindle's client against a scripted core:** `src/server/client/session.rs`.
- **An agent zone fed events:** `src/agent/tests.rs` and `src/agent/view/tests.rs` (`Fixture`, `FakeRequests`).
- **A `Workspace` in a GPUI test window with message terminals:** `src/workspace.rs` (`notify_outcomes_activate_matching_tabs_and_route_reports`), and `ZoneTreeView::from_restored` in `src/zone_view.rs`.

What they cannot, and why 259 cases sit in e2e:

- Brindle's client never meets a real core outside e2e. `a_real_core_runs_an_agent_session_and_a_broken_one_stays_listed` does it but is `#[ignore]`d, because it needs two built binaries named in environment variables.
- `Agent::spawn`, `spawn_choosing`, and `spawn_continuing` dial the server themselves, and `Terminal::spawn` is called inline at `src/workspace.rs` (two sites) and `src/zone_view.rs` (one). A `Workspace` test can hold neither an agent zone nor a session it controls.
- A message terminal's `Terminal::feed` bypasses the scanner. OSC finds (99, 7501, 3008, 22, 9;4, 133, 633) arrive only through `server::Sink`, which no test connects to a `Terminal`.
- Nothing hosts `SettingsDialog`; `Workspace::open_settings` reads `Config::path()`.
- `links::open` reads `BRINDLE_LINK_OPENER`, and tests may not set the environment (`testing R7`, `ports R10`).

Constraints that shape the approach: `fcis R1`–`R3` (decisions stay pure; pure code takes its values as arguments), `ports R4`, `R10`, and `R15` (platform `cfg`s stay in their seams, no process-wide environment changes, no upward band reference), `process R13`–`R14` (no IO in `render` or `prepaint`), and `testing R1`, `R7`, `R9`, `R13` (a test sits in the layer that answers its question, runs in parallel, and is never made to pass with a sleep).

## Goals / Non-Goals

**Goals:**

- Every `MOVE` and moving `SPLIT` share has a lower-tier test that fails for the regressions its e2e case catches, and the case is gone.
- Every seam added is an argument, not a decision: production behaviour is unchanged and each seam's production value is the code that ran before.
- The new tests run under plain `cargo test --workspace` on Linux and Windows, in parallel, with no display.
- The ledger stays true after every group.

**Non-Goals:**

- Changing any behaviour, key, config, wire message, or state file. Four bugs the moved tests found were fixed in the stack all the same: see "Found on the way".
- Moving any of the 103 `KEEP` cases, or weakening one: several hold joins for deleted cases.
- Speeding up the remaining e2e cases, or changing the e2e harness itself.
- Changing which cases `e2e-archive` selects: its filters stay, and it runs whatever remains, less a filter that no case matches any more (`windows-conpty`, below).

## Decisions

### D1. One change, landed as a stack of pull requests, one per group

The change is one OpenSpec change, as asked. Its task groups map to pull requests: the harness for a group, then the moves that wait on it. Each pull request deletes only cases whose replacement tests it adds, so `main` never has less coverage than before it.

*Alternative:* one pull request. Rejected: about 245 cases and nine seams in one diff can't be reviewed against the ledger, and a single bad move would block the rest.

### D2. A case and its replacement change in the same commit, with a break check

For each case moved, the commit adds the lower test and removes the case's registration in `tests/e2e/cases/mod.rs` or `win.rs`, its function when nothing else uses it, and its ledger entry. A function shared by a Linux and a Windows registration stays until both are gone.

**The break check:** before deleting a case, break the behaviour it guards with a temporary local edit (never committed) and see the new test fail. One break per new test function is enough when the function replaces several cases through the same path. The pull request lists the break used for each test. This is the guard against a lower test that asserts a value where the case asserted its effect, the error the audit's refuting pass found most.

If the break check shows the lower test cannot make the assertion, the case stays, its ledger entry becomes `KEEP` with the reason, and the group goes on.

*Alternative:* trust the ledger. Rejected: the ledger's `MOVE` verdicts were not refuted, on the grounds that a move deletes nothing until its test exists. This is where that is checked.

### D3. `client-real-core`: a `RealCore` fixture in the client's tests, helpers found beside the test binary

- **Where:** a test-only module under `src/server/client/` (the client band; nothing above it is named, `ports R15`). It starts a real holder and core in a temporary server directory under `/tmp` (socket paths must fit 108 bytes), dials with Brindle's own `client::Session`, and hands the test the session, an `AgentSink` or terminal sink, and the fake agent's script path.
- **Finding the binaries:** `brindle-remote` and `brindle-fake-acp-agent` are looked up in the profile directory above the running test executable (`target/<profile>/`), where `cargo test --workspace` builds them because `brindle-remote-agent` has integration tests. The paths are passed to the dial as arguments. No environment variable is read or set.
- **When they are missing** (`cargo test -p brindle` alone): the test skips through the existing capability mechanism (`remote-agent/tests/support/wait.rs`'s `skip` and `BRINDLE_TEST_REQUIRE`), with a new capability `built-helpers`. CI's Linux and Windows test jobs add it to `BRINDLE_TEST_REQUIRE`, so a missing binary fails there. The skip helper moves to a place both crates' tests can use without a crate reference between the binaries: a small `#[path]`-included support file, as `remote-agent/tests/support` already is.
- **Cleanup:** a guard stops the core and holder and removes the directory; a role still running after the guard fails the test, as an e2e case's scope check does.
- **Windows:** the same fixture, through the transport seam's named pipe. The `cfg` stays inside the existing seam (`ports R4`); test code may pair platforms.

The two `#[ignore]`d tests become ordinary tests on this fixture.

*Alternative A:* an integration test under `tests/`. Rejected: the client is crate-private, and exporting it for a test would widen the crate's surface.
*Alternative B:* put the tests in `remote-agent/tests/` and link Brindle's client. Rejected: the two binaries never reference each other (`ports R1`).
*Alternative C:* keep the environment variables and set them in CI. Rejected: a developer's plain `cargo test --workspace` would skip all of it silently.

### D4. `workspace-agent` and `workspace-session`: one `Starts` value the `Workspace` owns

The four inline `Terminal::spawn` sites and the `Agent::spawn*` calls go through one value, `Starts`, held by the `Workspace` and handed to its `ZoneTreeView`s. Its production value calls today's functions with today's arguments. A test's value returns a terminal fed by the test (D5) or an agent zone wired to `FakeRequests`, and records each start request so a test can assert the profile, directory, command, and environment asked for.

This is wiring, not a decision (`fcis R1`): which profile, directory, and kind to start is still decided by the pure code that decides it now, and the test asserts that decision's result at the seam.

For the handful of cases whose join is the agent zone and a real core together (group C cases that also name `client-real-core`), the test's `Starts` uses the `RealCore` fixture from D3. Both live in the `brindle` crate, and `workspace` is above `server::client`, so the reference points down.

*Alternative:* a trait object per zone kind. Rejected: two seams for one concern, and `ZoneStart` already is the closed enum of what a start yields.

### D5. `terminal-feed`: a test constructor that connects a `server::Sink` to a `Terminal`

`Terminal::fed(theme, config, cx)` (test-only) builds a terminal on the server backend's event path with no connection, and returns the `server::Sink` that feeds it. A test writes program output to the sink, so the scanner runs and its finds reach `Terminal::handle_found` as they do from a session. What the terminal would send back (query replies, typed input) is read from `Terminal::written()`, which exists under `cfg(test)`.

The sink is the client's type, so the scanner split across two writes (`progress-report`) is testable without a core.

### D6. `settings-dialog` and `config-path`: the path is read once, at startup

`main` resolves `Config::path()` once and stores it in the `Settings` global. `Workspace::open_settings`, the editor command, and the reload worker read it from there. Tests construct `Settings` with a path in their own temporary directory. The dialog is then hosted by the existing `Workspace` test window: open it with the action, drive it with `simulate_keystrokes`, and assert the model, the events the `Workspace` receives, the file written, and the terminal view's theme.

The settings cases that capture a background move on this basis: a preview, its end, and a reload all reach the tab through `Workspace::apply_tab_themes` and `ZoneTreeView::restyle`, and `reload-theme-attached` stays as the e2e case that captures that path's drawn effect. That case's entry gains a note that it holds this join.

### D7. `cli-process`: `tests/cli.rs` runs the built binary with no display

A plain integration test in the `brindle` package uses `CARGO_BIN_EXE_brindle`, gives each `Command` its own environment (state and server directories in a temporary directory, `DISPLAY` and `WAYLAND_DISPLAY` removed), and asserts stdout, stderr, and the exit code. It covers only runs that end before a window: usage errors, an unknown profile, removed options, `--list-fault-switches`, and the agent launch refusals. A run that would go on to open a window is not a `cli-process` test.

### D8. The clock and the single-case seams

- **Clock:** the two paths the ledger names take `now` as an argument (`fcis R3`); their callers pass `Instant::now()`.
- **Link opener:** `main` reads `BRINDLE_LINK_OPENER` once into `Settings`, as D6 does for the path; `links::open` takes the opener.
- **Helper lookup:** the function that finds the helper beside the executable takes the directory; its caller passes `current_exe()`'s.
- **A relay link that never answers its listing**, **a two-piece upload**, and **the headless font app** are test fixtures only, beside the tests that use them.

### D9. Windows cases

- The four ConPTY cases (`windows-conpty-host`, `windows-conpty-fallback`, `windows-passthrough`, `windows-glyph-width`) become holder tests in `remote-agent/tests/holder.rs`'s Windows module, where real ConPTY already runs.
- The Windows agent and terminal cases use D3's fixture in the Windows `cargo test` job.
- A lower test that replaces a case registered on both platforms must run on both. `scripts/check_ledger.py` already rejects a part that is `cfg(unix)` for such a case; the same holds here by review.

### D10. `PARTS` deletions go first and leave a mark on their join holders

The 23 `PARTS` cases need nothing built, so they are deleted in the first group after the doc change. Each join holder's ledger entry gains `Holds the join for: <cases>`, and its function gains a one-line comment saying the same, so nobody later moves a holder without re-judging what leaned on it.

### D11. The testing architecture says where GUI behaviour is tested

`docs/architecture/testing-architecture.md` changes in the first group, before any case moves:

- The "which layer" table's row "anything visible in the window → a named e2e case" becomes two rows: behaviour a GPUI test window can show (focus, keys, menus, palettes, the model behind what is drawn) → a view or `Workspace` test; what only the launched app shows (pixels, the window manager, another program, more than one launch, a real shell, the debug hooks) → a named e2e case.
- `R13` keeps "a GUI check is never a one-off script" and names both homes.
- A new rule: **each composed path keeps one plain e2e journey** (a local terminal, an agent zone, a remote endpoint, on each platform it runs on), because no lower test runs `main`, the window, the `Workspace`, the client, and a real core together. The ledger names the holders: `agent-first-prompt`, the `local-server-reattach-*` cases, the `remote-ssh-*` cases, `windows-pwsh-integration`, `windows-agent-prompt-stdin`, and `windows-agent-attach`.
- `openspec/config.yaml`'s task rule and `.agents/rules/` reminders that repeat the old row change in the same commit.

### D12. The ledger and the audit skill

Each group ends with `scripts/check_ledger.py` passing. A trimmed `SPLIT` case's text changes, so its hash goes stale: the group re-judges it with the skill (it should come out `KEEP`). After the last group, one skill run over whatever is stale closes the change, and `references/calibration.md`'s golden set is refilled, since most of its `MOVE` cases will be gone.

## Risks / Trade-offs

- **A lower test asserts less than its case** → the break check (D2), and the ledger entry's `Asserts` line as the checklist for what the test must cover.
- **A harness can't make an assertion the judges assumed it could.** Three were inferred, not read: that a GPUI test window lays out a `TerminalView` with real cell metrics, that simulated clicks reach terminal cells, and that a message terminal routes query replies as a server terminal does. → Each harness group starts with a spike task that proves these on one case. A case the harness can't reach stays `KEEP`.
- **`cargo test --workspace` gets slower and gains real processes** → the fixture gives each test its own directories and waits by polling within the scaled limit (`testing R7`); no sleeps. They stay in the required unit job (settled with the user); task 9.1 records that job's time before and after.
- **A flaky real-core test now blocks the required unit job, where the e2e shards were advisory** → flakes are fixed at the cause (`testing R9`); the fixture's waits reuse `remote-agent/tests/support/wait.rs`.
- **Seams change production signatures in hot files** (`workspace.rs`, `zone_view.rs`, `agent/mod.rs`) → each seam lands alone, before the tests that use it, with the existing e2e cases still in place to show nothing changed.
- **Deleting a join holder later** → D10's marks, and the checker's rule that a `PARTS` holder must stay.
- **In-flight changes add e2e cases while this lands** → the skill's `--stale` list picks up new cases; they are judged then, not folded into this change.

## Migration Plan

1. The doc change (D11) and the `PARTS` deletions (D10).
2. Group A: moves that need only existing harnesses.
3. The harnesses in the order `cases.md` uses, each followed by its moves: B `client-real-core`, C `workspace-agent`, D `terminal-feed`, E `workspace-session`, F `settings-dialog`, G `config-path`, H `cli-process`, I the clock, J the single-case seams.
4. CI: once groups B through E have landed, re-measure and set the e2e shard count and the Windows case filter.
5. A closing skill run and the calibration set.

Rollback is per pull request: reverting one restores its cases and removes its tests. A seam can stay in place when its moves are reverted.

## Found on the way

The Non-Goals rule out behaviour changes, but the moved tests found four bugs that couldn't wait for a change of their own: each one failed the stack's new tests or CI, and `testing R9` fixes a flake at its cause, never with a retry or a longer wait. Each fix is its own `fix` commit, a pure decision with tests in the same file, and can be reverted alone.

- **A local connection stops reconnecting once nothing uses it** (b125b68b, group 3, `fix(client)`). A local connection whose link went down polled for its core for up to 15 s, and started one 5 s in, even with nothing left to use it. Every real-core test that stopped its core left its reader thread doing this, outliving the test. `State::reconnect_step` now ends the connection at once when `State::in_use` is false, and the next local tab makes a new one. No spec: a fix.
- **A palette's lister waits until its session runs** (8633823a, group 4, `fix(agent)`). An agent could fold its choosing or ready state before the session's thread handed the session to the zone, and the conversations palette then said for good that the session was still starting. Parallel loops of the moved agent tests hit it. `ChatModel::lister_state` reads the session handle. It conforms to the agent-zones spec.
- **The login row is offered only once the session runs** (2f2358f3, group 4, `fix(agent)`). The same hand-over race let the login row offer methods that couldn't be sent. `ChatModel::login_row` waits for the running session, as the prompt input does. It conforms to the agent-zones spec and the archived `agents-client-state-fixes` decision 2.
- **The quit writes the state even with a write in flight** (fc8c98ff, group 9, `fix(session)`, issue #204). A tick's background write could mark the state written just before the quit, which then wrote nothing, and the exit ended the background write before its rename, so a closed window stayed recorded. It failed `restore-forget-on-exit` in the stack's e2e runs, and the user decided the fix goes in the stack. `SessionStore::final_write` gives the quit the state's text whenever this process owns the store and recorded something. It conforms to the session-restore spec's "Quitting keeps the state".

## Settled with the user (2026-12-05)

- **`e2e-archive` and `windows-e2e-archive` run whatever cases remain.** Their name filters stay as they are, so the jobs shrink as cases are deleted and still check the packaged build with every surviving server, remote, and agent case. One filter went (5590d065): after the moves, no case is named `windows-conpty*`, so `windows-e2e-archive` no longer names it. The packaged ConPTY is still checked there, since `windows-pwsh-integration` runs its session on the zip's helper, which carries it.
- **Shard counts are set from measurements.** The three e2e shards and three archive shards stay while the moves land; task 9.1 sets each job's count from the measured case time, aiming for a shard of about 15 minutes.
- **The testing rule changes in both parts** (D11): the table row splits, and the composed-path rule is a numbered rule.
- **The real-core tests run in the required unit job**, under plain `cargo test --workspace`, as the real-process tests in `remote-agent/tests/` do. A regression there blocks the merge.
