# Design

## Context

What Claude sends, from the brindle-windows session's masked traces of 2026-12-24 (claude-agent-acp 0.117 and later):

- **Live.** `tool_call` with `_meta.claudeCode.toolName` `SendMessage` and no input, then a `tool_call_update` with `rawInput {to, message, recipient, recipient_kind, …}`, then `completed`. The result is JSON inside a text item, for a resume and for a queued message alike; it isn't read.
- **By name**, `to` and `recipient` are the subagent's first name and `recipient_kind` is `name`. **By id**, both are the whole `subagentSessionId` of its first announcement and `recipient_kind` is `agent`; the resume (`ID:generation:2`) comes before the call's result.
- **`session/load`.** One `subagent_spawned` for the subagent, under `SESSION:replay-subagent:CALL` with its first name; each SendMessage `tool_call` with its input already in it; no resume at all; the subagent's end last. The replayed id is none of the agent's own, so a message by id can't be told there.

What the code does today: `acp/reduce/messages.rs` keeps the turn's SendMessage calls until a resume takes one, by the subagent's first name and the text, and the resume's `Entry::SubagentMessage { thread, name, task, call }` names it; the client draws the call's row as that entry's line. With no resume there is no line.

## Goals / Non-Goals

**Goals:** a message to a subagent reads as one line, wherever it was sent from and however it reaches the subagent, live and after a load; nothing guessed from text; two messages of the agent's are never one.

