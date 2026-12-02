# Design: `arch-remote-module-names`

## Context

`src/remote/` holds server-connection, endpoint-identity, relay-transport, client-port, and protocol-re-export code under names left over from when only remote tabs talked to a server (`remote/local.rs` for the client of every endpoint, `remote/client.rs` for the SSH/container transport, and `remote::protocol` aliasing `brindle_remote_protocol`).

## Goals / Non-Goals

**Goals:**
- Rename `src/remote/` and its submodules to match what they actually do:
  - `src/remote/mod.rs` -> `src/server/mod.rs` (`crate::server`)
  - `src/remote/local.rs` and `src/remote/local/*` -> `src/server/client.rs` and `src/server/client/*` (`crate::server::client`)
  - `src/remote/client.rs` -> `src/server/transport.rs` (`crate::server::transport`)
  - `src/remote/{agent,budget,host,hosts,identity,sink}.rs` -> `src/server/{agent,budget,host,hosts,identity,sink}.rs`
- Remove `pub use brindle_remote_protocol as protocol;` from `src/server/mod.rs` so callers import `brindle_remote_protocol::` directly and wire dependencies stay explicit.
- Keep `src/server/budget.rs` non-platform-gated directly under `src/server/`, preserving neutral builds/tests across platforms.
- Preserve all thread names (`server-reader`, `relay-reader`, etc.) and have Rust log targets follow the renamed module paths (`brindle::server::...`).

**Non-Goals:**
- Changing behavior, wire format, config, or persisted state.
- Renaming the external workspace crates `remote-protocol` or `remote-agent`.
- Wrapping `brindle-remote-protocol` client types into app types (`arch-wire-types-boundary`).

## Decisions

1. **Module layout under `src/server/`:**
   - Top-level `mod server;` in `src/main.rs` holds `agent`, `budget`, `client` (`#[cfg(any(target_os = "linux", windows))]`), `host`, `hosts`, `identity`, `sink`, and `transport`.
   - File rename sequence avoids path collisions: `remote -> server`, `server/client.rs -> server/transport.rs`, `server/local.rs -> server/client.rs`, `server/local -> server/client`.
2. **Direct protocol crate imports:**
   - Dropping `pub use brindle_remote_protocol as protocol;` converts `crate::remote::protocol::...` across `src/` to `brindle_remote_protocol::...`, making every module's protocol crate usage directly visible in source and architecture scans.
3. **Rule lists, seams, and documentation:**
   - Update `PURE_MODULES`, `SEAMS`, and `R4_EXCEPTION` in `tests/architecture.rs` alongside `docs/architecture/{README,functional-core-imperative-shell,ports-and-adapters,process-architecture}.md`, `.claude/rules/app.md`, `docs/c4/3-components-app.md`, `docs/code-map.md`, and `tests/common/server.rs` comments in the same change.
