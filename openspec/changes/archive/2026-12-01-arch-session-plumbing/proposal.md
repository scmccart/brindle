# Proposal

**Depends on:** nothing. `arch-module-order` lists `remote/` naming `terminal/` as an exception until this change lands.
**Next:** nothing depends on it. `arch-remote-module-names` touches the same paths, so the two are best designed together or back to back.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records the second of the nine upward references the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"), and the cohesion problem behind it: `terminal/` is the terminal model and also the plumbing every kind of session shares.

## Why

`terminal/` is named by code that has no terminal:

| Item | In | Named by |
| --- | --- | --- |
| `child_env`, `merged_env` | `terminal/mod.rs` | `remote/local/relay.rs` (a relay launch's environment), `agent/spawn.rs` (an agent's) |
| `cmdline::merge_environment` | `terminal/cmdline.rs` | `remote/local/windows.rs` |
| `GridSize` | `terminal/mod.rs` | `remote/local/relay.rs` |
| `tab_note` | `terminal/tab_note.rs` | `remote/local/connection.rs` |
| `events::{EventGate, Admit, Kind, Merge, Recovered}` | `terminal/events.rs` | `agent/sink.rs` |
| `pace::{Pace, …}` | `terminal/pace.rs` | `agent/mod.rs` |
| `TerminalEvent` | `terminal/mod.rs` | `agent/mod.rs`, which emits `TerminalEvent::Status` and `TitleChanged` as an agent |
| `links::{plan, Plan, Refusal, OpenError}` | `terminal/links.rs` | `agent/markdown.rs`, `agent/view.rs`, `agent/model/dump.rs` |
| `process::LOCAL_ENV_IGNORES_CASE` | `terminal/process.rs` | `agent/mod.rs` |
| `SINK_PANIC` | `terminal/mod.rs` | `agent/sink.rs`, `remote/local/session.rs` |

The first four make the server client name a module above it: `terminal/` is a caller of `remote/` (`Session`, `SessionSink`, `Host`). The rest make the agent zone depend on `terminal/` for things that aren't a terminal's. Either way a reader looking for "what a session's environment is" or "what bounds a zone's event channel" has to know it is filed under the terminal.

## What Changes

- **What a session is started with moves to where sessions are started.** The environment merge (`child_env`, `merged_env`, `cmdline::merge_environment`) and `GridSize` go below `terminal/`, in or beside the server client. That retires `remote/` → `terminal/`.
- **What every zone's feed shares gets a module of its own:** the event gate, pacing, the note line and the sink fault switch. `terminal/` and `agent/` both name it; it names neither.
- **Links in text become their own module:** `links.rs` finds URLs and decides what a click does, for terminal text and for Markdown alike.
- **`TerminalEvent`:** the part an agent emits (status, title) becomes a zone's event, or stays and is renamed for what it is.
- **Docs and the check:** the row leaves the C4 layering table and `arch-module-order`'s exception list; `docs/code-map.md`'s `terminal/` entry splits; `process R9` and `R14` call `EventGate` a terminal's gate, which it no longer only is.

No behaviour, wire, config or state change is intended. These are moves, and each moved file keeps its tests.

Open questions, to answer before a design:
1. **Where the shared feed goes, and what it is called.** `session.rs` is taken (the saved window). A module under `remote/` puts it below both users but files UI-thread pacing under the server client.
2. **The environment's home.** `child_env` reads a `Profile`, so it sits above `config`. Is it the client's (it builds what `SPAWN` carries), or a small module both `terminal/` and `agent/spawn.rs` name?
3. **How far to go.** The first bullet alone retires the exception. The others fix the cohesion problem but move more files. One change, or two?
4. **`process.rs`.** It is a platform seam (`ports R4`'s table) that also holds `LOCAL_ENV_IGNORES_CASE` and the local path style. Does the seam move with the environment, or does only the constant?
5. **Order with `port-to-macos`,** which adds per-platform items to `terminal/process.rs` and the client.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes.

## Impact

- `src/terminal/{mod,events,pace,links,tab_note,cmdline,process}.rs` and their users in `src/remote/local/`, `src/agent/`, `src/terminal_view.rs`, `src/zone_view.rs`, `src/workspace.rs`, `src/main.rs`.
- `tests/architecture.rs`: the pure-module list and the platform seam list name some of these files.
- `docs/architecture/{functional-core-imperative-shell,ports-and-adapters,process-architecture}.md`, `docs/code-map.md`, `docs/c4/3-components-app.md`, `CLAUDE.md`.
