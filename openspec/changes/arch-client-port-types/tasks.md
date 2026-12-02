# Tasks

## 1. Move pure client-port types and trait into `remote/`

- [ ] 1.1 Create `src/remote/agent.rs` with `AGENT_PROTOCOL`, `LINK_DOWN`, `NotSent`, `ReplyError`, `StartFailure`, `agent_start`, `too_old_text`, `Keeping`, `AgentSpawnRequest`, `AgentRestartRequest`, and their unit tests; create `src/remote/sink.rs` with `SessionSink`; declare both in `src/remote/mod.rs` and re-export `SessionSink` in `src/remote/mod.rs` and `src/remote/local.rs`; and verify `cargo test --locked -p brindle --bin brindle remote::agent` passes.
- [ ] 1.2 Register `src/remote/agent.rs` in `PURE_MODULES` (`tests/architecture.rs`) and the "Whole pure modules" table (`docs/architecture/functional-core-imperative-shell.md`), and verify `cargo test --locked -p brindle --test architecture` passes.

## 2. Rewire `remote/` and `agent/` callers

- [ ] 2.1 Update `src/remote/mod.rs` (`agent_link` taking `Box<dyn SessionSink>` on all platforms), `src/remote/local.rs` (remove `mod agent;`), `src/remote/local/connection.rs`, and `src/remote/local/session.rs` to use `crate::remote::agent` and `SessionSink`; delete `src/remote/local/agent.rs`; and verify `cargo test --locked -p brindle --bin brindle remote` passes.
- [ ] 2.2 Move `impl SessionSink for Sink` into `src/agent/sink.rs`, update `src/agent/mod.rs` (box `sink` for `remote::agent_link` and call `crate::agent::spawn::continuing`), `src/agent/model/{mod,ledger,phase}.rs`, and `src/agent/spawn.rs` to import/re-export moved items from `crate::remote::agent` and keep `continuing` in `src/agent/spawn.rs`; verify `cargo test --locked -p brindle --bin brindle agent` passes.

## 3. Documentation and verification

- [ ] 3.1 Update `docs/c4/3-components-app.md` (remove `agent === client` in Overview and `callers === connection` for agent types in Server Client diagram, recount `linkStyle` indices in both, update `sinktrait`/`sink` labels, Layering table, and prose) and `docs/code-map.md`, confirm no production line in `src/remote/` references `crate::agent`, and verify `cargo test --locked -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass with zero warnings.

## Workflow follow-up

- Archive `arch-client-port-types` after implementation and verification complete.
