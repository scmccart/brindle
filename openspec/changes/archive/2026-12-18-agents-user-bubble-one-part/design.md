# Design

## Context

See `proposal.md` for why. How a user message is drawn today:

- **The cut.** `src/agent/model/list/blocks.rs`'s `parts(text, from)` cuts a user message's text into byte ranges: a part ends at a blank line, or, once it is past `BLOCK_LIMIT` (4 KiB), at the next line break; the line breaks between parts belong to none. `parts` has one caller, `user_blocks`, which makes a `Block { part, start, last, body: BlockBody::UserText { text } }` per range. `blocks_of` adds a `BlockBody::Attached { index, attachment, state }` block per attachment after the text's, and the last of them ends the bubble. `change.rs` appends to a user message by re-cutting from its last part (`user_blocks(id, text, last.part, last.start)`), so text appended changes only the last part and adds new ones. The tests `a_message_splits_at_blank_lines_and_past_4_kib` and `user_messages_split_as_before` pin it. The cut at blank lines is `agents-markdown`'s decision 8, made for an agent message's streaming relayout and carried to user messages as "step 1's plain parts".
- **The drawing.** `src/agent/view.rs` draws each block as its own `MessageScroller` item: `Message::new(…).part(bubble_part(block.part, block.last))` holding a `SelectableText`, or the attachment's row. `ui/src/components/message.rs`'s `Message` puts the person's content in a column `max_w(relative(0.8)).items_end()` at the row's end, and `Bubble` pads and rounds only the outer edges of a part (`BubblePart::{Whole, First, Middle, Last}`).
- **The flaw.** Each item's column shrinks to its own text, so a wrapped paragraph is four fifths of the row wide and the short line after the blank line is as wide as its text; both end at the row's end, so their start edges differ. The bubble's outline steps in at the blank line, and the wide part's bottom corner is square (only `Last` rounds its bottom). An attachment's row is a part of its own and steps the same way. The user's report (2026-12-18) stresses that short messages show it too: two short lines of different lengths with a blank line between are two bubbles with different start edges.

An agent message is unaffected: its ghost bubble fills the row, so its parts line up, and it keeps its cut at blank lines (it streams, and its Markdown blocks are rendered per part).

## Goals / Non-Goals

**Goals:**

- A user message, whatever its size and with any blank lines and attachments, is one list item and one bubble, its inner (left) edge straight beside every line.
- A very large user message (a 1 MiB paste) keeps the UI thread within `process R13`/`R14`: its bubble is trimmed past 200 lines or 16 KiB, and the whole message opens in a sheet, measured by a perf case.
- Appending to a user message (a replayed `user_message_chunk`) replaces its one item in place.

**Non-Goals:**

- Changing how an agent message, a thought or a tool call is cut or drawn.
- Changing what a selection, a copy or the Rewind and Fork points do, beyond the part numbers they name.
- Capping the sheet's text: it shows the whole message, as the user asked.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| A user message's one block: its text and its attachment rows; `parts` and `BLOCK_LIMIT` go | GPUI-free model (`fcis R1`) | `brindle`, `src/agent/model/list/blocks.rs` (`user_blocks`, `blocks_of`), `src/agent/model/mod.rs`, `src/agent/model/list/change.rs` |
| `BlockBody::UserText` gaining its attachment rows; `BlockBody::Attached` going | GPUI-free model (`types R1`, `R2`) | `src/agent/model/list/blocks.rs` and every `match` on `BlockBody` (`selection.rs`, `points.rs`, `dump.rs`, `attach.rs`, the harnesses) |
| The trim: `user_trim(text) -> UserShown` (not `Shown`, which `model::Shown` already is), `USER_TRIM_LINES`, `USER_TRIM_BYTES`, and the words `more_lines_words` and `message_size_words` | pure (`fcis R1`, `types R1`) | `src/agent/model/list/blocks.rs` |
| `ZoneSheet::Message { entry }`; `ChatPoint`'s `Place::{Chat, Sheet}` | GPUI-free model | `src/agent/model/sheet.rs`, `src/agent/model/selection.rs` |
| One bubble holding the shown text, `Show whole message` and the attachment rows; the message's sheet | shell (entity) | `src/agent/view.rs` |
| The person's bubble fits its widest content, up to four fifths of the row | component (unchanged sizing) | `brindle-ui`, `ui/src/components/message.rs` |
| A very large user message's cost | perf case | `tests/perf/agent.rs`, `docs/reference/perf.md` |

