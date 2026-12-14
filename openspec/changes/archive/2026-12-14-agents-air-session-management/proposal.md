# Proposal

**Depends on:** `agents-air-extensions` (Brindle declares `_meta.jetbrains.air` and reads its records through `acp/air.rs`), `agents-session-list` and `agents-session-title`, and `agents-clear-rename` (its `/rename` routes and its cut of the log), all archived.
**Coordinates with:** `agents-air-codex` (designed, unmerged), which adds `planContentDelta` to the same AIR declaration: whichever lands second rebases the constant and the declaration requirement. `agents-air-background-work` (proposal), whose background tasks are what an adapter's `backgroundWork` refusal of a rewind names. `agents-acp-v2`, which maps ACP v2's own cursors and fork onto what this change adds.
**Next:** nothing depends on it.

**Status: designed (2026-12-11), answered and captured (2026-12-13), being applied.** Split from the user's request to implement claude-agent-acp's AIR extensions; the user chose to build the display extensions first (`agents-air-extensions`). The design was written while the user was away, with every open question decided as recommended; the user's answers (design.md, "Open questions for the user") keep the recommendations but approve gap G24, so archive and rename are a menu on a palette row. The captures R1–R6 are folded into the design.

## Why

claude-agent-acp's and codex-acp's AIR extensions (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md and https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) give a client that declares them more control over an agent's conversations than ACP v1 has: rewinding a conversation to before a message, forking it, and an indexed session list with rename and archive. Brindle lists and continues conversations (`agents-session-list`) and names them (`agents-session-title`, `agents-clear-rename`), but can't take a conversation back to an earlier point, copy it, or tidy the list. Declaring AIR already hides archived conversations from Brindle's list (A11 below) with no way to see them again.

## What Changes

- **Declaration.** Brindle adds `sessionIndex` and `sessionRewind` to its AIR capabilities and declares ACP's (unstable) session cursors, `clientCapabilities.session.cursors`. It reads the agent's own AIR declaration for the index and rewind capabilities.
- **Cursors on user messages.** The server places each `cursor_update` that sits right before a user message on that message, with what it allows (rewind, fork). Other cursors are ignored.
- **Rewind** (`_session/rewind`, ACP v1, both adapters): "Rewind to here" on a user message cuts the agent's conversation and Brindle's log from that message on, after a confirmation that says files stay as they are. The message's text goes back into the prompt input. Each refusal (busy, background work, before a compaction, the agent refused, couldn't be saved) is said in plain words.
- **Fork** (ACP `session/fork`): "Fork from here" on a user message, or the whole conversation from the palette, makes a new conversation that opens in a new zone, as a chosen conversation does.
- **Session index** (`sessionIndex`): the conversations palette pages through the agent's index, shows each conversation's state (running, needs input, failed), lists archived conversations under a last row, and opening an archived one unarchives it. A context menu on a palette row (a right press or shift-F10; design-system gap G24, approved) renames, archives or unarchives a listed conversation. Brindle never sends `session/delete`.
- **Wire:** client protocol 4, unreleased, is amended in place: four client requests (`AGENT_REWIND`, `AGENT_FORK`, `AGENT_ARCHIVE`, `AGENT_RENAME`), one core reply (`AGENT_FORKED`), optional fields on `AGENT_LIST`, `AGENT_CONVERSATIONS` and `WELCOME`, and two transcript events (`pointed`, `rewound`).
- **Not in this change:** the list subscription (`_session/list/subscribe`) and `_session/batch_get` (Brindle's list is a palette, read each time it opens), AIR's fork record by agent message id, and deleting.

## Side effects inherited from `agents-air-extensions`

Declaring AIR (which `agents-air-extensions` does in every `initialize`) already changed two things this change owns, listed in that change's design decision 2:

- **A11:** `session/list` leaves out conversations whose title starts `[archived] `, and a loaded conversation's title leaves the prefix out. This change lists them again under `Archived conversations…`, for agents that serve the index.
- **A12:** `session/delete` archives instead of deleting (for an AIR client without `sessionIndex`; with it, Claude's deletes for good). Brindle never sends it, and this change doesn't either.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the AIR declaration gains the index, rewind and cursors; cursors on user messages; rewinding, forking, archiving and renaming listed conversations through the server; the list's index facts and archived scope; what a core restart does to a rewind.
- `agent-zones`: the conversations palette's state words, archived row and opening an archived conversation; the rewind and fork message actions, the rewind confirmation and its notice; the palette actions to rewind and fork; a row's menu to rename, archive and unarchive.

## Impact

- `brindle-remote-agent`: `acp/air.rs` (the agent's declaration, list row records), `acp/v1/{encode,decode}.rs` (`cursor_update`, `messageId`, `_session/*`, `session/fork`), `acp/forms.rs`, `acp/reduce/` (new `cursors.rs`, `rewind.rs`, `fork.rs`; `list.rs`), `acp/rpc.rs`, `acp/limits.rs`, the checkpoint, the core's agent handlers, the fake ACP agent.
- `brindle-remote-protocol` and `brindle-transcript`: protocol 4 amended in place (fixtures, fuzz).
- `brindle`: `src/agent/conversations.rs`, `src/workspace/conversations.rs`, `src/agent/model/`, `src/agent/view.rs`, `src/actions.rs`, the dump; `brindle-ui` icons `undo-2` and `git-fork` if missing.
- Every Claude and Codex user's list changes (pages of 50 and 100, archived hidden as today); Copilot and Antigravity ignore the new declarations.

## Licensing

The AIR docs are part of Apache-2.0 repositories and set no terms of their own. Brindle implements the wire contract from their description. Specs paraphrase and link them, and never copy their text.
