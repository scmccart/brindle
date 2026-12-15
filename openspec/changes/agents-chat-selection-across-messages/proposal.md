# Proposal

**Depends on:** `agents-chat-selection` (its `ChatSelection` model, whose drag clamps to the anchor's entry, `SelectableText`, `SelectionFrame`, `MessageScroller::scroll_by` and `hold_follow`, edge scrolling, `Copy` in an agent zone, and the `--- agent-selection` dump line), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-14).** Split out of `agents-chat-selection` by the user's decision of 2026-12-14: that change selects within one text and within one message or open thought, and never across messages, as Zed's agent panel does. This is its design's step 3. It has no design, specs or tasks yet.

## Why

With `agents-chat-selection`, a user can select and copy part of one message, but not a run of the conversation: a question and its answer, a reply that spans an agent's message, a tool call and the message after it, or several turns to paste into an issue. Today that takes one copy per message, or the whole log from elsewhere. A browser selects across a chat page's messages, and terminals across their scrollback.

The user narrowed the first change to Zed's behaviour (a selection never leaves its message, and a press elsewhere clears it), which has no precedent for crossing messages, and deferred this step (about 1.5–2 weeks in `agents-chat-selection`'s proposal) rather than block steps 1 and 2 on it.

## What Changes (to design)

- A reach in `ChatSelection` (`Reach::{Entry, Conversation}`, brought back now that there are two; `agents-chat-selection` dropped its one-valued `Reach` under `types R12`): with `Conversation` a drag's head no longer clamps to the anchor's entry, so a selection runs from one message, thought or text across the entries after or before it, in reading order. The points already name an `EntryId`, so the model widens rather than changes.
- Hit testing over every drawn text in the zone, not just the anchor entry's, with the same nearest-text rule.
- The unselectable items between messages (tool call lines, permissions, notices, failures, markers, the plan, closed thoughts): what a selection draws over them and what a copy gives for them (nothing, or a one-line label).
- `copy_text` joining entries (a blank line between messages), and a selection whose ends are scrolled out of view still copying by identity, across entries the list hasn't laid out.
- Edge scrolling that no longer stops at the anchor entry's end, so a drag can scroll through the conversation.
- A selection when an entry in its middle leaves (a trim of its start, a rewind), and whether a partly trimmed selection is clamped or dropped.
- The dump's `--- agent-selection` line across entries, the e2e case extended across two messages, and the view tests (two messages, a tool line between, a closed thought, ten messages with the first scrolled out).

## Open questions

- **The items between:** whether a tool line, a permission or a notice inside a selection is drawn selected, and whether its label is copied, skipped, or copied as a one-line summary.
- **Closed thoughts:** whether a selection over a closed thought copies its hidden text, nothing, or a marker such as `Thought`.
- **Subagents and the Sheet:** whether a selection can cross into a subagent's conversation or the tool call sheet (presumably not, as they are other lists).
- **A press elsewhere:** whether a press in another message still clears the selection, or whether shift-click there extends across.
- **Cost:** a selection over a long conversation builds a large string on `Copy`, bounded by the zone's copy of the log (`LOG_LIMIT`); whether that needs a cap.
