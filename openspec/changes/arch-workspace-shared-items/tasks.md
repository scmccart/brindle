# Tasks

## 1. Pure identities, mark, and title rules

- [ ] 1.1 Create `src/ids.rs` with `TabId`, `TabTarget`, `ZoneId`, and unit tests; declare `mod ids;` in `src/main.rs`; re-export `ZoneId` in `src/zone_tree.rs`; update `src/workspace/tabs.rs`, `src/actions.rs`, `src/agent/conversations.rs`, `src/zone_view.rs`, `src/workspace.rs`, and `src/workspace/{conversations,send_output,targets}.rs` to import `TabId`/`TabTarget` from `crate::ids`; and verify `cargo test --locked -p brindle --bin brindle ids` and `tabs` pass.
- [ ] 1.2 Move `src/workspace/mark.rs` to `src/mark.rs` (importing `brindle_term_core::status::State`), declare `mod mark;` in `src/main.rs`, remove `pub mod mark;` from `src/workspace.rs`, update `src/workspace.rs` and `src/zone_view.rs` to import `crate::mark::{Mark, mark}`, and verify `cargo test --locked -p brindle --bin brindle mark::tests` passes.
- [ ] 1.3 Move `program_title`, `terminal_automatic_title`, and their unit tests from `src/workspace.rs` to `src/terminal/cmdline.rs`, update `src/workspace.rs` and `src/zone_view.rs` to import them from `crate::terminal::cmdline`, and verify `cargo test --locked -p brindle --bin brindle terminal::cmdline` passes.
- [ ] 1.4 Register `src/ids.rs` and `src/mark.rs` (replacing `src/workspace/mark.rs`) in `PURE_MODULES` (`tests/architecture.rs`) and update `docs/architecture/functional-core-imperative-shell.md` ("Whole pure modules" and "Pure items in shell modules"), then verify `cargo test --locked -p brindle --test architecture` passes.

## 2. Shortcut helper and strip height injection

- [ ] 2.1 Move `shortcut` and `keys_text` from `src/workspace.rs` to `src/actions.rs`, update `src/find_bar.rs`, `src/zone_view.rs`, and `src/workspace.rs` to import them from `crate::actions`, and verify `cargo test --locked -p brindle --bin brindle actions` passes.
- [ ] 2.2 Add `strip_height: f32` and `ZoneTreeView::with_strip_height` to `src/zone_view.rs`, replace `crate::workspace::tab_bar_height()` in `zone_outer_size` with `self.strip_height`, pass `.with_strip_height(tab_bar_height())` at all four `ZoneTreeView` construction sites in `src/workspace.rs`, make `tab_bar_height` private in `src/workspace.rs`, and verify `cargo test --locked -p brindle --bin brindle` passes.

## 3. Documentation and verification

- [ ] 3.1 Update `docs/c4/3-components-app.md` (remove the 4 red `workspace ===` arrows and Layering rows, recount `linkStyle` indices) and `docs/code-map.md` (document `ids.rs`, `mark.rs`, `shortcut` in `actions.rs`, and title rules in `cmdline.rs`), confirm `grep -rn "crate::workspace" src/` finds only `src/main.rs`, `src/workspace/*`, and `src/notify/mod.rs`, and verify `cargo test --locked -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero warnings.

## Workflow follow-up

- Archive `arch-workspace-shared-items` after implementation and verification complete.
