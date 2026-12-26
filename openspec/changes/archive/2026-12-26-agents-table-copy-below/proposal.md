## Why

A table's two copy buttons sit in a header row above its head, inside its frame. The user finds that the row looks like it takes over the table's header row. The buttons belong beside the table, not in it.

## What Changes

- No row above a table's head: the frame holds only the table.
- The two buttons, `Copy Markdown` and `Copy HTML`, sit below the frame, outside it, their text lined up with the table's left edge. They are small, muted text with no background or border, and the text is brighter under the pointer. They are always shown.
- A long table drawn in parts shows them once, below its last part. While a table streams, they stay below the last row drawn.
- Unchanged: what is copied, the labels, the two palette commands, focus and selection behaviour, the pointer targets `copy-table-md:N.P.K` and `copy-table-html:N.P.K`, and which tables get buttons (nested ones in quotes and lists included).

The user approved this mockup:

```
┌──────────────┬────────┐
│ name         │ size   │
├──────────────┼────────┤
│ main.rs      │ 12 KB  │
│ config.rs    │ 48 KB  │
└──────────────┴────────┘
Copy Markdown  Copy HTML
```

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones` (`openspec/specs/agent-zones/spec.md`): where a table's buttons sit, and that a long table shows them once at its end.
- `ui-components` (`openspec/specs/ui-components/spec.md`): a response's table copy buttons sit below the table.

## Impact

- `ui/src/components/response.rs`, its gallery page, and `ui/README.md` (gap G38's wording).
- `src/agent/markdown.rs` (`table_count` counts the pieces that carry the buttons, so `PartPlace.tables` and the pointer targets' `K` follow), and the view's tests.
- `docs/code-map.md`.
- No wire, config, or state-file change, no new dependency, and no change to the pointer targets' names or the clipboard's text.
