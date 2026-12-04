# Proposal

**Depends on:** nothing.
**Next:** nothing depends on it. `arch-session-plumbing` and `arch-client-port-types` move items in and out of the same module, so a rename is cheapest after them.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records a cohesion problem the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): `src/remote/` holds four things under names that say something else.

## Why

`src/remote/` was named when it held remote tabs. Since the terminal server took every tab (`process R17`), it holds:

| What | Where | What the name says |
| --- | --- | --- |
| The server client: connections, sessions, the sink port, uploads, upgrades | `remote/local.rs`, `remote/local/` | "local", though it is the client of every endpoint's server, remote ones included |
| An endpoint's transport and helper deployment: the `ssh` and `exec` commands, copying the helper | `remote/client.rs` | "client", though it is not the client |
| Which endpoint a session is on, and how each stands | `remote/host.rs`, `hosts.rs`, `identity.rs` | fits |
| The protocol crate under another name, `AgentLink`, `agent_link` and the helper lookup | `remote/mod.rs` | `remote::protocol` reads as a module of the app and is `brindle-remote-protocol` |

The cost shows wherever the code is described. The C4 page has to say "the module names mislead here"; `ports-and-adapters.md`'s seam table lists "the app's connection to a server" as `src/remote/local/{unix,windows,pipe}.rs`; and a local tab's whole path runs through a module called `remote`. `remote::protocol` also hides which modules depend on the wire: 10 files of `agent/` reach the protocol crate through it.

## What Changes

- **The modules are named for what they hold:** the server client, an endpoint's transport, and endpoint identity, each under a name of its own.
- **The protocol crate is named as itself,** or re-exported from one obvious place, so a reference to it reads as one.
- **Everything that cites the old paths follows:** `tests/architecture.rs` (the platform seam set and the `ports R4` exception list name `src/remote/local.rs` and `src/remote/mod.rs`), the architecture docs that cite them, `CLAUDE.md`, `.claude/rules/`, `docs/code-map.md`, `docs/c4/`.

No behaviour, wire, config or state change: a rename and nothing else.

Open questions, to answer before a design:
1. **The names.** `server_client/` (or `client/`) for `remote/local/`; `transport.rs` (or `deploy.rs`) for `remote/client.rs`; `endpoint/` for `host.rs`, `hosts.rs` and `identity.rs`. Does `remote/` stay as their parent, or do they become top-level modules?
2. **`budget.rs`.** The input budget bounds what waits for a session. It belongs with the client.
3. **Thread names and log targets.** `server-reader`, `relay-reader` and the `brindle::remote::…` log targets are what users grep in a log. Do they follow the modules, and is that a change worth a line in the changelog?
4. **Is it worth it.** A rename touches every open branch. If `port-to-macos` or an agent change is in flight, wait; if the names are judged tolerable with the C4 page explaining them, close this change with that recorded.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes.

## Impact

- `src/remote/**` and every `use crate::remote::…` in `src/` (about 30 files).
- `tests/architecture.rs`; `docs/architecture/*.md`; `docs/code-map.md`; `docs/c4/`; `CLAUDE.md`; `.claude/rules/`.
- Open branches that touch `src/remote/`.
