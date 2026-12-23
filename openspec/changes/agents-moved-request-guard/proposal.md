# Proposal

**Depends on:** `agents-breadcrumb-menus` (archived 2026-12-23), which shows subagents' requests in the main conversation and lets a double click answer only one.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-23).** From the review of `agents-breadcrumb-menus` (its question D1), which left it to a change of its own. The user approved it on 2026-12-23, and the design judges the point pressed rather than the request's move (its decision 1): the recommendation below is what it started from.

## Why

A subagent's request leaves the main conversation once it is settled, and the ones around it move to fill its place. A person who is about to press one request's button can then press another's, and allow something they haven't read.

`agents-breadcrumb-menus` stops the common case: the second click of a double click presses nothing. Two cases are left:

- **Two slower clicks.** The person presses `Allow once` twice, too far apart to count as a double click. The first request is settled in between, and the second click lands on another subagent's `Allow once`.
- **A request that goes by itself.** The agent withdraws one, its subagent ends, or another Brindle answers it, just as the person clicks on it or on its neighbour.

The main conversation's own requests don't do this: an answered one keeps its row.

## What Changes

**Recommended: a press on a request that moved within the last half second does nothing.**

- A request has moved when its row is drawn at another place because a request before or after it came or went. The person's own scrolling isn't a move, and neither is text arriving above, or a request could never be answered while the agent writes.
- For half a second after that, a press of the pointer on any of its buttons answers nothing. The buttons look as they do now, and the next press works.
- Enter, space, and a press by assistive technology always work. They go to the button that has focus, which is the same request's wherever it is drawn.
- When each request last moved is kept in the model, by subagent and entry, and the check is a pure function that takes the time of the press as a value (`fcis R2`).

**Alternatives:**

- **Keep an answered request's row,** as the main conversation does for its own, until the person scrolls or the turn ends. Nothing moves, so nothing needs a guard. But answered requests then pile up at the conversation's end, away from the subagent's log where they belong.
- **Leave it.** The double click is covered, and the rest needs bad timing. But the cost of the mistake is a command allowed unread.

**Decided on 2026-12-23:** the buttons don't show it, and the main conversation's requests take the same guard. The questions were whether a button shows that it is held back for that half second. If it does, it is a gap to approve (`design R3`). And whether the main conversation's requests take the same guard, since they can move when one above them is answered and its row gets shorter.

## Capabilities

### Modified Capabilities

- `agent-zones`: "A subagent's request in the main conversation" gains what a press meant for a request that went does, with scenarios for two slow clicks and a request withdrawn under the pointer. New requirements say when a press on any pending request counts, and that one held back does nothing.
- `ui-components`: a confirmation reports where its buttons are and lets its owner hold a press back, and a message scroller counts its scrolls.

## Impact

- **`brindle`**: `src/agent/model/request_places.rs` (the check), `src/agent/view/request_guard.rs` and `src/agent/view.rs` (the frames, and the time of the press, passed in), and `src/zone_view.rs` (an inactive zone stays inactive).
- **`brindle-ui`**: `Confirmation` and `MessageScroller`.
- No change to the wire or the terminal server.
- **Tests:** model tests for each way a request moves and for the bound on both sides, with the time given as a value and no sleep (`testing R7`), and view tests beside `a_double_click_on_one_request_never_answers_another`.
- **Docs:** `docs/code-map.md`, and the waiting badge's entry in `docs/manual-checks/README.md`.
