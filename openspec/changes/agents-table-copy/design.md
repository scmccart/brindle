## Context

- `Response` (`ui/src/components/response.rs`) draws `RichBlock`s. A code block's copy button is always drawn, is pointer-only, and gives its text to the owner (`on_copy_code`); the component never writes the clipboard.
- `src/agent/markdown.rs` turns a message into `Part`s, one per top-level block. A top-level table of more than 50 body rows becomes several parts, each a `Table` with a `Piece`, so no single drawn table holds all the rows.
- `Table`'s cells are `Inline`s with style runs, links, and citation chips. The chips aren't in the agent's text.
- A table wider than 32 columns is drawn as a code block of its source, which has its own copy button.
- GPUI 0.3.0's `ClipboardEntry` is `String`, `Image`, or `ExternalPaths`. It has no HTML flavour: X11's `text/html` atom is commented out in its source, and its Windows code registers no `HTML Format`.

## Goals / Non-Goals

**Goals:**
- One press gives the whole table, ready to paste as Markdown or as HTML source.
- Nothing an agent writes in a cell can become live markup in the HTML.

**Non-Goals:**
- Pasting a formatted table into a word processor (question 1).
- CSV, TSV, or downloading a file.
- Tables in plans, questions, and tool output, and the terminal's text.

## Decisions

### 1. The table's place comes from the walk

`Part` gains `tables: Vec<Range<usize>>`: for each table drawn as a grid in the part, in document order, its range in the message's source. A split table's parts each hold the whole table's range. The walk that decides what is drawn as a grid records it, so there is no second count to disagree about nesting or width. The response names a table by block and index, and `part.tables[index]` is its source.

### 2. Two pure functions over the source

A new whole pure module, `src/agent/table_copy.rs` (in `PURE_MODULES` and `fcis`'s table):

- `table_markdown(source, range) -> Option<String>`
- `table_html(source, range) -> Option<String>`

Both parse the source with the walk's own options and read the one table at `range`, so quote markers and list indentation around the rows fall away. `None` is a range that holds no table, which leaves the clipboard alone.

**Markdown:** each cell is its source slice, trimmed, so emphasis, links, and `\|` stay as written. Rows are `| a | b |`, short rows padded to the header's width, and the delimiter row is rebuilt from the alignments (`---`, `:---`, `:---:`, `---:`).

**HTML:**

```html
<table>
<thead>
<tr><th>Page</th><th>Load</th></tr>
</thead>
<tbody>
<tr><td>Home</td><td><code>310 ms</code></td></tr>
</tbody>
</table>
```

One row per line. Tags are a closed enum, so no other can be written. Text escapes `&`, `<`, and `>`, and `"` too in `href`. Raw HTML in a cell is text, except a bare `<br>`, `<br/>`, or `<br />`, the usual way to break a line in a table cell. A link keeps its target only for `http`, `https`, and `mailto`. An image is its alternative text. Alignment is dropped, since plain HTML has only `style` or the obsolete `align` for it. Citation chips are in neither form.

They run on a press, on the UI thread, over one message's text already in memory, and never in `render`.

*Alternative: build both from `RichBlock`.* The rows of a long table are spread over parts, the chips are mixed in, and the Markdown would lose what the runs don't keep.

### 3. The component

`Response::on_copy_table(Fn(TableCopy, &mut Window, &mut App))` with `TableCopy { block, index, format: TableFormat::{Markdown, Html} }`. With it set, `Piece::Whole` and `Piece::First` draw a header row inside the frame, above the head, with two ghost `Button`s at its end, wrapping when the table is narrow. Middle and last pieces draw none. The buttons follow the code block's: always drawn, pointer-only, focus and selection left alone. `ResponseTarget` gains `CopyTable { block, index, format }`.

The labels aren't selectable text, so a selection across the table copies what it does today.

### 4. The keyboard

The code block's button is pointer-only and has `copy_last_code_block` for the keyboard. The table has the same: `copy_last_table_markdown` and `copy_last_table_html`, listed in an agent zone, no default key, thoughts not counted.

### 5. The clipboard

Both forms are written with `ClipboardItem::new_string`: `UTF8_STRING`/`text/plain` on Linux (X11 and Wayland), `CF_UNICODETEXT` on Windows. Pasting HTML into an editor gives the source. No platform code is added.

### 6. Layers and failures

`table_copy` and `Part.tables` are pure; `Response` is in `ui`; the view looks up the source, calls, and writes the clipboard. No failure is expected. A table still streaming is copied as far as it has come. Nothing is stored, so restarts and upgrades don't matter.

The pointer hook gains `copy-table-md:N.P.K` and `copy-table-html:N.P.K`, numbered as `copy-code` is.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Table grid | AI Elements Response, https://ui.shadcn.com/docs/ai-elements/response | none new |
| Header above the grid | AI Elements Code Block's header, https://ui.shadcn.com/docs/ai-elements/code-block | Brindle addition: a header on a table. The user approved it in the mockup of 2026-12-22 |
| The two buttons | Button, `ghost`, small, https://ui.shadcn.com/docs/components/button | Brindle addition: text labels where Code Block has an icon, since two formats need telling apart. Approved in the same mockup |

Response renders through Streamdown, which has table controls of its own. They weren't checked while planning; task 3.1 compares them and brings any difference beyond the approved mockup to the user.

## Risks / Trade-offs

- [A header on every table, even a two-row one] → the user asked for the buttons to be there, and the mockup shows them so.
- [The first piece of a long table is taller by the header] → the list measures items; a window test covers the split table.
- [Streaming adds rows, so a part's ranges change] → the ranges belong to the rendered part and are replaced with it.

## Migration Plan

One PR, independent of the other changes. Nothing to migrate.

## Questions for the user (answered)

**The recommendations were taken without asking (2026-12-22):** (a) in both. For 1, the user's words were "plain HTML (just 'HTML' in the label)".

1. **What should "Copy HTML" put on the clipboard?**
   - a. The HTML source as plain text (recommended: it is what you asked for as "plain HTML", it pastes the same everywhere, and it needs no platform code).
   - b. The source, plus a rich HTML flavour, so a word processor or a mail pastes a real table. GPUI can't write one, so this needs a clipboard seam of our own for X11, Wayland, and Windows, and a paste into some editors would change. It would be a change of its own.
2. **Should the keyboard have it too?**
   - a. Two palette commands for the last table, as Copy Last Code Block has (recommended).
   - b. Buttons only.

The specs follow (a) in each.
