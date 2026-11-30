# Design

## Context

See proposal.md for why. The code as it is at `ba18a14` (after `agents-commands`, PR #151), which this design was checked against; the review's line numbers in `e.md` are from `5f335dc`, and the ones below are today's:

- **One item per top-level block.** `markdown::render` (`src/agent/markdown.rs:54`) walks pulldown-cmark's events and makes one `Part { range, block: Arc<RichBlock> }` per top-level block: `Walk::emit` (`:619-629`) pushes a part when no container frame is open. A list opens a `Frame::List` (`:366-373`) and each item a `Frame::Item` (`:374-381`); a table is a `Leaf::Table` whose rows `TagEnd::TableRow` collects (`:382-392`, `:460-465`). Tables are bounded in columns (`MAX_COLUMNS`, 32) only; lists, in nesting (`MAX_DEPTH`) only, not in items. `blocks_of` (`src/agent/model.rs:359-373`) makes one `BlockBody::AgentPart { block }` per part, and `AgentView`'s list draws one item per block. `Response`'s `Draw::list` and `Draw::table` (`ui/src/components/response.rs:557-641`) build the whole list or table as one element tree.
- **What gpui does with it.** gpui 0.2.2's `ListState::layout_items` (`elements/list.rs:604-660`) renders and lays out every item in view on every frame (`if visible_height < available_height || size.is_none()`, line 642), using an item's cached size only off screen. So a 1,000-row, 4-column table in view is about 5,000 divs and 4,000 `StyledText`s rebuilt and laid out per frame: per absorb, per motion tick (10 a second while the working row shows) and per hover redraw. `agents-markdown` decision 5's "the list lays out only the changed tail" holds for measurement of off-screen items only.
- **Table columns.** `Draw::table` lays its cells out with `grid_cols(n)`, which gpui turns into `repeat(n, minmax(0, 1fr))` (`gpui-0.2.2/src/taffy.rs:308-312`): equal columns, whatever the cells hold. It draws a line under the header and every body row but the last (`ruled = row < last_row`), and one rounded border round the grid.
- **Code's shown text.** `CodeBlock::render` (`ui/src/components/code_block.rs:94-97`) calls `shown_code` (`:41-46`), which copies the whole code into a new `SharedString` on every render when it ends in a line break, which a fence's code always does. `Code` (`response.rs:111-114`) has public `label` and `text` fields, built as literals in `markdown.rs` (`:386`, `:597`), `src/agent/view.rs` (`:1008`, `:1016`, a tool output's run and a raw value) and the gallery.
- **The dump.** `ChatModel::part_lines` (`model.rs:3177-3192`) prints one `--- block entry=N part=K` line per rendered part, `K` the part's index, its text `markdown::shown_text` (`markdown.rs:725`), then one `--- link` line per `markdown::block_links` (`:773`), which for a table reads the head's cells and then the rows'. `last_code_block` (`model.rs:2995`) returns `Option<&str>` through `markdown::last_code` (`:808`).
- **Where a growing message's splice is computed.** Today `ChatModel::update_entry` (`model.rs:1829-1894`) renders a grown agent message again, keeps the cached parts equal to the fresh ones from the start, and splices the blocks from the first that differs. `agents-absorb-cost` (remediation change 7) moves that into `ChatModel::draw`, run once per drained update, with the same comparison (its decision 4). `agents-module-structure` (change 5) moves `blocks_of`, `render_entry` and `last_code_block` into `src/agent/model/blocks.rs` and `part_lines` into `src/agent/model/dump.rs` (its module table).

**Refreshed at implementation, flagged (task 1.1, on `448a2d1a`, after #160–#172).** Changes 5 and 7 have landed, so the sites are where their modules put them; the lines above are `ba18a14`'s. On `448a2d1a`:

- `src/agent/markdown.rs`: `Part` :47, `render` :55, `Walk` :171, `Tag::List`/`Frame::List` :387, `Tag::Item`/`Frame::Item` :394, `Tag::Table`/`Leaf::Table` :399-405, `TagEnd::TableRow` :475, `close_leaf` :604 (code built :613), `close_frame` :620, `emit` :636, `kind_word` :705, `shown_text` :741, `blocks_text` :776, `block_links` :789, `last_code` :824; the wide table's code :401.
- `src/agent/model/blocks.rs`: `BlockBody::AgentPart` :35, `blocks_of` :212 (the part's block :246), `render_entry` :289 (which renders thoughts too), `last_code_block` :638, `the_last_code_block` :1103. `src/agent/model/dump.rs`: `part_lines` :260.
- The splice: `ChatModel::draw` (`src/agent/model/change.rs:510`, change 7's), which renders a marked message once and splices from the first part that differs; `update_entry` is gone. The tool text items' render is `change.rs:643` (`markdown::render`).
- `src/agent/tool.rs`: `DetailPart` :214. **#168 (`agents-zone-review-fixes`) added two more parts that build a `Code` in the view on every render:** `Title { label, text }` (a title of several lines) and `Report { item, text }` (a review's text), beside `Output { item, head, text }` :229 and `Raw { which, text }` :233. Decision 7 covers all four.
- `src/agent/view.rs`: `item_padding` :120, `copy_last_code` (the `copy_last_code_block` handler) :1034, `detail_element` :1290 (the four `Code` literals :1316-1335), `block_element` :1355 (the `pt_3` gap :1384, the `AgentPart` arm :1392), and a fifth `Code` literal, an attached text's row (:1538, `Code { text: text.clone().into() }` from `AttachedState::Text { text: String }`), which copies the shown text into a new string on every render while the row is open. It is outside this change's scope and kept as it was, now through `Code::new`; flagged as a follow-up.
- `ui/src/components/response.rs`: `Code` :111, `Table` :129, `Draw` :497 (its code arm :529), `Draw::list` :557, `Draw::table` :609. `ui/src/components/code_block.rs`: `shown_code` :41, `CodeBlock::render` :94.
- `tests/perf/agent.rs`: `agent-latency-quiet` :878 (`latency_args` :835, `agent_latency` :850), registered in `tests/perf/main.rs:109`. Change 7 merged, so decision 8's fallback doesn't apply.

## Goals / Non-Goals

**Goals:**
- Show, with numbers, whether a long table or list in view costs a shell beside it key-echo latency, before changing anything.
- If it does: a long top-level table or list costs, per frame, about as much as 50 rows or items of it, and still reads, dumps and copies as one block.
- A code block's shown text computed once, when it is built.

**Non-Goals:**
- Splitting code fences, thoughts, quotes, nested lists or tool text items (Open Questions 1 and 2).
- Caching rendered elements between frames. gpui 0.2.2 has no view cache, and the list's own item cache is per item; making each item small is what is in reach.
- Anything in the absorb path, its lock or its pacing (`agents-absorb-cost`).

## Layers

| Part | Layer | Crate |
| --- | --- | --- |
| `TABLE_ROWS`, `LIST_ITEMS`, continuation parts, `Part::continues`; code built through `Code::new` | pure module | `brindle` (`src/agent/markdown.rs`) |
| `BlockBody::AgentPart { continues }`; `last_code_block` | GPUI-free model | `brindle` (`src/agent/model/blocks.rs` after change 5) |
| `part_lines` grouping continuation parts | GPUI-free model | `brindle` (`src/agent/model/dump.rs` after change 5) |
| `DetailPart::Output` and `DetailPart::Raw` carrying a built `Code` | pure module | `brindle` (`src/agent/tool.rs`) |
| `Piece`, `Table::with_piece`/`piece`; `Code::new`/`label`/`shown`/`copy_text` | component data | `brindle-ui` (`components/response.rs`) |
| drawing a table piece; `CodeBlock::render` reading `Code::shown` | component | `brindle-ui` (`components/response.rs`, `code_block.rs`) |
| a continued part's spacing | view | `brindle` (`src/agent/view.rs`) |
| `agent-latency-table` | perf harness | `tests/perf/` |
| `agent-markdown-long-table` | e2e case | `tests/e2e/cases/agent.rs` |

Every decision is in the pure renderer or the GPUI-free model; the components take plain values (`Piece`, `Code`) and know nothing of Markdown or agents (`ports R2`). No crate reference changes (`ports R1`, `R3`).

## Decisions

### 1. Measure first; split only if the numbers show the cost (E-5 is plausible; `testing R10`, `R14`)

E-5's structure is confirmed by reading (one item per top-level block, gpui laying out every item in view each frame); its cost is estimated. So the change measures it before any product change:

- **`agent-latency-table`** (`tests/perf/agent.rs`, a `Measured::Latency`, no new report table): a tab of the perf suite's `Shell` with the agent profile `Fake` split beside it (`--action split_agent_right`), the agent's reply ending with a 1,000-row, 4-column table and a 1,000-item numbered list, in view, and the turn held running (the agent's `end_turn` waits on a `wait-file` gate the case opens only after the bench), so the working row's motion redraws the window ten times a second while the bench types; focus back in the shell (`--action focus_zone_left`), then `--latency-bench N`. That is E-5's per-frame cost as a user beside it feels it.
- **The baseline** is `agent-latency-quiet`, which `agents-absorb-cost` adds (its decision 9): the same layout beside an idle agent zone with a short reply, its turn ended. This change lands after that one (decision 8).
- **The criterion.** Both cases are run three times each on `main` before the change. The fault is shown when `agent-latency-table`'s p50 and p90 are both above `agent-latency-quiet`'s by more than the spread (largest minus smallest) of the three quiet runs' p50 and p90.
- **If it is shown,** decisions 2–6 are made and both cases are run again after them; the numbers before and after go in the as-built notes.
- **If it isn't,** the split (decisions 2–6) is not made. `agent-latency-table` stays in the suite as the pin, the as-built notes record the numbers and that the cost wasn't measurable at 1,000 rows on that machine, and the change is closed with decision 7 alone (which doesn't depend on the measurement). The spec deltas leave with the split: they are archived only if the split is made.

This replaces what the text had when E-5 was part of `agents-absorb-cost`, where the split was made even if the case showed nothing, on the grounds that it bounds a cost that grows with the table. The remediation rule for a plausible finding is that the fix waits on the fault being shown.

*Rejected:* a unit test as the showing. What E-5 claims is time per frame in gpui's layout, which only a run with a window shows; a test counting elements per item would show the structure, which is already confirmed by reading.

### 2. Long tables and lists in continuation parts (`types R1`, `R7`)

`a_long_table_renders_as_parts_of_fifty_rows` fails first on today's one part.

**In `markdown::render`.** `TABLE_ROWS = 50` and `LIST_ITEMS = 50`, like `tool::DETAIL_LINES`. When a top-level table closes with more than `TABLE_ROWS` body rows, `emit` pushes one part per run of 50 rows; when a top-level list closes with more than `LIST_ITEMS` items, one part per run of 50 items. `Part` gains `continues: bool` (it continues the part before it), the one fact the app keeps. The walk records each top-level row's and item's start offset (`Tag::TableRow`, and `Tag::Item` while the frame below it is the top-level list), so each part's range starts at its first row or item and runs to the next part's start, the last to the block's end. A table or list that grows while it streams therefore keeps its earlier parts equal (range and block) and splices only its last part, and the part before it once, when it stops being the last (the same rule as a message's bubble end, `agents-markdown` as built). The splice itself is computed where a grown message's splice is computed (decision 8), from the first part that differs; nothing there changes.

### 3. The pieces in `brindle-ui` (`ports R2`)

- `pub enum Piece { Whole, First, Middle, Last }` and `Table::with_piece(piece)` / `Table::piece()`. A `Table` keeps its head in every piece (its width and alignment come from it), and draws it only in `Whole` and `First`; its frame's top border and rounding only in `Whole` and `First`, its bottom only in `Whole` and `Last`; a line under every body row except the table's last (so under a `First` or `Middle` piece's last row too). Columns are `grid_cols(n)`, equal fractions of the same width, so every piece's columns line up without measuring cells.
- A list needs no piece: a numbered continuation is `ListKind::Numbered { start: start + 50k }` (saturating), and a bullet or task list is the same in every part.
- `Piece` is a closed enum: a table is exactly one of the four, and `Draw::table` matches it without a wildcard (`types R1`, `railway R3`). It rules out a piece that draws a header and joins the frame above it.

### 4. The view

`BlockBody::AgentPart { block, continues }`. A continuing part has no `pt_3` gap above it (a table's has none, a list's has the list's own `gap_1`), and `item_padding` treats it as inside its bubble (it already does for any part after the first that isn't the last).

Thoughts stay one item, as `agents-markdown` decision 5 requires (a collapsible can't span items), so a table in a thought is drawn whole; tool text items too. Nested lists and quotes are not split.

### 5. The dump and copying see one block

`part_lines` groups a part with the continuing parts after it: one `--- block` line, `part=K` counting top-level blocks, `kind` the first part's, its text the parts' `shown_text`s joined by line breaks (`shown_text` of a `Middle` or `Last` table leaves out the head), and the `--- link` lines of all of them under that `K`. That is the `command-line` spec's "one line per top-level block". The message copy button and Copy Last Agent Message copy the source, unchanged; `last_code_block` finds code in the last part, as before.

**A continued table's links.** A `Middle` or `Last` piece keeps the head (decision 3), and `block_links` reads a table's head cells, so the grouped `--- link` lines would repeat the head's links once per piece. `block_links` of a `Middle` or `Last` table piece reads its body rows only, as its `shown_text` leaves out the head. (This was missing from the text as first written in `agents-absorb-cost`, which said `block_links` was unchanged per part.)

### 6. Rejected ways to bound a long block

- **A repeated header on every piece:** the table would read as several, and the spec asks for one.
- **Measuring column widths across parts:** equal columns are what `grid_cols` already does, and measuring needs every cell laid out, which is the cost being removed.
- **Splitting inside `Response` at draw time:** the list item, not the element, is what the list virtualizes, so the split has to make items.

### 7. Code's shown text once (`types R7`)

`Code`'s fields become private behind `Code::new(label, text: String)`, which pops one final line break into `ends_in_break` and keeps the rest as the shown `SharedString`; `label()`, `shown()` and `copy_text()` (the shown text and the break) read it. `CodeBlock::render` clones the shown `SharedString` (a pointer) and builds the copy text only on a press. `markdown.rs` builds code through it; `tool.rs`'s output runs and raw values carry a built `Code` in their `DetailPart`s (`Output { item, head, code }`, `Raw { which, code }`), so the view builds none. `last_code_block` returns `Option<String>` (`copy_text`), and `shown_text` of a code block is its `copy_text`, so the dump and the clipboard read as today. `shown_code` goes.

The private fields make a `Code` whose shown text and copy text disagree unbuildable: both come from the one text `new` was given. This decision is made whatever decision 1's numbers show: the copy on every render is certain by reading, and removing it changes nothing a user sees. It is also one of the copies `agents-absorb-cost`'s decision 8 lists (its D-9 table), where it is marked as removed by this change.

### 8. Where this lands, and landing before `agents-absorb-cost`

The plan orders this change ninth, after `agents-absorb-cost` (7): it builds on that change's `ChatModel::draw`, which computes a changed message's splice from the first part that differs, and on `agents-module-structure`'s modules (`src/agent/model/blocks.rs`, `dump.rs`), and its baseline is change 7's `agent-latency-quiet`.

It shares no code with change 7's two absorb halves, its lock or its frame gate, so it can land first. If it does:
- A growing table's last part is spliced by today's `ChatModel::update_entry` (`model.rs:1829-1894` at `ba18a14`, or wherever change 5 put it), whose comparison from the first differing part decision 2 relies on; change 7 then moves that comparison into `draw` unchanged.
- This change adds `agent-latency-quiet` itself, as change 7's decision 9 describes it, and change 7's task that adds the latency cases adds only `agent-latency-trickle`.
- Change 7's D-9 table's `shown_code` row then reads "already removed".

### 9. The wire, the state and the server (`process R1`–`R6`, `R12`)

No message, protocol version, checkpoint, config key or state file changes. Parts are computed on the client from an entry's text and live only in a zone's memory; the next attach renders them again. The server is untouched: a core restart, a Brindle crash and an upgrade do what they do today. A renderer panic still shows the message's text as one plain paragraph (`render_entry`, under `catch_unwind`), so a fault in the new splitting shows as unstyled text, not a broken zone (`railway R5`).

### 10. Recorded decisions this changes

- `agents-markdown` decision 5: "a block longer than 4 KiB is one item" no longer holds for top-level tables and lists of more than 50 rows or items (decision 2), and its "the list lays out only the changed tail" holds for off-screen items only (Context).

No row of the remediation plan's decisions (D1, D2) or choices (C1–C5) touches this change.

### 11. Tests (`testing R1`, `R13`, `R15`)

- **Perf:** `agent-latency-table` against `agent-latency-quiet` (decision 1), before and after.
- **Pure, `markdown.rs`:** `a_long_table_renders_as_parts_of_fifty_rows`, `a_long_numbered_list_continues_its_numbers_across_parts`, `a_bullet_list_of_120_items_is_three_parts_of_the_same_kind`, `continuation_parts_cover_the_block_in_order`, `a_growing_table_keeps_its_earlier_parts`, `a_nested_list_and_a_table_in_a_quote_stay_whole`, `a_split_tables_shown_text_is_the_whole_tables`, `a_continued_table_piece_lists_its_rows_links_only`.
- **Pure, `tool.rs`:** `a_tool_outputs_and_raw_values_carry_a_built_code`.
- **Model, `blocks.rs` and `dump.rs` tests:** `a_split_table_is_one_block_line_in_the_dump`, `a_split_list_is_one_block_line_numbered_on`; the existing `the_last_code_block` with `last_code_block` returning `Option<String>`; `streaming_at_every_split_point_ends_with_the_whole_texts_parts` and `streaming_a_long_message_re_renders_only_what_changed` keep passing.
- **`brindle-ui`:** `code_block.rs` (`code_shows_its_text_without_the_last_line_break_and_copies_it_whole`); `response.rs` (`a_table_is_whole_until_given_a_piece`, `a_continued_table_draws_no_header_and_joins_its_frame`, `pieces_of_one_table_line_up_their_columns`, with `debug_bounds` of `response-cell` selectors); the gallery shows a table split into pieces (`-- --check`).
- **View:** `a_continued_part_sits_flush_under_the_one_before`.
- **e2e:** `agent-markdown-long-table` (`tests/e2e/cases/agent.rs`): a reply holding a 120-row table and a 120-item numbered list; the dump has one `--- block kind=table` line with every row and one `kind=list` line numbered 1 to 120. The existing `agent-markdown-*`, `agent-tool-*`, `agent-thoughts` and `agent-scroll` cases run unchanged.
- **Manual (`CLAUDE.md`):** a 1,000-row table and a 1,000-item list in an agent zone read as one table and one list (one header, columns aligned, no seam between rows 50 and 51), scrolled with the wheel, in brindle-light, brindle-dark and solarized-dark.

## Findings traced

- **E-5:** the one-item-per-block structure is confirmed (`markdown.rs:619-629`, `model.rs:359-373`, gpui `layout_items`); the cost is estimated. `agent-latency-table` measures it before the split (decision 1). The code block's copy per render is confirmed (`code_block.rs:41-46`, `:97`).

## Risks / Trade-offs

- **[Continuation parts change what a `Response` sees]** → a part is still a whole `RichBlock`; only a top-level table's piece and a list's start differ, and the unit and e2e tests pin the dump and the drawing.
- **[A piece's columns could drift from its neighbours']** → every piece is laid out at the same width with `grid_cols(n)`, equal fractions; `pieces_of_one_table_line_up_their_columns` pins it, and the manual check looks at the seam.
- **[A 50-row run with very tall cells is still a large item]** → cells wrap within equal columns, so a run's height grows with its text; the bound is in rows, as `DETAIL_LINES` is in lines. A pathological table of 50 huge cells is no worse than today's whole table.
- **[The numbers may not show the cost]** → then the split isn't made (decision 1), and the perf case stays to show it if a later change makes items costlier.

## Migration Plan

Nothing to migrate: no stored state changes. The change lands after `agents-absorb-cost` (7) and `agents-module-structure` (5) on `main` (decision 8 says what changes if it lands before 7). The perf case lands first in the same PR, so the "before" numbers are taken on the code as it was. Rolling back is reverting the PR.

## Open Questions

1. **Should code fences split too?** A 1,500-line fence is one item, laid out whole each frame it shows (`agent-markdown-stream`'s fence is one). `CodeBlock::joined` already draws runs as one frame for tool output. *Recommendation:* if `agent-latency-table`'s numbers make the case for tables, add a fence of 1,500 lines to that case; if it costs as much, split fences into runs of `DETAIL_LINES` lines in a follow-up, the first run carrying the label and a copy button that copies the whole block (each part holding the block's one `SharedString` and its line range).
2. **Tables inside thoughts and tool text items** stay one item. *Recommendation:* leave them until a thought can be split (a collapsible spanning list items), which `agents-chat-selection`'s cross-block work may bring.

## As built

### The "before" numbers (task 2.2)

Taken on `53910e93` (the perf case alone on `448a2d1a`), a release build in `target-lb`, three runs of `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_PERF=1 cargo test --test perf -- agent-latency-quiet agent-latency-table`, 500 samples each, on a Ryzen 7 8745HS (16 threads, `performance` governor) under Xvfb at 1920×1080. Run directories: `target-lb/tmp/perf/20261129T193925Z`, `20261129T194432Z`, `20261129T194951Z`. Milliseconds from the key to the frame that shows its echo (`frame`) and to its paint (`paint`); p50 and p99 are the summary's, p90 is read from each run's `latency.jsonl` (nearest rank over its 510 records, the summary printing p95 instead).

| run | case | frame p50 | frame p90 | frame p99 | paint p50 | paint p90 | paint p99 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | quiet | 23.34 | 24.03 | 24.16 | 8.46 | 9.12 | 9.25 |
| 2 | quiet | 22.98 | 24.01 | 24.12 | 8.06 | 9.09 | 9.21 |
| 3 | quiet | 23.42 | 24.04 | 32.04 | 8.56 | 9.12 | 16.88 |
| 1 | table | 174.86 | 190.74 | 326.96 | 142.40 | 155.62 | 272.46 |
| 2 | table | 175.64 | 191.26 | 441.91 | 151.68 | 156.49 | 323.66 |
| 3 | table | 176.89 | 191.25 | 206.81 | 150.92 | 157.62 | 171.29 |

**Decision (decision 1's criterion): the fault is shown.** The quiet runs' spread is 0.44 ms at frame p50 (22.98–23.42) and 0.03 ms at p90 (24.01–24.04); the table case's frame p50 (at least 174.86) and p90 (at least 190.74) are above the quiet case's largest by about 151 ms and 167 ms, some 7.5 times the quiet case's. Decisions 2–6 are made.

### The "after" numbers (task 8.3)

Taken on `28a0bb8e` (the summaries say `28a0bb8e-dirty`: only this file and `tasks.md` were uncommitted), the same machine and command with `agent-markdown-stream` added and `BRINDLE_PERF_BASELINE` set to the first before-run. Run directories: `target-lb/tmp/perf/20261129T213526Z`, `20261129T213717Z`, `20261129T213907Z`. p90 is read from `latency.jsonl` as before.

| run | case | frame p50 | frame p90 | frame p99 | paint p50 | paint p90 | paint p99 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | quiet | 23.37 | 24.05 | 32.03 | 8.47 | 9.13 | 17.05 |
| 2 | quiet | 23.08 | 24.08 | 24.25 | 8.16 | 9.15 | 9.33 |
| 3 | quiet | 23.50 | 24.03 | 24.17 | 8.60 | 9.12 | 9.31 |
| 1 | table | 21.60 | 23.64 | 30.27 | 9.64 | 11.74 | 18.11 |
| 2 | table | 21.56 | 23.65 | 31.58 | 9.57 | 11.76 | 18.00 |
| 3 | table | 22.51 | 27.55 | 81.67 | 10.29 | 11.77 | 25.89 |

Beside the 1,000-row table a key's frame now takes about 22 ms at p50 and 24 ms at p90, against 175 ms and 191 ms before: the same as beside an idle zone. The table case's frame is slightly quicker than the quiet case's because its paint is about 1.3 ms slower, which moves the key into an earlier frame. Run 3's p99 of 81.67 ms is a single tail; its p90 is 27.55 ms. The paint is about 1.2–1.7 ms above the quiet case's at p50, which is the cost of laying out the roughly 50 rows in view.

`agent-markdown-stream` did not get slower. The before-runs didn't include the case, so three more runs (`20261129T201956Z`, `202030Z`, `202104Z`) were taken with the before build, the release binary built on `53910e93`. Their summaries name `9f45c8e3` and `28a0bb8e`, the checkout's HEAD while they ran. Those took 2,253.7–2,261.1 ms streamed, 2,255.8–2,258.8 ms whole and 21,540–21,592 ms trickled. The after-runs took 2,252.8–2,256.3 ms streamed, 2,256.2–2,259.1 ms whole and 21,507–21,571 ms trickled. `streamed_renders` stayed at 2.

### What was built, and where it differs (flagged)

- **Decisions 2–7 as written,** with these additions:
  - `markdown::render_whole`, the same walk without the split. `render_entry` renders a thought with it and `change.rs` a tool text item, since each is one list item (decision 4): a split there would draw a long table's pieces inside one `Response`, with its block gap between them. After merging `main` with `agents-plans` (#173), `model/plan.rs` renders a plan's items and text with it too. A plan draws all its parts in one response above the prompt input, not as list items, so splitting would make nothing lazy; `a_plans_long_table_is_one_part` covers this.
  - `Piece::edges` (`PieceEdges { head, top, bottom }`) and `Piece::ruled(row, rows)` in `brindle-ui`, the pure decisions `Draw::table` reads; a table piece's body rows keep their selectors (`response-cell R,C`, R from 1) with or without the head.
  - `view::part_gap(block) -> PartGap::{None, Item, Block}` for decision 4's spacing: a continued table none, a continued list `pt_1` (the list's `gap_1`), any other later part `pt_3`.
  - Decision 7 covers `DetailPart::Title` and `Report` too (#168's).
- **Tests:** borders leave no bounds in gpui's test context, so `a_continued_table_draws_no_header_and_joins_its_frame` checks the head and rows by bounds, and the frame's edges are pinned by the pure `a_pieces_edges_and_rules`. `pieces_of_one_table_line_up_their_columns` lays the two pieces out in two windows of the same width, as their cells' selectors would collide in one. The gallery check is `table-pieces-join-as-one-table` (three pieces meet with no gap at the same edges).
- **Not changed, flagged as a follow-up:** an attached text's row (`AttachedState::Text { text: String }`) builds its `Code` from a copy of the text on every render while it is open, up to 256 KiB, as it did before through `shown_code`'s copy and its own `.into()`. Holding a built `Code` in the row's state would remove it.

The perf case as built differs from task 2.1's text, flagged: the reply puts the 1,000-item list first and ends with the 1,000-row table, and `--wait-for` waits for the table's last cell (`End of the long table.`). A zone following its end lays out only the items in view, and at 1,000 rows each, one block fills the view: the reply's last block is the one measured, so the table, the heavier of the two (about 5,000 cells' divs against the list's 1,000 items), is last. The reply is sent in 32 KiB chunks.