No crate reference changes; no module changes band (`ports R15`).

## Decisions

### 1. A user message is one part, whatever its size (user, 2026-12-18; `fcis R1`, `types R12`)

A user message is never cut: `user_blocks` makes one `Block { part: 0, start: 0, last: true, body: BlockBody::UserText { … } }` holding the whole text as sent, its blank lines and leading line breaks included, and `SelectableText` draws the blank lines as blank lines. An empty message is one empty block. `parts` (the blank-line and 4 KiB cut) has no caller left and goes, and so does `BLOCK_LIMIT` (`src/agent/model/mod.rs`), whose only reader is `parts` (`types R12`: nothing kept for a future use). `change.rs`'s append path replaces the one block with the grown one (one `Splice` of one item), where it re-cut from the last part.

The bubble is one element, so its width is its widest line's, up to four fifths of the row, and its start edge is straight beside every line: the user's case, a wrapped line, a blank line and a short line, is one rectangle. `Message`'s sizing (`max_w(relative(0.8))`, fit to content, at the row's end) is already right for a whole bubble; nothing in `ui/` changes but, if it speaks of a person's message in parts, the module doc.

Considered and not taken: the 4 KiB cut of D2.1 with every part four fifths of the row wide. The user's decision is one bubble no matter the size, and a split message's parts are separate items whose edges only line up by a fixed width.

### 2. Attachments go in the bubble (user, 2026-12-18; `types R1`, `R2`)

`BlockBody::UserText` gains `attached: Vec<AttachedRow>` (`AttachedRow { index, attachment, state }`, what `BlockBody::Attached` holds today). `BlockBody::Attached` goes, and every `match` on `BlockBody` loses the arm, which the compiler lists (`types R2`). The view draws the text, then each attachment's row under it, inside the one `Message`'s bubble, with the row's focus and its sheet (gap G15) as today; an attachment's hit name `attachment:N:I` and its opening are unchanged. An attachment row widens the bubble only if it is wider than the text.

A message with attachments and no text has one block, holding the rows. The waiting or held prompt's row still says how many attachments a prompt has; nothing about sending changes.

### 3. A very large message as one item (`process R13`, `R14`)

What the 4 KiB cut protected, and how one item answers it:

- **Layout and measuring.** `MessageScroller` is gpui's `list` (`ListAlignment::Bottom`, 512 px overdraw): it lays out only the items in view and the overdraw, and measures an item when it first comes near the view (or on `remeasure_all`, a width change). A large user message off screen costs nothing per frame. In view, the whole item is laid out: `SelectableText` holds one `StyledText`, whose wrapped lines gpui's text system shapes once and reuses from the previous frame while the text and width stay, so a still frame costs a cache lookup per line, and a width change reshapes the whole text once.
- **Item height.** One item may be far taller than the view. gpui's list scrolls within an item (`ListOffset { item_ix, offset_in_item }`), and `MessageScroller`'s anchoring rules (module doc, rules 4, 7 and 8) keep the top item's offset, so the view stays put inside a tall message as items change below it or it is remeasured.
- **Appending.** Only a replay appends to a user message; it replaces the one item, and rule 4 keeps its index and offset.
- **Selection.** A message is one `SelectableText`, so a selection inside it is one text's byte range; selecting across messages is `agents-chat-selection-across-messages`'s, keyed by part, and a user message's part is always 0.

