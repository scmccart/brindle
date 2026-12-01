# Tasks

## 1. Replace entity handles with identities and outcomes in `notify/`

- [ ] 1.1 Update `src/notify/mod.rs` to remove `Workspace` and `Terminal` imports, use `WindowId`, `TabId`, and `source: EntityId` in `Request`/`ProgramNotice`/`Target`/`Effects`, return `String`/`Option<String>` from `answer_alive`/`close_program`, add `Outcome` and `NotifyEvents` emitted by `on_reply`, and verify `cargo test --locked -p brindle --bin brindle notify` passes with new unit tests covering `on_reply`, `answer_alive`, and `close_program`.

## 2. Apply notification outcomes in `Workspace`

- [ ] 2.1 Update `src/workspace.rs` to subscribe to `Notifier::events` in `Workspace::new`, add `on_notify_outcome` and `write_osc99_report`, pass `WindowId`/`TabId`/`EntityId` in `on_attention` and `on_zone_tree_event`, update `show_tab` to take `TabId`, and verify `cargo test --locked -p brindle --bin brindle workspace` passes.

## 3. Documentation and verification

- [ ] 3.1 Update `docs/c4/3-components-app.md` (remove both `notify` red arrows and Layering rows, recount `linkStyle` indices) and `docs/code-map.md` (`notify/` entry), confirm `! grep -rn "crate::workspace\|crate::terminal" src/notify/` and `grep -rn "crate::workspace" src/` returns only `src/main.rs` and `src/workspace/*`, and verify `cargo test --locked -p brindle --test architecture`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `cargo build --locked && scripts/with-xvfb env BRINDLE_E2E=1 cargo test --locked --test e2e -- notify` pass.

## Workflow follow-up

- Archive `arch-notify-handles` after implementation and verification complete.
