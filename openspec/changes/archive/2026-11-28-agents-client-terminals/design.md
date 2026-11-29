# Design

## Context

See proposal.md for why. The code this change meets, on main at 3542577f:

- **The reducer answers every agent request it doesn't know `-32601`.** `forms::RequestKind` is `Permission` or `Unoffered`; `reduce/mod.rs`'s `message` writes `Request::Error { refusal: MethodNotFound }` for the second. `v1::encode`'s `initialize` offers `{"auth":{"terminal":true},"session":{"configOptions":{"boolean":{}}}}` and nothing else.
- **The tool row already shows a terminal's output.** `reduce/tools.rs`'s `ToolBook.outputs` keeps an `OpenOutput { entry, item, filter }` per terminal id: a `{type: "terminal", terminalId}` content item opens an `Output` item in its tool entry, and text reaches it as `Event::ToolOutput` through `plain::feed`. Codex fills it from `_meta` (`agents-tool-content` decision 6). An `Output` item keeps a 64 KiB suffix (`ITEM_LIMIT`), and a call holds at most three (`agents-event-bounds` decision 3).
- **Programs live in holders.** The core runs no program itself (`process R1`, `R2`): a terminal session is a holder's PTY session (H1 `SPAWN`), an agent a pipe session (`SPAWN_PIPES`). A held session's `meta` is opaque JSON the holder stores and hands back in `WELCOME` (`SessionMeta`).
- **The agent's environment.** `SPAWN_AGENT` and `AGENT_RESTART` carry the agent's complete environment, which the core passes to the holder and then forgets.
- **Checkpoints are deltas.** `acp::checkpoint` writes a base and segments; a field small and bounded is written whole in every record, a larger one only when it changed (`agents-checkpoint-deltas` decision 4). A whole checkpoint is at most `LARGEST_CHECKPOINT`, about 12.7 MiB under the holder's 64 MiB (`acp::limits`' I2).
- **Who calls `terminal/create`.** `agents-tool-content` task 1.1 offered `clientCapabilities.terminal: true` to claude-agent-acp 0.112 (Haiku), antigravity 1.5.16 and codex-acp 2.12.0, each asked to run `seq 1 4`: none called `terminal/create` (`*-edit-run-terminal.log`). Copilot wasn't captured (its `session/new` failed there). No later capture offers the capability: the `*-attach-*` logs of `agents-prompt-context` (claude 0.113, codex 2.12.1, copilot 1.0.117, agy 1.5.17) offer `auth.terminal` only. So no agent we can run is known to use it; the capture request in the report asks again (decision 2).
- **Versions.** No release since v0.3.0 has the terminal server, so client protocol 4, H1 3 and checkpoint format 2 are unreleased and are amended in place (`git tag`: v0.3.0 is the last; CHANGELOG.md's 0.3.0 predates `remote-protocol`).

## Goals / Non-Goals

**Goals:**
- A v1 agent whose profile allows it can run commands through the terminal server, read their output, wait for, kill and release them, as ACP's `terminal/*` methods say.
- What it runs is shown in the tool call that embeds the terminal, through the `Output` item the zone already draws.
- Every such command is bounded (how many, how much output kept) and ends with the agent that started it.

**Non-Goals:**
- A terminal zone of its own for an agent's command, or typing into one (a follow-up, decision 4).
- Keeping an agent's commands across a core restart or an upgrade (decision 5).
- `fs/*` (decision 7), ACP v2's agent-owned terminals (`agents-acp-v2`), a size or a signal name for the command.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `SpawnAgent.terminals`, `AgentRestart.terminals` | codec, additive | `brindle-remote-protocol` `client.rs` |
| `SessionMeta.agent` (the agent's key on a command's held session) | codec, additive | `brindle-remote-protocol` `holder.rs` |
| `TerminalRequest` (the five requests as Brindle's own forms), the `terminal` offer | pure types | `brindle-remote-agent` `acp/forms.rs` |
| Decoding the five requests, encoding their answers and `clientCapabilities.terminal` | pure, version | `acp/v1/{decode,encode}.rs`, through `acp/dialect.rs` |
| The agent's terminals: the table, the read-back buffer, the answers, the bounds, the ops for the shell | pure, takes `now` | `acp/reduce/terminals.rs` (new), `reduce/mod.rs`, `reduce/tools.rs` |
| The bounds (`MAX_TERMINALS`, `TERMINAL_OUTPUT_LIMIT`, `MAX_TERMINAL_REQUESTS`, `MAX_TERMINAL_ENV`) and I2's new terms | pure consts | `acp/limits.rs` |
| The terminals' checkpoint fields | pure | `acp/checkpoint/{state,adopt}.rs` |
| The agent's commands as held PTY sessions: placing, routing holder events, pausing, hanging up, adoption | shell (loop handler) | `server/core/commands.rs` (new), hooks in `core/{holders,sessions,agents}.rs` |
| The profile key `terminals` | config | `src/config.rs`, `src/agent/spawn.rs`, `src/remote/local/{connection,session}.rs` |
| The fake agent | test binary | unchanged: its `send` and `expect-response` steps already script `terminal/*` |

References keep their direction (`ports R1`): nothing new names another crate, and only `acp/v1/` names the schema crate's terminal types (`ports R14`). No platform code changes: the command is a PTY session, which both platforms' holders already run (`ports R4`, `R5`). The holder doesn't change (`process R1`).

## Decisions

### 1. Offer `terminal` to v1 agents, with a profile key to turn it off (decided by the implementer, flagged)

The user moved this change to the front, so the question is how to bound it. `initialize` offers `clientCapabilities.terminal: true` when the session's spawn asks for it, and the reducer answers `terminal/create`, `terminal/output`, `terminal/wait_for_exit`, `terminal/kill` and `terminal/release`. Without the offer they stay `-32601`, as today.

- **The key.** An agent profile's `terminals` (a boolean, default `true`) says whether its agent is offered terminals. Brindle sends it as `SpawnAgent.terminals` and `AgentRestart.terminals`, each `#[serde(default, skip_serializing_if = "is_false")]`: absent means not offered, so a client that doesn't send it gets today's behaviour, and every existing encoding stays byte for byte (`process R5`). `terminals` on a terminal profile is a config error naming the profile ("`terminals` applies only to agent profiles"), so a key that would do nothing doesn't load silently (`types R1`).
- **The bound it removes.** `agents-sessions`' Risks and decision 13 say an agent "can't make [the core] read files or run commands (no `fs`, no `terminal`)". With the offer, an agent can make the terminal server run any command, as the agent's user, with the agent's environment, on the agent's host (decision 3). The `fs` half stays (decision 7). Nothing else of decision 13's bound changes: permission answers still come from a person, pending requests are capped, the log is bounded, and the commands are capped too (decision 6).
- **Why it is acceptable.** The command runs with exactly the authority the agent process already has: the same user, environment and host, which the agent can use to run anything itself. It gains the agent no privilege. What it loses is the agent's own sandbox, if it has one (decision 3).
- *Rejected:* offering it with no key (a user who relies on an agent's sandbox, such as Codex's read-only mode, couldn't keep it), and a global `[agent]` key (the choice belongs to the agent, so to its profile).

### 2. Who uses it (decided by the implementer, flagged)

No agent we can run is known to call `terminal/create` (Context). The change goes ahead anyway: the user wants it, Zed's ACP agents (the protocol's reference client) use it, and an agent that doesn't call it sees an offer it ignores, which the three captures show is harmless. The fake agent plays the requests for every test. The report carries a capture request (Copilot, which wasn't captured, and the newest Claude adapter, Codex and Antigravity, with `clientCapabilities.terminal: true`), to be recorded here under "As built" when it is answered; it changes no requirement either way.

**Answered (2026-11-28, `capture/client-terminals`):** with `clientCapabilities.terminal: true` in `initialize`, asked to "Run the shell command `seq 1 4` and tell me its output" (then, where `seq` found no command on the Windows host, "Run `cmd /c echo 1 2 3 4`"), every permission allowed and canned answers ready for the terminal methods, **no agent called any `terminal/*` method**: Claude (`claude-agent-acp` 0.113.0), Codex (`codex-acp` 2.12.1), Copilot (1.0.117) and Antigravity (`agy acp` 1.5.17). Claude and Codex made no client request at all (Codex ran the command through its own `pwsh` and Claude through its own shell tool); Copilot and Antigravity asked only `session/request_permission`, then ran it themselves. The change ships anyway, for the reasons above. Codex puts its **own** terminal in a tool call's content, `{"type":"terminal","terminalId":"exec-<uuid>"}`, with its output in `_meta` (`terminal_info`, `terminal_output_delta`, `terminal_exit`): such an id is the agent's, never one of Brindle's `brindle-N` terminals, and `an_agent_offered_terminals_that_never_calls_them_gets_the_session_it_always_had` (`acp/reduce/mod.rs`, replaying the four captures in `remote-agent/tests/fixtures/acp/` with terminals offered) pins that the row shows it as before, with no terminal created. It passed on its first run, so it is a regression test.

### 3. Where the command runs: the agent's own host (user decision, 2026-11-28)

An agent's terminal runs on the agent's own host, in the terminal server that runs the agent: this machine for a local profile, the remote host for an SSH profile, inside the container for a container profile. It runs as the agent's user, with the agent's environment (the `SPAWN_AGENT`'s or `AGENT_RESTART`'s, with the request's `env` set over it) and in the directory the agent asks for (`cwd`, absolute; the session's directory when the request names none).

**It bypasses any sandbox the agent applies to its own commands.** An agent that runs a command itself may confine it (Codex's `read-only` and `workspace-write` modes, Claude Code's permission modes). A command it hands to the client runs outside all of that: the terminal server runs it as the agent's user with nothing in between. A user who relies on such a sandbox turns `terminals` off for that profile. The README's profile key says so.

### 4. On a PTY in the terminal server, shown in the tool row (decided by the implementer, flagged)

- **A PTY, not pipes.** A command's stdout and stderr interleave on a terminal as a person would see them, which is what `terminal/output` returns; a pipe session keeps only a 16 KiB stderr tail at the exit (`agents-sessions` decision 2). The PTY is a held session of an ordinary H1 `SPAWN`, so the holder is unchanged (`process R1`). Its size is fixed at 160 columns by 50 rows (`COMMAND_COLS`, `COMMAND_ROWS`): ACP names no size, and a wide terminal keeps ConPTY and width-aware programs from breaking lines.
- **Its output.** The command's bytes go through `plain::feed` once (escape sequences removed, a line's carriage returns resolved) into the terminal's read-back text, which `terminal/output` returns. The same text feeds the tool row: when a tool call's content names the terminal (`{type: "terminal", terminalId}`), the row's `Output` item is opened with the command line and directory, seeded with the read-back text so far (its last `ITEM_LIMIT`), and appended to as more comes, with the exit status at the end. So nothing new reaches the transcript, the wire or Brindle: the zone shows it as it shows Codex's output today.
- **Independent bounds.** The read-back text is bounded by the request's `outputByteLimit` (decision 6), kept in the reducer, and never in the log. The row's item keeps its 64 KiB suffix and a call its three outputs (`agents-event-bounds` decision 3); what the agent reads back doesn't depend on either.
- *Rejected:* the command's own terminal zone, drawn by the emulator, that the user could type into. It needs a terminal session the agent shares with a person, a layout, and a lifetime rule for the zone: a follow-up change (`agents-terminal-zones`, proposal only).

