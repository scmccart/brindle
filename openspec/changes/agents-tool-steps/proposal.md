# Proposal

**Depends on:** `agents-ui-reference-gaps` (tool lines open a sheet; the zone's one sheet), archived in #213.
**Coordinates with:** `agents-air-background-work`, whose subagent and background-task rows would be steps of a group too, and the proposed breadcrumb trail for background work.

**Status: designed (2026-12-08).** From the user's dogfooding notes of 2026-12-08: group the tool calls of an agent step with the AI Elements Chain of Thought pattern, with the working indicator folded into it; stop the tool lines' trailing parts floating to the far right and show them only on hover; open a tool call's sheet at its top.

## Why

A busy turn draws a long column of tool lines between the prompt and the reply, so the reply is far from the question and the conversation is hard to scan once the turn is over. The working indicator sits at the end of the conversation, apart from the lines that show what the agent is doing. Each tool line's description and `chevron-right` are pushed to the zone's right edge (the title is drawn `flex-1`, which the pinned Trace doesn't do), so on a wide zone they float far from the words they describe. And a tool call's sheet opens scrolled to its end, so a long file change or command output opens in its middle of nowhere rather than at its first line.

## What Changes

- **Step groups.** A run of consecutive steps in a turn (tool calls, thoughts, relayed-text lines and pending permission requests, with no agent text between them) is drawn as AI Elements' Chain of Thought: one collapsible summary line with the steps indented under it. The group is open while it runs and closes once the reply starts or the turn ends, unless the user opened or closed it; a group holding a pending permission request is always open. A finished run of one step is drawn as that step alone.
- **The working indicator joins the group.** While the turn's newest group is running, its summary line is the working row: `Working…` shimmering with a spinner (`Stopping…` while a cancel is under way, `Waiting for approval` while a request in it is pending). Once done it summarises: `Took 5 steps`, `Took 5 steps, 1 failed`, with the file changes' `+a −r` as its description. Before the first step, and while the reply streams, the working row stays where it is today.
- **A toggle for the keyboard.** `toggle_agent_steps` opens or closes every step group of the zone, as `toggle_agent_thoughts` does thoughts; the lines themselves take no focus (gap G9).
- **Trailing parts follow the title.** A trace line's description and trailing icon sit the reference's `gap-2` after its title instead of at the line's far end (a defect against the pinned Trace, fixed for every trace line).
- **Tool lines show their trailing parts on hover.** A tool line's summary (`+12 −3`, `exit 1`, a permission's answer) and its `chevron-right` show only while the pointer is over the line, while its call shows in the sheet, or, for a failed line, always (its words are its status). Their room is kept while hidden, so the title doesn't reflow. A gap to approve (G23).
- **Sheets open at their top.** A tool call's, a relayed text's and a compaction's sheet open scrolled to their start, with the scroll button showing when there is more below; output that arrives follows only once the user has scrolled to the end.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-zones`: step groups (new requirement), the working row, tool call rows, thoughts, a tool call's sheet, command output as it arrives, the toggle action.
- `ui-components`: trace lines (trailing parts follow the title), tool rows (trailing parts on hover), message scroller (opened at its start), and the Chain of Thought summary and step parts.

## Impact

- `ui/src/components/trace.rs` (title no longer `flex-1`), `tool.rs` (hover reveal), a new `chain_of_thought.rs` (summary line and step inset), `message_scroller.rs` (`reset_at_start`), `ui/README.md`, the gallery.
- `src/agent/model/blocks.rs` (a step-group pass over the blocks, a `Steps` block body, nesting on member blocks, open state per group), `attention.rs` (working row placement), `sheet.rs`, `src/agent/view.rs` (drawing the summary and the inset steps; sheets reset at their start), `src/actions.rs` (`toggle_agent_steps`), the screen dump (`src/agent/model/dump.rs`) and `docs/reference/debug-hooks.md`.
- View tests in `src/agent/view/tests.rs`, unit tests in the model, the agent e2e cases that read tool lines after a turn ends, `docs/manual-checks/agents.md` (hover), README's agent section and `docs/code-map.md`.
- No wire, transcript or config-file change: groups are drawn from the entries Brindle already holds.
