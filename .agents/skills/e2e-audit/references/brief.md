# e2e audit: the judge's brief

You are judging a list of Brindle's e2e cases (`tests/e2e/cases/`). This is read-only: change no tracked file, do not run `cargo fmt` (the repository isn't rustfmt-formatted), do not run the e2e suite or open windows, and do not start subagents. Running one unit test with `cargo test -p <crate> <name>` to confirm it exists and passes is fine, though reading is normally enough.

## The question

For each case: **would a lower-tier test fail for the same regressions this case catches?**

That is the only test. How long a case takes, how many cases a feature has, and whether a case looks like "just a variant" are not reasons to move it. A slow case that only e2e can cover stays. A fast one that a unit test covers equally well goes.

Read the case's whole body and the helpers it calls before judging. Judge what it asserts, not what its doc comment says.

## The tiers below e2e

- **unit**: `#[cfg(test)] mod tests` beside pure code, in any crate (`src/`, `ui/`, `term-core/`, `remote-protocol/`, `transcript/`, `remote-agent/src/`).
- **view integration**: windowless GPUI `TestAppContext` tests, such as `src/agent/view/tests.rs`, `src/agent/tests.rs`, `src/workspace.rs`'s tests, and the `ui/src/components/*` tests. They dispatch real actions and keys through GPUI's focus and keymap with no window, GPU, or server.
- **real-process**: `remote-agent/tests/`, the real holder, core, and relay with the fake ACP agent, no GUI.
- **transcript and fuzz**: `remote-protocol/`.

`docs/architecture/testing-architecture.md` describes the layers, `docs/reference/e2e.md` the harness, and `docs/code-map.md` where each area's code lives. The repository has a CodeGraph index: `codegraph explore "<symbols or question>"` prints the source of the relevant symbols and the call paths between them.

## What only e2e can adequately cover

A case stays when an assertion needs one of these. Name which, and the assertion that needs it:

- **Pixels**: a capture's colours, rings, borders, or measured layout.
- **The real window**: the GPU, font shaping, the window manager, real window sizes.
- **More than one Brindle process or launch**: quit and restore, reattach, handoff, a second instance, an upgrade. The exception is a chain every link of which is already tested below, with nothing between the links that only the composed app wires.
- **The OS or another program**: the X clipboard, `xclip`, a real shell's integration script, Docker, SSH, a real PTY's bytes reaching a real program.
- **Wiring only the composed app has**: `main.rs` taking arguments to a window, the debug hooks themselves, the path from the terminal server's client to the view, where no lower test composes those parts.

## Where verdicts have gone wrong before

These are the mistakes a second pass found in earlier audits. Check for each before giving a verdict that removes a case:

- **A join that runs the path only at its default.** A case that acts on the first row, the default occasion, or the previous prompt doesn't hold the join for one that moves the highlight, sets another occasion, or jumps to the next prompt: a bug that drops the moved value would pass it. The join holder must carry a non-default value down the same line of code.
- **The same event kind, not just the same transport.** Brindle's client forwards every event kind alike, but what receives it then treats some kinds differently. One case holds another's join only when they differ in an event's content, not when they differ in its kind or in the action dispatched.
- **A test taken from its name.** Read the body of every test you cite. A test named for a behaviour sometimes asserts only a prefix of the message, or only one half of what its name says.
- **A test that doesn't run where the case does.** A `#[cfg(unix)]` test covers nothing for a case that also runs on Windows, and an `#[ignore]`d test covers nothing anywhere.
- **An action or assertion nothing else makes.** Search for the action name and the asserted text across the other cases and the lower tests. If this case is the only place it appears, the case stays, or moves with a test that makes it.
- **A lower test that checks the state but not its effect.** If the case measures what was drawn (a cell width after a font-size change), a test of the setting alone is not the same assertion.

Be strict in both directions:

- "It is a GUI behaviour" is not a reason to stay if a `TestAppContext` test dispatching the same key reaches the same assertion.
- "It is only state" is not a reason to move if the state only comes out right through wiring no lower test composes.

## Verdicts