### 5. Lifetime: the agent's process (decided by the implementer, flagged)

A command lives at most as long as the agent process that created it.
- `terminal/release` ends it if it runs, and forgets it: its id is unknown from then on.
- The agent's exit, its loss with its holder, its hang-up for a restart, and its session's end (`CLOSE`, `KILL`, `STOP`) end every command it still has. Pending requests then get no answer: no process is left to read one. A fault in the session's ACP handling (`process R3`) ends them too; it doesn't answer them either, since a failed session sends the agent nothing but permission cancellations (agent-sessions' "A faulty agent is confined to its session").
- **A core restart or an upgrade ends them.** The command's PTY session lives in a holder and outlives the core, but its read-back text and exit live only in the core's memory. The smallest safe answer: the new core hangs up every held session marked as an agent's command (`SessionMeta.agent`) when it adopts the holder, and keeps none of them; the agent's checkpoint holds the terminals' ids and the agent's requests still waiting (decision 8), so the adopted reducer answers each waiting request with an error ("the terminal server restarted and ended the command"), closes their rows' outputs, and adds one warning notice to the log. Later requests naming those ids get the unknown-terminal error. An upgrade mid-build kills that build; the agent sees why and can run it again.
- **A Brindle crash or quit** changes nothing: the commands belong to the agent session, which runs detached.
- **Listing.** A command is no session of its own: `LIST`, `brindle-remote list`, `ATTACH` and the sessions palette never show it, and no client message can name it. It counts towards its holder's sessions in the holder, not in the core's `STATUS`.
- *Rejected:* keeping commands across core restarts. It needs each command's read-back text in the checkpoint (up to `MAX_TERMINALS` × 1 MiB), the PTY's output tail replayed through the filter, and a reattach of held sessions to an agent by key. That is a follow-up if real use shows upgrades killing long builds.

### 6. Limits (decided by the implementer, flagged)

| Bound | Value | Past it |
| --- | --- | --- |
| terminals an agent session holds (created and not released, running or exited) | `MAX_TERMINALS` = 8 | `terminal/create` is answered with an error naming the limit |
| read-back text a terminal keeps | the request's `outputByteLimit`, at most and by default `TERMINAL_OUTPUT_LIMIT` = 1 MiB | truncated from the front at a character boundary; `truncated: true` |
| the agent's terminal requests waiting for an answer (a create before its start, a wait before the exit) | `MAX_TERMINAL_REQUESTS` = 16 | answered with an error at once |
| the environment kept for commands | `MAX_TERMINAL_ENV` = 256 KiB encoded | the capability isn't offered, and the core logs why |
| a request's command line (command, arguments, environment, directory) | the line bound (`MAX_LINE`, 8 MiB) | as any line |

So an agent session's terminals hold at most 8 MiB of text in the core's memory, beside its log. An `outputByteLimit` over 1 MiB is clamped: ACP lets a client keep "slightly less than the specified limit", and the `truncated` flag tells the agent.

### 7. `fs` stays out (decided by the implementer, flagged)

`fs/read_text_file` and `fs/write_text_file` stay `-32601`. They would let an agent read and write files through the client, which in ACP's model means the editor's unsaved buffers; Brindle has none, so they would only duplicate what the agent does itself. A follow-up proposal-only change (`agents-client-fs`) records the question, as ACP v2 drops it too.

### 8. The reducer owns the terminals (`fcis R1`–`R3`, `types R1`)

`acp/reduce/terminals.rs` holds the session's `Terminals`:

```rust
pub struct Terminals {
    offer: Offer,                       // Off | On { env: BTreeMap<String, String> }
    next: u64,                          // the next id: brindle-<next>
    live: BTreeMap<String, Terminal>,   // by id, at most MAX_TERMINALS
}
struct Terminal {
    command: String, cwd: String,       // the row's command line and directory
    state: Run,                         // Starting { create: Id } | Running | Exited(Ended)
    text: Readback,                     // plain::State, the kept text, its limit, truncated
    waits: Vec<Id>,                     // wait_for_exit requests not yet answered
}
enum Ended { Exit { code: Option<i32> }, Lost }
```

- `Starting` carries the create request's id, so a terminal can't be running and still owe its create's answer; `Exited` carries how it ended, so there is no exit without an end. `Offer::Off` has no environment.
- **Requests** (`RequestKind::Terminal(TerminalMethod)`, decoded by the dialect into `forms::TerminalRequest::{Create { command, args, env, cwd, limit }, Output, Wait, Kill, Release}`): a create gets the next id, a `TerminalOp::Start` for the shell, and its answer once the shell steps `Input::Command(CommandEvent::Started)` (or an error at `Failed { message }`, its message "cannot run …" as the holder says). `output` answers at once with the read-back text and, once exited, the exit status; `wait_for_exit` at once once exited, else when it exits; `kill` asks the shell to hang it up and answers `{}` at once; `release` does the same and forgets it, answering any wait still pending with the released error.
- **Refusals** are `forms::TerminalRefusal::{NotOffered, BadParams, Unknown, TooMany, Busy, StartFailed(message), Released, Lost}`, each with its code and text in `v1::encode` (`ports R14`): `-32601` for the first, `-32602` for bad params and unknown ids, `-32603` for the rest.
- **Events from the shell** are `Input::Command(CommandEvent::{Started, Failed { message }, Output { bytes }, Exited { code }, Lost })`, each naming its terminal id. One for an id the table doesn't hold (released, or of an earlier process) is ignored.
- **The shell's ops** are `Output::commands: Vec<TerminalOp>`, `TerminalOp::{Start { terminal, command, args, env, cwd }, End { terminal }}`, applied after the stdin and before the hang-up. `Start`'s `env` is already the agent's environment with the request's set over it.
- **The row.** `tools.rs`'s output handling asks the table whether an id is one of its terminals: a content item naming one opens its output with the command line and directory and seeds it; the terminal's later output and exit go to that open output. The agent's `_meta` forms for the same id (none known) are left as they are.
- **Ending with the process.** `exited`, `lost`, a restart's hang-up and a fault call `Terminals::end_all`, which returns an `End` for each live terminal and forgets them all; nothing is answered.
- **Exit statuses.** The holder's `EXITED` carries an exit code or none (a signal); ACP's `exitStatus` is `{exitCode, signal}`. A code is sent as `exitCode` (Windows codes as their unsigned value), none as both `null`, since the holder doesn't say which signal; the row shows the code, or none.

### 9. The core runs each command as a held PTY session (`process R1`, `R2`, `R8`, `R9`)

`server/core/commands.rs` keeps `Core.commands: BTreeMap<SessionId, Command>`, apart from `Core.sessions`, so nothing that lists, attaches or answers clients sees a command:

```rust
struct Command { agent: SessionId, terminal: String, life: CommandLife, paused: bool }
enum CommandLife { Waiting(h1::Spawn), Placed { holder: Token, hung_up: bool }, Running { holder: Token, hung_up: bool }, Orphan { holder: Token } }
```

- **Start:** a `TerminalOp::Start` allocates a session id (shared with sessions, so a holder never sees two programs under one id), builds the H1 `SPAWN` (the PTY size of decision 4; `meta` a `SessionMeta` with the command line, the directory, a fresh key, `policy: kill` and `agent` the agent session's key) and waits for placement beside the waiting spawns (`place_waiting`, `SpawnMode::Pty`). While the core stops or steps down it fails at once ("the terminal server is stopping").
- **Holder events** for a command id (`SPAWNED`, `SPAWN_FAILED`, `OUTPUT`, `EXITED`, the holder's loss) step the owning agent with the matching `CommandEvent`, under the same `catch_unwind` as every agent step (`process R3`); `SPAWN_FAILED`, `EXITED` and the loss forget the command. A command whose agent is gone or no longer running is hung up and kept as `Orphan` until its `EXITED`.
- **Backpressure (`process R9`):** a command's output becomes `ToolOutput` events for the agent's attached client, so when the core pauses the agent session for its client (past 1 MiB queued), it pauses the agent's commands too, and resumes them together. A paused command's program blocks on its PTY, as a paused terminal's does.
- **`End`** hangs the command up once (`HANGUP`); a waiting one is dropped. `STOP` hangs every command up.
- **Adoption:** a `WELCOME` session whose meta has `agent` becomes an `Orphan` and is hung up at once; it is never a `Session`. Its checkpoint and tail are read and dropped as for any unknown id.
- **No checkpoint** is written for a command (decision 5): the holder keeps its tail to `TAIL_LIMIT`, then truncates, which bounds it.

### 10. The checkpoint (`agents-checkpoint-deltas` decision 4)

Two fields, both left out when there's nothing to say:

| field | holds | in a segment |
| --- | --- | --- |
| `terminal_env` | the offer's environment (`On`), as a sorted JSON object | never: only the base writes it. It changes only with a respawn, after which the next record is a base (`Agent::restarted` forgets what is stored) |
| `terminals` | `{ next, live: [id], waiting: [request id] }` | always, whole: at most 8 ids of 16 bytes and 16 request ids of 1 KiB, under 17 KiB |

The read-back text, the terminals' states and their commands aren't written (decision 5). `checkpoint::adopt` restores the offer and `next`, then steps the reducer's `Terminals::lost_in_restart`: each waiting request answered `-32603`, each live terminal's open output closed, one warning notice ("the terminal server restarted and ended 2 commands the agent ran") when any was live, and `Moment::Answered`. An older record with neither field reads as not offered with nothing live, which is what such a core had.

**I2.** `LARGEST_CHECKPOINT` gains `MAX_TERMINAL_ENV` and `TERMINALS_STATE` (`MAX_TERMINALS` × (`MAX_TERMINAL_ID_LEN` + 8) + `MAX_TERMINAL_REQUESTS` × (`MAX_PERMISSION_ID` + 8) + 64), 0.27 MiB of the 12.7 MiB spare; its const assertion and `the_frame_and_checkpoint_bounds_follow_from_the_constants` keep holding.

### 11. Wire and versions (`process R4`–`R6`, `R15`)

- **Client protocol 4** (unreleased, amended in place): `SpawnAgent.terminals` and `AgentRestart.terminals`, optional, omitted when false. A core of this build meets a Brindle of this build; a protocol 4 client that omits the field gets no offer. Pinned by a new `client-agent-terminals.hex` transcript (a `SPAWN_AGENT` and an `AGENT_RESTART` with `terminals: true`), and the existing fixtures stay byte for byte.
- **H1 3** (unreleased, additive): `SessionMeta.agent`, the owning agent session's key, omitted when none (every terminal session, so existing metas encode as before). A holder stores it opaquely. Pinned by a new `holder-agent-command.hex` (a `SPAWN` with it, and a `WELCOME` listing it). An older core adopting a newer holder (a rollback) would list the command as a detached terminal session; the user can kill it.
- **Checkpoint format 2** (unreleased, amended in place): decision 10's two fields, optional, so a record without them reads as before.
- **ACP v1:** `clientCapabilities.terminal: true` beside `auth` and `session`, only when offered; the five methods' params and results as the schema crate 1.22.0 has them, decoded through its types (`CreateTerminalRequest`, …) in `v1/decode.rs` and encoded by hand in `v1/encode.rs`, as every other line is.
- **Config:** a profile's `terminals`, additive; an older Brindle rejects an unknown key (`deny_unknown_fields`), as for every new profile key (`process R15`).

### 12. Tests (`testing R1`–`R6`)

- Unit, in the reducer and its forms: each request in each state, the bounds, the read-back's truncation at a character boundary, the row seeded and appended, `end_all` at each ending, `lost_in_restart`, ignored events; the v1 decode and encode of each method against the schema's field names; the checkpoint fields round-tripping and the adoption's answers.
- Transcripts: the two fixtures of decision 11.
- Real-process (`remote-agent/tests/agents.rs`, Linux, through the fake agent's `send` and `expect-response`): a command created, read, waited for and released; not offered without `terminals`; the cap; `kill`; the agent's exit ending a running command; a core killed with `SIGKILL` while a wait is pending (the agent gets the error once, and the command's process ends).
- e2e (`tests/e2e/cases/agent.rs`): `agent-client-terminal` (the tool row's output block holds the command's text and exit status, and the agent read the same text back) and `agent-client-terminal-off` (a profile with `terminals = false`: no offer, `-32601`).
- Manual: a real agent that calls `terminal/create`, if the capture finds one (decision 2).

## Risks / Trade-offs

- [The command bypasses the agent's sandbox] → the user decided it runs as the agent's user on its host; the profile key turns it off, and the README says what it means.
- [A command that waits for input (a pager, a prompt) never ends] → the agent can `kill` or `release` it, and ending the agent ends it. As built, a command's environment starts from `TERM=dumb`, `PAGER=cat` and `GIT_PAGER=cat`, under the agent's and the request's (see "As built"), so `git log` and `man` don't stop at a pager.
- [An upgrade ends a running command] → decision 5; the agent is answered and the log says so.
- [ConPTY re-renders output as a screen on Windows] → the plain filter removes its sequences; the wide size (decision 4) avoids its line breaks for most output. The read-back may differ from the program's bytes on Windows; the real-process tests run on Linux, and the Windows check is manual.
- [No agent may use it] → decision 2; the offer costs an agent that ignores it nothing.
- [Output floods the attached client] → the commands are paused with their agent session (decision 9), and the row's item keeps only its suffix.
- [A rollback lists a command as a session] → decision 11; it is a held PTY session the user can kill.

## Migration Plan

Additive. A Brindle and its helper of this build offer terminals for agent profiles by default; `terminals = false` keeps today's behaviour. A core upgraded from a pre-release build adopts agent checkpoints with neither field as not offered (the agent was never told otherwise). Rollback: an older core ignores the new fields and lists an agent's command as a session (decision 11).

## As built (2026-11-28)

Where the code differs from the decisions above, and why. Only the fault's answers change a requirement: "An agent's commands end with its process" in this change's `agent-sessions` delta, amended to match.

- **The reducer's types** (decision 8) are `Terminal { command, cwd, state: TerminalState, text: Readback, waits }` with `TerminalState::{Starting { create }, Running, Exited(CommandExit)}`, the transcript's own exit type, rather than separate `Run` and `Ended` enums: the row already shows a `CommandExit`, and a holder's loss reads as an exit with no code. The shell's ops are `Output::terminals: Vec<TerminalOp>`, the holder's events `Input::Terminal { terminal, event: CommandEvent }`, and the adoption's step `Input::TerminalsLost`.
- **Refusals** (decision 8): there is no `NotOffered` variant. A terminal method from an agent that wasn't offered terminals goes down the path every unknown method takes, `-32601`, so the answer is byte for byte what a core before this change sent. The restart's refusal is `Restarted` (decision 8's `Lost`).
- **A fault answers what waits** (decision 5): when the session's ACP handling fails but the agent's process runs on (`Closing::LeftRunning`), its commands are ended and each waiting terminal request is answered `-32603` "the terminal server's ACP handling failed", rather than left unanswered. The process may still read its stdin, and an unanswered `wait_for_exit` would hang its tool call for good; the answer is one line per waiting request, at most `MAX_TERMINAL_REQUESTS`. The agent's exit, its loss and a restart's hang-up answer nothing, as decided.
- **The command's environment** (decision 3): `TERM=dumb`, `PAGER=cat` and `GIT_PAGER=cat` first, then the agent's environment, then the request's `env`. Either of the last two overrides them. A command on a PTY with the agent's `TERM` and no pager setting stops at `less` for `git log`, waiting for a key no one can press; the read-back filter has no use for a `TERM` that asks for colour.
- **The core's command table** (decision 9): `CommandSession { holder, owner: Option<(agent, terminal)>, hung_up }`. A command is spawned directly on its agent's own holder, the one already running the agent, so it needs no placement and no `Waiting` state: the agent's host is that holder's (decision 3). An adopted command is one whose `owner` is `None`, hung up at once and forgotten at its `EXITED`; a running command whose agent is gone is hung up the same way. A failed send of the `SPAWN` steps `CommandEvent::Failed` at once.
- **The notice** (decision 10): "the terminal server restarted and ended a command it ran for the agent", or "… ended N commands it ran for the agent".
- **`TERMINALS_STATE`** counts 64 bytes of JSON per terminal, not 8, for its quoting and separators. That is still well within the spare.

## Open Questions

None that change the specs. The capture of decision 2 is recorded under "As built" when it is answered.
