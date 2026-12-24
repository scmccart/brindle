# Proposal

**Depends on:** `agents-sent-files`, whose image view closes for a request, and whose list of the requests that wait (`ChatModel::asking`) and hold on the keys (`ViewGone`) this uses.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-23), waiting for the user's decision.** Found by the review of `agents-sent-files` and left out of it, since the sheets were so before it. This change has no design, specs, or tasks yet.

## Why

A sheet opens at the right of an agent zone, over 75% of its width and 384 px at most. A permission request that arrives while one is open is drawn under it, and the sheet stays. In a narrow zone the sheet then hides the buttons, so the person can't answer, and may not see that they are asked. The zone's attention mark and the notification are as ever, and Escape or a press beside the sheet closes it.

Measured in a view test, with a message's sheet open, the centre of Allow at x = 169, and of Reject at x = 80:

| Zone's width | The sheet covers from | Allow | Reject |
| --- | --- | --- | --- |
| 260 | 65 | hidden | hidden |
| 400 | 100 | hidden | in view, under the overlay |
| 490 | 154 | hidden | in view, under the overlay |
| 600 | 264 | in view, under the overlay | the same |
| 800, 1,200 | 464, 864 | in view, under the overlay | the same |

So a sheet hides Allow in a zone of up to about 490 px, which a split of a small window has. From 600 px on it covers at most the right part of the request's text.

The image view of `agents-sent-files` has the same question and closes for every request, since it covers the whole zone. A sheet is different: it may be what the person reads to decide, such as the tool call's whole input or the message they sent.

## What Changes

**Recommended: a sheet closes for a request only where it covers the request's buttons.**

- When a request or a question comes that the zone shows, and the open sheet covers any of its buttons, the sheet closes, with focus where it was, or in the prompt when that was a request's button.
- Where the buttons are clear of the sheet, it stays open, and nothing changes.
- A request that waited already when the person opened the sheet doesn't close it: they chose to read.
- For half a second after such a closing, the keys that the sheet answers do nothing, as for the image view, so that Escape doesn't stop the turn. A click is held back already, since a sheet counts as a cover for the moved-request guard.
- Making the zone narrower while a sheet is open and a request waits closes nothing. The person moved it themselves.

**Alternatives:**

- **Close for every request.** Simpler, and the same as the image view, but it takes away what the person reads in a zone where nothing was hidden.
- **Leave it.** The mark, the notification, and Escape are there.

**To decide with the design:** how the sheet knows where the buttons are. They are measured as they are painted, a frame after the request comes, and a request below the visible part of the conversation has none. Its width against the zone's is the simpler rule: the sheet closes in a zone narrower than one where the buttons fit beside it.

## Capabilities

### Modified Capabilities

- `agent-zones`: the requirements for the zone's sheets gain what a request does to an open one, with scenarios for a narrow zone, a wide one, a request that waited before, and a key pressed as the sheet goes.

## Impact

- **`brindle`**: `src/agent/model/sheet.rs` and `src/agent/model/sent.rs` (the rule beside `image_follows`), `src/agent/view.rs`, and `src/agent/view/request_guard.rs`.
- No change to the wire, the terminal server, or `brindle-ui`.
- **Tests:** model tests for the rule, and view tests at the widths above.
- **Docs:** `docs/code-map.md`.
