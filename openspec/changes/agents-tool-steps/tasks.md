# Tasks

The reference is pinned at shadcn-ui/ui `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style: read Chain of Thought, Trace and Tool there. The repo is not rustfmt-formatted: never run `cargo fmt`. Gap G23 (tool line parts on hover) waits on the user's answer: group 0 comes first.

## 0. The user's answers

- [ ] 0.1 Record the user's answer on G23 (hide a tool line's summary and chevron until hover, kept for error lines and the call in the sheet) and on one-step runs drawn bare, with the date, in design.md's decisions 1 and 7, and update the specs and tasks below if either answer changes them; verify `openspec validate agents-tool-steps --strict` passes.

## 1. Pure rules

- [ ] 1.1 `step_runs(entries, turn)` and `RunState` (`Live`, `Waiting`, `Stopping`, `Done { steps, failed, added, removed }`) in a new `src/agent/model/steps.rs`, with `grouped` (two or more, or live); verify unit tests for: a run cut by an agent message, by a notice, by a user message and by the turn's end; text between steps giving two runs; a live run of one grouped and a done run of one not; a pending request making `Waiting`; a cancel making `Stopping`.
- [ ] 1.2 The summary words and description (`Took N steps`, `, M failed`, `+a −r` summed, left out at zero) as a pure function beside `step_runs`, failures counted with the test `tool::trace_status` uses; verify unit tests for no failures, one failed status, one failed exit, and file changes summed across two calls.

## 2. Brindle-ui

- [ ] 2.1 `TraceLine`: drop `flex_1` from the title wrapper and the trigger so the line is as wide as its parts up to the row (`.cn-trace-line` `w-fit max-w-full`, `.cn-trace-title` `min-w-0 truncate`, `gap-2`); verify a new test that a description on a short title in a 1000 px row starts `gap_2` after the title, and the existing trace and tool tests (long title cut, description whole) still pass.
- [ ] 2.2 `Tool::reveal_on_hover(shown)`: a gpui group on the line, description and chevron `invisible()` with a `group_hover` back to visible unless `shown` or the status is `Error`; mark `//! Brindle addition (G23): …` in `tool.rs` and list it in `ui/README.md`'s "Brindle additions"; verify a GPUI test window test that the parts are hidden away from the pointer, shown after `simulate_mouse_move` onto the line, the title's bounds unchanged either way, and an error line's description shown with the pointer away; and `brindle_additions_are_listed` passes.
- [ ] 2.3 `ChainOfThought` and `StepInset` in a new `ui/src/components/chain_of_thought.rs` (`//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought`): the summary line as a collapsible `TraceLine` (spinner icon while running), the inset as `.cn-trace-collapsible-content-inner` split per item (`first`/`last` margins, consecutive borders meeting); list both in `ui/README.md`, "AI elements", with the split as a constraint; verify GPUI tests that a press asks the owner to flip it and moves no focus, and that three consecutive insets' border lines meet; and `ui_components_name_their_counterpart` passes.
- [ ] 2.4 `MessageScroller::reset_at_start(count)` (offset zero, `Follow::Away`); verify a test for the spec's "Reset to its start" scenario (first item at the top, scroll button shown, view unmoved when the last item grows) and that scrolling to the end then follows.
- [ ] 2.5 Add a chain of thought (running, done, closed) and a hover-revealing tool line to `ui/examples/gallery.rs`; verify `cargo build -p brindle-ui --examples`, and ask the user before running the gallery's `-- --check` (it opens a window).

## 3. The chat model

- [ ] 3.1 `BlockBody::Steps { title, description, tone, open, key }` and `Block.inset` (`Inset::None`, `Inset::Step { first, last }`) in `blocks.rs`; the first member's entry draws the summary block before its own; a closed group's members draw no blocks; verify `ChatModel` unit tests that blocks for a grouped run are summary-then-inset members when open and summary alone when closed, and that a bare run of one has no summary.
- [ ] 3.2 Open state: `steps_auto_open`, `steps_toggled` keyed by the run's first entry, forced open while `Waiting`; `toggle_step_group(key)` and `toggle_steps()` returning splices, redrawn when a run's state changes (a reply starting, the turn ending, a request arriving or answered); verify unit tests for each scenario of the spec's "Step groups" and "Toggling every step group" against blocks and splices.
- [ ] 3.3 The working row (`attention.rs`, `TailItem`): no `TailItem::Working` while the newest thing is a grouped live run, whose summary takes `Working…`, `Stopping…` or `Waiting for approval`; verify unit tests for each scenario of the spec's "The working row", including the tail row coming back while the reply streams.
- [ ] 3.4 Previous/Next Tool Call and `permission_block` with members of a closed group (no blocks): stepping still finds every call with a detail and opens its sheet; verify unit tests stepping across a closed group.
- [ ] 3.5 The dump: a `--- steps key=… open=… title="…"` line before each grouped run, every entry still listed; document it in `docs/reference/debug-hooks.md`; verify dump unit tests and that the e2e cases' tool-title waits still read from the dump.

## 4. The view and actions

- [ ] 4.1 Draw `BlockBody::Steps` as `ChainOfThought` and inset members with `StepInset` in `src/agent/view.rs`, a press toggling the group; the live summary on the motion clock; verify view tests in `src/agent/view/tests.rs` for "Grouped while working", "Closed by the reply" and "A pending request stays in view" (the request's buttons drawn and focusable while the user had closed the group), and that `agent_views_compose_only` passes.
- [ ] 4.2 Tool lines `reveal_on_hover(shown)`, `shown` for the call the zone's sheet shows; verify a view test that the open call's summary shows with the pointer away and another call's doesn't.
- [ ] 4.3 `toggle_agent_steps` in `src/actions.rs` ("Toggle Agent Steps"), handled by `AgentView`, listed only while an agent zone is active; document it in README's agent section beside Toggle Agent Thoughts; verify a `Workspace` test that the palette lists it in an agent zone and not a terminal zone, and a view test that it opens three closed groups.
- [ ] 4.4 `sync_sheet` calls `reset_at_start` when the sheet's subject changes; verify view tests for "A long file change" (first lines in view, scroll button), "Stepping keeps the start" and "Opened while running" (output appended doesn't move the view until scrolled to the end).
- [ ] 4.5 Update `docs/code-map.md`'s agent entries (step groups, the working row's place, sheets at their start) and README's agent section; verify the descriptions match the specs.

## 5. Integration

- [ ] 5.1 Update the agent e2e cases (`tests/e2e/cases/agent.rs`) whose waits or dumps assume a tool line after the turn ends or a working row at the end, and add a case that a turn of two tool calls and a reply dumps a `--- steps … open=false` line; verify `BRINDLE_E2E=1 cargo test --test e2e agent` on a debug build under `scripts/with-xvfb`.
- [ ] 5.2 Add manual checks to `docs/manual-checks/agents.md`: hovering a tool line shows its summary just after its title, moving away hides it without the title moving, and a sheet opened on a long diff starts at its top; verify the entries name the steps and what to see.
- [ ] 5.3 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`; verify both pass.

## Workflow follow-up

- Archive the change once implemented and merged, syncing `agent-zones` and `ui-components`.
