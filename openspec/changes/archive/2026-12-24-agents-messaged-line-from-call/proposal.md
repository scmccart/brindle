# Proposal

**Depends on:** `agents-subagent-spawn-line` (archived 2026-12-24: the start line, the Messaged line, the SendMessage match).

**Status: approved by the user, 2026-12-24.** The check of `agents-subagent-spawn-line` with real agents (its task 5.1) showed where its Messaged line falls short; the user approved drawing it from the SendMessage call itself. The same check showed two of Claude's messages joined into one, fixed here as a requirement of its own.

## Why

A SendMessage call's row becomes the line `Messaged NAME` only when a later resume of the subagent matches it. With real Claude (claude-agent-acp 0.117 and later) that resume is often missing:

- Two messages to one subagent in a turn: Claude resumes it for the first and queues the second, with no second resume. The second stays a plain SendMessage row.
- A conversation loaded again: Claude replays the subagent and the SendMessage calls, and no resume. Every message is a plain row.
- A message by the subagent's id: the match knew names alone, so the row and a standalone line both show.

The line also carries the name the resume gave itself (`List project folder files`), while the menu and the start line say `lister`.

**Two messages read as one.** The same load sent two `agent_message_chunk` updates in a row with different `messageId`s, "…I'll give you the product of 8 and 13." and "104", with nothing between them, and Brindle joined their text.

## What Changes

- A SendMessage call whose input names exactly one held subagent, by its first name or its id as `recipient_kind` says, is drawn as `Messaged NAME` with the message under it once the call completes. No resume is needed. `NAME` is the subagent's own name, as the menu shows it.
- An ambiguous or unknown recipient keeps the plain row, and so does a call that isn't known to have sent its message: one that failed, with its error, was refused or cancelled, waits for approval, or was still running when its turn or the session ended.
- A resume that such a call sent adds nothing. Any other resume adds its standalone Messaged line as before, now also with the subagent's own name.
- A chunk whose message id differs from the open message's starts a new message, live and in a replay, in the main conversation and a subagent's, for messages, thoughts, and replayed prompts alike. A chunk with no id goes on as today.
- Protocol 4, the transcript, and the checkpoint are unreleased and amended in place: a tool call's hint gains a message form, and a subagent message entry loses its name and its call.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: a message names its subagent on the call, a resume's entry only where no call sent it, the entries' forms, and chunks of two messages.
- `agent-zones`: the Messaged line's name and where it is drawn, and the dump.

## Impact

- `brindle-transcript`: `ToolHint::Message`, `Entry::SubagentMessage` without `name` and `call`, their fixtures and tests.
- `brindle-remote-agent`: `acp/reduce/messages.rs` (who a call's message is to, in place of the match by name and turn), `children.rs`, `tools.rs`, `mod.rs` (the open message's id), `acp/air.rs`, `acp/forms.rs`, `acp/limits.rs`, and `acp/checkpoint/state.rs`.
- `brindle`: `src/agent/tool.rs`, `src/agent/model/` (blocks, facts, change, children, dump), the `agent-subagent-spawn-line` e2e case, and the docs that describe the line.