What it doesn't answer alone is a very large paste in view: a 1 MiB message is about 13,000 80-column lines laid out and painted while any of it shows, and its first measure shapes them all on the UI thread. The bubble is trimmed (decision 6), so what the conversation lays out for one message is bounded at 16 KiB whatever was sent; a perf case measures the trimmed message in view and the sheet that shows it whole (decision 5).

### 6. A message past 200 lines or 16 KiB is trimmed in its bubble, whole in a sheet (user, 2026-12-18; `fcis R1`, `types R1`, `process R13`)

The user's decision: "huge messages are rare, but we could always trim the bubble at a fixed length and allow the user to view the whole message in a sheet if they need."

- **The limit.** 200 lines or 16 KiB, whichever comes first (`USER_TRIM_LINES`, `USER_TRIM_BYTES` in `src/agent/model/list/blocks.rs`). 200 lines is five screens of a 40-line zone, longer than any typed prompt, so only pastes reach it; 16 KiB is 200 lines of 80 columns, and bounds a paste of a few very long lines (a minified file, a log line) that the line limit wouldn't catch. The bubble then lays out at most 16 KiB, which is the size of an ordinary long reply's part, well within a frame.
- **The cut.** A pure `user_trim(text) -> UserShown` (named so because `model::Shown` is taken) gives `UserShown::Whole` or `UserShown::Trimmed { end, more_lines }`: `end` is the byte where the 201st line starts, or, if 16 KiB comes first, the last line break at or before 16 KiB, or, in a single line longer than 16 KiB, the last `char` boundary at or before it. `more_lines` counts the lines after `end` (a cut inside a line counts that line). Unit tests cover each case and multi-byte text, and the words (`800 more lines`, `1 more line`, `12,345 more lines`, `1,024 lines · 64 KiB`). `BlockBody::UserText` gains `shown: UserShown`; no flag and no sentinel (`types R1`). The block's `text` holds only the shown part (at most 16 KiB), so the conversation's blocks stay bounded; the sheet, the selection in it and the copy buttons read the whole text from the entry.
- **The bubble.** A trimmed message's one bubble shows its text up to `end`, then, inside the same bubble under the text and above the attachment rows, a muted line `12,345 more lines` and a `Show whole message` button (shadcn Button `variant="link"`, `size="sm"`). The bubble stays one rectangle as wide as its widest shown line. A selection in the bubble covers the shown text; the message's copy button copies the whole text, as today.
- **Keyboard.** The button is a focus stop in the zone's order, after the message's text and before its footer's buttons, with the hit name `show-message:N`; enter or space opens the sheet, as a press does.
- **The sheet.** `ZoneSheet::Message { entry }` (`src/agent/model/sheet.rs`) opens the zone's `Sheet` (`ui/src/components/sheet.rs`, https://ui.shadcn.com/docs/components/sheet) titled `Your message`, its description the message's size (`1,024 lines · 64 KiB`), its content the whole text as one `SelectableText` in the bubble's font, which scrolls within the sheet, and a `SheetFooter` holding a `Copy` button (lucide `copy`, the focus stop `sheet:copy`) that copies the whole text. Focus moves into the sheet on opening; escape, the close button or a press outside closes it and gives focus back to `show-message:N`, as an attachment's sheet gives it back to its row (G15). Opening another sheet (an attachment, a tool call) replaces it, as sheets do today. The text is the model's own copy of the entry; nothing is fetched. While the sheet is open the list holds the text once as a shared string (`ChatList::whole`, set when the sheet opens and taken again when the entry's text changes, a reset replaces the entries or a trim drops it), so the sheet's item, a selection's press and drag steps, the edge scroll and a copy share one allocation and `render` and `prepaint` copy nothing of a pasted megabyte (`process R13`, `R14`): the description is worked out when the sheet's items change, not in `render`, and the footer's `Copy` reads the text in its click.
- **Selecting in the sheet.** The sheet's text joins the zone's one selection ("Focus and one selection in an agent zone"): `ChatPoint` gains where it is, `Place::{Chat, Sheet}`, a press in the sheet's text starts a selection there and clears the chat's, and copy gives the selected text by the same keys and menu as in the chat. Closing the sheet clears a selection in it. The dump's selection line names a sheet point `sheet:N.0.0:B`.

