# Tasks

Before starting:
- G35 (the badge row's placement, design "Design system") must be answered by the user. Tasks 5.1 and 5.3 draw what the answer chooses; the rest doesn't depend on it. Re-check that G35 is still free in `ui/README.md`'s gap list and in the open changes' designs.
- The wire change amends client protocol 4 in place (design decision 4). Re-check with the user that this still holds before 1.1, and re-check that client number 79 and core number 50 are still free in `remote-protocol/src/client.rs` and in the open changes.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real `git` against the user's repositories in tests: fixtures and temporary repositories only.

## 1. Shared contracts

- [ ] 1.1 Add `GitStatus` (`GIT_STATUS`, 79), `Git` (`GIT`, 50), `GitState`, `GitRepo`, `Head`, `Upstream`, `Worktree` and `Welcome.git` to `remote-protocol/src/client.rs`, with the protocol notes under protocol 4's amendments (decision 4). Verify with the transcripts `client-git-status`, `client-git-repo`, `client-git-repo-partial`, `client-git-not-a-repo`, `client-git-no-git`, `client-git-refused`, `client-git-timed-out` and `client-welcome-git` in `remote-protocol/tests/transcripts.rs`, the existing `WELCOME` transcripts unchanged byte for byte, both decoders in `fuzz.rs`, an unknown `kind` decoding to an error, and the largest `GIT` fitting one frame.
- [ ] 1.2 Add the seam item `run_bounded(program, args, dir, env, time, cap) -> RunOutcome::{Exited { code, stdout, stderr, truncated }, NotFound, TimedOut, Failed(String)}` to `remote-agent/src/server/platform/{unix,windows}/` (stdin null, no console window on Windows, in its own process group on Unix or a kill-on-close job object on Windows, the whole tree killed and reaped at the deadline (design decision 2), stdout read to `cap` and stderr to 16 KiB). Verify with tests on both platforms (CI's Linux and Windows jobs): a program printing past the cap is truncated; a sleeping child is killed at the deadline and reaped; a child that starts a sleeping grandchild (on Windows through a `.cmd` shim) leaves neither running after the deadline; a missing program is `NotFound`; `platform_cfgs_stay_in_their_seams` passes.

## 2. Pure code (`brindle-remote-agent`)

- [ ] 2.1 Add `remote-agent/src/server/core/git.rs` with `parse_status`, `parse_rev_parse`, `parse_shortstat` and `plan` (the commands, the `-uno` retry, how each outcome folds into `GitState`) (decisions 1 and 3); add it to `PURE_MODULES` and fcis's table. Verify with unit tests on captured fixtures in `remote-agent/src/server/core/git/fixtures/`: clean, detached, unborn, ahead and behind, gone upstream, staged and unstaged, rename, conflicts, untracked, submodule, a path with a newline and a non-UTF-8 path, a linked worktree, insertions only, truncated output; malformed records give `ParseError`, never a panic; `plan` retries once without untracked files and gives `TimedOut` on the second timeout, `NotARepo` on exit 128 with "not a git repository", `Refused` with git's message otherwise, `NoGit` on `NotFound`.

## 3. The core (shell)

- [ ] 3.1 Add `ChildPlaces` (`MAX_CHILD_READS` 2, a usage reader holding at most one; design decision 2) and the git worker on them in `server/core/finder.rs` (`catch_unwind`), with unit tests of `ChildPlaces`: a third child worker waits, a second usage reader waits while one place is free for git, the finder's `MAX_SEARCHES` places untouched; running the plan through `run_bounded` with `GIT_TIME` (2 s) and `MAX_GIT_OUTPUT` (1 MiB) and the environment of decision 1; handle `GIT_STATUS` (refusing a relative or over-long path, joining a second read of one `(client, dir)` to the first) and set `WELCOME.git`. Edit `docs/architecture/process-architecture.md`'s R8 with the new kind, its bounds and its child in the same commit. Verify with real-process tests in `remote-agent/tests/core.rs` against temporary repositories made with `git init` in a temp dir (skipped with the capability helper when `git` is missing): a repository's state; a linked worktree; not a repository; `PATH` without git gives `no_git`; a relative path refused; a read dropped when its client leaves; `WELCOME` has `git`.
- [ ] 3.2 Pin the index-lock behaviour: with a read in flight in a temporary repository, a `git commit` there succeeds. Verify with a real-process test in `remote-agent/tests/core.rs`.

## 4. Brindle's client and model

- [ ] 4.1 Send `GIT_STATUS` and route `GIT` in `src/server/client` only to a core whose `WELCOME` has `git`, giving the zone `GitShown::Unsupported` otherwise (`types R9`). Verify with unit tests of the client's request gating and a fake-core test that the answer reaches the zone's channel.
- [ ] 4.2 Add `src/agent/model/git.rs`: `GitWatch` with `Trigger::{Opened, TurnEnded, DirectoryChanged, Focused, Tick}` and `GitShown`, and `GitView::of` (decisions 5 and 6). Verify with unit tests: one read in flight and a waiting trigger sent on the answer; `Focused` and `Tick` dropped within 5 s; `Tick` only while visible; the row's parts for every `GitState` and for `Unsupported`, `NotAsked` and `Reading`; a `TimedOut` after a `Repo` keeping the row marked stale; the hover card's lines, including "untracked not counted".
- [ ] 4.3 Add the `--- git zone=ID state=…` line to `src/agent/model/dump.rs`. Verify with unit tests of the line for each state; update `docs/reference/debug-hooks.md` in the same commit.

## 5. The view

- [ ] 5.1 Draw the badges after the directory crumb with `Badge` (`outline`, `secondary` for the muted states; https://ui.shadcn.com/docs/components/badge) and wrap them in `HoverCard` (https://ui.shadcn.com/docs/components/hover-card), in the place G35's answer chooses (until then, beside the breadcrumb in the dock row), the background dropdown kept at the row's end; feed `GitWatch` from turn ends, directory changes, focus, visibility and a 30 s timer, the request on the background executor. Verify with view tests in `src/agent/view/tests/` (a GPUI test window, the fake ACP agent): the row for a repository state; nothing for `NotARepo`; muted badges for `NoGit` and `Refused` with their hover text; a turn end triggers a read; a hidden zone doesn't tick; `cargo test -p brindle --test architecture` (`agent_views_compose_only`) passes.
- [ ] 5.2 Pin the row's accessibility tree in `src/test_support/a11y.rs`: one focusable trigger named "Repository: main, 2 ahead, 5 changed files", the hover card's text. Verify the tree test passes.
- [ ] 5.3 After G35 is answered: record the answer in design.md and `ui/README.md`'s gap list with the date; for the proposed trailing group, add it to `ui/src/components/breadcrumb.rs` marked `//! Brindle addition (G35): …`, listed in "Brindle additions", with component tests and a gallery entry; move the row into it, with the narrow-zone cutting order (decision 7). Verify with component tests and a view test of a narrowed zone, and `brindle_additions_are_listed` passing.

## 6. End to end, manual checks and docs

- [ ] 6.1 Add the e2e case `agent_git_status` (`tests/e2e/cases/agent.rs`, the fake ACP agent): a zone opened in a temporary repository on a branch with one commit ahead of a local upstream and one changed file shows `--- git … state=repo branch="main" ahead=1 …` in the dump; after the fake agent's turn writes a file the dump's counts change. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e agent_git` run from a `systemd-run --user --scope`.
- [ ] 6.2 Add a manual check to `docs/manual-checks/README.md`: hovering and tabbing to the badges with a real pointer and keys, Orca reading the trigger's name, a remote agent on `A8` in a real checkout, and a container repository owned by root showing git's message. Verify by reading the steps against the built row.
- [ ] 6.3 Update `docs/code-map.md`: the core's git worker and `run_bounded` (server section), the agent breadcrumb's repository row and `GitWatch`. Verify by reading it against the code.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-zones and terminal-server deltas.
- Write the terminal-zones follow-up as a proposal-only change once the user picks a place (design, Open Questions).
