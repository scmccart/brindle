# Design

## Context

See proposal.md for why. Today:

- `ChatModel` (`src/agent/model/blocks.rs`) draws each entry as zero or more `Block`s, one `MessageScroller` item each, and reports changes as `Splice`s. A thought's open state follows the same pattern this change needs: `auto_open` (open while it is the newest thing) and `toggled` (the user's choice, which wins), redrawn by `redraw_thought` and flipped for every thought by `toggle_thoughts`.
- The working row is a `TailItem::Working` after the blocks (`attention.rs`, `working_row`), drawn by `working_row` in `src/agent/view.rs` as a shimmering `Marker`.
- A tool line is `brindle_ui::Tool` over `TraceLine` (`ui/src/components/trace.rs`). `TraceLine` draws its title `flex_1`, so its description and chevron end at the row's far end. The pinned Trace draws `TraceLine` `w-fit max-w-full` and `TraceTitle` `min-w-0 truncate` (no grow), with `gap-2` between parts (`style-vega.css`, `.cn-trace-line`): the far-end placement is a defect, not a constraint.
- The zone's sheet body is a `MessageScroller` (`sheet_scroller`), and `MessageScroller::reset` starts it `Follow::AtEnd`, which is why a sheet opens at its end.
- The pinned AI Elements Chain of Thought (`/docs/ai-elements/radix/chain-of-thought`, at `c1ead5c9`) is not a component of its own: it is a `TraceCollapsible` whose trigger is the summary `TraceLine` and whose content is a `Trace` of step lines. Its AI SDK recipe opens it while the steps run and the reply hasn't started (`open ?? running`), titles it `Researching` while running and `Researched in N steps` after, and sets its status from the steps. The Trace docs' "Whole Turn" example shows text between steps sitting between two lists.

## Goals / Non-Goals

**Goals:**
- Group a turn's steps as the pinned Chain of Thought, built from the Trace parts Brindle already has.
- Fold the working indicator into the running group's summary line.
- Put the trace line's trailing parts where the reference puts them, and hide a tool line's until hover.
- Open the zone's scrolling sheets at their start.

**Non-Goals:**
- Subagents and background tasks as steps (`agents-air-background-work`), and the breadcrumb trail for background work. A step group is the natural parent for them; that change decides how.
- Any wire, transcript or config change. Groups are a drawing of entries Brindle holds.
- Durations in the summary (`Worked for 2m 4s`): entries carry no times a group can use, and a client clock would differ between attached windows.
- A keyboard stop on a summary line: lines take no focus (G9); `toggle_agent_steps` is the keyboard's path.

## Decisions

### 1. A run of steps is a pure function of the entries

`step_runs(entries, turn) -> Vec<StepRun>` in a new `src/agent/model/steps.rs`: each run is the ordered entry ids of consecutive step entries (tool call, thought, relayed text, permission request) of one turn, cut by any other entry (agent message, user message, notice, failure, compaction) and by the turn's end. A `StepRun` carries its `key` (its first entry's id), its members, and `RunState`, a closed enum: `Live` (newest thing of a working turn), `Waiting` (live, a member request pending), `Stopping` (live, a cancel under way) or `Done { steps, failed, added, removed }`. It also decides `grouped`: a run of two or more, or any live run; a done run of one is drawn bare. Unit-tested in the same file (`fcis R1`, `R2`).

Alternatives: grouping in the view (rejected, `fcis R1`); grouping on the wire or in the terminal server's reducer (rejected: it's presentation, and every attached window would have to agree on open state).

Notices end a run rather than joining it. At the `verbose` transcript level they can split a group, which is accepted: notices are what the agent reported, not what it did.

### 2. The summary line is a block of the run's first entry

The first member's entry draws a `BlockBody::Steps { title, description, tone, open, key }` before its own blocks, and every member block carries `inset: Inset` (`None`, `Step { last: bool }`) so the view draws it inside the chain of thought's border line. A closed group's members draw no blocks, as an answered permission request draws none today. Opening or closing splices the members' ranges in or out, so the scroller keeps the rows in view still (`agents-zone-focus-and-scroll` decision 5). `entry_blocks`, the newest-call search for Previous Tool Call and `permission_block` read blocks, so a member of a closed group has none and is skipped where a drawn line is needed, but its sheet still opens (`tool_sheet` reads the entry).

Open state mirrors thoughts: `steps_auto_open` (the live run) and `steps_toggled: HashMap<EntryId, bool>` (the user's choice, keyed by the run's first entry), with a forced open while `RunState::Waiting`. `toggle_steps` flips every grouped run, keeping a waiting one open.

Alternative: one scroller item for a whole group (rejected: a group can hold hundreds of lines and a 400-line permission detail; the scroller lays out items in view only, so a giant item defeats it).

### 3. The working row becomes the live run's summary line

`working_row()` keeps deciding whether the turn shows a working row and its words. `TailItem::Working` is emitted only when the newest thing is not a grouped live run; otherwise the live run's `Steps` block takes `WorkingRow`'s words and runs the spinner and shimmer on the motion clock (`Motion::want` already holds while the working row shows). `Waiting` reads `Waiting for approval` with no shimmer, matching today's rule that no working row shows while a request is pending. Once the reply streams, the run is `Done` and the tail row comes back at the end.

Alternative: keep the tail row and only add groups (rejected: the user asked for the indicator inside the group, and the reference's summary line is the running indicator).

### 4. Summary words

`Took N steps`, `Took N steps, M failed` (error tone: M tool calls with `ToolStatus::Failed` or a failed exit, the same test `trace_status` uses), and as description the sum of the members' `+a −r` (`tool::summary`'s counts), left out when zero. Past tense per the reference's status table; a pure function with tests.

