# Proposal

**Depends on:** nothing. `arch-module-order` lists this pair as an exception until this change lands.
**Next:** `arch-wire-types-boundary` decides what the same port carries of the protocol's own types.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records the first of the nine upward references the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): the server client names the agent zone.

## Why

The agent zone is a caller of the server client: `agent/mod.rs` holds an `AgentLink` and names `remote::{AgentStart, Host, SessionKey, Unsupported}`. The client names the agent zone back, in production code:

- `remote/local/connection.rs` and `session.rs` name `agent::model::{NotSent, ReplyError, StartFailure, LINK_DOWN, agent_start}` and `agent::spawn::{AgentSpawnRequest, AgentRestartRequest}`.
- `remote/mod.rs` names the same, and `agent::sink::Sink`: `agent_link(host, start, sink: AgentSink)` takes the zone's concrete sink, then boxes it as a `dyn SessionSink` on its first line.
- `remote/local/agent.rs` is `impl SessionSink for agent::sink::Sink`, 81 lines of forwarding. The terminal's sink implements the same trait in its own module (`terminal/server.rs`).
- `SessionSink::reply` is declared with `agent::model::ReplyError`, so the port every session kind implements is written in one caller's type.

So `remote/` and `agent/` can't be read or tested apart, and a change to the chat model's ledger (`agent/model/ledger.rs`, where `NotSent` and `ReplyError` live) is a change to the connection. What the client names there are plain values, outcomes and requests with no entity, which is why this is a move and not a redesign.

## What Changes

- **Outcomes the client produces move to the client.** `NotSent`, `ReplyError` and `LINK_DOWN` (why a request wasn't sent or answered) and `StartFailure` with `agent_start` (the protocol gate) are the client's own results. They move under `remote/`, with their unit tests (`fcis R8`), and `agent/model/` names them from there, which points down.
- **Requests the client sends are the client's types.** `AgentSpawnRequest` and `AgentRestartRequest` move beside `SpawnRequest` and `AttachRequest`. The pure builders that fill them from a profile (`agent_spawn_request`, `continuing_profile`) stay in `agent/spawn.rs`.
- **The sink is passed as the port.** `agent_link` takes `Box<dyn SessionSink>`, and `impl SessionSink for Sink` moves to `agent/sink.rs`, as the terminal's is in `terminal/server.rs`. `remote/local/agent.rs` goes.
- **Docs and the check:** the row leaves `docs/c4/3-components-app.md`'s layering table and `arch-module-order`'s exception list; `functional-core-imperative-shell.md`'s table of pure modules follows the moved files; `docs/code-map.md`.

No behaviour, dump, wire or state change is intended; the agent e2e cases and the connection's tests pin that.

Open questions, to answer before a design:
1. **Who owns `StartFailure`.** It is the client's gate result and also what the model's phase shows. Does the model keep a phase type of its own and map the client's outcome into it, or name the client's type?
2. **One trait or two.** `SessionSink` has 19 methods. A terminal's sink implements 9 and leaves `transcript`, `reply`, `page`, `conversations`, `attachment`, `upload_progress`, `files`, `running` and `link_down` to their defaults; an agent's implements 17, logs and drops `output`, and leaves `foreground` and `replay_size`. Is it one port with defaults, or a terminal port and an agent port over a shared part (`note`, `replay`, `exited`, `lost`, `failed`, `broken`)? Splitting it is `types R1`'s argument applied to a trait, and makes `Waiting::Agent` and `Waiting::Spawn` hold different sinks.
3. **The tests.** `remote/local/session.rs`'s tests name `agent::transcript`, `agent::shared::StatusFrom` and `agent::conversations::Page` to drive a real agent sink. Do they move to `agent/`, or stay as a test module that pairs the two (which `arch-module-order` question 5 decides)?
4. **Order with open agent changes.** `agents-model-state-ownership` restructures `agent/model/`; this is cheapest before it or folded into it.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes.

## Impact

- `src/remote/mod.rs`, `src/remote/local/{connection,session}.rs`; `src/remote/local/agent.rs` removed.
- `src/agent/model/{ledger,phase}.rs`, `src/agent/spawn.rs`, `src/agent/sink.rs`, `src/agent/mod.rs`.
- `docs/c4/3-components-app.md` (the overview's red line, the server client diagram's, the table row), `docs/code-map.md`, `docs/architecture/functional-core-imperative-shell.md`.
- `tests/architecture.rs`: the pure-module list, and the exception list once `arch-module-order` has landed.
