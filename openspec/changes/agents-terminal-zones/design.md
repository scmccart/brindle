# Design

**Recommendation: hold.** This change stays proposal-only: it builds nothing, writes no delta specs (`.openspec.yaml` sets `skip_specs`) and its tasks only re-check the evidence. The captures it waited for show that no agent we can run calls `terminal/create`, so a terminal zone for an agent's client terminal would be reachable only by the fake agent. Decision 1 gives the evidence, decision 2 what would revive it.

## Context

See proposal.md for why the zone was proposed. The code it would meet, on main at 09a38877:

- **Client terminals exist and are invisible.** `acp::reduce::terminals` holds a session's `Terminals` (the table, the read-back text, the answers), and `server::core::commands` runs each command as a `CommandSession` on the agent's own holder: a PTY of `COMMAND_COLS` by `COMMAND_ROWS` (160 by 50) with `TERM=dumb`, `PAGER=cat` and `GIT_PAGER=cat` first in its environment (`COMMAND_DEFAULTS`), marked by `SessionMeta.agent`, never listed or attached, hung up at a core restart. What it prints reaches the tool row's `Output` item as plain text (`agents-client-terminals` decisions 4, 5 and 9).
- **The captures are already pinned.** `CLIENT_TERMINAL_CAPTURES` in `acp/reduce/mod.rs` replays the four `*-client-terminal.log` fixtures with terminals offered, and `an_agent_offered_terminals_that_never_calls_them_gets_the_session_it_always_had` asserts that none sends a `terminal/` method and none gets a terminal. A new capture added to that list that does call one fails the test's first assertion: that is the tripwire for decision 2.
- **ACP v2 drops the client terminal API.** `agents-acp-v2`'s proposal: in v2 "the client file system, terminal and session modes APIs are gone", replaced by agent-owned terminals reported through `terminal` content, `terminal_update` and `terminal_output_chunk`, which that change maps onto the same `Output` items. The Claude and Codex adapters are building on v2.

### What the agents sent

Every capture offered `clientCapabilities.terminal: true` in `initialize`, allowed every permission and had answers ready for the terminal methods. The `client-terminal` prompts were "Run the shell command `seq 1 4` and tell me its output" and, where the Windows host had no `seq`, "Run `cmd /c echo 1 2 3 4`"; the `edit-run-terminal` prompt asked for a file edit and then `seq 1 4`.

| Agent (capture) | `terminal/*` calls | How the command ran | cwd, env | Output as the client sees it | Duration | Kill, release, background | Interactive |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Antigravity 1.5.17 (`client-terminal`), 1.5.16 (`edit-run-terminal`) | none | its own `run_command`, after `session/request_permission` | none sent (the session's directory); no env | one text block: "Created At / Completed At / Command exited with code N / Command output:", and `rawOutput.exit_code` | about 2 s each | none; `WaitMsBeforeAsync: 5000` in `rawInput` (its own runner goes async after 5 s) | no |
| Claude, `claude-agent-acp` 0.113.0 (`client-terminal`), 0.112.0 (`edit-run-terminal`) | none | its own `Bash` tool, with no client request at all in 0.113.0 | none sent; its stderr notes "Shell cwd was reset to /home/user/scratch" | `_meta.claudeCode.toolResponse { stdout, stderr, interrupted }`, then a console-fenced text block | short (not timed) | none | once, by accident: `cmd /c echo …` (the `/c` mangled by its shell) opened an interactive `cmd` that printed its banner and prompt and ended on its closed stdin; Claude retried as `cmd //c` |
| Codex, `codex-acp` 2.12.1 (`client-terminal`), 2.12.0 (`edit-run-terminal`) | none | its own unified exec through `pwsh -Command`, after its own "Guardian Review" (a `think` tool call); 2.12.0 also made the edit with `sed -i` | `rawInput.cwd` and `_meta.terminal_info.cwd`: the session's directory; no env | its own terminal in the content, `{"type":"terminal","terminalId":"exec-<uuid>"}`, with `_meta.terminal_output_delta` (text with `\r\n`, no escape sequences) and `terminal_exit { exit_code, signal }` | 2 to 3 s (the review's `startedAtMs` to `completedAtMs`) | none | no |
| Copilot 1.0.117 (`client-terminal`) | none | its own shell, after `session/request_permission` (`rawInput.commands: ["seq"]`) | none sent; `rawOutput.contents[].cwd` is the session's directory | text, then "`<shellId: N completed with exit code X>`"; `rawOutput.contents[]` of `shell_exit { shellId, exitCode, cwd, outputPreview }` | short (not timed) | none; it numbers its own shells (`shellId` 0, 1) | no |

