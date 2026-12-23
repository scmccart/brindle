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

**Non-Goals:** finding a command in prose; unwrapping a shell (`pwsh -Command …` shows as sent); showing every other field of a raw input, such as a timeout, when the call has content; a new look.

## Decisions

### 1. The command is the request's, decoded at the boundary

`acp/v1/decode.rs` reads a raw input object's command: `command` (Codex, Claude, Copilot) or `CommandLine` (Antigravity), a string that isn't blank, and its `cwd`. It is a form (`forms::CommandForm`) that any version's decoder can make, so the reducer names no field.

`Entry::Permission` gains an optional `command: AskedCommand { text, cwd, cut, more }`:

- `text`, cleaned and cut at `FIELD_LIMIT`; `cut` says so.
- `cwd` only when it isn't the session's directory (`same_dir`).
- `more` when the call's raw input says more than the two, so a client knows whether showing the command replaces it.

It is taken from the request's own `toolCall`, else from the raw input the call's entry held before the request, else from the command of the call's terminal. An AIR client gets trimmed requests, so the second matters.

An argument list (`"command": ["bash", "-lc", …]`) isn't joined, since that would invent quoting. The raw input shows instead.

The field is optional and left out when unset, so every existing transcript encodes byte for byte as before (process R5). Protocol 4 and the checkpoint are amended in place: a restarted core reads the field back with the log, and an older checkpoint reads as having none.

### 2. One pure function decides what a pending request shows

`tool::request(title, command, call) -> Request { says, directory, parts }` in `src/agent/tool.rs`. `says` is closed: `Shown`, `Command { text, cut }`, `NoCommand`, or `NoDetails`. The row's parts, the accessible text, the dump, and the notification all read it. A subagent's request is an `Entry::Permission` of its own log, drawn through the same function.

1. With a command the title doesn't hold: the command first, whole, then the directory, then the call's detail. A raw input that says no more than these is left out.
2. With a command the title holds: the directory, when there is one, and the call's detail.
3. With no command: the call's detail. If that shows nothing of what is approved (for an `execute` call, if it has no raw input), the raw input the content hid, else the call's own title when it isn't the request's, and then the words `The agent didn't give the command` or `There are no details beyond this title`.

A title holds the command when it is the command, quotes it whole, or ends with it after other words, with or without a `?`. A command of one word counts only when it is the title or quoted, so `Run the test?` doesn't hold `test`.

### 3. Hidden characters are written out

`tool::spell_out` writes invisible, direction-turning, and control characters as `⟨U+202E⟩`, in a pending request's title, command, directory, raw input, and notification. The server already turns C0 and C1 controls into U+FFFD. Line breaks and tabs stay in the row, which draws them. The notification is one line, so it writes a line break as `↵`.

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
- **A right-to-left title with legitimate direction marks shows them written out**, while the request waits.
