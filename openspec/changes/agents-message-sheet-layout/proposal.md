# Proposal

**Depends on:** `agents-user-bubble-one-part` (a user message as one bubble, trimmed past 200 lines or 16 KiB, whole in a sheet).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-18).** Follow-up named by `agents-user-bubble-one-part`'s task 4.1 and design decision 5: "a slow sheet opening is a proposal-only follow-up change". The perf case `agent-user-paste` measured the opening. This change has no design, specs or tasks yet.

## Why

`Show whole message` opens the zone's sheet with the message's whole text as one `SelectableText` in one item of the sheet's scroller. For a 1 MiB paste (about 13,000 lines of 80 columns) the first frame that draws the sheet shapes and lays out all of it on the UI thread: Brindle's own `agent sheet opened` line, from the press to the end of the first frame that drew the sheet, read **361 ms** (median of three launches under `scripts/with-xvfb`, release build), after the per-frame copies of the text were removed (the figure before that fix was about the same, about 370 ms). That is more than twenty frames in which the zone, and the window with it, doesn't paint or take input (`process R13`). The perf case's other number is fine: the trimmed bubble's frame p50 beside the paste is 24 ms, as without it. Messages that large are rare (the user's own words: "huge messages are rare"), and the sheet is only on request, so the stall isn't one of the conversation's, but a person who asks for the whole message gets a frozen window for about a third of a second, longer on a slower machine, and the sheet's scroller can't virtualise a message that is one item.

## What Changes

- **The sheet lays out only what it shows.** Candidates, to be settled in the design: the sheet's text as many items of the scroller (a piece for each run of lines, cut at line breaks, as `user_trim`'s `USER_TRIM_BYTES` cuts), which `MessageScroller`'s list measures only when they come near the view; or the sheet opening on the first piece and the rest following as the person scrolls. The threshold for the design to meet: the first frame of the sheet within 100 ms for a 1 MiB message (the usual bound for an action to feel instant), which the case `agent-user-paste` already measures.
- **Selection and copy across the pieces.** The sheet's one selection (`ChatPoint`'s `Place::Sheet`) currently addresses one text in one block; pieces would be parts of the sheet's synthetic block list, as the conversation's parts are, so a drag across them selects and copies as one text, and the footer's `Copy` still writes the whole message.
- **The screen-reader copy in the conversation.** With a screen reader active, `message_speech` (`src/agent/view.rs`) copies the entry's whole text into the message's accessible name on every render of its first part, so a 1 MiB user message is a 1 MiB copy per frame under a screen reader (the bubble itself is bounded by the trim; its spoken text is not). The design should bound or cache it (speak the shown text and say that more is in the sheet, or hold the string once as the sheet's text is held), since a user message is now always one entry.

Not in this change: the bubble's trim limits, an agent message's cut, and the size a message may have (the sheet still shows the whole message).

## Open questions

1. **Pieces or lazy loading.** Pieces are the smaller change and keep the whole text in the model (as now); lazy loading would only matter if the text weren't held. Which cut keeps `Place::Sheet` selection simple (`fcis R1`: the cut is a pure function with tests, as `user_trim` is).
2. **The measure.** Whether the time to the first frame is the right number once the sheet virtualises, or a scroll's frame times matter too (the perf case's `--latency-bench` doesn't run with the sheet open).
3. **The speech text.** What a screen reader says of a message it can't read whole.

## Capabilities

### Modified Capabilities
- `agent-zones` ("Focus and one selection in an agent zone" as it concerns a message's sheet, and the message's sheet itself).

## Impact

- `src/agent/view.rs` (the sheet's items and the message's speech), `src/agent/model/list/blocks.rs` (`sheet_block` and a pure cut of the whole text), `src/agent/model/selection.rs` (`Place::Sheet` over pieces), `tests/perf/agent.rs` and `docs/reference/perf.md` (the threshold), `docs/code-map.md`, `docs/reference/debug-hooks.md` if `sheet:N.0.0:B` names pieces.
