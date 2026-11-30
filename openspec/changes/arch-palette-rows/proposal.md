# Proposal

**Depends on:** nothing. `arch-module-order` lists `agent/` naming `picker` as an exception until this change lands.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records one of the nine upward references the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): the agent zone names the palette.

## Why

The palettes sit above the agent zone: `picker/sessions.rs` names `agent`, and the workspace opens a palette over a zone. The agent zone names the palette back, for two plain types:

- `agent/commands.rs` builds an `OptionsList { groups: Vec<PaletteGroup>, … }` of `PaletteRow`s for the agent's options.
- `agent/conversations.rs`'s `rows(now)` returns `Vec<PaletteRow>` for the conversations palette.

`PaletteRow` (`label`, `detail`, `shortcut`, `disabled`) and `PaletteGroup` (`heading`, `rows`) are values with no behaviour beyond `PaletteRow::item`, which maps a row onto `brindle-ui`'s command item. They are defined in `picker.rs`, beside the palette entity, so anything that wants to say "these are my rows" depends on the palette's whole module, GPUI entity included.

## What Changes

- **The row types move below their users.** `PaletteRow` and `PaletteGroup` leave `picker.rs` for a place `agent/` and `picker.rs` both name.
- **`picker.rs` keeps the mapping** from a row to the list component's item, and the entity.
- **Docs and the check:** the row leaves the C4 layering table and `arch-module-order`'s exception list; `docs/code-map.md`'s `picker.rs` entry.

No behaviour or dump change: `--- palette` rows print as they do.

Open questions, to answer before a design:
1. **Where they go.** `brindle-ui` already holds the command list the palette draws with. A row of label, detail and shortcut is a UI value, and `ports R2` keeps the crate free of the app's concepts, which these aren't. Or a small app module, if the row is thought of as the app's.
2. **Or no shared type.** `agent/` returns rows of its own (`OptionItem` and the conversations list already are models), and the workspace maps them when it opens the palette. That removes the type from the agent zone, at the cost of a mapping per palette.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: `command-palette` holds as written.

## Impact

- `src/picker.rs`, `src/picker/sessions.rs`, `src/agent/{commands,conversations}.rs`, `src/workspace/{conversations,send_output}.rs`, and `ui/` if the types go there.
- `docs/c4/3-components-app.md`, `docs/code-map.md`.
- `tests/architecture.rs`: the exception list once `arch-module-order` has landed.
