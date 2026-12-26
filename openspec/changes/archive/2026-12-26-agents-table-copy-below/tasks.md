# Tasks

Never run `cargo fmt`.

## 1. Component

- [x] 1.1 In `ui/src/components/response.rs`, draw the two buttons below a `Whole` or `Last` table's frame as small muted text, and no header above the head (decisions 1, 3). Verify with GPUI tests in `ui`: no row above the head, the buttons below the frame with their text at its left edge, side by side and wrapping when narrow, the same text colour muted and brighter under the pointer, a press asking the owner for the right table and form with focus unmoved, and no owner drawing the table as before.
- [x] 1.2 Verify a split table: the buttons show once, on the last piece, and a table in a quote or list keeps its buttons.
- [x] 1.3 Update the gallery's response page and its checks, `ui/README.md` (G38 and "Brindle additions"), and the `//!` note on `response.rs`. Drop `response.rs` from `SEMANTICS_COMPOSED` in `tests/architecture.rs`.

## 2. The app

- [x] 2.1 Make `markdown::table_count` count the pieces that carry the buttons (decision 2). Verify with unit tests of `table_count` and `part_places` for a split table and a table after it.
- [x] 2.2 Verify in view window tests that a press on the last part's button copies the whole table, the pointer targets name the right table, a table in a quote and a list still copy, and a streaming table's button is under its last row.
- [x] 2.3 Update `docs/code-map.md`.

## 3. Checks

- [x] 3.1 Run `cargo test --workspace`, clippy as CI does, and the gallery's checks headless.
- [x] 3.2 Look at the gallery page's screenshot, headless.
- [ ] 3.3 Manual, by the user: look at a table in a real conversation, wide and narrow.
