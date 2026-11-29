## 1. Shared contracts

- [x] 1.1 **Client protocol 4: `terminals`** (`remote-protocol/src/client.rs`). `SpawnAgent.terminals` and `AgentRestart.terminals`, `bool`, `#[serde(default, skip_serializing_if = …)]` (omitted when false). Add `client-agent-terminals.hex` to `remote-protocol/tests/transcripts.rs` (a `SPAWN_AGENT` and an `AGENT_RESTART` with it), and check the existing fixtures are unchanged. Extend `fuzz.rs` only if its generators build these messages by field.
  Done: both fields, `client-agent-terminals.hex`, and the fuzz cases for both messages; every existing fixture byte for byte.
- [x] 1.2 **H1: `SessionMeta.agent`** (`remote-protocol/src/holder.rs`). `Option<String>`, the owning agent session's key, omitted when none, read by `from_value` like the other fields (a wrong type is a `MetaFault`). Add `holder-agent-command.hex` (a `SPAWN` whose meta has it, and a `WELCOME` listing that session).
  Done: `SessionMeta.agent`, a wrong type a `MetaFault`, and `holder-agent-command.hex`.
- [x] 1.3 **ACP forms and v1** (`acp/forms.rs`, `acp/dialect.rs`, `acp/v1/{decode,encode}.rs`). `RequestKind::Terminal(TerminalMethod)`; `TerminalRequest::{Create, Output, Wait, Kill, Release}` decoded through the schema crate's types (bad params a `BadParams`); `Request::Initialize` gains whether to offer `terminal`; the answers `TerminalCreated`, `TerminalOutput`, `TerminalExit`, `TerminalDone` and `TerminalRefused(TerminalRefusal)` encoded in `v1/encode.rs`, with their codes there (`ports R14`). Unit tests: each method's decode against the schema's field names (camelCase, `env` as `{name, value}`, `outputByteLimit`), malformed params, each answer's exact line, and `initialize` with and without the offer (the capture's line otherwise unchanged).
  Done: the five methods decoded through the schema's types; the answers and their codes in `v1/encode.rs`; `Rpc::initialize_offering`. A method not offered keeps the unknown method's `-32601` (design "As built").

## 2. The reducer

- [x] 2.1 **Limits** (`acp/limits.rs`). `MAX_TERMINALS` (8), `TERMINAL_OUTPUT_LIMIT` (1 MiB), `MAX_TERMINAL_REQUESTS` (16), `MAX_TERMINAL_ENV` (256 KiB), `TERMINALS_STATE`, and both in `LARGEST_CHECKPOINT`, with its const assertion and derivation test still passing.
  Done: the constants, both in `LARGEST_CHECKPOINT` (64 bytes of JSON per terminal), the assertion and the derivation test pass.
- [x] 2.2 **`reduce/terminals.rs`** (new; add it to `PURE_MODULES`). `Terminals`, `Offer`, `Terminal`, `Run`, `Ended`, `Readback`, `TerminalOp`, `CommandEvent`; the requests and the events of design decision 8; `end_all`; `lost_in_restart`. Wire it into `reduce/mod.rs`: `AgentSession.terminals`, `Input::Command`, `Output::commands` (merged by `then`), the request dispatch, the offer set by the shell (`AgentSession::offer_terminals`), and `end_all` at the exit, a loss, a restart's hang-up and a fault. Unit tests for every request in every state, the bounds, the read-back's truncation at a character boundary, ignored events, and each ending.
  Done: `reduce/terminals.rs`, which is in `PURE_MODULES`, with the types as built (design "As built"), the `end_terminals` at each close, and unit tests for each request, bound and ending.
- [x] 2.3 **The row** (`reduce/tools.rs`). A content item naming one of the session's terminals opens its output with the command line and directory and seeds it with the read-back text so far; the terminal's output and exit then go to that output. Unit tests: named before and after output, after the exit, a resent content list, the seed bounded to `ITEM_LIMIT`.
  Done: `tools.rs` opens the item through `command_item`, seeded with the last `ITEM_LIMIT` bytes and their `omitted` count, and appended to by the command's output and exit.
- [x] 2.4 **The checkpoint** (`acp/checkpoint/{mod,state,adopt}.rs`). `terminal_env` in the base only, `terminals` in every record, both left out when empty; `adopt` steps `lost_in_restart`. Unit tests: the round trip through a base and segments, a record from before (neither field), and the adoption's answers, closed outputs and notice.
  Done: both fields, left out when empty; `adopt` steps `Input::TerminalsLost`; a unit test runs the restart through encode, decode and adopt.

## 3. The terminal server

- [x] 3.1 **`server/core/commands.rs`** (new) and its hooks (design decision 9): `Core.commands`; `TerminalOp::Start` placed as a PTY spawn with the agent's key in its meta and `End` as a hang-up, applied by `agent_apply`; the holder's events for a command routed to its agent (`holders.rs`, `sessions.rs`); the offer and environment set at `SPAWN_AGENT`, `AGENT_RESTART` and a login's restart (`agents.rs`); pausing with the agent session; `STOP`; an orphan hung up at adoption and when its agent is gone; ids allocated beside the sessions'.
  Done: `Core.commands` of `CommandSession`s, each spawned on its agent's own holder with no placement (design "As built"), paused with its agent, and hung up at `STOP`, at adoption and when it is orphaned.
- [x] 3.2 **Real-process tests** (`remote-agent/tests/agents.rs`, Linux, the fake agent's `send` and `expect-response`): create, output, wait and release of a command; not offered without `terminals`; the cap; `kill`; the agent's exit ending a running command; a core killed with SIGKILL while a wait is pending (one error answer, the command's process ended, the notice); `brindle-remote list` showing no session for a command.
  Done: five tests in `agents.rs` (the round trip and the row; not offered; kill and the cap; the agent's exit; SIGKILL while waiting); `LIST` checked in the round trip and the SIGKILL test. All pass 15 runs out of 15.

## 4. Brindle

- [x] 4.1 **The profile key** (`src/config.rs`): `terminals: Option<bool>` on `Profile`, `Profile::offers_terminals`, the config error on a terminal profile. Unit tests for the default, `false`, and the error's text.
  Done: the key and `Profile::terminals()`, which is `true` by default, plus the error naming the profile and a unit test covering all three. The settings dialog writes no agent profile, so it needs no change.
- [x] 4.2 **Sending it** (`src/agent/spawn.rs`, `src/remote/local/{connection,session}.rs`, `endpoint_env.rs` where it copies a restart): `AgentSpawnRequest.terminals` into `SpawnAgent.terminals`, and the restart's from the profile. Unit tests where the request is built.
  Done: `AgentSpawnRequest` and `AgentRestartRequest` carry the profile's value onto the wire, and `spawn.rs` and `session.rs` test it.
- [x] 4.3 **README**: the `terminals` key, what it allows, and that the command runs outside the agent's own sandbox.
  Done: Agent tabs says where a command runs, as whom, what ends it, and that it is outside the agent's sandbox, with a `terminals = false` example.

## 5. End to end and documents

- [x] 5.1 **e2e** (`tests/e2e/cases/agent.rs`): `agent-client-terminal` (the fake agent creates a terminal, names it in a tool call, waits, reads and releases it; the dump's tool item is the output block with the command line, text and exit status, and the recorded answers hold the same text) and `agent-client-terminal-off` (`terminals = false`: no offer in the recorded `initialize`, and `-32601`).
  Done: both cases, in `cases/agent.rs`, pass under `scripts/with-xvfb`. The dump needed no new lines, since a command's row is the existing output item.
- [x] 5.2 **Docs**: `docs/code-map.md` (the ACP client's and the core's entries), `docs/architecture/process-architecture.md` R19's list of what the core answers, CLAUDE.md where it describes the agent's requests, and the two follow-up proposal-only changes `agents-terminal-zones` and `agents-client-fs`.
  Done: code-map's core and ACP client entries, R19, and the two proposals. CLAUDE.md describes neither the agent's requests nor a new dump line, so it is unchanged.
- [x] 5.3 **Manual checks** listed in the report: a real agent that calls `terminal/create`, once a capture finds one, on Linux and on Windows (ConPTY's output read back).
  Done: listed in the implementation report, with the capture request.