What this shows, and how sure it is (`testing R11`):
- **Observed:** none of the four agents, in seven captures across two versions each (Copilot one), called `terminal/create` or any other `terminal/` method. Each ran the command in its own runner; Claude and Codex never asked the client anything.
- **Not exercised:** output limits (`outputByteLimit`), long runs, kill and release, and a command that waits for a person. The prompts were trivial. These columns describe the agents' own runners, not anything Brindle would run.
- **Inferred, not observed:** a harder prompt wouldn't change the route. Each adapter wires its shell tool to its own runner (Antigravity's `run_command`, Claude's `Bash`, Codex's unified exec, Copilot's numbered shells), and the choice didn't depend on the command. The re-capture (tasks.md, 2.1) includes a command that waits for input to test this.
- **Not captured:** Gemini CLI, whose login had expired.

## Goals / Non-Goals

**Goals:**
- Record, with the evidence, why the zone isn't built now, so the question is answered on evidence rather than forgotten.
- Say what would revive it, and keep the answers to the proposal's open questions so a revival starts from them.

**Non-Goals:**
- Any change to code, wire, config, checkpoints or specs.
- A view of an agent's own terminal (Codex's `exec-<uuid>`, ACP v2's agent-owned terminals): decision 3.
- Removing or changing `agents-client-terminals`' client terminals: they cost an agent that ignores them nothing, and the fake agent keeps them tested.

## Layer map

Nothing changes in any layer: no crate, module, protocol, config key or view. The tripwire test already exists (`acp/reduce/mod.rs`, pure reducer tests). A revival's layer map is sketched in decision 4.

## Decisions

### 1. Keep the change proposal-only (decided by the implementer, flagged)

The proposal waited for real agents to be seen calling `terminal/create`. They were seen not calling it:
- **No caller.** All four agents we can run handle commands themselves (table above). The zone would show only the fake agent's commands. `agents-client-terminals` shipped its client terminals anyway because an offer an agent ignores costs nothing; a zone costs a great deal.
- **The API has no future.** ACP v2 removes the client terminal methods. The adapters that might have adopted them in v1 (Claude, Codex) are moving to v2, so the chance that one starts calling `terminal/create` is shrinking.
- **The cost is large.** Each of the proposal's five open questions is a real change: an agent's command made visible to clients while the agent owns its life (`LIST`, `ATTACH`, the sessions palette, `types R9`'s envelopes), a resize that changes the agent's read-back, adoption across a core restart (`process R2`, `R12`, against `agents-client-terminals` decision 5), a layout in the agent's tab, and UI with no settled shadcn/ui counterpart (decision 4's gaps).
- *Rejected:* building it now on the fake agent alone. It would add protocol, core and UI surface (`process R4`–`R6`) that no real agent reaches, and would have to be re-checked against whatever v2 does with terminals.
- *Rejected:* withdrawing the change. The question it records (a command that wants a person never gets one) is real; it stays open, held, so it is revisited on evidence.

### 2. What revives it (decided by the implementer)

