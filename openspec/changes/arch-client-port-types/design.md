# Design

## Context

See [proposal.md](proposal.md) for motivation. Currently the server client (`remote/`) and the agent zone (`agent/`) name each other in production code: `remote/mod.rs`, `remote/local/connection.rs`, `remote/local/session.rs`, and `remote/local/agent.rs` import `NotSent`, `ReplyError`, `StartFailure`, `LINK_DOWN`, `agent_start`, `AgentSpawnRequest`, `AgentRestartRequest`, and `agent::sink::Sink`.

## Goals / Non-Goals

**Goals:**
- Retire the upward reference from `remote/` to `agent/` in production code (`docs/c4/3-components-app.md`, "Layering").
- Move client-produced outcomes, protocol-gate values, and client request structs into `remote/` as pure values (`fcis R1`, `R2`, `R8`), and move `SessionSink` into a platform-neutral `remote/sink.rs` port module.
- Move `impl SessionSink for Sink` from `remote/local/agent.rs` into `agent/sink.rs`, matching `terminal/server.rs`.
- Update `tests/architecture.rs`, `docs/architecture/functional-core-imperative-shell.md`, `docs/c4/3-components-app.md`, and `docs/code-map.md`.

**Non-Goals:**
- Splitting `SessionSink` into separate terminal and agent traits (both kinds stay behind one trait with default methods).
- Changing `brindle-remote-protocol` types on the port (`arch-wire-types-boundary`) or renaming `remote/` modules (`arch-remote-module-names`).
- Moving `#[cfg(test)]` integration tests in `remote/local/{session,endpoint_env}.rs`.

## Decisions

- **Decision 1 — New pure module `src/remote/agent.rs` (`fcis R1`, `R2`, `R8`):** Move the client's agent outcomes, protocol gate, and request structs (`AGENT_PROTOCOL`, `LINK_DOWN`, `NotSent`, `ReplyError`, `StartFailure`, `agent_start`, `too_old_text`, `Keeping`, `AgentSpawnRequest`, `AgentRestartRequest`) and their unit tests into a platform-neutral whole pure module `src/remote/agent.rs` (declared `pub mod agent;` in `src/remote/mod.rs` with no platform `cfg` gate, registered in `PURE_MODULES`).
  - Keep `pub fn continuing(request: AgentSpawnRequest, conversation: &Conversation) -> AgentSpawnRequest` in `src/agent/spawn.rs` since `Conversation` belongs to `agent::transcript`.
  - Re-export the moved items from `src/agent/model/mod.rs` and `src/agent/spawn.rs` so existing `agent/` callers continue pointing down cleanly.
- **Decision 2 — `StartFailure` owned by `remote/agent.rs`:** `StartFailure` is a plain value enum produced by the client's protocol gate and spawn path. `agent/model/phase.rs` uses `crate::remote::agent::StartFailure` directly in `AgentPhase::NotStarted(StartFailure)` rather than maintaining a duplicate enum and identity conversion.
- **Decision 3 — Platform-neutral `src/remote/sink.rs` and `Box<dyn SessionSink>`:**
  - *One trait vs two:* Keep `SessionSink` as one trait with defaults rather than splitting into terminal/agent traits, avoiding duplicate `Waiting` / `Shown` dispatch tables in `Connection` while achieving the full layering fix.
  - Move `pub trait SessionSink: Send` from `src/remote/local/connection.rs` to platform-neutral `src/remote/sink.rs` (`pub mod sink;` and `pub use sink::SessionSink;` in `src/remote/mod.rs`, re-exported in `src/remote/local.rs`). This allows `remote::agent_link(host: Host, start: AgentStart, sink: Box<dyn SessionSink>)` to accept the port trait uniformly on every platform (`ports R4`, `R5`).
  - Move `impl SessionSink for Sink` from `src/remote/local/agent.rs` into `src/agent/sink.rs`, delete `src/remote/local/agent.rs`, and pass `Box::new(sink)` from `src/agent/mod.rs`.

## Risks / Trade-offs

- [Non-Linux/non-Windows build paths in `src/remote/mod.rs`] → Placing `remote::agent` and `remote::sink` outside `#[cfg(any(target_os = "linux", windows))]` ensures `AgentLink` and `agent_link` stay consistent across all platforms with no extra `cfg`s (`fcis R7`).
- [Pure-module list drift] → Register `"src/remote/agent.rs"` in `PURE_MODULES` (`tests/architecture.rs`) and `docs/architecture/functional-core-imperative-shell.md` in the same commit.
