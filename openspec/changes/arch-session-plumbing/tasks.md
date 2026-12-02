# Tasks

## 1. Extract `session_env/`, `grid_size.rs`, `tab_note.rs`, and `Host` path style

- [ ] 1.1 Create `src/session_env/platform.rs` with `LOCAL_ENV_IGNORES_CASE` from `src/terminal/process.rs`, and `src/session_env/mod.rs` with `merge_environment`, `child_env`, `merged_env`, and their unit tests from `src/terminal/{cmdline,mod}.rs`; keep `server_env` in `src/terminal/mod.rs`; rewire callers in `src/remote/local/{relay,windows,endpoint_env}.rs`, `src/agent/{mod,spawn}.rs`, and `src/zone_view/login.rs`.
- [ ] 1.2 Create `src/grid_size.rs` with `GridSize` from `src/terminal/mod.rs`, re-export it in `src/terminal/mod.rs`, and update `src/remote/local/relay.rs` and `src/remote/client.rs` to use `crate::grid_size::GridSize`.
- [ ] 1.3 Move `src/terminal/tab_note.rs` to `src/tab_note.rs`, remove `pub mod tab_note;` from `src/terminal/mod.rs`, update callers in `src/remote/local/{connection,endpoint_env}.rs` and `src/terminal/{mod,server}.rs`, and update `src/remote/host.rs` to import `brindle_term_core::shell_integration::PathStyle`.

## 2. Extract `zone_feed/` and `links.rs`, and rewire `agent/` and `terminal/`

- [ ] 2.1 Create `src/zone_feed/{mod,events,pace}.rs` with `SINK_PANIC`, `ZoneEvent`, `EventGate`/types/tests, and `pace.rs`; keep `kind_of` and `pass` in `src/terminal/events.rs`; update `src/terminal/{mod,server}.rs`, `src/main.rs`, `src/remote/local/session.rs` tests, `src/agent/{mod,sink,tests}.rs`, and `src/zone_view.rs`.
- [ ] 2.2 Move `src/terminal/links.rs` to `src/links.rs` importing `brindle_term_core::shell_integration::{PathStyle, is_absolute_path}`, remove `pub mod links;` from `src/terminal/mod.rs`, update callers in `src/terminal/mod.rs`, `src/terminal_view.rs`, `src/zone_view.rs`, `src/workspace.rs`, and `src/agent/{markdown,view,model/dump,model/harness}.rs`, and update `src/agent/` to import `brindle_term_core::status::State`.

## 3. Architecture tests, documentation, and verification

- [ ] 3.1 Update `tests/architecture.rs` (`PURE_MODULES` 115 -> 119, `SEAMS`), `docs/architecture/{functional-core-imperative-shell,ports-and-adapters,process-architecture}.md`, `docs/c4/3-components-app.md`, `docs/code-map.md`, `CLAUDE.md`, and `.claude/rules/app.md`.
- [ ] 3.2 Confirm `grep -rn "crate::terminal" src/remote/` and `grep -rn "crate::terminal" src/agent/` return empty, and verify `cargo test --locked -p brindle --bin brindle`, `cargo test --locked -p brindle --test architecture`, and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero failures and zero warnings.

## Workflow follow-up

- Archive `arch-session-plumbing` after implementation and verification complete.
