# Tasks

Never run `cargo fmt`. No `_ =>` arm on a Brindle enum.

## 1. The menu item (brindle-ui)

- [x] 1.1 Add `MenuItem::keeps_open`, the pure `keeps_open(entries, key)`, `forward_selection` leaving the menu open for such an item, and `Menu::replace_entries` with the highlight by key (G47, shadcn `DropdownMenuItem`). Verify: unit tests for the lookup and for `MenuNav` with a highlight by key; a menu test in a GPUI test window for enter, space, a click, a plain item still closing, and the highlight kept.
- [x] 1.2 Add a gallery check and the G47 entry (gap, additions list) to `ui/README.md`. Verify: `scripts/with-xvfb cargo run -p brindle-ui --example gallery -- --check`.

## 2. The models

- [x] 2.1 Add `Finished`, `BackgroundChoice::Finished`, and the hiding of ended rows with the toggle to `conversation_menu` and `tasks_menu`. Verify: model tests for each scenario of the two deltas, nested kept rows, a waiting ended row, the shown ended row, and no `Subagents` heading over nothing.
- [x] 2.2 Give `ChatModel` the menus' entries for either `Finished`, and the dump the folded lists and the expanded ones. Verify: dump tests.

## 3. The view

- [x] 3.1 Mark the toggle `keeps_open` and answer `BackgroundChoice::Finished` in `choose_background`: rebuild the opener's entries from the model and call `replace_entries` with the other toggle's key. Verify: view tests in a GPUI test window for pointer and keyboard, both menus, folding again, opening folded again, a row that ends while open staying, and the toggle in view in a menu taller than the window.
- [x] 3.2 Update the existing view, workspace, and e2e cases that read ended rows in the menus. Verify: `scripts/with-xvfb` under `systemd-run --user --scope`, the breadcrumb and subagent cases.

## 4. Docs

- [x] 4.1 Update `docs/code-map.md`, `docs/reference/debug-hooks.md`, and the README if it describes the menus.
- [x] 4.2 Run `cargo test --workspace`, the clippy command from AGENTS.md, and `openspec validate --strict`.
