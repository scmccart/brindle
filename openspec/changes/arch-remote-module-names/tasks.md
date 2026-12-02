# Tasks

## 1. Rename `src/remote/` tree to `src/server/` and drop `protocol` re-export

- [ ] 1.1 Move `src/remote` -> `src/server`, `src/server/client.rs` -> `src/server/transport.rs`, `src/server/local.rs` -> `src/server/client.rs`, and `src/server/local` -> `src/server/client` via `git mv`.
- [ ] 1.2 Update `src/main.rs` (`mod server;`, callers) and `src/server/mod.rs` (declare `client`, `transport`, `agent`, `budget`, `host`, `hosts`, `identity`, `sink`; remove `pub use brindle_remote_protocol as protocol;`; update internal paths and docs).
- [ ] 1.3 Rewire all `crate::remote::...` and `remote::protocol::...` paths across `src/server/**` and the rest of `src/` to `crate::server::...`, `crate::server::client::...`, `crate::server::transport::...`, and `brindle_remote_protocol::...`, and confirm `grep -rn "crate::remote" src/` returns empty.

## 2. Update architecture tests, docs, and comments

- [ ] 2.1 Update `PURE_MODULES`, `SEAMS`, and `R4_EXCEPTION` in `tests/architecture.rs`, matching `docs/architecture/README.md`, `docs/architecture/functional-core-imperative-shell.md`, `docs/architecture/ports-and-adapters.md`, `docs/architecture/process-architecture.md`, and `.claude/rules/app.md`.
- [ ] 2.2 Update `docs/c4/3-components-app.md`, `docs/code-map.md`, and `tests/common/server.rs` comments for `src/server/`, `src/server/client/`, `src/server/transport.rs`, and direct `brindle_remote_protocol` imports.

## 3. Verification

- [ ] 3.1 Confirm `! grep -rn "crate::remote" src/` and `! grep -rn "remote::protocol" src/`, and verify `cargo test --locked -p brindle --test architecture`, `cargo test --locked -p brindle --bin brindle`, and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero failures and zero warnings.

## Workflow follow-up

- Archive `arch-remote-module-names` after implementation and verification complete.