- `KEEP`: needs e2e for a reason above, **and no lower-tier harness, existing or buildable, could make the same assertion**. A case that stays only because a harness hasn't been built is a `MOVE`, not a `KEEP`: the audit's most useful output is which harnesses would let the most cases move, so don't hide those behind `KEEP`. Pixels, the real window manager, Docker, SSH, a real shell's script, and the debug hooks themselves are inherent. "Nothing below composes the client with a real core" or "no test feeds output into a `Terminal`" is a missing harness.
- `DUPLICATE`: one existing lower-tier test already makes the same assertion, through the same parts the case runs, so the case can be deleted with nothing added. Cite the test as `` `path/to/file.rs::test_fn` ``, exactly in that form, and only after you have read that test. A checker confirms the function exists.
- `PARTS`: no single lower test makes the assertion, but every part of the path is tested below (say, the server's half in a reducer and a real-process test, the client's half in a view test), **and a different e2e case that is itself staying runs the same join between those parts**. Cite each part's test as for `DUPLICATE`, and name the case in `Join held by`. The join is the path the parts don't test together: for an agent case, usually the server's events reaching the client and the zone. The case you name must run that same path, not a similar one: a case that kills a core under a terminal session doesn't hold the join for one that kills it under an agent session, and an ordinary turn doesn't hold the join for a failure or a killed process. If no staying case runs the join, the verdict is `MOVE` when a lower test composing the parts could be written (with `client-real-core`, say), and `KEEP` only when the join is inherently e2e. Don't name a case you are also marking `DUPLICATE`, `PARTS`, or `MOVE`: deleting the case would then rest on one that is going too. When two cases could each hold the other's join (two queries on one route, say), the one that stays is the one listed first in your prompt's list, or the one already outside your list: the choice must come out the same every time.
- `MOVE`: a lower tier would be adequate, but the test doesn't exist yet. Name the tier, the file the test would go in, and the harness it would use, whether or not that harness exists today. A `MOVE` deletes nothing until its test is written, so give it whenever a lower test, once written, would fail for the same regressions; say plainly what must be built first. Tag the harness in the `Harness` field, from this list, so that moves sharing one can be counted:
  - `unit`: a pure function or model, tested beside it (exists);
  - `view-fixture`: the agent view `Fixture` in `src/agent/view/tests.rs` (exists);
  - `workspace-terminal`: the `Workspace` test window with message terminals, as in `notify_outcomes_activate_matching_tabs_and_route_reports` (exists);
  - `zone-tree`: `ZoneTreeView::from_restored` with message terminals (exists);
  - `real-process`: `remote-agent/tests/`, the real holder, core, and relay (exists);
  - `settings-dialog`: `SettingsDialog` hosted in the `Workspace` test window, `src/workspace/window_tests/settings.rs` (exists);
  - `workspace-agent`: an agent zone inside a `Workspace` test, `src/workspace/window_tests/agents.rs` (exists);
  - `workspace-session`: starting a session (a new tab, a split) inside a `Workspace` test through its `Starts`, `src/workspace/window_tests/started.rs` and `live.rs` (exists);
  - `config-path`: the config path the `Settings` global carries, read once in `main` (exists);
  - `terminal-feed`: output fed into a `Terminal` through its `server::Sink` (`Terminal::fed`), for the OSC routes, `src/workspace/window_tests/fed.rs` (exists);
  - `client-real-core`: Brindle's own client against a real `brindle-remote`, the `RealCore` fixture in `src/server/client/real_core.rs`, which plain `cargo test --workspace` runs (exists);
  - `clock`: a clock or `now` passed in where code reads `Instant::now()` (exists where an earlier move needed it; elsewhere to build);
  - `cli-process`: `tests/cli.rs`, a plain `cargo test` integration test that runs the built `brindle` binary with no display, for what it prints and exits with before any window (exists);
  - `other: <what>`: anything else, described.
- `SPLIT`: some assertions need e2e and some don't. List which stay, and for the rest whether they are duplicates, parts (cited as above, with `Join held by`) or moves.
- `UNSURE`: say exactly what you couldn't determine. Prefer this to a guess.

Both kinds of error cost something. A wrong `DUPLICATE` or `PARTS` deletes a case nothing replaces. A wrong `KEEP` leaves a slow case in the suite for good and hides a harness worth building. Don't lean either way: decide on what the code shows.

A case with several runs may hold several independent checks. Judge each.

Your prompt's list gives each case's platform: `unix`, `windows`, or `both`. A Windows case's parts must be tests the Windows `cargo test` job runs, and its join must be held by a case that also runs on Windows: a Linux case proves nothing about ConPTY, named pipes, or the Windows core.

## Output

Append one entry per case to the ledger path your prompt gives, in exactly this form (a checker parses it):

```
### <case-name>
- Asserts: <what the case checks, in one to three lines>
- Verdict: KEEP | DUPLICATE | PARTS | MOVE | SPLIT | UNSURE
- Why: <for KEEP, which e2e-only thing and which assertion needs it; otherwise why the lower tier is adequate>
- Lower tier: <cited tests, or the target tier, file, and what the new test would do; `none` for KEEP>
- Harness: <for MOVE, and a SPLIT's moving share: one or more tags from the list above, comma-separated; otherwise `n/a`>
- Join held by: <for PARTS, and a SPLIT with a parts share: the staying e2e case's name and the path it runs; otherwise `n/a`>
- Confidence: high | medium | low
- Hash: <the hash your prompt gave for this case, copied unchanged>
```

Write entries as you go, every ten cases or so, so that partial work survives.

Reply with only the ledger's path, a count per verdict, and up to five lines on anything surprising. Say which claims you verified by reading and which you inferred.
