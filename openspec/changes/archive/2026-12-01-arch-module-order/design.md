# Design: `arch-module-order`

## Context

Changes `arch-palette-rows`, `arch-workspace-shared-items`, `arch-notify-handles`, `arch-client-port-types`, `arch-session-plumbing`, and `arch-remote-module-names` retired all nine upward module references identified in the 2026-11-30 architecture review. Today only three cross-band re-export shortcuts remain (`layout.rs` and `session.rs` importing `zone_tree` items through `zone_view`, and `session.rs` and `theme.rs` importing `brindle_term_core` items through `terminal`). Neither binary has an automated check preventing new upward module references from slipping in.

## Goals / Non-Goals

**Goals:**
- Define **`ports R15`** in `docs/architecture/ports-and-adapters.md` assigning every top-level production module in `brindle` (`src/`, Bands 1–7, with `main.rs` unconstrained as composition root) and `brindle-remote-agent` (`remote-agent/src/`, Bands 1–3, with `main.rs` unconstrained and `fake_acp/` as a separate test binary; `server/core` and `server/holder` never naming each other).
- Replace the three cross-band re-export shortcuts in `src/layout.rs`, `src/session.rs`, and `src/theme.rs` with direct imports from `crate::zone_tree` and `brindle_term_core` so `ports R15` needs zero exceptions.
- Add automated architecture tests in `tests/architecture.rs` (`app_modules_stay_in_their_bands`, `helper_modules_stay_in_their_bands`, and unit test `an_upward_module_reference_is_found`).
- Update `docs/architecture/{ports-and-adapters,README}.md`, `docs/c4/3-components-{app,server}.md`, `CLAUDE.md`, and `.claude/rules/{app,remote-agent}.md`.

**Non-Goals:**
- Changing runtime behavior, wire format, or public UX.
- Enforcing intra-band restrictions inside `src/` beyond `server/core`↔`server/holder` isolation in the helper crate.

## Decisions

1. **Direct imports in `layout.rs`, `session.rs`, and `theme.rs`:**
   - Replace `crate::zone_view::{SplitAxis, ZoneId, ZoneTree}` with `crate::zone_tree::{SplitAxis, ZoneId, ZoneTree}` in `src/layout.rs` and `src/session.rs`.
   - Replace `crate::terminal::shell_integration::{PathStyle, is_absolute_path}` in `src/session.rs` and `crate::terminal::{context, progress, status}` in `src/theme.rs` with direct `brindle_term_core::` imports.
2. **Band order and completeness check (`ports R15`):**
   - `APP_BANDS` assigns every production top-level module under `src/` (other than `main.rs`) to Bands 1–7 matching `docs/c4/3-components-app.md`.
   - `HELPER_BANDS` assigns every production top-level module under `remote-agent/src/` (other than `main.rs` and `fake_acp/`) to Bands 1–3 matching `docs/c4/3-components-server.md`.
   - Both tests fail on missing band assignments (completeness), extra stale entries, any `crate::<higher>` reference in `production_lines`, and (for `remote-agent`) any `core`↔`holder` cross-reference.
