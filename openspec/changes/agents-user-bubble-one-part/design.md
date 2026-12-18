# Design

## Context

See `proposal.md` for why. How a user message is drawn today:

- **The cut.** `src/agent/model/list/blocks.rs`'s `parts(text, from)` cuts a user message's text into byte ranges: a part ends at a blank line, or, once it is past `BLOCK_LIMIT` (4 KiB), at the next line break; the line breaks between parts belong to none. `parts` has one caller, `user_blocks`, which makes a `Block { part, start, last, body: BlockBody::UserText { text } }` per range. `blocks_of` adds a `BlockBody::Attached { index, attachment, state }` block per attachment after the text's, and the last of them ends the bubble. `change.rs` appends to a user message by re-cutting from its last part (`user_blocks(id, text, last.part, last.start)`), so text appended changes only the last part and adds new ones. The tests `a_message_splits_at_blank_lines_and_past_4_kib` and `user_messages_split_as_before` pin it. The cut at blank lines is `agents-markdown`'s decision 8, made for an agent message's streaming relayout and carried to user messages as "step 1's plain parts".
- **The drawing.** `src/agent/view.rs` draws each block as its own `MessageScroller` item: `Message::new(…).part(bubble_part(block.part, block.last))` holding a `SelectableText`, or the attachment's row. `ui/src/components/message.rs`'s `Message` puts the person's content in a column `max_w(relative(0.8)).items_end()` at the row's end, and `Bubble` pads and rounds only the outer edges of a part (`BubblePart::{Whole, First, Middle, Last}`).
- **The flaw.** Each item's column shrinks to its own text, so a wrapped paragraph is four fifths of the row wide and the short line after the blank line is as wide as its text; both end at the row's end, so their start edges differ. The bubble's outline steps in at the blank line, and the wide part's bottom corner is square (only `Last` rounds its bottom). An attachment's row is a part of its own and steps the same way. `ui-components`' "Messages" already says "A message drawn in parts SHALL give every part the same width and start", and the module doc says it for the ghost bubble only: the muted bubble breaks the spec and its reference.

An agent message is unaffected: its ghost bubble fills the row, so its parts line up, and it keeps its cut at blank lines (it streams, and its Markdown blocks are rendered per part).

## Goals / Non-Goals

**Goals:**

- A user message of up to 4 KiB, with any blank lines and any attachments, is one bubble with straight edges.
- A user message past 4 KiB keeps being cut, and its parts line up exactly.
- Appending to a user message (a replayed `user_message_chunk`) still re-cuts only its last part.

**Non-Goals:**

