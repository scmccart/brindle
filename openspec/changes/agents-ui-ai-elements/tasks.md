# Tasks

Before starting, check that the user has answered design.md's gaps (G1–G17) and open questions (1–4); nothing in groups 2–5 starts until they have. The reference is pinned at shadcn-ui/ui `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style (design decision 1): read each component's source and style there, not on `main`, and the patterns at https://ui.shadcn.com/docs/ai-elements.

## 0. The user's answers

- [ ] 0.1 Record the user's answer to each gap and open question in design.md (approved as proposed, approved with a change, the alternative, or refused), with the date; for each approved gap add its requirements to this change's spec deltas and its tasks below; verify `openspec validate agents-ui-ai-elements --strict` passes.
- [ ] 0.2 If the user chooses another style than Vega (open question 1), re-read the sizes in the audit and the spec deltas against that style's sheet and update them; verify every size the deltas name appears in `apps/v4/registry/styles/style-<style>.css` at the pinned commit.

## 1. The guard

Lands first, in its own PR if the user agrees (open question 3), so the rest is built under it.

- [ ] 1.1 Write `docs/architecture/design-system.md` (`design`) in the other docs' form (Why, Rules R1–R7 as design decision 12 words them, Anti-patterns, Enforcement, PR checklist), with the pinned reference (both URLs, the commit, Radix, Vega); add its rows to `docs/architecture/README.md` (the doc table, "Read by layer" for `ui/**` and the views in `src/**`, and the exceptions table listing the views that predate R5); verify the README's links resolve and `cargo test -p brindle --test architecture` still passes.
- [ ] 1.2 Add the design rule and the tasks rule to `openspec/config.yaml` (decision 12); verify `openspec instructions design --change agents-ui-ai-elements --json` shows them.
- [ ] 1.3 Add `ui_components_name_their_counterpart` to `tests/architecture.rs` (each `ui/src/components/*.rs` but `mod.rs` starts `//! Follows:` with a `https://ui.shadcn.com/` URL or `//! Gap:` naming a change under `openspec/changes/`), with a planted-offender test; give today's components their `Follows:` lines (the four this change rebuilds name the pattern they will follow); verify the test passes and the planted offender fails it.
- [ ] 1.4 Add `agent_views_compose_only` to `tests/architecture.rs` (no `.text_size(`, `.text_color(`, `.bg(`, `.border`, `.rounded`, `.opacity(`, padding or `.font_family(` call in `src/agent/view.rs` and `src/agent/view/`), with a planted-offender test, and mark it ignored with the reason "until `agents-ui-ai-elements` group 4" so the guard lands green; verify the planted offender fails it.
- [ ] 1.5 Rewrite `ui/README.md`'s "AI elements" section around the pin: a "Reference" block (the docs URL, the repository and commit, Radix, Vega), and the 24 listed differences re-sorted into constraints (each naming its gpui fact or rule), approved gaps (each naming its change and date) and defects (each naming the task here that removes it); verify every bullet has a kind.
- [ ] 1.6 Add the rule and the pinned URLs to `.claude/rules/ui.md` and `.claude/rules/app.md`, and list `design-system.md` in CLAUDE.md's "Architecture rules" with one line; verify `scripts/lint-commits` passes on the commit.

## 2. Pure mappings and component state types

- [ ] 2.1 Add the closed state types beside their components in `brindle-ui` (`TraceStatus { Plain, Running, Pending, Error }`, `BubbleVariant { Muted, Ghost }`, `AttachmentState { Done, Uploading, Error }`, `MarkerVariant { Default, Separator }`, `CodeLine { Default, Added, Removed }`) and the pure helpers (a progress share clamped to its track; a hover card's open state from pointer enter and leave times and its delays); verify unit tests for each helper's edges (a share below 0 and above 1; a leave before the open delay, a return within the close delay).
- [ ] 2.2 Add `trace_of_tool` in `src/agent/tool.rs`: a tool call's icon, title, summary and `TraceStatus` from its kind, status, last exit and whether the turn works (decision 5's table); verify unit tests for each row of the table, a completed call whose command exited 1 or by a signal being `Error`, and an in-progress call outside a working turn being `Pending`.
- [ ] 2.3 Add the thought, plan and answered-permission mappings in `src/agent/model/` (`Thinking`/`Thought`; `Plan: ` and the current step, `Plan` alone, a Markdown plan's title, `3 of 7 done`; the permission's shield icon and chosen option or `Cancelled`); verify unit tests, including a plan with every item completed and one with a cancelled current step.
- [ ] 2.4 Replace `usage_note` in `src/agent/model/usage.rs` with `context_of(usage, cost) -> Option<ContextShown>` (trigger text, card counts, share, warning), keeping the shortening and cost rules; verify the existing usage tests rewritten for the new texts (`7% context`, `9.4k context`, `4% context · $0.20`, `$0.25`, `0.20 EUR`, the 80% edge).

## 3. Components in `brindle-ui`

Each task adds the component's `//! Follows:` line, its gallery entry and `--check` scenarios for what keys can drive, its `TestAppContext` tests by `debug_selector`, and its `ui/README.md` entry.

