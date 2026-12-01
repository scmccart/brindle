# Tasks

## 1. Pure palette-row module and architecture registration

- [ ] 1.1 Create `src/palette_rows.rs` with `PaletteRow`, `PaletteGroup` (`unnamed`, `named`), and unit tests, declare `mod palette_rows;` in `src/main.rs`, and verify `cargo test --locked -p brindle --bin brindle palette_rows` passes.
- [ ] 1.2 Register `src/palette_rows.rs` in `PURE_MODULES` (`tests/architecture.rs`) and the "Whole pure modules" table (`docs/architecture/functional-core-imperative-shell.md`), and verify `cargo test --locked -p brindle --test architecture` passes.

## 2. Rewire picker and callers

- [ ] 2.1 Remove `PaletteRow` and `PaletteGroup` from `src/picker.rs`, replace `PaletteRow::item` with a private `row_item` helper in `src/picker.rs`, update `src/picker.rs` and `src/picker/sessions.rs` to import from `crate::palette_rows`, and verify `cargo test --locked -p brindle --bin brindle picker` passes.
- [ ] 2.2 Update `src/agent/commands.rs`, `src/agent/conversations.rs`, `src/workspace.rs`, `src/workspace/conversations.rs`, and `src/workspace/send_output.rs` to import from `crate::palette_rows`, confirm `grep -rn "crate::picker" src/agent/` returns no matches, and verify `cargo test --locked -p brindle --bin brindle agent::commands` and `agent::conversations` pass.

## 3. Documentation and verification

- [ ] 3.1 Update `docs/c4/3-components-app.md` (remove the `overlays === agent` red arrow and Layering row, recount `linkStyle` indices) and `docs/code-map.md` (update `picker.rs` and note `palette_rows.rs`), then verify `cargo test --locked -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero warnings.

## Workflow follow-up

- Archive `arch-palette-rows` after implementation and verification complete.
