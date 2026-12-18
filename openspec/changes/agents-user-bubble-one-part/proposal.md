# Proposal

**Depends on:** nothing unbuilt. It changes how `agents-markdown` (archived 2026-11-25, decision 8) cuts a user message into list items. It is written in the words of `agents-session-wording` ("the chat"), which should land first.
**Next:** `agents-chat-selection-across-messages` keys its ranges by part: it should be designed against this change's parts (a user message is always one part), so this change lands before it.

**Status: proposal, design, specs and tasks written; revised 2026-12-18 to the user's decision, which replaces D2.1 and D2.2 of the feedback batch: "The whole prompt input should result in one bubble no matter the size — attachments can be within the bubble. One message should read as one block."** And, on very large messages: "huge messages are rare, but we could always trim the bubble at a fixed length and allow the user to view the whole message in a sheet if they need." No gap is opened and no constraint is listed: the fix brings the bubble back to its reference, and the trim uses the existing Button and Sheet.

## Why

A prompt with a long line that wraps, then a blank line, then a short line, is drawn with a jagged edge: the bubble's inner (left) edge pulls in close to the short line. It happens with short messages too, not only long ones. A user message is cut into list items at every blank line, and each item is its own shrink-to-fit bubble pushed to the row's end, so a wide paragraph and a short one have different start edges, and the wide one's bottom corner is square and exposed. The same happens between a message's text and each of its attachments. shadcn/ui's Message draws the person's content as one bubble, and one message should read as one block.

## What Changes

- A user message is always one list item and one bubble, whatever its size: its blank lines are kept as blank lines inside the bubble, not cut points, and the 4 KiB cut (`BLOCK_LIMIT`) goes.
- The bubble is one rectangle as wide as its widest line, up to four fifths of the row, so its inner edge is straight beside every line.
- A message's attachments (files, images, links) are drawn inside the bubble under its text, not as list items of their own.
- A message past 200 lines or 16 KiB is trimmed there in its bubble, which then says how many lines are left and holds a `Show whole message` button (keyboard reachable) opening the whole message in the zone's sheet, scrollable, selectable and copyable; escape closes it and gives focus back to the button.
- A user message's parts are renumbered: it has only part 0. The dump's `agent-part E-P`, the selectable-text names `text:N.P.0` and the selection's keys follow; agent messages keep their parts.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: "An agent message has no bubble" (a user message is one bubble whatever its size, its inner edge straight beside every line, its blank lines inside it), and "Attachments in the conversation" (attachments inside the bubble); ADDED "A very long user message" (the trim and the sheet).
- `ui-components`: "Messages": the person's content, text and attachments, is one bubble as wide as its widest line; a new scenario for the short line after a blank line.

## Impact

- `brindle`: `src/agent/model/list/blocks.rs` (`parts` and `BLOCK_LIMIT` go, `user_blocks` makes one block, `blocks_of`: the attachments in that block), `src/agent/model/mod.rs` (`BLOCK_LIMIT`), `src/agent/model/list/change.rs` (appending to a user message replaces its one block), the trim (`user_trim`, in `blocks.rs`), `src/agent/model/sheet.rs` (`ZoneSheet::Message`), `src/agent/view.rs` (one bubble holding text, `Show whole message` and attachment rows; the message's sheet), `src/agent/model/selection.rs` (a selection in the sheet), `src/agent/model/points.rs`, `src/agent/model/dump.rs` and the harnesses that name `BlockBody::Attached`.
- `brindle-ui`: `ui/src/components/message.rs` only if its module doc speaks of a person's message in parts; its sizing (`max_w(relative(0.8))`, fit to content) is already right for one bubble.
- Tests: the model's split tests, `ui`'s Message tests, view tests on the bubble's bounds in `src/agent/view/tests.rs`, and a perf case for a very large user message (`tests/perf/agent.rs`).
- Docs: `docs/code-map.md` (the user message's one part), `docs/reference/perf.md` (the new case), `docs/reference/debug-hooks.md` (a user message's text is `text:N.0.0`; the new `show-message:N` and a sheet selection point `sheet:N.0.0:B`).
