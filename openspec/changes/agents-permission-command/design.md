# Design

## Context

What the captured requests in `remote-agent/tests/fixtures/acp/` carry, and what the row showed before this change:

| Agent, request | Request's title | Command or input | Row showed it |
| --- | --- | --- | --- |
| Codex 2.14.0, a command | `Run command?` (AIR's presentation) | `rawInput.command`, `cwd` | only when the call held no content; a command's call holds a terminal, so no |
| Codex 2.12, a command | the inner command, or `Read file '…'` | `rawInput.command` (with its shell), `cwd` | the inner command in the title |
| Codex 2.14.0, an edit | `Make edits?` | the call's diff, `locations` | yes, the diff |
| Codex 2.13.0, a plan | `Implement this plan?` | `rawInput.plan` | yes, the raw input |
| Claude, a command | the command | `rawInput.command`, `description` | yes, the title |
| Claude, an edit, a write, a read, a plan | what it does | the diff, `locations`, or the plan's text | yes |
| Copilot, a command | the command | `rawInput.command`, `commands` | yes, the title |
| Copilot, an edit, a read outside the workspace | `Update file`, `Access paths outside trusted directories` | `rawInput`, `locations` | yes |
| Antigravity, a command | the command | `rawInput.CommandLine` | yes, the title |
| Antigravity, an edit, a read | `File …` | the diff, `locations` | yes |

No capture has a request for a fetch or an MCP tool.

## Goals / Non-Goals

**Goals:** the row says exactly what is approved, from structured fields, and says so when nothing does.

**Non-Goals:** finding a command in prose; unwrapping a shell (`pwsh -Command …` shows as sent); a new look.

## Decisions

### 1. The command is the request's, decoded at the boundary

`acp/v1/decode.rs` reads a raw input object's command: `command` (Codex, Claude, Copilot) or `CommandLine` (Antigravity), a string that isn't blank, and its `cwd`. What it finds is a closed `forms::InputCommand` that any version's decoder can make, so the reducer names no field: `Read`, `Absent`, or `Unread` for a command that is there in any other form (a list of arguments, `cmd` or `argv`, two such fields, a raw input that is no object). An argument list isn't joined, since that would invent quoting.

`Entry::Permission` gains an optional `command: AskedCommand { text, cwd, cut }`:

- `text`, cleaned and cut at `FIELD_LIMIT`; `cut` says so.
- `cwd: AskedDir { path, session }`, `session` when it is the session's directory (`same_dir`), which a client doesn't name.

It is taken from the request's own `toolCall`, else from the raw input the call's entry held before the request, else from the command of the call's terminal. An AIR client gets trimmed requests, so the second matters. An `Unread` in the request or the call stops the search: an older command would stand for a new one.

The field is optional and left out when unset, so every existing transcript encodes byte for byte as before (process R5). Protocol 4 and the checkpoint are amended in place: a restarted core reads the field back with the log, and an older checkpoint reads as having none.

### 2. One pure function decides what a pending request shows

`tool::request(title, command, call) -> Request { says, directory, parameters, parts }` in `src/agent/tool.rs`. `says` is closed: `Shown`, `Command { text, cut }`, `Unread`, `NoCommand`, or `NoDetails`. The row's parts, the accessible text, the dump, and the notification all read it. A subagent's request is an `Entry::Permission` of its own log, drawn through the same function.

1. With a command: the command first, whole, unless the title stands for it; how long it is, past 16 lines or 1,500 characters; its directory; the raw input's other fields; then the call's detail.
2. With no command: the call's detail and its raw input. An `execute` call with a raw input says that Brindle can't tell which command it runs. When nothing says what is approved, the call's own title when it isn't the request's, and then the words `The agent didn't give the command` or `There are no details beyond this title`.

A call's content hides its raw input in the call's own sheet, but not here. A field whose text the row already shows, such as Claude's `description`, is left out, one field for each text, so no other parameter goes with it. A file change is the exception: its diff stands for the raw input, which would repeat it. Fields are `key: value` lines, a value of several lines indented under its key so it can't pass for another field, or JSON when a value isn't a string.

The command is the one asked about. The rest is the call as it is now, so an update while the request waits shows its new input beside the command.

A title stands for the command only when it is the command, or exactly `Run COMMAND?` with or without backticks. The agent words every other title (`Cancel instead of running rm -rf x`), and a command shown twice is the lesser harm.

### 3. Nothing hides or pads what runs

`tool::spell_out` writes invisible, direction-turning, and control characters as `⟨U+202E⟩` in everything a pending request draws: its title, reason, option names, and every part, with the call's sheet that `Show all` opens and the parts a growing output redraws. A Markdown text that holds one is drawn as plain text. The server already turns C0 and C1 controls into U+FFFD. Line breaks and tabs stay. In a title, command, directory, or raw input, `tool::written_out` also writes a run of more than 80 spaces or 3 empty lines as its length.

A copy button gives the text as sent (`brindle_ui::Code::drawn_as`). The notification is one line, so it writes a line break as `↵`.

### Layers

Pure: the decoder, `tool::request`, `tool::spell_out`, and the notification's text (fcis R1). Shell: none new. No failure is new (railway): a raw input that doesn't read is one with no command.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The command | Code Block, https://ui.shadcn.com/docs/components/code-block, as a title of several lines already shows in the row, labelled `command` | none; long lines wrap, and it isn't cut |
| The directory, `The agent didn't give the command`, and the other notes | the muted text the detail's marks already use | none |
| The alert's accessible text | Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | none drawn; a text child, as Message's `spoken` |

## Risks / Trade-offs

- **A shell-wrapped command shows beside a title that names the inner one** (Codex 2.12 on Windows). It is what runs, so it shows.
- **A very long command pushes the buttons down.** Cutting it would hide what runs. The conversation scrolls, and Tab reveals the buttons.
- **A file change's flags aren't shown** (Claude's `replace_all`): its diff is what is approved.
- **A right-to-left title with legitimate direction marks shows them written out**, while the request waits.
