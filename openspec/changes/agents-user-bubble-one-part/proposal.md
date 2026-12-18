# Proposal

**Depends on:** nothing unbuilt. It changes how `agents-markdown` (archived 2026-11-25, decision 8) cuts a user message into list items. It is written in the words of `agents-session-wording` ("the chat"), which should land first.
**Next:** `agents-chat-selection-across-messages` keys its ranges by part: it should be designed against this change's parts (a user message under 4 KiB is one part), so this change lands before it.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D2.1 (one part up to 4 KiB, longer messages split with every part four fifths of the row wide) and D2.2 (attachments inside the text's bubble) of the feedback batch are the design. No gap is opened: the fix brings the bubble back to its reference, and the fixed width of a split message is a constraint to list (design, "Design system").

## Why

A prompt with a long line that wraps, then a blank line, then a short line, is drawn with a jagged edge: the bubble steps in at the blank line. A user message is cut into list items at every blank line, and each item is its own shrink-to-fit bubble pushed to the row's end, so a wide paragraph and a short one have different start edges, and the wide one's bottom corner is square and exposed. The same happens between a message's text and each of its attachments. shadcn/ui's Message draws the person's content as one bubble, and `ui-components`' "Messages" already says the parts of one message share their width and start; the drawing breaks it.

## What Changes

- A user message is one list item, one bubble, until its text passes 4 KiB: its blank lines are kept as blank lines inside the bubble, not cut points.
- A message's attachments are drawn inside the bubble under its text, not as list items of their own.
- A user message past 4 KiB is still cut (past 4 KiB, at the next line break, as today) so a long paste doesn't relayout as one item, and every part of it is four fifths of the row wide, so the parts line up whatever their text.
- A user message's parts are renumbered: what were parts 1 and up of a short message are now part 0. The dump's `agent-part E-P`, the selectable-text names `text:N.P.0` and the selection's keys follow; agent messages keep their parts.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: "An agent message has no bubble" (a user message is one bubble with straight edges, its blank lines inside it), and "Attachments in the conversation" (attachments inside the bubble).
- `ui-components`: "Messages" gains a scenario: a person's message drawn in parts takes four fifths of the row in every part (the requirement already says the parts share their width and start).

## Impact

- `brindle`: `src/agent/model/list/blocks.rs` (`parts` for user text, `user_blocks`, `blocks_of`: the attachments in the last part's block), `src/agent/model/list/change.rs` (appending to a user message), `src/agent/view.rs` (one bubble holding text and attachment rows), `src/agent/model/selection.rs`, `src/agent/model/points.rs`, `src/agent/model/dump.rs` and the harnesses that name `BlockBody::Attached`.
- `brindle-ui`: `ui/src/components/message.rs` (a person's part that isn't whole takes four fifths of the row).
- Tests: the model's split tests, `ui`'s Message tests, a view test on the bubble's bounds in `src/agent/view/tests.rs`.
- Docs: `ui/README.md` (the constraint), `docs/code-map.md` (the user message's parts), `docs/reference/debug-hooks.md` only if a user part's numbering is described there.
