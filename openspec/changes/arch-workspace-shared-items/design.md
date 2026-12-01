# Design

## Context

See [proposal.md](proposal.md) for motivation. Four modules under `Workspace` (`actions.rs`, `agent/conversations.rs`, `find_bar.rs`, and `zone_view.rs`) reach back up into `workspace` for plain identities (`TabId`, `TabTarget`), a keybinding helper (`shortcut`), pure title rules (`program_title`, `terminal_automatic_title`), a status mark (`mark::{Mark, mark}`), and the strip height (`tab_bar_height()`).

## Goals / Non-Goals

**Goals:**
- Retire all four upward references into `workspace` (`docs/c4/3-components-app.md`, "Layering").
- Keep all moved identities, title rules, and status mark helpers pure (`fcis R1`, `R2`, `R3`) with their unit tests (`fcis R8`).
- Update `tests/architecture.rs`, `docs/architecture/functional-core-imperative-shell.md`, `docs/c4/3-components-app.md`, and `docs/code-map.md`.

**Non-Goals:**
- Moving helpers inside `workspace.rs` that no other module references.
- Changing any UI geometry, title format, tab-strip height, or dump output.

## Decisions

- **Decision 1 — Stable window identities in `src/ids.rs` (`types R3`, `fcis R2`):** Move `TabId` and `TabTarget` from `src/workspace/tabs.rs`, and `ZoneId` from `src/zone_tree.rs`, into a new zero-dependency pure module `src/ids.rs`, declared in `src/main.rs`.
  - *Alternative: put `TabId` and `TabTarget` in `src/zone_tree.rs`.* Rejected: `zone_tree.rs` imports `crate::config::Profile` and `crate::remote::Host`, whereas `actions.rs` and `notify/` (in `arch-notify-handles`) sit at or below `zone_tree`'s band and only need the plain integer/enum IDs. A standalone `src/ids.rs` has zero `crate::` dependencies and sits below every caller.
  - Keep `pub use crate::ids::ZoneId;` in `src/zone_tree.rs` (which `zone_view.rs` already re-exports) to avoid unnecessary churn in `zone_tree::ZoneId` callers, and update all `TabId` and `TabTarget` callers to import from `crate::ids`. Remove `pub use tabs::{TabId, TabTarget};` from `src/workspace.rs`.
- **Decision 2 — `shortcut` and `keys_text` move to `src/actions.rs`:** Move `pub(crate) fn shortcut` and `pub(crate) fn keys_text` from `src/workspace.rs` into `src/actions.rs`, where action keybindings live. Update `find_bar.rs`, `zone_view.rs`, and `workspace.rs` to import them from `crate::actions`.
- **Decision 3 — `program_title` and `terminal_automatic_title` move to `src/terminal/cmdline.rs` (`fcis R2`, `R8`):** Move both pure functions and their unit tests from `src/workspace.rs` into `src/terminal/cmdline.rs` (already in `PURE_MODULES`), importing `brindle_term_core::shell_integration::PathStyle` directly. Update `zone_view.rs` and `workspace.rs` to import them from `crate::terminal::cmdline`.
- **Decision 4 — `mark` moves to `src/mark.rs` (`fcis R2`):** Move `src/workspace/mark.rs` to `src/mark.rs`, declared in `src/main.rs`, and change its import from `crate::terminal::status::State` to `brindle_term_core::status::State` so `src/mark.rs` has zero `crate::` imports and stays below `zone_view.rs` and `workspace.rs`.
- **Decision 5 — `tab_bar_height` passed into `ZoneTreeView` (`fcis R5`):** Keep `fn tab_bar_height() -> f32` private in `src/workspace.rs` rather than turning it into a `brindle-ui` token (it is window-strip layout combining `TAB_LIST_HEIGHT` and `ZONE_GAP`, not a theme token). Add `strip_height: f32` (default `0.0`) and `pub fn with_strip_height(mut self, height: f32) -> Self` to `ZoneTreeView` in `src/zone_view.rs`; `ZoneTreeView::zone_outer_size` reads `self.strip_height`, and all four `ZoneTreeView` construction sites in `src/workspace.rs` chain `.with_strip_height(tab_bar_height())`.

## Risks / Trade-offs

- [Unit tests constructing `ZoneTreeView` directly] → Defaulting `strip_height` to `0.0` keeps `ZoneTreeView::new` and `from_restored` signatures unchanged for unit tests, while `Workspace` always supplies `tab_bar_height()`.
- [Pure-module list drift] → Replace `"src/workspace/mark.rs"` with `"src/mark.rs"` and add `"src/ids.rs"` in both `PURE_MODULES` (`tests/architecture.rs`) and `docs/architecture/functional-core-imperative-shell.md` in the same commit, and remove `src/workspace.rs (program_title)` from the "Pure items in shell modules" table.
