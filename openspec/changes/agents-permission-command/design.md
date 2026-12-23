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

### 1. What was asked is the server's word

`Entry::Permission` gains an optional `asks: Asked { run, input }`, a snapshot that later updates of the call never change:

- `input`: the request's own raw input, else the one its call held then, bounded as a tool entry's is.
- `run`: a closed `AskedRun`. `Command(AskedCommand { text, cwd, cut })`, `Unread` when the raw input names a command that can't be read as one text, or `Missing` when the call runs a command and the agent gave none. The client never works either out from the call's kind or content. `cwd` is `AskedDir { path, session }`, `session` when it is the session's directory (`same_dir`).

`acp/v1/decode.rs` reads the command: `command` (Codex, Claude, Copilot) or `CommandLine` (Antigravity), a string that isn't blank, and its `cwd`. It answers with a closed `forms::InputCommand`, so the reducer names no field: `Read`, `Absent`, `Unread` for a command in any other form (a list of arguments, `cmd` or `argv`, two such fields), or `Unnamed` for a raw input with no fields, which is a command only when its call runs one. An argument list isn't joined, since that would invent quoting.

The command is the request's own, else the one its call's raw input held before the request's replaced it (an AIR client is sent trimmed requests), else its call's terminal's. An unreadable one stops the search: an older command would stand for a new one.

The field is optional and left out when unset, so every existing transcript encodes byte for byte as before (process R5). Protocol 4 and the checkpoint are amended in place: a restarted core reads the field back with the log, and an older checkpoint reads as having none.

### 2. One rule decides what a pending request shows

`asked::request(title, asks, call)` in `src/agent/asked.rs`, a pure module: **the row shows the command and every field of the request's own raw input. A field is left out only when its key and its value are both already drawn, exactly, in a part Brindle made. If in doubt, it shows.** Two reviews of cleverer rules each found ways past them, so what stands for a field is this closed list, by key and by exact value:

| Key | Drawn by |
| --- | --- |
| `command`, `CommandLine` | the command's part, or the title when, trimmed, it is the command |
| `cwd` | the directory's line |
| `description` | the call's text, when Markdown draws it letter for letter |
| `old_string`, `Target` | a diff's old side, when the whole diff is drawn |
| `new_string`, `content`, `Replacement`, `Content` | a diff's new side, when the whole diff is drawn |

Drawn means whole. A diff's header and a code block's label are cut to their width, so neither stands for anything, and a path always shows in the raw input. A diff with more behind `Show all` doesn't either, nor does any part whose text had to be written out in other words. A window test holds that the parts in the table wrap.

No title but the command itself stands for it: the agent words every other one (`Cancel instead of running rm -rf x`), and a template with backticks is ambiguous for a command that holds one.

The rest shows as `key: value` lines, a value of several lines indented under its key so it can't pass for another field, or as JSON when a value isn't a string. An input that changed while the request waits shows whole under a line that says so. `says` is closed: `Shown`, `Command`, `Unread`, `NoCommand`, or `NoDetails`. The row, the accessible text, the dump, and the notification read the same result, and a subagent's request goes through the same function.

The rule is guarded by a property test over random titles, contents, raw inputs, and updates (`every_field_of_a_requests_input_is_in_its_row`), with its own reading of the row, and by the server's half (`what_was_asked_is_the_requests_input_whatever_the_updates`).

### 3. Nothing hides or pads what runs

`brindle_transcript::draws_blank` is the one predicate for a character that draws blank, draws nothing, or turns the text round it: Unicode's `White_Space`, `Default_Ignorable_Code_Point`, `Bidi_Control`, `Cc`, and `Cf`, with the braille blank U+2800. A test checks it over every code point against the `regex` crate's Unicode tables.

`asked::written_out` is the one function that every text of a pending request goes through. It writes each as its code point (`⟨U+202E⟩`), but an ordinary space, tab, and line break, and a run of more than 80 blank characters or 3 blank lines as its length. That is so in everything a pending request draws: its title, reason, option names, and every part, with the call's sheet that `Show all` opens and the parts a growing output redraws. A Markdown text that holds one is drawn as plain text. The server already turns C0 and C1 controls into U+FFFD in a command.

A copy button gives the text as sent (`brindle_ui::Code::drawn_as`). The notification is one line, so it writes a line break as `↵`.

### Layers

Pure: the decoder, `src/agent/asked.rs`, `draws_blank`, and the notification's text (fcis R1). Shell: none new. No failure is new (railway): a raw input that doesn't read is one with no command.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The command | Code Block, https://ui.shadcn.com/docs/components/code-block, as a title of several lines already shows in the row, labelled `command` | none; long lines wrap, and it isn't cut |
| The directory, `The agent didn't give the command`, and the other notes | the muted text the detail's marks already use | none |
| The alert's accessible text | Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | none drawn; a text child, as Message's `spoken` |

## Risks / Trade-offs

- **A shell-wrapped command shows beside a title that names the inner one** (Codex 2.12 on Windows). It is what runs, so it shows.
- **A log entry keeps the raw input twice**, up to 16 KiB more for each request.
- **A very long command pushes the buttons down.** Cutting it would hide what runs. The conversation scrolls, and Tab reveals the buttons.
- **Rows get longer.** A file change's flags show under its diff, and a file of more than 16 lines shows its first lines as a diff and its whole content as the raw input, when the agent sends that. Nothing is hidden for looks.
- **An emoji's joiners and a no-break space are written out** while a request waits.
- **A right-to-left title with legitimate direction marks shows them written out**, while the request waits.
