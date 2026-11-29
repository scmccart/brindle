# Proposal

**Depends on:** `agents-tool-content` (tool call rows and their details), `agents-zone-focus-and-scroll` (the conversation's list and its reading place) and `agents-zone-review-fixes` (rows start closed, and a long title shows in the detail), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It comes from the user's second round of manual checks (2026-11-28, item 2): "WANTED (new feature)".

## Why

An open tool call row can be much taller than the zone: a diff of a few hundred lines, or a command's output kept to 64 KiB. Once the user scrolls past the row's line, the only way to close it is to scroll back up to that line, or to toggle every row with Toggle Tool Details. The user asked for the line to stay at the top of the conversation while its detail is in view, so it can be closed from where they are reading.

## What Changes

- While any part of an open tool call row's detail is in view and its line has scrolled above the conversation's top, the line SHALL be drawn pinned at the top of the conversation, over the detail. It reads as the row's line does: icon, title, summary, badge, chevron.
- A press on the pinned line closes the row. The conversation keeps the reading place: the entries below the closed row don't jump under the pointer.
- The pinned line goes once the detail has scrolled out of view, or another open row's detail takes the top.

Open questions, to answer before a design:
1. **Whether it extends to other blocks.** A permission row's detail, a thought, or a long code block in a message could pin too.
2. **Where the reading place goes after a close from the pinned line.** It could keep the next entry at the top, or put the closed row's line there.
3. **How it is drawn.** The conversation is a gpui `list` that lays out only the items in view, and a row's detail is several list items (one per part), so the pinned line is an overlay the view draws from the model's knowledge of which row's parts are at the top. The question is whether that knowledge belongs in `ChatModel` (pure) or in the scroller.
4. **Focus and the keyboard.** The pinned line takes no focus, as the row's line doesn't. The question is whether a key (escape on the conversation, say) should close the row whose line is pinned.
5. **The dump.** Something like `--- pinned entry=N`, so an e2e case can check it.

## Capabilities

### New Capabilities
- None expected.

### Modified Capabilities
- `agent-zones`: a new requirement for a pinned row line.
- `ui-components`: possibly a pinned header slot in `MessageScroller`.
- `command-line`: the dump's pinned line.

## Impact

- `ui/src/components/message_scroller.rs`: drawing a pinned header over the list.
- `src/agent/model/`: which open row's parts are at the top.
- `src/agent/view.rs`: wiring the pinned line's press to `toggle_tool`.
- `tests/e2e/cases/agent.rs`: a case with a long open diff scrolled past its line.
