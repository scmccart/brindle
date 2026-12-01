# Design

## Context

See [proposal.md](proposal.md) for motivation. Currently `PaletteRow` and `PaletteGroup` are defined in `src/picker.rs` alongside the `Palette` GPUI entity. Because `src/agent/commands.rs` and `src/agent/conversations.rs` build palette rows and groups, the agent zone (`agent/`) imports from `crate::picker`, creating an upward dependency from Zone content to Overlays (`docs/c4/3-components-app.md`, "Layering").

## Goals / Non-Goals

**Goals:**
- Remove the upward reference from `agent/` to `picker` while keeping palette row and group types shared across callers.
- Keep `PaletteRow` and `PaletteGroup` in a pure, GPUI-entity-free module (`fcis R1`, `R2`, `R3`) below both `agent/` and `picker`.
- Update architecture tracking (`tests/architecture.rs`, `docs/architecture/functional-core-imperative-shell.md`, `docs/c4/3-components-app.md`, `docs/code-map.md`).

**Non-Goals:**
- Changing palette rendering, filtering, key handling, or `--dump-screen-after` output (`command-palette`).
- Moving `PaletteRow` / `PaletteGroup` into `brindle-ui`.

## Decisions

- **Decision 1 — New pure module `src/palette_rows.rs` (`fcis R2`, `R3`, `ports R2`):** Move `PaletteRow` and `PaletteGroup` (with `PaletteGroup::unnamed` and `PaletteGroup::named`) into `src/palette_rows.rs`, declared in `src/main.rs`.
  - *Alternative: move into `brindle-ui`.* Rejected: `brindle-ui` already defines `CommandItem` (with `key` and `checked`) and `CommandGroup` (with `separator`) matching shadcn's `Command`. `PaletteRow` and `PaletteGroup` are Brindle-app convenience data for unkeyed, position-indexed palette lists; keeping them in the app avoids expanding `brindle-ui`'s API with app-specific list conventions (`ports R2`).
  - *Alternative: return agent-specific row structs and map in `workspace`.* Rejected: adds redundant per-palette mapping types and functions across `agent/commands.rs`, `agent/conversations.rs`, and `workspace/`, whereas `PaletteRow` and `PaletteGroup` are already plain values (`SharedString` + `bool` only, no entity or `crate::` references).
- **Decision 2 — Mapping to `CommandItem` stays in `src/picker.rs`:** Replace `PaletteRow::item(&self, key: ItemKey) -> CommandItem` with a private helper `fn row_item(row: &PaletteRow, key: ItemKey) -> CommandItem` in `src/picker.rs`. That keeps `src/palette_rows.rs` free of `brindle_ui` and keeps `CommandItem` conversion beside `command_groups`.
- **Decision 3 — Direct imports, no re-exports:** Update all callers (`agent/commands.rs`, `agent/conversations.rs`, `picker.rs`, `picker/sessions.rs`, `workspace.rs`, `workspace/conversations.rs`, `workspace/send_output.rs`) to import from `crate::palette_rows` directly rather than re-exporting from `picker.rs`. Re-exporting from `picker.rs` would invite future upward imports back into `picker`.

## Risks / Trade-offs

- [Pure-module list drift] → Register `src/palette_rows.rs` in both `PURE_MODULES` (`tests/architecture.rs`) and `docs/architecture/functional-core-imperative-shell.md` in the same change so `the_pure_module_list_matches_the_fcis_table` and `the_pure_modules_read_nothing_ambient` pass.
- [Mermaid `linkStyle` index shift in `docs/c4/3-components-app.md`] → Recount all edges in the Overview diagram when removing `overlays ===|"↑ PaletteRow, PaletteGroup"| agent` so `linkStyle` styles only the remaining red `===` arrows.
