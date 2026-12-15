# Proposal

**Depends on:** `agents-air-session-management` (its fork: `AGENT_FORK`, `session/fork`, `AGENT_FORKED`, the open-in question, and a new zone continuing the fork).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-15).** Proposed on 2026-12-14 as `agents-fork-shared-process`, to fix Codex's fork by opening the fork in the source zone's agent process, as Zed does. On 2026-12-15 the user broadened it: zones running the same agent profile on the same host share one agent process, with a fork as one case, to start fewer processes. It has no design, specs, or tasks yet.

## Why

**Brindle starts one agent process per zone.** Each agent zone spawns its own ACP adapter. Claude's adapter, for example, is a Node process with the Claude Code SDK. Five Claude zones on one machine are five processes, and each zone pays for a spawn and an `initialize` before its first prompt.

**ACP lets one connection carry many sessions.** Every `session/new`, `session/load`, `session/resume`, and `session/fork` carries its own working directory and MCP servers, and every message names its session. Zed relies on this: it runs one process per agent server and opens every conversation over it (`crates/agent_servers/src/acp/v2.rs`, read only to learn the approach; Zed is GPL-3.0). claude-agent-acp and codex-acp both serve several sessions on one connection.

**Codex's fork fails because of the one-process model.** `agents-air-session-management` (decision 5) forks in the source zone's agent process, closes the fork there with `session/close`, and continues it in a new zone with its own agent process. That works with Claude. With Codex the new zone fails:

- The new process's `session/load` of the fork is refused with `-32600`, `data.reason: "thread_active_writer"`. The zone shows "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client …".
- Codex keeps the fork thread's writer in the process that forked it until that process exits. `session/close` of the fork is answered `{}` but doesn't release it. The same happens after a 15 s wait, with `session/resume` in place of `session/load`, and on codex-acp 2.14.1. It was reproduced outside Brindle with `scripts/capture-air.py` (the Windows real-agent checks of 2026-12-14, main 79c2fa53).
- With a shared process the fork's zone is another session in the process that made it, so the writer never has to move.

## What Changes (to design)

- **One process per agent profile and host.** Zones whose sessions would run the same command, arguments, and environment on the same host share one agent process, each zone its own ACP session over that connection. Different agents (Claude and Codex), different profiles, and different hosts never share.
- **Forks:** a fork's zone opens the fork in the source's process and keeps it there, not closing it with `session/close`.
- **The terminal server:** how the core holds one agent process with several sessions, each with its own zone, log, checkpoint, slot, and turn, where today a session and its process are one; and how the checkpoint and the holder keep a shared process and its sessions across a core restart and an upgrade.
- **Lifetimes:** the process starts with the first session that needs it and ends after the last one closes (or after an idle time). Stop and `/exit` in a zone end that zone's session only.
- **Failures:** a crash or a hang of the shared process reaches every zone on it. What each zone shows, and how they restart (together, or each into a new process).
- **Logins and restarts:** one process is logged in once, so the zones sharing it share that account. A restart for a login restarts the shared process, and with it every zone's session.
- **Agents that don't cope:** a per-agent or per-profile setting that keeps one process per zone for an agent that misbehaves with many sessions.
- **What the zone and the wire show,** if anything: that a zone's agent is shared, and with how many sessions.

## Open questions

- **Scope of sharing:** every zone of a profile on a host by default, or opt-in per profile? And whether the remote agent helper (`brindle-remote`) shares the same way on its host.
- **Blast radius:** is a crash taking several zones down acceptable by default, or should sharing cap the sessions per process?
- **Restart policy:** after a crash, do all the zones restart into one new process, or does each restart on demand?
- **Process lifetime:** end the process when its last session closes, or keep it warm for a while to make the next zone start faster?
- **Codex upstream:** whether to report to codex-acp that `session/close` doesn't release the thread's writer. It wouldn't matter once forks share the process, but it affects agents with sharing turned off.
