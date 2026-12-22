# Tasks

Before starting:
- Independent of the other changes. `agents-sent-files` also edits `src/agent/view.rs` and `src/pointer_hook.rs`: merge main before pushing.
- Never run `cargo fmt`.

## 1. Pure code

- [x] 1.1 Add `Part.tables`, recorded by the walk (`src/agent/markdown.rs`, decision 1). Verify with unit tests: two tables, one in a quote, one in a list, one past `MAX_COLUMNS` (not recorded), a 1,000-row table whose parts all hold its one start, a growing table's parts staying equal, and streaming in chunks giving what a whole render gives.
- [x] 1.2 Add `markdown::table_at` and `src/agent/table_copy.rs` with `table_markdown` (decision 2), and add the module to `PURE_MODULES` and `fcis`'s table. Verify with unit tests: alignments, `\|`, emphasis and links kept, short rows padded, a quoted table without `>`, 1,000 rows, a start with no table giving `None`, and the output parsing back to the same cells.
- [x] 1.3 Add `table_html`. Verify with unit tests: the exact text of a small table, `<script>`, `&`, and quotes escaped, each `<br>` form, `http`, `https`, and `mailto` links kept, `javascript:`, `file:`, and relative ones as text, an image, no alignment, and no attribute but `href`, and a corpus of hostile cells whose output holds no element outside the listed ones.
- [x] 1.4 Add `last_table` to the block list beside `last_code_block`. Verify with unit tests: the last table of the latest message that has one, thoughts not counted, and none.

## 2. Actions

- [x] 2.1 Add `copy_last_table_markdown` and `copy_last_table_html` (`src/actions.rs`, decision 4) and their handlers. Verify with the actions table's tests and a window test that each fills the clipboard, and leaves it alone with no table.

## 3. Component

- [x] 3.1 Compare the header with Streamdown's own table controls (done in design.md's Design system section) and note the result and gap G38 in `ui/README.md`; ask the user only about a difference the mockup didn't settle.
- [x] 3.2 Add `TableFormat`, `TableCopy`, `Response::on_copy_table`, and `ResponseTarget::CopyTable`, drawing the header with two ghost `Button`s (decision 3). Verify with GPUI tests in `ui`: each press reports its table and format, only whole and first pieces have the header, no owner draws none, focus stays, and both labels show whole at 160 px.
- [x] 3.3 Add tables with the buttons to the gallery's response page, wide and narrow, and document them in `ui/README.md`.

## 4. View

- [x] 4.1 Wire `on_copy_table` for messages and thoughts in `src/agent/view.rs`, and add the two pointer targets (`src/pointer_hook.rs`). Verify with view window tests: each button's clipboard text, the second of two tables, a split table copied whole, and a selection across a table unchanged by the header.

## 5. Docs and checks

- [x] 5.1 Update `README.md` (copying, and the two commands), `docs/code-map.md`, and `docs/reference/debug-hooks.md` (the targets).
- [x] 5.2 Run `cargo test --workspace` and clippy as CI does. No new e2e case: GPUI window tests read the clipboard.
- [ ] 5.3 Manual, by the user, on Linux and on Windows: copy a table each way and paste it into another application.
