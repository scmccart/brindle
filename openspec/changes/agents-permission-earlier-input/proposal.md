# A permission row shows what the call said earlier

## Why

An agent may report a tool call with one raw input and ask permission for it with a shorter one. Copilot does so for every command: the call has `description`, `mode`, and `initial_wait`, the request only `command` and `commands`. The request's input replaces the call's in the log, so a field that only the call had, such as `dangerouslyDisableSandbox`, is never shown (S2 of the review of `agents-permission-command`).

A second request for the same call loses more. By then the call holds the first request's input, so a command that only the call named is gone, and the row says that the agent didn't give it.

## What Changes

- The server keeps what the call itself reported, from `tool_call` and `tool_call_update`, apart from what its requests say, for the life of the call, in the checkpoint too.
- Each request keeps the fields that the call reported and the request's own input leaves out, and takes its command from the call's report when it names none itself.
- The row, the accessible text, and the dump's `parameters=yes` include those fields, as what the call said earlier, above the command.

A first version worked them out from the input the log held when the request came. It was taken out of `agents-permission-row-order`, because the first request had already replaced that input for the second one.

## Open questions

- **Does the user want it?** It only adds to a row. It makes every Copilot command longer, and a file of more than 16 lines written by an agent whose requests are trimmed, since the row's diff isn't whole then.
- **Where is the report kept?** It is up to 16 KiB for each call, for as long as the log holds the call, so the checkpoint's bound and the log's must count it, and the log's trims, a rewind, and a cut entry must take it along. One way is a field of the tool entry, which also reaches the client. Another is the server's `ToolBook`, beside the outputs still open. A third is to stop a request's input from replacing the call's, now that the request keeps its own; that changes what the call's sheet shows, and the row's "The agent changed this call's input after it asked".
- **How is it compared?** By the fields as decoded, not by the log's text, which may be cut.

## Capabilities

### Modified Capabilities

- `agent-sessions`: a request keeps what its call said earlier.
- `agent-zones`: the row shows it.
