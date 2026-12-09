# Proposal

**Depends on:** `agents-air-extensions` (Brindle declares `_meta.jetbrains.air` and reads its capabilities), `agents-session-list` and `agents-session-title`, archived.
**Coordinates with:** `agents-clear-rename`, which adds `/rename` for the conversation a zone shows (through `session/set_title`, as Rename Tab does) and `/clear`. This change keeps `_session/rename` of a listed conversation from the conversations palette.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-06).** Split from the user's request to implement claude-agent-acp's AIR extensions. The user chose to build the display extensions first (`agents-air-extensions`) and keep this group as a proposal. It has no design, specs or tasks yet.

## Why

claude-agent-acp's AIR extensions (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) give a client that declares them more control over Claude's conversations than ACP v1 has: rewinding a conversation to before a message, forking it at a message, and an indexed, live session list with rename and archive. Brindle lists and continues conversations (`agents-session-list`) and names them (`agents-session-title`), but can't take a conversation back to an earlier point or tidy the list.

## What Changes (to design)

- **Rewind** (`sessionRewind`, ACP v1 only): `_session/rewind` with a cursor before a user message cuts the conversation there, in the same session. Agents announce which messages can be cut. A rewind can be refused (busy, background work, before a compaction, and so on), and files are never reverted. Brindle would offer "Rewind to here" on a user message, and say plainly that files stay as they are.
- **Fork at a message** (no capability; `session/fork` with `_meta.jetbrains.air.fork`): a new conversation that keeps the history up to a chosen message, opened in a new zone.
- **Session index** (`sessionIndex`, which the client asks for): `session/list` gains bounded pages with row metadata (last prompt, model, state, cost, archived), plus `_session/rename`, `_session/archive`/`_session/unarchive`, `_session/batch_get`, and a list subscription (`_session/list/subscribe`, with `_session/list/changes` notifications). The conversations palette could show cost and state, archive rows, and refresh live.

**codex-acp offers these too (2026-12-08).** codex-acp implements AIR as well (`agents-air-codex`), with the same session index, rename, archive, fork and rewind requests and its own refusals, in its doc (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md). Design each for both adapters.

## Side effects inherited from `agents-air-extensions`

Declaring AIR (which `agents-air-extensions` does in every `initialize`) already changes two things this change owns, listed in that change's design decision 2:

- **A11:** `session/list` leaves out conversations whose title starts `[archived] `, and a loaded conversation's title (in `session_info_update` and `session/set_title`'s answer) leaves the prefix out. A conversation archived in another AIR client, or by that title prefix, has already left Brindle's Conversations palette. This change decides whether Brindle shows archived conversations, and how.
- **A12:** `session/delete` archives instead of deleting. Brindle never sends it today. If this change offers deleting a conversation, it must say that it archives.

## Open questions

- Whether a rewind also needs Brindle's own log cut in the terminal server (the transcript is Brindle's, not the agent's), and how a rewound part shows, if at all.
- Whether fork and rewind wait for ACP v2's equivalents, since the doc says rewind is v1-only and the session index is never offered under v2.
- Whether archive belongs in the conversations palette, and what `session/delete` means for an AIR client (the adapter archives instead of deleting).
- What a protocol 4 client gets for each new event, and which client protocol version carries them (`process R4`–`R6`).

## Licensing

The AIR doc is part of an Apache-2.0 repository and sets no terms of its own. Brindle implements the wire contract from its description. Specs paraphrase and link it, and never copy its text.
