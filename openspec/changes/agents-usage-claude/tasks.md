# Tasks

## 1. The footer note's parts (`brindle-ui`)

- [ ] 1.1 Change `FooterNote` in `ui/src/components/prompt_input.rs` to `parts: Vec<FooterPart { label, tone }>`, drawn in order with a muted ` · ` between parts, each in its own tone. Update the existing note tests and add the "Parts in their own tones" scenario. Verify with `cargo test -p brindle-ui prompt_input`.
- [ ] 1.2 Move the zone's `footer_note_of` (`src/agent/view.rs`) to build a one-part note. Verify the existing usage e2e case (`cargo test --test e2e -- usage`, under `scripts/with-xvfb`) still passes and `cargo clippy --locked --workspace --all-targets -- -D warnings` is clean.

## 2. The limits model (pure, `src/agent/model/limits.rs`)

- [ ] 2.1 Add the types of design decision 1 (`Limits`, `LimitWindow`, `WindowName` with its short label, `WindowStatus`, `Share`, `EpochSeconds`, `Overage`). Add the file to `PURE_MODULES` in `tests/architecture.rs` and to `fcis`'s first table. Verify with `cargo test -p brindle --test architecture`.
- [ ] 2.2 Add `claude_limits` (decision 2), with unit tests over every `_claude/rateLimit` shape in `remote-agent/tests/fixtures/acp/claude-*` (copied in as literals), a non-object, a window with a bad `utilization`, no `unifiedWindows` with and without a top-level `utilization`, an unknown status and an over-100% share. Verify with `cargo test -p brindle agent::model::limits`.
- [ ] 2.3 Add `limits_note(&Limits, now)` (decision 3), with unit tests for: the nearest choice and each tie-break; the reset units at 59 m 30 s, 23 h 59 m, 1 d 23 h and 20 s; `limit reached`; each level rule (warning status, 80%, 79%, unknown status); expiry moving the shown window and leaving none; and `next_change` for each unit and at an expiry. Verify with `cargo test -p brindle agent::model::limits`.
- [ ] 2.4 Add `ChatModel::limits_note(now)` beside `usage_note`, with a test in `src/agent/model/mod.rs` that the note follows a second `usage_update` and stays after the agent exits. Verify with `cargo test -p brindle agent::model`.

## 3. The zone and the dump

- [ ] 3.1 In `src/agent/view.rs`, read the wall clock where the footer is built, give the prompt input the usage part then the limit part, and keep one timer that fires at `next_change` and notifies (decision 5). Add a unit test for whatever pure helper turns `next_change` and `now` into the wait. Verify with `cargo test -p brindle agent` and clippy.
- [ ] 3.2 Add the `--- limits` and `--- limit` lines to `src/agent/model/dump.rs` (decision 6), after `--- usage` and before `--- session-info`, with `now` passed in. Add unit tests for both spec scenarios plus no limits and every window expired. Verify with `cargo test -p brindle agent::model::dump`.
- [ ] 3.3 Document the two dump lines in CLAUDE.md's `--dump-screen-after` paragraph, after the `--- usage` line's description, and update `docs/code-map.md`'s agent entry (the limits model, the footer parts, the timer). Verify by reading the paragraph against the dump code.

## 4. End-to-end

- [ ] 4.1 Add the `agent-limits` case to `tests/e2e/cases/agent.rs`. The fake ACP agent sends a `usage_update` whose `_claude/rateLimit` has `five_hour` at 0.17 and `seven_day` at 0.81 (`allowed_warning`), with `resetsAt` values the case computes when it writes the script (now + 2 days 5 hours). The case `--wait-for`s `--- limits`, checks `label="Week 81% · resets 2d"`, `level=high`, the overage fields and both `--- limit` lines. A second update moves the nearest window to `five_hour`. Verify with `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-limits`.
- [ ] 4.2 Add the manual checks to CLAUDE.md's list: the two footer parts' colours in brindle-light, brindle-dark and solarized-dark, at a large profile font size, and a real Claude zone's limit after a turn (on Linux and on Windows).
- [ ] 4.3 Run the full `cargo test --workspace`, clippy, and the e2e `agent-` cases under `scripts/with-xvfb`, as separate chores (CLAUDE.md, Delegation). Verify that all pass.

## Workflow follow-up

- HTTP capture of Claude with the user (proposal, "HTTP capture"). It doesn't block the tasks above. A window it finds that `_claude/rateLimit` lacks becomes a follow-up change.
- Open the PR, wait for its checks, archive the change on the same PR, and the user merges.
