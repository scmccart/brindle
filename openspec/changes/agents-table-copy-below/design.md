## Context

`agents-table-copy` put the two buttons in a header row inside the table's frame, above the head, on the first piece of a long table. The mockup the user approved then showed that row. Seen in use, the row reads as the table's own header row. This change moves the buttons below the frame, as the user's new mockup shows.

## Decisions

### 1. The buttons go below the frame, on the table's last piece

`Response` draws a table as its framed grid and, when the owner takes table copies and the piece is `Whole` or `Last` (`Piece::edges().bottom`), a row of the two buttons under the frame, in one column with it. Nothing about the frame changes: with no owner, or on a `First` or `Middle` piece, the table is drawn as before and no wrapper is added.

A long table's parts are drawn one under another with no gap, so the last part's frame closes the table and the buttons follow it. A table that is still streaming is `Whole` until it passes 50 rows, then `First` and `Last`, and each time a run fills, the old last piece becomes a middle one and the new last piece holds the buttons: they stay below the last row drawn.

### 2. Numbering and the copy follow the last piece

- The owner's `index` is a table's place among the block's tables, every piece counted (a part of a split table is its own block holding one piece, so its index is 0). That is unchanged, so the view's click handler, which asks for `part.tables[index]` of the part the button is in, now asks the last part. Every part of a split table holds the whole table's start (`agents-table-copy`, decision 1), so the last part names the whole table and the copy is the whole table.
- `markdown::table_count` counts the tables that carry the buttons, and `PartPlace.tables` counts them in a group's earlier parts for the pointer targets' `K`. It counted `edges().head` (whole tables and first pieces) and now counts `edges().bottom` (whole tables and last pieces). A split table's pieces all add 0 before the last, so its button is `copy-table-md:N.P.0` with P the group, as before; a table that follows it in a list's run is counted the same way it was.

### 3. The buttons' look: inside `Response`

The look is small muted text, no background or border, brighter under the pointer, with no padding at the left so the text lines up with the frame's edge. `Button` has no variant for it: `ghost` draws an `accent` background under the pointer and in the foreground colour, `link` is the primary colour with an underline under the pointer, and both carry the size's side padding. A `Button` option would be a new Brindle addition on a shadcn component, so the look is kept inside `Response`, as part of gap G38, which the approval covers: a private element in `response.rs` drawn as a button node (role button, named by its label), muted foreground, the foreground colour under the pointer, no focus, pointer-only as a code block's copy button is, and the same hit target names. `ui/README.md`'s G38 says so.

`SEMANTICS_COMPOSED` in `tests/architecture.rs` listed `response.rs` as having only composed `Button` controls. It now sets semantics itself, so its entry goes and `ui_components_set_semantics` checks it like the others.

### 4. Spacing

The row sits one `gap-1` (4 px) under the frame, in a column that is one item of the response's `gap-2` flow. What follows a table is as far from the row as it was from the frame, so a table with buttons is taller by the row and its gap, and a table without an owner is unchanged. The conversation's list measures its items from what they draw, so a taller last part needs no other change. The part gap rules (`part_gap`) are unchanged: a later part of a table has none, and the row belongs to the last part.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Table grid | AI Elements Response, https://ui.shadcn.com/docs/ai-elements/response | none new |
| The two buttons below the grid | Button, `ghost` and `link`, https://ui.shadcn.com/docs/components/button | Brindle addition (gap G38, as approved by the user in the mockup above): muted text with no background, brighter under the pointer, set at the table's edge and below it. Neither variant gives this look, so it is drawn in `Response`, not as a new `Button` option |

## Risks / Trade-offs

- [The row is not a `Button`, so a change to `Button` doesn't reach it] → it is two labels with a click; the semantics and the activation come from the same helpers `Button` uses.
- [The last part is taller by the row while streaming] → the list measures items by what they draw; window tests cover a split table and a streaming one.
- [A table at the end of a message leaves the row as the last thing in the bubble] → the bubble's bottom padding is the message's, as under a code block's footer.

## Migration Plan

One PR. Nothing to migrate: no wire, config, or state change.