- Measuring a split message's widest line to size its parts: it would shape text in the model or lay out twice.
- Changing how an agent message, a thought or a tool call is cut or drawn.
- Changing what a selection, a copy or the Rewind and Fork points do, beyond the part numbers they name.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| The user cut: one part until 4 KiB, then at a line break past each 4 KiB | pure (`fcis R1`) | `brindle`, `src/agent/model/list/blocks.rs` (`user_parts`, beside the agent's `parts`) |
| A user message's blocks: the attachments in the last text block | GPUI-free model | `src/agent/model/list/blocks.rs` (`user_blocks`, `blocks_of`), `src/agent/model/list/change.rs` |
| `BlockBody::UserText` gaining its attachment rows; `BlockBody::Attached` going | GPUI-free model (`types R1`, `R2`) | `src/agent/model/list/blocks.rs` and every `match` on `BlockBody` (`selection.rs`, `points.rs`, `dump.rs`, `attach.rs`, the harnesses) |
| One bubble holding the text and the attachment rows | shell (entity) | `src/agent/view.rs` |
| A person's part that isn't whole takes four fifths of the row | component | `brindle-ui`, `ui/src/components/message.rs` |

No crate reference changes; no module changes band (`ports R15`).

## Decisions

### 1. A user message is cut only past 4 KiB (D2.1; `fcis R1`, `R8`)

The user cut stops treating a blank line as a cut point: a part ends only once it is past `BLOCK_LIMIT`, at the next line break, and that line break belongs to no part, as today. A message of up to 4 KiB is one part whatever it holds, and `SelectableText` draws its blank lines as blank lines. The cut keeps its property that a cut point depends only on the text before it, so `change.rs`'s append path is unchanged: appending re-cuts from the last part's start, and a message that grows past 4 KiB gains a part.

The user cut becomes its own function, `user_parts`, and `parts` (the blank-line cut) stays for nothing else, or goes if no caller remains (`types R12`: no function kept for a future use). The leading line breaks a part skips today are kept inside the one part (the text is drawn as sent), except that an empty message stays one empty part.

Considered and not taken: keeping the cut at blank lines and drawing the parts at one width (decision 3 alone). A short prompt would still be several items, and the blank line would still be a gap between two items rather than a line of the text.

### 2. Attachments go in the bubble (D2.2; `types R1`)

`BlockBody::UserText` gains `attached: Vec<AttachedRow>` (`AttachedRow { index, attachment, state }`, what `BlockBody::Attached` holds today), set on the message's last text block and empty on the others. `BlockBody::Attached` goes, and every `match` on `BlockBody` loses the arm, which the compiler lists (`types R2`). The view draws the text, then each attachment's row under it, inside the one `Message`'s bubble, with the row's focus and its sheet (gap G15) as today; an attachment's hit name `attachment:N:I` and its opening are unchanged.

A message with attachments and no text has one block, holding the rows. The waiting or held prompt's row still says how many attachments a prompt has; nothing about sending changes.

Considered and not taken: keeping attachments as parts of their own at the fixed width of decision 3. A text-and-image message would still be several items and a fixed-width bubble around a one-word prompt.

### 3. A split message's parts are all four fifths of the row (D2.1; `design R4`)

In `Message`, a person's part that isn't `BubblePart::Whole` takes `w(relative(0.8))` instead of `max_w(relative(0.8))`; a `Whole` one keeps shrinking to its text. So every part of a message past 4 KiB starts and ends at the same edges. Such a message nearly always wraps to four fifths already; the change makes it exact.

This is a constraint, not a gap: gpui's `list` lays out each item alone, so the parts of one bubble can't share a measured width, and four fifths is the least deviation (it is the bubble's own maximum). It goes in `ui/README.md`'s constraints with that reason (`design R4`). Considered and not taken: measuring each part's widest line to set a shared minimum width, which needs text shaping in the model or a second layout pass, risks a frame of the old width, and puts the work on the UI thread (`process R13`).

### 4. The part numbers a user message's names carry

A user message under 4 KiB had a part per paragraph and per attachment; it now has one. What names a part changes with it, and nothing else:

- the selection's keys (`PartItem { entry, part, index }`) and the selectable-text names `text:N.P.0`: a short user message's paragraphs are all `text:N.0.0`;
- the dump's `agent-part E-P` debug selectors (`src/agent/view.rs`);
- `--- block` lines for a user message.

No e2e case names a user message's part beyond `.0` (`tests/e2e/cases/` was searched: `agent-select-copy` selects across an agent message's parts). `docs/reference/debug-hooks.md` describes a user message's text as `text:N.P.0` and needs no edit; `docs/code-map.md`'s note of the cut does.

A selection made before a re-cut can't survive it: a message is cut once, when it arrives or is appended to, and a selection inside its last part is kept or dropped by the existing rule for a part that changes ("A selection while the conversation changes").

### 5. Tests (`testing R1`, `R13`)

- **Unit tests** (`blocks.rs`): a message with blank lines is one part, its blank lines kept; past 4 KiB it is cut at the next line break, and every prefix's parts but its last are the whole text's (the existing prefix property, kept); an empty message is one empty part; a message with two attachments is one block holding both rows, and one with attachments and no text is one block. `a_message_splits_at_blank_lines_and_past_4_kib` and `user_messages_split_as_before` are replaced by "a user message is one part until 4 KiB" and "appending to a user message re-cuts only its last part".
- **Component tests** (`ui/src/components/message.rs`, a GPUI test window, beside `the_person_fits_the_text`): a person's message in two parts, the first a word and the second wider than the row, draws both parts with equal left and right edges at four fifths of the row; a whole one still fits its text.
- **View test** (`src/agent/view/tests.rs`, the pattern of `f.cx.debug_bounds("bubble")`): the user message `"<a line wider than the zone>\n\nshort"` draws one bubble, four fifths of the row wide, ending at the row's end, holding both lines; `hi` with a text attachment draws one bubble holding the attachment's row.
- No e2e case: what the bubble looks like is the view's, which a GPUI test window shows (`testing R13`). The manual list gains nothing.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A user message's bubble | Message, https://ui.shadcn.com/docs/components/message (the person's content as one muted bubble, `w-fit`, at most four fifths of the row) | none: the defect (parts of different widths) is fixed |
| A user message past 4 KiB | Message, https://ui.shadcn.com/docs/components/message | **constraint**: drawn in parts that are each four fifths of the row wide rather than `w-fit`, because gpui's `list` lays out each item alone, so the parts can't share a measured width (`ui/README.md`, constraints) |
| Attachment rows in the bubble | Attachment, https://ui.shadcn.com/docs/components/attachment, inside the Message's content | none: they move from list items of their own into the message's content, under its text |

## Risks / Trade-offs

- [A user message just under 4 KiB is one item, re-laid out whole when it is appended to] → appending to a user message happens only in a replay of `user_message_chunk`s, and 4 KiB of plain text is cheap to lay out; the agent's streamed messages keep their cut.
- [`agents-chat-selection-across-messages` (open) keys ranges by part] → this change lands first, and that change's design names a short user message's one part.
- [A message just over 4 KiB draws a fixed-width last part around a short tail] → the parts line up, which is the point; the tail's bubble is wider than its text.
- [Removing `BlockBody::Attached` touches every `match` on `BlockBody`] → the compiler lists each (`types R2`); no `_ =>` arm hides one.

## Migration Plan

Nothing to migrate: no wire, state file or config changes. A replayed or reopened zone cuts its user messages the new way.
