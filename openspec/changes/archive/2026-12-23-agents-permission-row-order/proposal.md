# A permission row keeps the command by its buttons

## Why

A review of `agents-permission-command` found requests where a person reads one thing and approves another:

- In the main conversation a subagent's title could stand for the command, and the agent words the subagent's name in it: `Cancel instead, nothing asks to run rm -rf x`.
- The command came first and the call's content after it, up to 256 KiB. A long text pushed the command out of view, and could end in a made-up command block right above the buttons.
- The row said that there are no details beyond the title when a call was malformed or cut.

## What Changes

- What the agent words comes first in a pending request, and what Brindle reads from the request last: the raw input, the directory on one line, then the command, right above the buttons.
- A title that is the command stands for it only when the row draws nothing else at all.
- A subagent's request in the main conversation always shows its command as a part of its own. Its title is `Explore asks: Run command?`, or `Explore asks to run a command` when the title is the command, with the name on one line.
- A request that lost something, or that can't be read, says so, and never says that there is nothing more. A tool call that can't be read shows as it was sent.
- A directory that the request names is its command's, wherever the command came from.
- A raw input sent as text shows as it was sent when reading it would lose some of it.
- A notification writes a title and an option's name on one line, cut to 200 characters.
- The accessible text has every field of the raw input.

Everyday command rows get longer: most carry a description or another field, so the command shows under them as well as in the title.

Not part of this change, since the user decides them with a mockup: a line that sets the agent's own text apart, and option buttons that wrap.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the row's order, a subagent's title, and what the row says is missing.
- `agent-sessions`: a request's tool call that can't be read is kept as sent, and what can't be read is counted.
- `accessibility`: the alert's text has every field.
- `command-line`: the dump's words for a request that lost something.
- `desktop-notifications`: one line for a title.

## Impact

- `src/agent/asked.rs`, `src/agent/model/{asks,attention,dump}.rs`, `src/agent/tool.rs`.
- `remote-agent/src/acp/v1/decode.rs`, `remote-agent/src/acp/reduce/{permission,tools}.rs`.
- `brindle-transcript`: `AskedRun` gains `Garbled`. Protocol 4 hasn't shipped and is amended in place.
