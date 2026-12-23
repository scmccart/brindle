# A permission row says what it approves

## Why

Codex titles its permission requests `Run command?` and puts the command only in the tool call's raw input. A pending request hides that call's line, and the raw input shows only for a call with no content. A command's call holds a terminal, so the row offers `Yes, proceed` and never names the command. The person approves something they can't see.

## What Changes

- The terminal server keeps the command a request asks to run, and the directory it runs in when that isn't the session's, with the permission request.
- A pending request whose title isn't the command shows it whole above the buttons, in the code block a command of several lines already has.
- The row shows every field of the request's raw input, and leaves one out only when its key and its value are both already drawn, exactly, in a part Brindle made. An input that changes while the request waits shows beside the one that was asked.
- The server says what a request runs, that it can't be read, or that it wasn't given, and never offers an older command for a new one.
- A request that carries nothing about what it approves says so in the row.
- Invisible, direction-turning, and control characters in anything a request shows are written out by code point, and long runs of spaces and empty lines as their length, so they can't hide, reorder, or push away what runs. Copies stay as sent.
- The alert's accessible text, the notification, and the dump name the command too.

The change is additive on the wire: the new field is optional and left out when unset. Protocol 4 and the checkpoint are amended in place.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: a permission request keeps what it asked.
- `agent-zones`: a permission row says what it approves.
- `command-line`: the dump's permission line names the command, or that there is none.
- `desktop-notifications`: a permission notification names the command.
- `accessibility`: the permission alert reads what the row shows.

## Impact

- `transcript/`: `Entry::Permission` gains `asks`, and `draws_blank` is new.
- `remote-agent/src/acp/`: `v1/decode.rs`, `forms.rs`, `dialect.rs`, `limits.rs`, and `reduce/permission.rs`.
- `src/agent/`: a new pure `asked.rs`, `model/list/blocks.rs`, `model/attention.rs`, `model/dump.rs`, and two lines of `view.rs`.
- `ui/`: `Confirmation` takes text for its accessibility node. Nothing drawn changes in it.