Considered and not taken: a "Show more" that grows the bubble in place, which would bring the whole cost back into the conversation's list; fetching the text from the server as a 256 KiB-capped attachment does, which isn't needed since the model holds the message.

### 4. The part numbers a user message's names carry

A user message had a part per paragraph, per 4 KiB and per attachment; it now has one, part 0. What names a part changes with it, and nothing else:

- the selection's keys (`PartItem { entry, part, index }`) and the selectable-text names: a user message's text is always `text:N.0.0`;
- the dump's `agent-part E-P` debug selectors (`src/agent/view.rs`): a user message is `agent-part E-0`;
- the dump's `--- block` lines are an agent message's alone (a user message has none), so nothing changes there;
- an attachment's hit name `attachment:N:I` is unchanged (it never carried a part);
- new: a trimmed message's button is `show-message:N`, its sheet's footer `Copy` is `sheet:copy` (a focus stop and hit name, as `sheet:stop` is for a task's Stop), a selection point in its sheet is `sheet:N.0.0:B` (decision 6), and the user entry's dump line says `open=yes` while its sheet shows, as a relayed text's and a tool call's lines do.

No e2e case names a user message's part beyond `.0` (`tests/e2e/cases/` was searched: `agent-select-copy` selects across an agent message's parts). `docs/reference/debug-hooks.md` describes a user message's text as `text:N.P.0`; it becomes `text:N.0.0`. `docs/code-map.md`'s note of the cut ("user messages stay `UserText`, cut by `parts`") changes too.

A selection inside a user message replaced by a replayed append is kept or dropped by the existing rule for a part that changes ("A selection while the conversation changes").

### 5. Tests (`testing R1`, `R13`)

