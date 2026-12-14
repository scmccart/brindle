# Proposal

**Depends on:** `agents-air-session-management` (its fork: `AGENT_FORK`, `session/fork`, `AGENT_FORKED`, the open-in question, and a new zone continuing the fork).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-14).** Raised by the real-agent checks of `agents-air-session-management` on Windows (main 79c2fa53, codex-acp 2.14.0 and 2.14.1). The user chose on 2026-12-14 to share the agent process, as Zed does, over restarting the source agent or refusing Codex's fork. It has no design, specs or tasks yet.

## Why

`agents-air-session-management` (decision 5) forks in the source zone's agent process, closes the fork there with `session/close`, and continues it in a new zone with its own agent process. That works with Claude. With Codex the new zone fails:

- The new process's `session/load` of the fork is refused with `-32600`, `data.reason: "thread_active_writer"`. The zone shows "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client …".
- Codex keeps the fork thread's writer in the process that forked it until that process exits. `session/close` of the fork is answered `{}` but doesn't release it. The same happens after a 15 s wait, with `session/resume` in place of `session/load`, and on codex-acp 2.14.1. It was reproduced outside Brindle with `scripts/capture-air.py`.
- The captures missed it because the fork scenario loaded the forks only after the forking process had exited.

Zed doesn't meet this. It runs one agent process per agent server and opens many sessions over it. Its `fork_session` sends `session/fork` on that connection, and then opens the fork by resuming it on the same connection (`crates/agent_servers/src/acp/v2.rs`, read only to learn the approach). Brindle runs one agent process per zone, so a fork has to change processes, and Codex refuses that.

## What Changes (to design)

- A fork's zone uses a second session in the source zone's agent process, not a process of its own: the fork is opened (resumed or loaded, with its replay) on the same connection, and is not closed there.
- How the terminal server's core holds one agent process with several sessions, each with its own zone, log, checkpoint, slot, and turn. Today a session and its process are one.
- Lifetimes: what happens to the fork's zone when the source zone closes, stops, restarts, or `/exit`s, and the other way round. What a crash of the shared process does to both zones. Whether either zone can be continued alone afterwards (in a process of its own once the writer is free).
- Restarts and upgrades: how the checkpoint and the holder keep a shared process and its sessions across a core restart and an upgrade.
- Whether this applies only where it is needed (Codex, or any agent whose fork can't move) or to every fork, and whether Claude's forks, which move fine today, change.
- What the wire and the zone show, if anything: a zone whose agent is shared, and a Stop that ends only its own session or the shared process.

## Open questions

- **Scope:** every fork in the source process, or only for agents that hold the writer (detected how: by agent, by a declared capability, or by the refusal's `thread_active_writer`)?
- **Closing the source:** when the source zone closes, does the shared process stay for the fork's zone, and does the source's session get `session/close`?
- **Stop and restart:** does Stop or a restart in either zone end the other's turn, and does a restart for a login restart both?
- **Other sessions in one process:** should this also cover other ways two zones could share an agent (a second conversation opened from Agent Conversations…), or stay with forks?
- **Codex upstream:** whether to report to codex-acp that `session/close` doesn't release the thread's writer, which would let the current design work unchanged.
