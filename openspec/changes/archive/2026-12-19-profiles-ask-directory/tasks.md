# Tasks

Before starting:
- `remotes-default-directory` (and through it `remotes-named`) must be built first: this change adds `Requested::Chosen` to `start_dir` (with its `Source` and the exception in `with_checked_dir`; `remotes-default-directory` leaves them out until a producer exists, `types R12`) and uses the palette's row order. Done: both landed (#295, #296); design.md "Matched to main" records where main differs from what this change assumed.
- The wire change amends client protocol 4 in place (design decision 5). Re-check with the user that this still holds before 1.1; the alternative is protocol 5. Done: reconfirmed by the user on 2026-12-19. The field claims no message number or `WELCOME` field.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Shared contracts

- [x] 1.1 Add `Spawn.cwd_required` (`remote-protocol/src/client.rs`, `default`, omitted when false) and document it under protocol 4's amendments in the module notes (design decision 5). Verify with the transcript `client-spawn-cwd-required` in `remote-protocol/tests/transcripts.rs` (a fixture under `tests/fixtures/`), the existing `SPAWN` transcripts unchanged byte for byte, and a fuzz seed with the field in `fuzz.rs`.

## 2. Pure code

- [x] 2.1 Move `src/agent/directory.rs` to `src/directory_palette.rs` with no behaviour change: update `PURE_MODULES`, fcis's table, `APP_BANDS` (Band 5) and `ports R15`'s list, and every import. Verify `cargo test -p brindle directory_palette` passes with the moved tests and `cargo test -p brindle --test architecture` passes.
- [x] 2.2 Add `AskCwd::{KindDefault, Always, Never}` and `Profile.ask_cwd` (`src/config.rs`, decision 1). Verify with unit tests: absent, `true` and `false` parse to the three; a string is a type error naming the key.
- [x] 2.3 Replace `launch::agent_start` with `zone_start` (decision 2), taking an `Opener`, add `LaunchWith::Scripted` (launched by `brindle terminal` without `-e` and by a restored tab with no record), and give `zone_tree::split_dir` the `AskCwd`. Verify with table unit tests over kind × `AskCwd` × pins × `Opener` × `has_tabs` (a terminal with `Always` asks from a window with a tab; never for the first tab, a restore or a launch command; `Never` never asks; `KindDefault` keeps today's rows), and split tests (`Always` asks on the same host; `Never` starts in the default on another host).
- [x] 2.4 Add the `profile directory` row to `DirectoryModel` (decision 3), first and not repeated below. Verify with unit tests: with a profile `cwd` and an active zone, the profile row first and highlighted; without one, today's order; the row equal to a recent directory listed once.
- [x] 2.5 Add `Requested::Chosen` and `Source::Chosen` to `start_dir` (`spawn_request` setting the request's `cwd_required` from `Source::Chosen`, and `with_checked_dir` leaving a required directory alone: the request already carries the one fact, so the `Source` isn't passed again), and make the start request from a palette choice carry it and `cwd_required` for a terminal, `~` without it for the `~` row, and leave a chosen local directory unchecked by `with_checked_dir` (decision 4). Verify with unit tests of `spawn_request` and `SpawnRequest::remote` for a chosen directory, the home row and a non-chosen one.

## 3. The core (`brindle-remote-agent`)

- [x] 3.1 In the core's terminal `client_spawn`, check a required directory with `platform::required_directory` and answer `ERROR "<dir> isn't a directory here"` without starting, as `client_spawn_agent` does; send the checked absolute directory to the holder. Verify with real-process tests in `remote-agent/tests/core.rs`: a required present directory starts there; a required missing one is refused with no session (the transcript `client-spawn-cwd-required-missing`); an unrequired missing one starts in home.

## 4. Brindle's shell

- [x] 4.1 Generalize `ask_directory` (`src/workspace/directory.rs`) to terminal profiles: open the palette for a `DirStart::Ask` (design decision 2) or `SplitDir::Ask` of either kind (a split's `DirectoryAsk` carrying the split zone's directory for the `active zone` row), start a terminal tab or split on a choice, send the home row as home (not as no directory), record the choice as recent for both kinds (not `~`), and have an agent that doesn't ask follow the active zone as a terminal does (design "Matched to main"). Verify with Workspace tests in a GPUI test window: a terminal profile with `ask_cwd = true` opens the palette and no tab; enter on the highlighted row opens a terminal tab with that directory required; escape opens nothing and returns focus; a split of it asks with the split zone's directory highlighted; a chosen terminal directory is listed as recent in the next agent palette.
- [x] 4.2 Show a refused terminal start on the tab's notice line, naming the directory and the host. Verify with a Workspace test feeding the client's refusal: the tab says it can't start there and has no session.
- [x] 4.3 Add "Ask for directory" to the profile editor (`src/settings_dialog/profiles.rs`), a `Select` (https://ui.shadcn.com/docs/components/select) with a `FieldDescription` (https://ui.shadcn.com/docs/components/field) per type (decision 6). Verify with unit tests of the planned profile write (`true`, `false`, absent) and a view test that the description reads as the type's default.

## 5. End to end, docs

- [x] 5.1 Add the e2e case `terminal_asks_directory` (`tests/e2e/cases/`, local): a terminal profile with `ask_cwd = true` opened from the profile menu shows the palette (wait on the palette's dump line), a typed directory chosen with `picker_confirm` starts a shell whose `pwd` prints it; and `ssh_terminal_directory_gone` (`tests/e2e/cases/remote.rs`): a directory removed on the SSH container between the choice and the start leaves the tab's refusal line. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e terminal_asks` and `… ssh_terminal_directory`, run from a `systemd-run --user --scope`. As built: the cases are `terminal-asks-directory` (opened by its `new_tab_with_profile_2` shortcut, chosen with `list_confirm`, the shell comparing its `pwd`, which a long path would wrap) and `remote-ssh-terminal-directory-gone` (the profile's `cwd`, never made in the container, chosen from its unchecked `profile directory` row: the same refusal with no race to time); filtered as `terminal-asks` and `ssh-terminal-directory`.
- [x] 5.2 Update README (asking for a directory, `ask_cwd`), `docs/code-map.md` (`directory_palette.rs`, `zone_start`, the required directory), and `docs/reference/debug-hooks.md` if the palette's dump line changes. Verify by reading them against the specs and the code.

## 6. Integration

- [x] 6.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## 7. Review fixes

- [x] 7.1 Give `launch::recorded_dir` the `NewTabCwd`, so an agent that follows the active zone records nothing in pure code, not by a flag in `launch_on` (`fcis R1`); `agent_cwd` gives a `NewTabCwd`; one `AgentOpener` in `LaunchPlan::Agent` in place of `OpenedBy` and `Opener` (`types R1`). Verify with the `recorded_dir` rows for `FollowActive` and the `AgentOpener` unit test in `launch.rs`.
- [x] 7.2 Move the terminal's palette-choice decision into `directory_palette::terminal_start` and `profile_dir` out of the shell (`fcis R1`, `R8`). Verify with unit tests: a choice is `Requested::Chosen` on either host, home is named (`~` on a remote) and unrequired; the `profile directory` row expands `~` only on this machine, and a blank or absent `cwd` has none.
- [x] 7.3 Name the remote by its config name in a terminal's refused-directory line (`Host::label`, the user's decision of 2026-12-19), with one `server::named_place` for the tab and the agent alert. Verify with `Host::label`'s unit test (a remote's name, never its target; "this machine" locally), `named_place`'s, the Linux real-core Workspace test ("on this machine"), and the e2e case `remote-ssh-terminal-directory-gone` matching `on ssh-fixture`.
- [x] 7.4 Start an unrequired missing directory in home on the Windows holder as on Linux (`platform::windows::pty::start_directory`, the shared pure `start_dir`), and assert the home on every host in `remote-agent/tests/core.rs`'s `a_required_terminal_directory_is_used_or_refused_never_swapped_for_home`. Verify with that test on Windows (the brindle-windows session) and Windows clippy for `brindle-remote-agent`.
- [x] 7.5 Name the stop-while-the-holder-starts race the real-core Workspace test waits around as the follow-up change `server-stop-while-holder-starts`; reword the stale "an agent never follows the active zone" doc comments; add the terminal palette and the editor's description to `docs/manual-checks/README.md`.
- [x] 7.6 Name the remote by its config name in an agent zone's alerts too (`AgentZone::names` gives `Host::label`, the user's decision of 2026-12-19), and the `agent-zones` delta says so. Verify with the existing alert tests (`Host::label`'s unit test covers the name; no test asserted an agent alert's SSH target). Make `the_profile_directory_row_expands_home_only_on_this_machine` build its local expected path with `Path::join`, so it holds on Windows, where a local path is native (`C:\Users\x\src`) and only a remote's is left as written.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the six delta specs, after `remotes-default-directory` (its agent-zones requirement "The order of the directory palette's rows" is named here).
