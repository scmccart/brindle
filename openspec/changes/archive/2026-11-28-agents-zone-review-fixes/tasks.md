# Tasks

Tests come first in each group, written as sentences (`testing R15`). No test sleeps (`testing R9`). Run cargo with `CARGO_TARGET_DIR=/home/scmccart/src/brindle/target-zr TMPDIR=/var/tmp/bp`, and GUI and e2e runs only as `systemd-run --user --scope --quiet scripts/with-xvfb env … cargo test …`.

## 1. The captures

- [x] 1.1 Add `codex-acp-2.12.1-command-tool-call.log` and `copilot-1.0.117-apply-patch.log` from `origin/capture/zone-review` (69c92be) to `remote-agent/tests/fixtures/acp/`, the logs alone. In `acp::reduce`'s capture tests, replay each and assert what design.md's Context rests on:
  - Codex's command call is `execute`, its title has 10 line feeds and no carriage return, and it holds `C:\\Program Files` with two backslashes as bytes.
  - Its review call is `think` and its raw result holds `"status": "approved"` and `"riskLevel": "low"`.
  - Copilot's call holds one diff of one hunk of 13 added lines.
  - Verify: `cargo test -p brindle-remote-agent acp::reduce::tests::the_zone_review_captures`.
  - Done: `the_zone_review_captures_hold_what_the_fixes_rest_on` passes. The captures ran on Windows, so the replay starts the agent in the directory each log's `session/new` names.

## 2. brindle-ui

- [x] 2.1 (item 6) Tests first:
  - `tabs.rs`: "one_line turns each run of line breaks into one space and keeps a text without one as it is".
  - `tool.rs`: "a tool row whose title holds the captured 11-line command is as tall as one with a one-line title". Record that the row test fails.
  - Then add `one_line` and use it in `trigger_label`.
  - Verify: `cargo test -p brindle-ui`.
  - Done: `a_multi_line_title_keeps_the_row_one_line_high` failed first (the title 249 px tall against 22.5 px), and passes with `one_line`. brindle-ui: 322 pass.
