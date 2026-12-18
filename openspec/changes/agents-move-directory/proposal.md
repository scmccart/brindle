# Proposal

**Depends on:** `profiles-ask-directory` (proposal, for the user's review), whose generalized directory palette (`src/directory_palette.rs`, `ask_directory` for any zone) this change opens for a move; and `agents-session-wording` for its words ("session"). Build those first. It reuses, as they are on main, the fork of `agents-air-session-management`, the restart and continue of `agents-session-recovery`, the option restore of `agents-option-restore` and the clear of `agents-clear-rename`.
**Next:** "Add Directory to Session…" through ACP's `additionalDirectories`, a separate follow-up, not designed here (see below). `agents-git-status` (proposal), when built, reads git state again on the move, which its `DirectoryChanged` trigger already names.

**Status: research done and decided overnight 2026-12-17, for the user's review: build or not.** Decision D8 of the feedback batch. The research found that every agent Brindle runs can be moved with its history except Gemini, but each needs its own route, and the one route that looks universal (restarting the agent with the new directory) silently fails on Antigravity. Proposal, design, specs and tasks are written so the change can be built as is; the first task group is the live checks still open, done on the Windows peer before any code.

## Why

The user: "AGY at least couldn't change its working directory, that's a harsh restriction. I'd like to be able to move working directories. Treat this as research, I need to know what is possible."

An agent session is pinned to the directory it started in. To work in another checkout a person starts a new session there and loses the context, or runs the agent's own `/cwd`-style command where one exists, after which Brindle's breadcrumb, file mentions, client terminals and Continue all still name the old directory.

### What is possible

ACP has no request that changes a session's directory: `session/set_cwd` is "method not found" (-32601) on every agent captured, and no ACP RFD proposes one (the Additional Workspace Roots RFD lists "adding RPC methods" as a non-goal). A `cd` inside a tool call never carries to the next call. ACP v2 says a resume MUST send the session's own directory and lets an agent refuse another; the one protocol-sanctioned way to put a session's history in a new directory is `session/fork` with a new `cwd` (Session Fork RFD: the fork takes `session/new`'s setup options, `cwd` among them).

| Agent | Moves with its history | Does not move | Confidence | Source |
|---|---|---|---|---|
| Claude (claude-agent-acp 0.118.1) | `session/fork`, `session/load` and `session/resume` with the new `cwd`; load and resume reset the model to the default | — | high | live capture; adapter source (`fork-session.ts`: "params.cwd can name a different workspace") |
| Codex (codex-acp 2.16.1) | `session/fork`, `session/load`, `session/resume` with the new `cwd` | — | high | live capture; adapter source (`thread/fork` with "the destination workspace") |
| Copilot (1.0.127) | `session/load` with the new `cwd` from a **fresh** agent process; its own `/cwd DIR` command in the live session | `session/load` in the process that has the session (-32602 "already loaded"); offers no resume or fork | high | live capture; Copilot CLI docs |
| Antigravity (agy 1.5.27) | `session/fork` with the new `cwd` only | `session/load` and `session/resume` **answer success, but its tools keep working in the old directory** (a write landed in the old one): what the user hit | high | live capture |
| Gemini CLI (0.71.1) | none: its sessions are stored per directory, so a load elsewhere should fail as an unknown session; no fork, no directory command in ACP mode | load, resume (not offered) | medium | source reading only (not installed on the capture machine; its login here has expired) |

Live captures: Windows, ACP v1, 2026-12-17, branch `capture/feedback-batch-20261217` at `f0ec50ed` (`docs/research/feedback-batch/README.md`, job A). The raw logs stay on that branch, unmerged: they hold personal data. The full research report, with the ACP schema and adapter source references, is the feedback batch's `research-acp-cwd.md`.

So a move is feasible for Claude, Codex, Copilot and Antigravity with their history, by two different routes, and for Gemini or an agent Brindle doesn't know only as a new session. An agent's success answer can't be trusted to mean the session moved, so which agent takes which route must be an explicit table, not inferred from success.

## What Changes

