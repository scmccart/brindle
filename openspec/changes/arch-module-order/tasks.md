# Tasks

## 1. Remove cross-band re-export shortcuts in `src/`

- [ ] 1.1 Update `src/layout.rs`, `src/session.rs`, and `src/theme.rs` to import `SplitAxis`/`ZoneId`/`ZoneTree` directly from `crate::zone_tree` and terminal core types directly from `brindle_term_core`.

## 2. Enforce `ports R15` in `tests/architecture.rs` and update docs

- [ ] 2.1 Add `APP_BANDS`, `HELPER_BANDS`, `upward_module_refs`, `forbidden_role_refs`, `app_modules_stay_in_their_bands`, `helper_modules_stay_in_their_bands`, and `an_upward_module_reference_is_found` to `tests/architecture.rs`.
- [ ] 2.2 Add `ports R15` to `docs/architecture/ports-and-adapters.md` (Rule, band tables, Enforcement, PR checklist), and update `docs/architecture/README.md`, `docs/c4/3-components-{app,server}.md`, `CLAUDE.md`, and `.claude/rules/{app,remote-agent}.md`.

## 3. Verification

- [ ] 3.1 Verify `cargo test --locked -p brindle --test architecture`, `cargo test --locked -p brindle --bin brindle`, and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero failures and zero warnings.

## Workflow follow-up

- Archive `arch-module-order` after implementation and verification complete.