- [x] 2.2 (item 4) Tests first, in `diff.rs`:
  - "the 13 lines of the captured diff meet with no gap or overlap under a spacer of 0.1 to 0.9 px": a test window, line lengths and text from the Copilot capture, one debug selector per line.
  - "whole_pixel_line_height rounds to device pixels".
  - Record that the first fails.
  - Then add `whole_pixel_line_height` and set it on the lines' container.
  - Verify: `cargo test -p brindle-ui`.
  - Done: `wrapped_lines_meet_at_any_offset` failed first ("offset 0.1: lines 1 and 2", 56 px against 55.5 px: a device pixel's gap at scale 2), and passes with the whole-pixel line height. Each line's selector is now `diff-line-N`. brindle-ui: 324 pass.
- [x] 2.3 (item 5) Add `Icon::ShieldCheck` (lucide `shield-check` in polylines) to `Icon` and `ALL`. Verify: `cargo test -p brindle-ui icon`.
  - Done: its curves and arcs are sampled into polylines, as `brain`'s and `wrench`'s are. The icon tests (every icon builds, turns and is listed once) pass, 9 of them.

## 3. Pure code in Brindle

- [x] 3.1 (item 3) Tests first:
  - `tool.rs`: "the default policy keeps a running and a finished row closed".
  - `config.rs`: "tool_details defaults to closed".
  - Then change `ToolPolicy::default()`, `AgentConfig::default()` and `assets/default-config.toml`, and fix the model tests that assumed open rows by naming the policy they need.
  - Verify: `cargo test -p brindle --bin brindle agent:: config::`.
  - Done: the config, default-config and row-state tests failed first (`tool_details: Open` against `Closed`), then pass. Ten model tests that assumed open rows now name `Zone::open_while_running()` (`OPEN_WHILE_RUNNING`, the old default), and `paged` uses it too. A cancelled permission's row is closed again. brindle bin: 1377 pass.
- [x] 3.2 (item 6) Tests first, in `tool.rs`:
  - "a title of several lines has a detail and opens with it whole, labelled command for an execute call";
  - "a one-line title adds no part".
  - Then add `DetailPart::Title`, extend `has_detail` and `detail`, and match the new part in `blocks.rs` and `change.rs`.
  - Verify: `cargo test -p brindle --bin brindle agent::`.
  - Done: the two tests (written before the part existed, so they first failed to build) pass, and so do 308 `agent::` tests. The view's arm (a `CodeBlock` under the label, with a copy button) went in here so the crate builds; 4.1 adds its view test.
- [x] 3.3 (item 5) Tests first, in `tool.rs`, from the Codex capture's raw values pretty-printed as the helper keeps them:
  - "a think call's review is read from its raw result, else its raw input";
  - "a non-think call, a value that isn't JSON and a review with no status are no review";
  - "a review's words read approved · risk low and in review";
  - "a review's text items are reports".
  - Then add `Review`, `ReviewStatus`, `review`, `review_words` and `DetailPart::Report`.
  - Verify: `cargo test -p brindle --bin brindle agent::tool`.
  - Done: the four tests failed to build first (35 errors: nothing named `Review`), then pass; `agent::` 312 pass. `ReviewStatus::word` gives the dump's word. A cut or non-JSON raw value is no review, and a cut result falls back to the input's review. The view draws a report as a `CodeBlock` labelled `review` whose copy button copies the item.
- [x] 3.4 (items 5 and 6) Tests first, in the model:
  - "a review row's summary is its review's words";
  - "the dump's tool line ends with review=approved risk=low before its title".
  - Then put the review on `BlockBody::Tool` (its words as the summary, a `review: bool` for the icon) and the fields in `dump.rs`.
  - Verify: `cargo test -p brindle --bin brindle agent::model`.
  - Done: both tests pass, with `agent::` at 314. The dump test fails without `dump.rs`'s change, checked by stashing it. It also checks that a multi-line command reads `open=no items=0` and opens to its title. The view's row arm picks `Icon::ShieldCheck` for a review.

## 4. The view

- [x] 4.1 Draw `DetailPart::Title` as a `CodeBlock` labelled `command` or `title`, and `DetailPart::Report` as a `CodeBlock` labelled `review`, both with a copy button. Draw a review row with `Icon::ShieldCheck`. Add an `AgentView` test: "a review row shows the shield and its words".
  - Verify: `cargo test -p brindle --bin brindle agent::view` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.
  - Done: the parts' arms went in with 3.2 and 3.3. `row_icon(kind, review)` picks the shield. `a_review_row_shows_the_shield_and_its_words` checks four things: the review row's words and closed state, the report's code block once opened, a multi-line command's one-line title, and its whole-command block. `agent::view`: 42 pass. Clippy is clean, once `std::f32::consts::GOLDEN_RATIO` replaced the literal φ (`approx_constant`).

## 5. End to end

- [x] 5.1 Set `[agent] tool_details = "open"` where a case checks a running row open:
  - `agent-tool-diff`;
  - `agent-tool-output`;
  - `agent-permission-detail` (the "allowed" run);
  - `agent-tool-settings`' reload;
  - the perf case `agent-tool-output`.

  Add to `agent-tool-settings` a run with no `[agent]` table: a running call reads `open=no`, then a finished one `open=no`.
  - Done: `TOOL_ROWS_OPEN` is set on `agent-tool-diff`, `agent-tool-output` and `agent-tool-theme`, which samples the open diff's colours. `agent-permission-detail` runs "open" with it and "closed" with the default, and its "allowed" run goes both ways (`open=yes`, then `open=no`). `agent-tool-settings` has the "defaults" run, and its reload sets both keys open. In the perf suite, `config_with` and `run_with` give `agent-tool-output` alone `tool_details = "open"`, so its numbers stay comparable.
- [x] 5.2 Add `agent-tool-review`: the fake agent replays the Codex capture's review lines (the in-progress `tool_call`, then the completing update), and the case checks the dump:
  - `review=in_progress` while it runs;
  - then `summary="approved · risk low" review=approved risk=low`.

  Add a call with a multi-line title, which reads `open=no` (not `none`).
  - Done: the case reads the capture's two Guardian `session/update`s from the fixture (`include_str!`) and sends their `update` objects. The `agent-tool-*` cases and `agent-permission-detail` pass under `scripts/with-xvfb`: 10 of 10.
- [x] 5.3 Run the agent cases: `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent`, and the perf self-test.
  - Done:
    - The agent cases: 94 passed, 0 failed, 3 skipped. The skips are `remote-agent-ssh`, `-login-terminal` and `-attach`, which need a static musl fake agent built from these sources. Building one needs README's Docker build.
    - Both harnesses' `--self-test` pass.

## 6. Docs

- [x] 6.1 (item 1) README: the agent profile examples run `npx -y @agentclientprotocol/claude-agent-acp`, with a note on the old adapter. Also update the `[agent]` reference's default and the review rows.
  - Done: the profile example gains a `Claude` profile, with a note on the old adapter and Windows' `cmd /c`. "Claude on A8" uses the new adapter. The tool rows paragraph covers one-line titles, the closed default and review rows, and the `[agent]` reference reads `"closed"`. `config::tests::the_readme_agent_example_parses` now reads both profiles. No other doc named the old adapter: the other mentions are test fixtures.
- [x] 6.2 CLAUDE.md's dump documentation: the tool line's `review=` and `risk=`, and the default `open=no`. `docs/code-map.md`'s tool call detail entry.
  - Done: CLAUDE.md's tool line, plus the code map's "Tool call detail" entry (Title, Report, `review`, `review_words`, `row_icon`, the whole-pixel diff lines, `one_line`). `ui/README.md`'s icon list, `Tool` and `Diff` were updated too.
- [x] 6.3 (item 7) In `docs/manual-checks/agents-prompts.md`, mark each size check in sections 2 and 4 covered by its case or test, keeping a box only for what none can check, and why. Add "Round 2 fixes": the checks of this change's fixes.
  - Done: every size limit names its unit test or e2e case. Most of section 2's are the helper's unit tests, not e2e cases. Four boxes remain, each with its reason: a split reply after a relaunch (a gap a fake-agent case could fill, flagged), two "stays responsive" checks (a feel), and a slow real link. Section 6, "Round 2 fixes", holds the fixes' checks.
- [x] 6.4 Add the proposal-only change `agents-sticky-row-headers` (item 2).
  - Done: in a7d45063, with Phase 1.
- [x] 6.5 Run the whole workspace's tests, clippy and `openspec validate agents-zone-review-fixes --strict`.
  - Done:
    - `cargo test --workspace --locked` passes: brindle 1386, brindle-remote 795, brindle-ui 324, and every other target at its baseline count.
    - Clippy (`-D warnings`) is clean.
    - The change validates.
    - The e2e run is in 5.3.
