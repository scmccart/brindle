# Tasks

Each "move" task means, for every case in the named `cases.md` section: write or extend the lower-tier test so it asserts what the case's ledger entry lists under `Asserts`; run the break check (design D2) and note the break in the pull request; then, in the same commit, remove the case's registration, its function when unused, and its ledger entry. A `SPLIT` case keeps the share its entry says stays. A case the harness can't reach stays, and its ledger entry becomes `KEEP` with the reason.

Every group ends when `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `python3 -I .agents/skills/e2e-audit/scripts/check_ledger.py docs/reference/e2e-audit-ledger.md` pass, and `docs/code-map.md` and `docs/reference/e2e.md` describe what the group changed. Don't run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Rules, shared support, and the free deletions

- [x] 1.1 Reword `docs/architecture/testing-architecture.md` as design D11 says (the two table rows, `R13`, and the new composed-path rule with its holders), and change `openspec/config.yaml`'s task rule and every `.agents/rules/` reminder that repeats the old row in the same commit; verify `cargo test -p brindle --test architecture` passes and `grep -rn "named e2e case" docs .agents openspec/config.yaml` shows only the new wording.
- [x] 1.2 Move the capability skip helper (`skip`, `REQUIRE_VAR`) to a support file both crates' tests include by `#[path]`, add the `built-helpers` capability, and add it to `BRINDLE_TEST_REQUIRE` in `.github/workflows/ci.yml` and `build-windows.yml`; verify `cargo test --workspace` passes and `tests/architecture.rs` still finds no crate reference between the binaries.
- [x] 1.3 Delete the 23 `PARTS` cases in `cases.md` section K, add `Holds the join for: …` to each join holder's ledger entry and a one-line comment on its function (design D10); verify the checker passes, `cargo test -p brindle --test e2e -- --self-test` passes, and each holder still appears in `tests/e2e/cases/mod.rs` or `win.rs`.

## 2. Group A: moves on existing harnesses