**Non-Goals:** reading a call's result; telling two subagents with one name apart; the start line's task (it shows the latest message's text live and the first task after a load; see the open question).

## Layer map

| Part | Kind | Where |
| --- | --- | --- |
| `ToolHint::Message`, `Entry::SubagentMessage { thread, task }` | pure, shared contract | `brindle-transcript` |
| Reading `recipient_kind` beside `to`, `recipient`, and `message` | pure, version module's reader | `acp/air.rs`, called by `acp/v1/decode.rs` |
| Who a message is to, and which resume a call sent | pure | `acp/reduce/messages.rs` |
| The open message's id | pure | `acp/reduce/mod.rs` (`Run`), checkpointed in `acp/checkpoint/state.rs` |
| The line from the call | pure, GPUI-free model | `src/agent/tool.rs`, `src/agent/model/` |

The view is unchanged: `ToolLine::Messaged` and `BlockBody::SubagentMessage` keep their form. No crate reference and no platform code changes (`ports R1`, `R4`).

## Decisions

### 1. The call says whom it messaged: `ToolHint::Message { thread, text }`

A tool call already carries at most one hint of what it is beyond its title (`Command`, `Mcp`, `Skill`, `Subagent`), on its `Added` and its `ToolChanged`, kept by a change that has none. A message to a subagent is one more: `{"kind":"message","thread":N,"text":"…"}`. The name isn't in it, since the client reads the record's, which never changes. Only the server makes one, once it knows the subagent; an agent's own hint on the same call never replaces it, and it replaces one that came before it.

*Rejected:* a field of its own on `Entry::Tool` and `ToolChanged`, which every reader of a call would carry for one agent's tool; the client reading the call's raw input, which is the agent's format and may be cut.

### 2. Who it is to

`air::message` reads `MessageForm { to: Recipient, text }` with `Recipient::{Name(String), Session(String)}`: `recipient_kind` `name`, or none (an adapter from before it), is a name; `agent` is an id; any other kind says that it is no subagent and doesn't read. As before, `to` and `recipient` must agree, and the name or id is kept whole or not at all.

`recipient(records, children, to) -> Option<ThreadId>` answers for exactly one held subagent: `Name` by the record's name, over every record, those a rewind left behind included; `Session` by the exact child session id. It is one pure function, so a change of Claude's form is a change there. Nothing else is tried: a name isn't looked up as an id, or the other way round.

It is asked **once, when an input first names a recipient**, against the subagents held then. A later input that names the same recipient changes the text alone, so a namesake that comes later changes nothing, and neither does a subagent that takes a name nobody had. An input naming another recipient is asked again, as the call then says something else.

A call and its input come apart, and only the opening names the tool, so `messages.rs` keeps the open calls (`MessageCall { log, call, said, to }`, at most `MAX_MESSAGE_CALLS`, oldest out first). Calls of every log count, a subagent's too: it can message another. A permission request that carries the input counts as an update does.

- **A call that fails** leaves the queue; its hint, if it had one, stays, and the client draws the plain row with the error, as it reads the call's status.
- **Trims, a rewind, a clear, another conversation:** the hint is part of the call's entry and goes or stays with it. The queue forgets what left the log.
- **A request that was refused or cancelled** takes its call from the queue, and so does the end of a turn that left the call unfinished: nothing says that either was sent. A request that opens the call, before its `tool_call`, queues it as that would.
- **A core restart** keeps the hints with the log. The queue is memory only, and is read back from the logs: a call that names a subagent and is still at work in a running turn waits for its resume again. A completed one doesn't, as no log says whether its resume came, so a queued message whose resume comes after a restart has two lines. A call open across it with no input yet stays a plain row. An upgrade is the same; a Brindle crash changes nothing (`process R1`, `R2`).
- **A muted replay** adds no call, and the kept log's calls have their hints. **A shown one** is as live: by name it works, by id the id isn't held and the row stays plain.

### 3. A resume

`subagent_spawned` for a held subagent takes the oldest queued call to that subagent whose text is the resume's task, both as kept, whichever log it is in. With one, the message is already shown where it was sent, and the resume adds nothing. Without one, `Entry::SubagentMessage { thread, task }` goes in the parent's log as before. The entry's `name` goes, since the line shows the subagent's own; its `call` goes, since the call says it itself.

The queue is no longer emptied at a turn's start and end, or by a replayed prompt: the call names the subagent, not a name to be matched, and a message queued by Claude can be delivered by a resume after the turn. A call that never gets its resume is taken by a later one with the same text to the same subagent, whose own line then isn't added; a row with that text is there. A call whose input comes only after its resume shows its line as well as the resume's: an entry can't be taken back, and no trace does this. A call that fails, or is left unfinished, **after** its resume leaves no Messaged line at all: the resume added none, and the call's row is its tool line. That undoes review N2 of `agents-subagent-spawn-line`, which drew the line at the message entry's place then; the start line still shows the new task, and no trace has it.

*Rejected:* telling a resume by the subagent alone, which would swallow one another agent's message caused.

### 4. The client

`ChatList::call_message` reads the held call's hint, its status, its newest answered permission request, and the subagent's record: a `Message` hint on a call that **completed** and wasn't refused, for a subagent with a record, is `ToolLine::Messaged` with the record's name and the text's first line.

`Messaged` says that something was sent, and only the call's completion does. Until then the row is the plain tool line: while the call runs or waits for approval, when the turn was stopped or the session ended first, and when it failed (review S1). A refused call is a plain row whatever status the agent gives it, with the answer's word (`PermissionOutcome::refused`, shared with the server's queue). The cost is that a call reads `SendMessage` for the moment that it runs. *Rejected:* drawing the line at once and taking it back when the turn stops, which says a thing before it is known. `Facts::messaged` and the message entry's yielding to its call go. The line needs no parent to match: a call may message any subagent, and its press opens it. A step group, the sheet's stepping, the press, and the splice of a row that becomes or stops being a line work as they did.

### 5. Two messages in a row

A run of chunks ends when a chunk of its kind comes with another `messageId` (`agents-air-session-management` reads it already). `Run` gains the id's digest, a `u64` by `build_id::fnv1a`, the same in every build whatever its toolchain, so it stays small and `Copy`, and a checkpoint that holds an open run holds it (`"message"`, left out when there is none).

| Open message | Chunk | |
| --- | --- | --- |
| id A | id A | goes on |
| id A | id B | a new entry |
| id A | none | goes on, and stays A's |
| none | id A | goes on, and becomes A's |
| none | none | goes on |

The mixed cases go on as today: an id that is missing says nothing. In every real capture in `remote-agent/tests/fixtures/acp/`, Claude, Codex, and Copilot give every chunk of a message the same id, and Antigravity sends none; the ids that change with nothing between are two messages each time (Codex's question then its next message, two of Copilot's thoughts, a subagent's answer after a resume). So no agent needs an exception. It holds for messages with their cited links, thoughts, and user-side text, in every log. A message past an entry's size goes on in a new entry with its id.

### 6. Wire and state (`process R4`–`R6`)

Protocol 4 and the checkpoint are unreleased, and the user treats them as amendable in place. A client of an older dev build can't read a call with the new hint, the risk its other amendments took.

Checkpoints of the merged build before this one (#357, 36ac1aa7) still load, and a test holds that: the `name` and `call` of their message entries are ignored. A message sent under that build then has two rows, its plain call and its message entry, as the entry can't be dropped (ids follow on) and no longer names its call. The other way, that build can't read a checkpoint with the new hint or a new message entry, and gives the conversation up as not restored: once this is installed, don't go back past it with such conversations open. New fixtures: `tool-changed-hint-message.json` and `added-tool-hint-message.json`. `added-subagent-message.json` and `-bare.json` are written again in the new form, and `-call.json` goes; every other fixture stays byte for byte. The checkpoint's decoder refuses a hint naming a subagent never announced, or a text past `MAX_CHILD_TASK`, as it does an entry's. `LARGEST_CHECKPOINT` grows by the 31 bytes of the open message's digest, to 86,480,084; the hint is in the log's measure and within `HINT_LEN`.

## Design system

No part is added or changed in look: the Messaged line is the one `agents-subagent-spawn-line` approved, on more rows and with another name.

## Risks / Trade-offs

- [Claude renames a field or a kind] → nothing matches and the rows are plain; hand-written tests hold the forms seen.
- [A queued message shows as sent before the subagent reads it] → it was sent then, and the line has no state.
- [An input that named a subagent is followed by one that names none] → the call keeps the one it named, as a change can't take a hint back; no trace changes a recipient.
- [An agent that gives each chunk its own id would be split] → none does; the captures are checked by a test.

## Open question for the user

The start line's task is the latest message's text live and the first task after a load. Now that each message has its own line, showing the first task on the start line in both would be the same before and after a load, and say each thing once. Not changed here.