Either of these, seen in a capture:
- **A v1 agent calls `terminal/create`.** Adding its capture to `CLIENT_TERMINAL_CAPTURES` fails `an_agent_offered_terminals_that_never_calls_them_gets_the_session_it_always_had` at "an agent called a terminal method". That failure is the signal: move the capture to its own test, and revive this change with `openspec-update-change`.
- **ACP v2 lets a client write to an agent-owned terminal.** Then the zone would show the agent's own terminal, not one Brindle runs, and its answers differ from decision 4's: the session lives in the agent, not in a holder. This is recorded for `agents-acp-v2` to notice; it isn't specified here.

A capture where the agent still runs commands itself, even one that waits for input, keeps the hold.

### 3. No read-only view of an agent's own terminal instead (decided by the implementer, flagged: UX)

Codex streams its own command's output (`terminal_output_delta`), and ACP v2 makes that the norm. One could draw such a stream with Brindle's emulator, in a zone or in the row, rather than as filtered text. Not now: no capture shows escape sequences in that stream (Codex sends plain lines with `\r\n`), so the emulator would draw what the row's `Output` item already shows, and no one could type into it. If a capture shows screen output (progress bars, full-screen programs) in an agent's own stream, that is its own proposal-only change, not this one.

### 4. If revived: the recommended answers (a sketch, not binding)

So a revival starts from answers, here are the implementer's recommendations to the proposal's open questions, each to be confirmed then:
1. **Sharing the session.** The command stays the agent's (`SessionMeta.agent`) and stays out of `LIST` and the sessions palette. Brindle attaches it only through the agent session that owns it (a new message carrying the agent session and the terminal id, in a new negotiated client protocol version, `process R4`), so no other client can name it. Closing the zone detaches; it never kills. Only the agent's `kill` or `release`, or the agent's end, ends the command.
2. **Size.** The zone may resize the PTY while attached, and the PTY returns to `COMMAND_COLS` by `COMMAND_ROWS` when the zone detaches. The agent's read-back is the plain filter's text, which already joins a line's carriage returns; lines wrapped at the zone's width are an accepted cost, said in the spec.
3. **When it opens (UX).** On demand only: a control on the tool row's `Output` item opens the zone. No auto-open on "seems to wait": a heuristic that moves focus or the layout while the user reads is worse than a click. The row may say the command is waiting, if the core can tell (no output for a while, the process in the foreground reading its terminal), as a hint beside the control.
4. **Layout (UX).** The zone opens as a terminal zone beside the agent zone in the same tab (`zones-mixed-tabs`), one zone per command, reusing the open zone when the user opens the same command again. When the command ends, the zone stays, showing its last screen and the exit status, until the user closes it.
5. **Core restarts.** A command with an attached zone is worth adopting rather than ending, which needs the read-back in the checkpoint and the reattach by key that `agents-client-terminals` decision 5 rejected. Decide this with evidence of how long real agents' commands run.

**Design system, if revived.** The terminal zone itself exists. Two parts would need a counterpart at the pinned reference before they're built (`design R1`–`R3`): the open control on the `Output` item (likely shadcn/ui `Button`, ghost, icon size, in AI Elements' `Tool` output) and the "waiting for input" hint (likely `Badge`). Both are gaps to put to the user then. Nothing a person sees changes in this change, so it has no design system table (`design R2`).

## Risks / Trade-offs

- [An agent starts calling `terminal/create` and its commands wait for a person] → `agents-client-terminals` already bounds it: `TERM=dumb` and no pager keep the common cases from waiting, the agent can `kill` or `release`, and its end ends the command. The re-capture's tripwire (decision 2) says when to revisit.
- [The captures go stale as the adapters move] → tasks.md 2.1 asks for fresh ones, with a command that waits for input.
- [The hold is read as "won't do"] → the change stays open and unarchived while held (tasks.md, "Workflow follow-up"), and the proposal's status says so.

## Migration Plan

None: nothing changes.

## Open Questions

None that change this change. The answers in decision 4 are confirmed only on a revival.