### 5. Brindle-ui: `ChainOfThought` and `StepInset`

A new `ui/src/components/chain_of_thought.rs`, `//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought`:

- `ChainOfThought`: the summary line, a collapsible `TraceLine` with the owner's title, description, status (`Running` draws a `Spinner` in the icon slot), open state and `on_toggle`.
- `StepInset`: one step drawn inside the open content's border (`ml-[calc(--spacing(2)-1px)] border-l pl-4`, `.cn-trace-collapsible-content-inner`), with no vertical margin between consecutive insets so their borders meet, and the content's `mt-2 mb-1` on the first and last.

Splitting the content over insets is a constraint: the conversation is a virtualized list (`MessageScroller`, gpui's `list`), so a group's steps are separate items and can't share one parent element.

### 6. Trailing parts follow the title

`TraceLine` drops `flex_1` from its title wrapper and its trigger; the line is `max_w_full`, `min_w_0`, the title `min_w_0` and truncating, parts at `gap_2`. This fixes every trace line (plan steps, reasoning, relayed lines) at once, as the reference does. The user's "set padding" is the reference's `gap-2` (0.5 rem).

### 7. Hover reveal on `Tool`

`Tool::reveal_on_hover(shown: bool)`: the line gets a gpui `group`, and its description and chevron get `invisible()` with a `group_hover` back to visible, unless `shown` or the status is `Error`. `visibility` hides without removing layout, so the title is cut the same with the parts shown or hidden. The app passes `shown` for the call the zone's sheet shows. A Brindle addition: the reference shows trailing parts always (gap **G23**, to approve; requested by the user on 2026-12-08). Permission requests (`Confirmation`) are unaffected: their buttons always show.

Alternatives: `opacity(0.)` (rejected: `design R5` bars opacity in views, and in the component it's the same as visibility with worse semantics); removing the parts (rejected: the title would reflow under the pointer).

### 8. Sheets reset at their start

`MessageScroller::reset_at_start(count)`: offset zero, `Follow::Away`, which shows the scroll button when the content overflows and follows once the user scrolls to the end (`Follow::after_draw`). `AgentView::sync_sheet` calls it when the sheet's subject changes (a new call, a relayed text, a compaction); same-subject updates keep splicing as today.

### 9. The dump

`--dump-screen-after` lists entries, not drawn lines, so every tool line stays in the dump whether its group is open or not, and existing e2e waits on tool titles keep working. A `--- steps key=<id> open=<bool> title="…"` line before each grouped run's first entry records the grouping.

### Architecture

| Part | Layer | Crate |
|---|---|---|
| `step_runs`, `RunState`, summary words | pure functions | `brindle` (`src/agent/model/steps.rs`) |
| open state, `Steps` blocks, insets, splices | GPUI-free model | `brindle` (`ChatModel`) |
| toggle action, sheet reset, drawing | shell / view | `brindle` (`src/agent/view.rs`, `src/actions.rs`) |
| `ChainOfThought`, `StepInset`, `Tool::reveal_on_hover`, `TraceLine` gap, `reset_at_start` | components | `brindle-ui` |

Rules relied on: `fcis R1`, `R2`, `R5`; `design R1`–`R3`, `R5`, `R6`, `R8`; `types` (closed `RunState`, `Inset`); `process R13` (nothing new on the UI thread beyond a pass over held entries, done when entries change, not in `render`).

### Design system

| Part | Follows | Difference | Kind |
|---|---|---|---|
| Step group summary line | AI Elements Chain of Thought, https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought (`TraceCollapsibleTrigger` + `TraceLine`) | none | — |
| Steps under it | Trace `TraceCollapsibleContent` + `Trace`, https://ui.shadcn.com/docs/components/radix/trace | content split into one inset per list item | constraint: virtualized `MessageScroller` (gpui `list`) items can't share a parent |
| Running summary | Trace status `running`, shimmer; Spinner in the icon slot as the AI SDK recipe's running state | none | — |
| Tool line trailing parts at `gap-2` | Trace `TraceLine` `w-fit`, `TraceTitle` `truncate` | none (today's far-end placement is a defect) | — |
| Tool line parts on hover | Tool, https://ui.shadcn.com/docs/ai-elements/radix/tool | hidden until hover, kept for error lines and the call in the sheet | gap to approve: **G23** (user asked 2026-12-08) |
| Sheet at its start | Sheet + Message Scroller | none: the reference sheet scrolls from its top | — |

## Risks / Trade-offs

- [Hiding a line's summary hides information a reader scanning a finished turn used] → errors stay shown, groups summarise counts and diff totals, and the sheet's line shows its parts.
- [Pointer-only reveal] → no keyboard user lost anything that isn't in the sheet (Previous/Next Tool Call), the dump, or a failed line; noted as a manual check.
- [A user's choice keyed by a run's first entry is lost when an earlier page loads and the run grows backwards] → rare (a run spanning a page boundary); the group falls back to closed.
- [Splicing members out on close could move the view] → splices go through the same path as thoughts and answered requests, which keep rows in view still.
- [View tests and e2e cases that look for a tool line's bounds after the turn ends] → updated in this change; dump-based waits are unaffected (decision 9).

## Migration Plan

None: drawing only. Rollback is a revert.

## Open Questions

- The exact summary wording (`Took N steps` vs `Worked through N steps`) can change in review without touching the approach.