- **Unit tests** (`blocks.rs`, `change.rs`): `"one\nline\n\n\ntwo\n\nthree"` is one block holding all of it; 64 KiB of short lines is one block; `""` and `"\n\n"` one block each; `hi` with two attachments is one block holding both rows; attachments with no text are one block; appending `c\n\nd` to `**a**\n\nb` splices the one block. `a_message_splits_at_blank_lines_and_past_4_kib`, `parts`' tests and `user_messages_split_as_before` go.
- **View tests** (`src/agent/view/tests.rs`, the pattern of `f.cx.debug_bounds("bubble")`): the user's case, `"<a line wider than the zone>\n\nok"`, draws one bubble four fifths of the scroller wide, ending at its end, holding all three lines; `"a short line\n\nok"` draws one bubble as wide as `a short line` and its padding, holding `ok` inside it (the inner edge left of both lines); `hi` with a text attachment draws one bubble holding the attachment's row; a 64 KiB message of short lines draws one bubble holding its first 200 lines, `more lines` and the `Show whole message` button, above its attachment row.
- **Unit tests for the trim** (`blocks.rs`): `user_trim` on 200 lines is `Whole`, on 201 `Trimmed` at the 201st line's start with one more line; 300 lines of 100 bytes is trimmed at the last line break before 16 KiB; one 20 KiB line is trimmed at a `char` boundary at or before 16 KiB, in ASCII and in `é`s.
- **View tests for the sheet**: focusing `show-message:N` from the keyboard and pressing enter opens `ZoneSheet::Message`, showing the whole text (`agent-sheet-text`) with the message's size in its description; escape closes it and focus is back on `show-message:N`; a drag in the sheet's text selects there and clears a selection in the chat, and copy gives the selected text; the footer's `Copy` writes the whole text.
- **Perf case** (`tests/perf/agent.rs`, `agent-user-paste`): the fake agent replays a conversation whose user message is 1 MiB of 80-column lines, then a short reply; `--latency-bench` with the trimmed message in view, as `agent-latency-table` does, then the time to open its sheet. `summary.toml` keeps both; it skips without the fake agent. The suite records; a sheet that stalls is a follow-up change.
  - **How the opening is timed.** The first design (`--click @show-message:N`, then a `--wait-for` of the message's last line) can't work: in a run not paced by readiness the step after a click comes a full step interval later, and the dump's entry line already holds the whole message. A first substitute (the quit after the click, delayed past a 250 ms step interval by however long the sheet held the UI thread) understated the stall by one interval and read 0 for any stall under it. What was built times it inside Brindle, as `agent-start` does: `show_message` stamps the press, the first `render` that finds the sheet open schedules a next-frame callback (the typable stamp's pattern), and that callback, which runs once the frame is out, logs `agent sheet opened entry=E ms=M` (`model::opened_line`, a pure function with a unit test) at `RUST_LOG=brindle=debug`. The case takes `M` from three launches' logs with a pure parser (a `--self-test` row) and keeps the median as `sheet_open_ms`. `M` ends when the next frame starts, so it overstates the stall by up to one frame interval. The step interval is 2 s only so the quit comes after the line.
  - **The figure.** After the render-time copies of the text were removed (review M1 and S1: the description worked out when the sheet's items change, `Copy` reading the text in its click, the open message held once as a shared string), `agent-user-paste` read **361 ms** to open a 1 MiB message's sheet (release build under `scripts/with-xvfb`, median of three); the trimmed bubble's frame p50 in the latency run was 24.4 ms against `agent-latency-quiet`'s 23 ms. The stall is the one-item layout of about 13,000 wrapped lines, which no copy removal touches.
  - **The bar.** This design set no number for "slow". A sheet that holds the UI thread for more than 100 ms (the usual limit for an action to feel instant, and six frames) is slow, so 361 ms is, and task 4.1's follow-up is written: `agents-message-sheet-layout` (proposal only), which also notes that `message_speech` copies the whole text on every render of a message's first part while a screen reader is active.
- No e2e case: what the bubble looks like is the view's, which a GPUI test window shows (`testing R13`). The manual list gains nothing.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A user message's bubble | Message, https://ui.shadcn.com/docs/components/message (the person's content as one muted bubble, `w-fit`, at most four fifths of the row) | none: the defect (one message drawn as several bubbles of different widths) is fixed |
| Attachment rows in the bubble | Attachment, https://ui.shadcn.com/docs/components/attachment, inside the Message's content | none: they move from list items of their own into the message's content, under its text |
| `Show whole message` in a trimmed bubble | Button, https://ui.shadcn.com/docs/components/button (`variant="link"`, `size="sm"`), inside the Message's content | none |
| `N more lines` above the button | Marker, https://ui.shadcn.com/docs/ai-elements/radix/chat (a line in the conversation), inside the Message's content | none |
| The whole message's sheet | Sheet, https://ui.shadcn.com/docs/components/sheet (`brindle-ui`'s `Sheet` and `SheetFooter`, as the attachment's and tool call's sheets) | none |
| `Copy` in the sheet's footer | Button, https://ui.shadcn.com/docs/components/button (`variant="outline"`, `size="sm"`), in the `SheetFooter`, as a task's Stop is | none |

## Risks / Trade-offs

- [A 1 MiB paste's sheet lays out the whole text when opened] → only on the user's request, once per opening; the perf case measures it, and a slow opening is a follow-up change. The conversation's own cost is bounded by the trim. Measured: 361 ms on a development machine, so the follow-up `agents-message-sheet-layout` exists (decision 5).
- [A trimmed message hides text a person may want to select in the conversation] → the sheet shows it whole and selectable, and the copy button copies it whole.
- [`agents-chat-selection-across-messages` (open) keys ranges by part] → this change lands first, and that change's design names a user message's one part.
- [Removing `BlockBody::Attached` touches every `match` on `BlockBody`] → the compiler lists each (`types R2`); no `_ =>` arm hides one.

## Migration Plan

Nothing to migrate: no wire, state file or config changes. A replayed or reopened zone draws its user messages the new way.