- [ ] 3.1 Bubble and Message's content and footer; `Message` rebuilt on them (the person's muted bubble at the end, the other side ghost, actions in the footer, always shown); remove `BubblePart`'s edges for the ghost side; verify tests for the "Messages" and "Bubbles" scenarios.
- [ ] 3.2 Spinner (`Loader` renamed, same owner-stepped rotation) and Marker; verify tests for "Markers" and that a Spinner asks for no frames.
- [ ] 3.3 Trace (line, icon, title, description, collapsible trigger and content); `Reasoning`, `Tool` and `Plan` rebuilt as compositions of it, the plan's dismiss button beside its line; verify tests for "Trace lines", "Reasoning blocks", "Tool rows", "Plan blocks" and "Plan block dismiss mark", including that a running line's title shimmers and an error line is destructive.
- [ ] 3.4 Item, then `Confirmation` rebuilt on it (requested: outline `sm` Item, the destructive tone kept; answered: a trace line); keep "Confirmation action descriptions" for the login row until G1 is answered; verify tests for "Items" and "Confirmations".
- [ ] 3.5 Code Block's header, title, actions, `sm` size and line variants; `Diff` rebuilt on it, its `diff_added` and `diff_removed` tokens removed from every built-in token set and theme; verify tests for "Code block lines", "Diff blocks", "Diff block lines" (whole device pixels kept) and "Response code blocks", and that `ui_tokens_are_legible_for_every_builtin` passes.
- [ ] 3.6 Attachment; the prompt input's attachments and previews on it (picture covering its square); verify tests for "Attachments", "Prompt input attachments" and "Prompt input attachment previews".
- [ ] 3.7 Progress and Hover Card (pure timing from 2.1), then `Context` on them; verify tests for "Progress bars", "Hover cards" and "Context usage".
- [ ] 3.8 Input Group (frame, addons, button, text, textarea); `PromptInput` rebuilt on it (attachments in the top addon; the add button, footer items as outline buttons, the context usage and a round submit in the bottom addon; the queue row above the frame); remove the footer note; verify tests for "Input groups", "Prompt input" and "Prompt input footer items", and that tab from the text area still reaches only today's stops.

## 4. The agent view

- [ ] 4.1 Compose messages, thoughts, tool lines (2.2) and their detail (Code Blocks, nested location lines), and permissions (2.3) in `src/agent/view.rs`; verify `src/agent/view/tests.rs` cases for an agent message with no surface, a failed command's red line, and an answered permission's one line.
- [ ] 4.2 Compose the prompt input: the add button's menu (Attach File…, Paste Image), each option's button opening a dropdown menu of its grouped choices anchored to it (on/off options toggling), and the context usage from `context_of`; verify view tests that a press on `Opus` opens its menu with the current choice marked, choosing asks the server, and the add button runs Attach File… for the zone.
- [ ] 4.3 Compose the plan (2.3), the working row and the Earlier row as Markers, and conversation attachments as Attachments; verify view tests for the plan's `Plan: Run the tests` line and `3 of 7 done`, and the Earlier row's separator.
- [ ] 4.4 Move every styling call left in `src/agent/view.rs` into `brindle-ui` (a component, or a scope the zone's root takes); un-ignore `agent_views_compose_only` and remove the agent view from `design R5`'s exceptions; verify `cargo test -p brindle --test architecture` passes.
- [ ] 4.5 Update `docs/code-map.md`'s agent view and `brindle-ui` entries; verify they name the new components and no removed one.

## 5. The dump and end-to-end cases

- [ ] 5.1 Make the dump's `--- usage` label the Context trigger's text; update `tests/e2e/brindle.rs`'s expected dump and `cases/agent.rs`'s usage case (`7% context · $0.25`, `85% context · $0.25`) and CLAUDE.md's dump description; verify `BRINDLE_E2E=1 cargo test --test e2e -- agent-usage` under `scripts/with-xvfb`.
- [ ] 5.2 Rewrite `agent-markdown-layout` to measure the code block's frame and the paragraph's left edge rather than a bubble's border, and `agent-permission-style` to capture the tint on the Item; verify both pass under `scripts/with-xvfb` on a debug build.
- [ ] 5.3 Add the `agent-ai-elements` case: in the `e2e` theme, no surface behind the agent's reply, the person's bubble on the muted colour, a running tool line with no border, a failed one in the destructive colour; verify it passes under `scripts/with-xvfb`, and that the Windows agent cases still pass (`windows-e2e` on CI).

## 6. Integration and manual checks

- [ ] 6.1 Add to CLAUDE.md's manual checks, on Linux and on Windows, in brindle-light, brindle-dark and solarized-dark and at a large profile font size: the Context hover card opening and closing with a real pointer; an option button's menu opened and chosen from with a pointer; the add button's menu; the always-shown copy button; trace lines' shimmer and a failed line's colour; the person's bubble and the agent's unframed reply; the diff's added and removed lines; replace the checks this change makes stale (the footer note's colours, "one bubble across the zone"); verify each names what to press and what to see.
- [ ] 6.2 Run `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and the e2e suite under `scripts/with-xvfb` on Linux, and `cargo test` and the Windows e2e cases on Windows; verify all pass.

## Workflow follow-up

- Hand the manual checks to the user with `scripts/run-throwaway.sh` and `scripts/run-throwaway.ps1`.
- Archive the change after review.
