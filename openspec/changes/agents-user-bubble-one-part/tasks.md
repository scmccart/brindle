# Tasks

Before starting:
- `agents-session-wording` is meant to land first: the agent-zones delta says "the chat" for the list of messages. If it hasn't landed, re-copy the two MODIFIED requirements from `openspec/specs/agent-zones/spec.md` at archive time and keep this change's edits only.
- `agents-chat-selection-across-messages` should not land before this change (design, risks). If it has, re-check its part keys against design decision 4 first.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. The cut and the blocks (pure, `src/agent/model/list/`)

- [ ] 1.1 Add `user_parts` to `blocks.rs` (design decision 1): one part until `BLOCK_LIMIT`, then cut at the next line break past each limit, blank lines kept inside a part, an empty message one empty part; use it in `user_blocks`, and remove `parts` if nothing else calls it. Verify with unit tests: `"one\nline\n\n\ntwo\n\nthree"` is one part holding all of it; a text past 4 KiB cut at the next line break; the prefix property (every prefix's parts but its last are the whole text's) over a text with blank lines and multi-byte characters; `""` and `"\n\n"` one part each. Replace `a_message_splits_at_blank_lines_and_past_4_kib`.
- [ ] 1.2 Move a user message's attachments into its last text block (decision 2): `BlockBody::UserText { text, attached: Vec<AttachedRow> }`, `BlockBody::Attached` removed, and every `match` on `BlockBody` updated with no `_ =>` arm (`selection.rs`, `points.rs`, `dump.rs`, `attach.rs`, `harness.rs`, the view). Verify with unit tests: `hi` with two attachments is one block holding both rows; attachments with no text are one block; a message past 4 KiB carries its rows on its last part only; `each_entry_is_drawn_as_its_blocks` updated (`user("a\n\nb")` one block).
- [ ] 1.3 Check the append path in `change.rs` with the new cut: replace `user_messages_split_as_before` with a test that `**a**\n\nb` is one plain part, appending `c\n\nd` splices that one part, and a message past 4 KiB gains parts by appending. Verify the test passes and `cargo test -p brindle agent::model` passes.

## 2. The bubble (`brindle-ui`)

- [ ] 2.1 In `ui/src/components/message.rs` (Message, https://ui.shadcn.com/docs/components/message), give a person's part that isn't `BubblePart::Whole` `w(relative(0.8))` instead of `max_w(relative(0.8))` (decision 3), and update the module doc's note on parts. Verify with component tests in a GPUI test window beside `the_person_fits_the_text`: a person's message in two parts (a paragraph wider than the row, then `ok`) has both parts 480 pixels wide in a 600-pixel row, at the same edges; a whole one still fits `ok`.
- [ ] 2.2 List the constraint in `ui/README.md` (a person's message in parts is four fifths of the row in every part, because gpui's `list` lays out each item alone, `design R4`), and correct the `Message` and `Bubble` entry's note on parts. Verify by reading both against the component.

## 3. The chat (shell, `src/agent/view.rs`)

- [ ] 3.1 Draw a user block's text and then its attachment rows inside one `Message` bubble (Message, https://ui.shadcn.com/docs/components/message, holding Attachment rows, https://ui.shadcn.com/docs/components/attachment), keeping each row's hit name `attachment:N:I`, its focus for the sheet (G15) and its opening. Verify with view tests in `src/agent/view/tests.rs`: `hi` with a text attachment draws one `bubble` holding the attachment's row; opening the attachment from its row and closing the sheet gives focus back to the row.
- [ ] 3.2 Add the view test for the reported edge: the user message `"<a line wider than the zone>\n\nshort"` draws one `bubble` (`f.cx.debug_bounds("bubble")`), four fifths of the message scroller's width and ending at its end, holding both lines; and a 6 KiB message's bubbles share their left and right edges. Verify both pass.
- [ ] 3.3 Check the names that carry a user part (decision 4): the dump's `agent-part E-P` selectors, `text:N.P.0`, and the selection keys. Verify the existing selection and dump tests pass with a short user message as part 0, and that no e2e case names a user part past `.0` (`grep -rn 'text:' tests/e2e/cases`).

## 4. Docs and integration

- [ ] 4.1 Update `docs/code-map.md`'s note of how a user message is cut and drawn (one part until 4 KiB, attachments in the bubble). Verify by reading it against the code.
- [ ] 4.2 Run `cargo test --workspace`, `cargo test -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify all pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-zones and ui-components deltas into the main specs.
