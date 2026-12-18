# Proposal

**Depends on:** `agents-session-wording` (which renames what people see and leaves the internal names).
**Next:** nothing depends on it.

**Status: proposal stage; tech debt to come back to.** The user decided on 2026-12-18 (D11.1 of the feedback batch) that `agents-session-wording` renames only what people see, and that renaming the internals is recorded here as future tech-debt work. It has no design, specs or tasks yet.

## Why

After `agents-session-wording`, the UI says "session" for the agent's thread of work, and the code, the wire, the files on disk and the debug hooks still say "conversation". A glossary line in `docs/code-map.md` bridges the two. Searching the code for a word from the UI then finds nothing, and every new change has to translate between the two vocabularies. That is a cost every change pays from then on, and it grows as the agent code grows.

## What Changes

- Rename the internal names from "conversation" to "session" wherever they mean the agent's session (sense (a) in `agents-session-wording`'s design), and to "chat" where they mean the list of messages:
  - types, modules and files (`src/agent/conversations.rs`, `src/workspace/conversations.rs`, `AgentContinueConversation`, `AgentConversations`, `Conversation` and its fields);
  - wire messages and fields (`AGENT_CONVERSATIONS`, `conversation`), by amending protocol 4 in place under the user's standing rule, with transcript tests updated;
  - files on disk (`agent-options.toml`'s `[[conversations]]`, the usage ledger's `conversations` and `conversation_total`, checkpoint fields, the transcript's `conversation` event), with no migration readers. The user is the only consumer and fixes or loses this state once;
  - debug-hook words (`--- conversation`, `--- palette conversations`, the focus words, `failure:N:new_conversation`, the selector `agent-subagent-conversation`), with the e2e cases and `docs/reference/debug-hooks.md` changed in the same commit;
  - requirement and scenario titles in `openspec/specs/`, which `agents-session-wording` kept so that in-flight deltas would still match. Rename them when no open change modifies them.
- Remove the glossary line from `docs/code-map.md`.
- Where Brindle's own server-held "agent session" (the process-level object `/clear` keeps) would collide with the new names, use "agent process" in code too, as the UI does.

## Open questions

1. When to do it: in one sweep once the agent-UI changes in flight have landed (fewer deltas to rebase), or piece by piece as each area is next touched.
2. Whether the `agent-sessions` capability is renamed, given that its name already says "session" for the server's object.

## Capabilities

### Modified Capabilities
- `agent-zones`, `agent-sessions`, `command-line`, `agent-usage-ledger`, `terminal-server` and `session-restore`: requirement titles and the hook words they quote. No behaviour changes.

## Impact

- `src/agent/`, `src/workspace/`, `src/actions.rs`, `remote-agent/src/` (reducer, checkpoint, ledger, core), `remote-protocol/src/` (message names), `tests/e2e/cases/` (debug-hook words), `docs/reference/debug-hooks.md`, and `docs/code-map.md`.
- Breaking for stored state and running sessions, accepted under the user's rule that they are the only consumer. The implementation PR title takes `!`.