- [x] 2.1 Move A/agent.rs, A/agent_options.rs, A/agent_plans.rs, and A/images.rs (10 cases) onto `src/agent/view/tests.rs`, the agent model's unit tests, and `remote-agent/tests/agents.rs`; verify each new test fails under its break and the group's commands pass.
- [x] 2.2 Move A/input.rs, A/palette.rs, A/tabs.rs, A/profile_menu.rs, A/tab_menu.rs, and A/zone_menu.rs (14 cases) onto the `Workspace` test window and `zone_view` tests; start by proving on one case that a test window lays out a `TerminalView` with usable cell metrics and that `simulate_mouse_down` reaches a terminal cell, and record the result in `docs/reference/e2e.md`.
- [x] 2.3 Move A/clipboard.rs (4 right-click cases) onto a `Workspace` test with GPUI's test clipboard; verify the paste, off, selection, and empty assertions each fail under a break.
- [x] 2.4 Move A/restore.rs, A/local_server.rs, A/launch.rs, A/links.rs, and A/search.rs (9 cases) onto unit and real-process tests; verify as above.
- [x] 2.5 Move A/win.rs (3 cases, among them the ConPTY checks that need only `remote-agent/tests/holder.rs`'s Windows module, design D9); verify the Windows `cargo test --locked --workspace` job passes with the new tests listed in its output.
- [x] 2.6 Add the tests the audit found missing at every tier: a bare `file://` URL found as a link, "Copy Last Agent Message" on a Markdown message (source, not rendered text), a permission request carrying content for a tool call the agent never sent, a split refused in a terminal login's zone, the motion clock released after an image upload, and a Linux real-process test that the core leaves colour queries unanswered; verify each fails before its assertion's behaviour is restored by a break check.

## 3. Group B: Brindle's client against a real core

- [x] 3.1 Build the `RealCore` fixture (design D3): helpers found beside the test binary and passed to the dial, a temporary server directory under `/tmp`, a cleanup guard that fails the test when a role is left running, and the `built-helpers` skip; verify with a test that starts a core, opens a terminal session, reads its output, and leaves no process, on Linux and Windows.
- [x] 3.2 Turn `a_real_core_runs_an_agent_session_and_a_broken_one_stays_listed` and `a_real_core_starts_from_a_copy_and_answers` into ordinary tests on the fixture and remove their `#[ignore]`; verify `cargo test --workspace` runs them (not "ignored") and that they pass 20 times in a row in parallel with the rest.
- [x] 3.3 Document the fixture in `docs/code-map.md` (the client's entry) and `docs/reference/e2e.md`, and note in `docs/reference/ci.md` that the unit jobs now start real cores; verify the documented single-test command runs as written.
- [x] 3.4 Move B/agent.rs rows 1–17 (turns, streamed chunks, tool calls and output, permissions); verify each event kind the ledger names (`Appended`, `tool_call_update`, output deltas) is asserted through the client against the fake agent's script.
- [x] 3.5 Move B/agent.rs rows 18–34 (login states, restarts, continues, exits, cancel, unqueue, resend, usage); verify as above.
- [x] 3.6 Move B/agent_options.rs, B/agent_plans.rs, B/attach.rs, and B/images.rs (16 cases: option sets and starting values, plan updates and replays to a second client, uploads); verify the replay cases attach a second client and assert the folded lists and plans.
- [x] 3.7 Move B/local_server.rs (3 cases: the client reconnecting to a restarted core and the failure paths); verify each kills or restarts the real core and asserts what the client reports.
- [x] 3.8 Move B/win.rs (4 cases) by running the same tests in the Windows job; verify the Windows job's output lists them as run.

## 4. Group C: an agent zone in a `Workspace` test

- [x] 4.1 Introduce `Starts` (design D4) for the agent side: `Agent::spawn`, `spawn_choosing`, and `spawn_continuing` are reached through a value the `Workspace` owns, whose production value is today's calls; verify no behaviour changes by running the agent e2e cases still present (`scripts/with-xvfb`, in a `systemd-run --user --scope`) and `cargo test --workspace`.
- [x] 4.2 Add the `Workspace` test fixture holding an agent zone wired to `FakeRequests`, and one wired to `RealCore`; verify with a test that opens an agent tab, feeds a conversation title, and asserts the tab's title.
- [x] 4.3 Move C/agent.rs (12 cases: palettes, notice lines, titles, notifications, sessions); verify as the head of this file says.
- [x] 4.4 Move C/conversations.rs, C/agent_options.rs, C/attach.rs, C/images.rs, C/mixed.rs, and C/win.rs (12 cases); verify as above, the Windows case in the Windows job.

## 5. Group D: output fed into a `Terminal`

- [x] 5.1 Add `Terminal::fed` (design D5), test-only, returning the `server::Sink` that feeds it; verify with tests that an OSC 133 mark, an OSC 9;4 report split across two writes, and an OSC 11 query each reach the terminal, and that the query's reply appears in `written()`.
- [x] 5.2 Move D/shell.rs, D/status.rs, D/progress.rs, D/context.rs, and D/commands.rs (13 cases); verify as the head of this file says.
- [x] 5.3 Move D/notify.rs (9 cases); first make `Notifier::init_for_test` return its log receiver so a test can read the notification log, and verify the title, body, and occasion each case asserts.
- [x] 5.4 Move D/colors.rs, D/pointer.rs, D/search.rs, D/clipboard.rs, and D/tab_menu.rs (12 cases); verify the query replies through `written()` and the pointer cases through simulated mouse events on laid-out cells.
- [x] 5.5 Move D/attach.rs, D/local_server.rs, D/remote.rs, and D/win.rs (8 cases, with `RealCore` where the ledger names it); verify as above.

## 6. Group E: a session start in a `Workspace` test

- [x] 6.1 Extend `Starts` to the four `Terminal::spawn` sites (`src/workspace.rs` twice, `src/zone_view.rs` once, `src/zone_view/login.rs` once), with a test value that records each request and returns a fed terminal; verify no behaviour changes as in 4.1, and that a test asserts the profile, directory, command, and environment of a new tab's and a split's request.
- [x] 6.2 Move E/zones.rs, E/tabs.rs, E/profile_menu.rs, E/zone_menu.rs, E/palette.rs, E/colors.rs, E/shell.rs, and E/restore.rs (10 cases); verify as the head of this file says.
- [x] 6.3 Move E/agent.rs and E/mixed.rs (9 cases: terminal logins, mixed zones, splits beside an agent); verify as above.
- [ ] 6.4 Move E/local_server.rs and E/win.rs (8 cases, with `RealCore` where the ledger names it); verify as above, the Windows cases in the Windows job.

## 7. Groups F and G: the settings dialog and the config path

- [x] 7.1 Read `Config::path()` once in `main` into `Settings` and have `open_settings`, the editor command, and the reload worker take it from there (design D6); verify no behaviour changes with the settings e2e cases still present and a unit test that `Settings` built for a test names the test's path.
- [x] 7.2 Host `SettingsDialog` in the `Workspace` test window, following the existing `brindle-ui` Dialog; verify with a test that opens it by action, moves focus through its stops with `simulate_keystrokes`, and closes it.
- [x] 7.3 Move F/settings.rs (7 cases); verify as the head of this file says.
- [ ] 7.4 Move G/settings.rs and G/fonts.rs (11 cases: apply, cancel, preview, profile edits, the file written); for the preview cases assert the terminal view's theme, and add to `reload-theme-attached`'s ledger entry that it holds the drawn effect for them.
- [x] 7.5 Move G/agent.rs, G/clipboard.rs, G/input.rs, G/palette.rs, G/profile_menu.rs, and G/reload.rs (11 cases); verify as above.

## 8. Groups H, I, and J: the binary, the clock, and single-case seams

- [ ] 8.1 Add `tests/cli.rs` (design D7) and move H (7 cases: usage errors, an unknown profile, a removed option with its exit code 2 and stderr, the fault-switch list, the agent launch refusals); verify the tests pass with `DISPLAY` and `WAYLAND_DISPLAY` unset and that `tests/architecture.rs` accepts the file.
- [ ] 8.2 Pass `now` into the two paths the ledger's `clock` entries name and move I (2 cases); verify with unit tests at fixed instants.
- [ ] 8.3 Pass the link opener in from `Settings` (read once in `main`) and move the three link cases in J/links.rs; verify a failing opener's message and a click's request with a test opener.
- [ ] 8.4 Pass the executable's directory into the helper lookup, add the scripted relay link and the two-piece upload fixtures, and move the rest of J (5 cases); verify as the head of this file says.

## 9. Closing checks

- [ ] 9.1 Re-measure CI: set the shard counts of `e2e` and `e2e-archive` from the new per-case times, aiming for a shard of about 15 minutes, leave the archive jobs' name filters as they are, drop deleted cases from the Windows e2e case filter in `.github/workflows/ci.yml`, and update `docs/reference/ci.md`; verify a full CI run passes and record in the pull request the e2e case time and the unit jobs' time before and after.
- [ ] 9.2 Run the `e2e-audit` skill over whatever `check_ledger.py --stale` lists (the trimmed `SPLIT` cases and any case added meanwhile) and refill `references/calibration.md`'s golden set; verify the checker passes with nothing stale.
- [ ] 9.3 Run the whole e2e suite once on Linux (`scripts/with-xvfb`, in a `systemd-run --user --scope`) and ask the `brindle-windows` session for a Windows run; verify every remaining case passes and every composed-path holder named in `testing-architecture.md` is among them.

## Workflow follow-up

- Land each group as its own pull request in a stack; the user merges.
- Run an architecture review on each group's diff before it merges.
- Archive the change after the last group merges, with the archive commit on the last implementation pull request.