- A new command, `Move Agent Session to Directory…` (the "Move to Directory…" the user asked for, named as the palette's other agent session commands are), in the command palette of an agent zone whose host's terminal server moves sessions, bindable as `agent_move_session`. It opens the directory palette of `profiles-ask-directory` for the zone's host, without the zone's own directory, and moves the session to the chosen one. It is refused, saying why on the notice line, while a turn runs, a prompt waits, the agent isn't ready, or a fork, clear or move is under way.
- The terminal server picks the route, a pure decision over what the agent offered at `initialize` and a table of known agents:
  - **Fork** (Claude, Codex, Antigravity, and any agent that offers fork): fork the session into the new directory, close the source, and continue the fork in a new agent process started there. The history is kept; the session id changes; the source stays under Agent Sessions… in the old directory.
  - **Reopen** (Copilot; Claude and Codex if they stop offering fork): close the session, then load it with the new directory in a new agent process started there, never one that already has it. The history and the id are kept.
  - **Handoff** (Gemini, agents Brindle doesn't know that don't fork, Antigravity if it stops offering fork): a new session in the new directory. A confirmation says the agent starts fresh; after the move the chat starts over as a `/clear` does, and the prompt input holds a summary Brindle wrote from the chat, which the person reads, edits and sends, or deletes. Nothing is sent to the agent on its own.
  - Antigravity's load and resume are blocked by name: they answer success without moving.
- After a move the session's recorded directory is the new one: the breadcrumb, file mentions, client terminals, later Continues, restored zones and the session listing use it, and it becomes the host's most recent agent directory. The option values the session had (model, mode, effort…) are set back where the agent didn't keep them, as a continued session's are (Claude resets its model on load and resume).
- A move that fails leaves the session in its old directory: a refused fork changes nothing; a new agent that can't start or continue in the new directory leaves the zone ended with the agent's words, and Continue session resumes it in the old directory.
- The wire: `AGENT_MOVE` (client message 80), `WELCOME.move`, `HELLO.move`, the transcript's `moved` event and the session record's `moves` (the route it would take), amending client protocol 4 and the agent checkpoint format in place, per the user's rule that unreleased protocols aren't binding. Because 0.4.0 shipped protocol 4 and its decoder refuses an unknown event kind, the core sends `moved` and `moves` only to a client whose `HELLO` says `move`; any other client gets the moved notice and the record's new directory.
- The session's billing setting (`agents-billing-plan`, when built) is kept on the agent session, so a move's new agent process reports under it as a restart's does; `AGENT_MOVE` carries none of its own.

Not in this change: an "Add Directory to Session…" command, sending ACP `additionalDirectories` (which Claude, Codex and Antigravity take at new, load, resume and fork, and Copilot as its `/add-dir`) so a session reaches another directory without moving. It is a smaller, separate follow-up (a proposal-only change when wanted). Nor does Brindle follow an agent's own `/cwd` or `/cd` typed by the person: ACP has no notification that would tell it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the move command and its directory palette; when a session can't be moved now; the three routes; a moved session's history, directory and options; the handoff and its summary; a move that fails; a chosen directory gone at the move.
- `terminal-server`: the core says it moves agent sessions; a client can move one; what a core restart does to a move.
- `agent-sessions`: "Transcript event forms are fixed for each protocol version" (modified): a new event kind or value in a shipped protocol 4 may go only to a client whose greeting asked for it.

Apart from that one, every requirement is added; none restates an existing one, since `remotes-default-directory`, `agents-git-status` and `agents-session-wording` already modify the directory palette's, the optional requests' and the recent directories' requirements.

## Impact

- `brindle-remote-protocol`: `AgentMove` (`AGENT_MOVE`, 80), `MoveRoute`, `Welcome.move`; protocol notes; transcripts and fuzzing.
- `brindle-transcript`: `Event::Moved`, `Conversation.moves`; encoding tests and fuzzing.
- `brindle-remote-agent`: a pure route decision and the move's steps in the reducer (`acp/reduce/moving.rs`, new); `Restart::Move` through the restart's lifecycle (`core/agents.rs`, `policy::processes::restart_plan`, never joining a running process); the checkpoint's `restart` amended in place; `AGENT_MOVE` and `WELCOME.move` in the core; the fake ACP agent's scripts for real-process tests.
- `brindle`: the command and action (`src/actions.rs`); `DirThen::Move` in `src/workspace/directory.rs`; the pure move model, refusal words and handoff summary (`src/agent/model/moving.rs`, new); the handoff confirmation (the close confirmation's `CloseTarget::Move`); `Agent::directory()` following the session's record; the option store's values copied to a fork's id; recent directories; the dump's `--- move` line.
- Docs: README (moving a session), `docs/code-map.md`, `docs/reference/debug-hooks.md`, `remote-protocol/src/client.rs`'s protocol notes, `docs/manual-checks/README.md` (a real agent moved).
