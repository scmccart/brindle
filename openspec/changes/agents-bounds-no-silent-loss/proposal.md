# Proposal

**Depends on:** nothing.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It came out of a review of the agent session's bounds (`remote-agent/src/acp/limits.rs`, from `agents-event-bounds`) on 2026-12-07. Most of those bounds limit only what Brindle keeps and shows, never what the agent does, and say so with a mark or a notice. Two of them can lose something without saying so, or stall a turn.

## Why

1. **Slash commands can go missing without a word.** `bounded_commands` (`remote-agent/src/acp/reduce/options.rs`) keeps the offered commands within one `TEXT_CHUNK` (64 KiB) event, each description cut at `MAX_OPTION_DESCRIPTION` (1 KiB). A command that would take the list past 64 KiB is skipped, and so is every later one that doesn't fit, with no notice. An agent with many skills or plugins, each with a long description (Claude Code with a large plugin set), can pass 64 KiB, and its later commands then neither complete nor show in the palette. The person can still type them, but nothing tells them they exist.
2. **A line past 8 MiB can stall a turn.** `Lines` drops a line longer than `MAX_LINE` (8 MiB) and the reducer posts a warning notice. If that line was a request (a `session/request_permission` whose raw input holds a large file being written), nothing answers it and the agent waits forever; if it was the response to one of Brindle's own requests, that request never settles. The turn shows working until the person stops it.

## What Changes

- A command list over the event's budget keeps every typeable command (up to `MAX_COMMANDS`): descriptions are shortened first, longest first, before any command is left out; if some still don't fit, the zone shows a notice naming how many were left out.
- A dropped over-long line is answered rather than ignored, as far as its start allows: the lines splitter keeps a bounded prefix of a too-long line, and when that prefix names a top-level `id` (and a `method` or not), a request is answered with a JSON-RPC error (`-32600`-style, "message too large") and a response to Brindle's own pending request fails that request, its turn ending with the failure shown. A line whose prefix names no id keeps today's notice.

Open questions, to answer before a design:
1. **Commands:** shorten descriptions to a shared budget, or send the list across several events (paging the `Commands` event, a protocol change with a new negotiated version), or both.
2. **The prefix:** how much of a too-long line is kept to find its `id` and `method` (they normally come first, but JSON doesn't promise it), and whether a permission request answered this way is shown in the zone as refused for size.
3. **The prompt bound (separate, maybe its own change):** `MAX_PROMPT` refuses a prompt over 256 KiB with a clear message. Whether a long paste should instead become a text attachment on its own (`agents-prompt-context`), so the agent still receives it.

## Capabilities

### Modified Capabilities
- `agent-zones` (the commands notice, a turn failed by an over-long response), and the remote agent's session behaviour where its bounds are specified.

## Impact

- `remote-agent/src/acp/reduce/options.rs`, `remote-agent/src/acp/lines.rs`, `remote-agent/src/acp/reduce/mod.rs` (the `Piece::TooLong` arm), `remote-agent/src/acp/rpc.rs`, the checkpoint's `Partial` state (a kept prefix is session state), and `limits.rs`'s derivation if a bound moves. No wire change unless open question 1 chooses paging.
