# Proposal

**Depends on:** nothing unbuilt. It changes words, not behaviour, across the agent zone as it is on main.
**Next:** land it **before** the other agent-UI changes in flight, `agents-question-steps`, `agents-user-bubble-one-part` and `agents-prompt-list-editing` first among them: their delta specs are already written in its words ("session" for what is continued, "the chat" for the list of messages), and every change after it then writes the new words from the start rather than being swept later. Other in-flight changes that still say "conversation" in UI text (`agents-usage-outside-sessions`, `agents-chat-selection-across-messages`, `agents-subagent-spawn-line`, `agents-code-highlighting`, `agents-permission-rules`, `agent-response-semantics`, `agents-acp-v2`, `agents-prompt-paste-attachment`, `debug-scroll-hook`) should use the new words when they are next revised; none of them modifies a requirement this change restates.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D11.1 to D11.3 of the feedback batch are the design: user-visible text only (wire, on-disk, type and debug-hook names unchanged, with a glossary line); the two action ids renamed with no aliases (the user's decision of 2026-12-18 replaced the overnight pick of keeping aliases); and the words for the meanings that would collide ("agent process", "Chat", "Main agent").

## Why

Brindle calls the agent's thread of work, what is continued, listed, forked, rewound, archived, renamed and cleared, a "conversation". The agents themselves, ACP (`session/new`, `session/load`, `sessionId`) and the other clients call it a session (Claude Code's `/resume` lists sessions, Codex's too). A person who uses Claude or Codex elsewhere looks for "sessions" and finds "conversations", and Brindle's own words differ from what its agents print.

## What Changes

- Every user-visible "conversation" that means the agent's session becomes "session": the palette's `Continue Agent Session…`, `Agent Sessions…`, `Continue This Session`, `Rewind Agent Session…`, `Fork Agent Session…`; the zone's `Continue session`, `Sessions…`, `New session`, `Choose a session`, `Archived sessions…`, `Rename session`, `Whole session`; the start steps (`Opening a new session`, `Continuing the session`); the compaction line (`Compacting session…`, `Session compacted`); notices, refusals and CLI errors; the settings dialog's Usage section (`N sessions followed`).
- The server's notices and refusals that show in a zone (`remote-agent`'s reducer, checkpoint and core strings, such as "this continues an earlier session; what follows is the agent's replay of it") change the same way.
- Where "conversation" means the list of messages in a zone, it becomes "chat": the log's accessible name `Conversation` becomes `Chat`, and a subagent's `Subagent conversation` becomes `Subagent chat`.
- The background-work menu's group `Conversations` becomes `Agents`, its `Main conversation` becomes `Main agent`, and `Back to Main Conversation` becomes `Back to Main Agent`: a subagent's thread is part of the same session.
- Brindle's own server-held "agent session" (what `/clear` keeps while it starts a new session) becomes "agent process" in user-visible text ("the agent process isn't connected; nothing was sent"). `Attach Session…` keeps meaning the terminal server's sessions; its agent rows read `agent · <activity> · <session title>`.
- The action ids `agent_continue_conversation` and `agent_conversations` become `agent_continue_session` and `agent_sessions`; **BREAKING:** the old ids are dropped, with no aliases, so a `[keybindings]` entry or `--action` naming an old id stops resolving and the config line reports it as an unknown action. The implementation PR's title takes `!`. Your keymap edit: `agent_continue_conversation` → `agent_continue_session`, `agent_conversations` → `agent_sessions`.
- Unchanged: wire messages and fields (`AGENT_CONVERSATIONS`, `conversation`), on-disk names (`agent-options.toml`'s `[[conversations]]`, the usage ledger's `conversations` and `conversation_total`, checkpoint fields, transcript files and the `conversation` event), type, module and file names (`src/agent/conversations.rs`), and the debug hooks' words (`--- conversation`, `--- palette conversations`, the focus words `conversations` and `conversation`, `failure:N:new_conversation`). `docs/code-map.md` gains a glossary line: "conversation" in code is "session" in the UI. Renaming the internals is tech debt recorded as the proposal-only change `agents-session-internals` (the user's decision of 2026-12-18).
- README, `docs/` and `ui/README.md` use the new words. The main specs' requirements that name a changed string or action are restated in the new words; the rest of the specs' prose is swept when the change is archived (design, decision 6). Requirement and scenario titles keep their words, so other changes' deltas still match them.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

Each modified requirement keeps its behaviour; only the words a person sees, and the prose around them, change.

- `agent-zones`: the 30 requirements that name a changed string or action (continuing, the sessions palette and its rows, the choosing screen, a stopped zone's choices, the start steps, failure actions, compactions, `/clear`, `/rename`, rewind and fork, archiving and renaming, the background-work menu, attention across subagents, the subagent commands, starting values, a shared agent's crash).
- `command-line`: continuing from the command line, nothing to continue, the dump of the sessions palette, driving it with `--action agent_continue_session`, the start in the dump.
- `command-palette`: the agent session commands in the palette.
- `accessibility`: the log is named `Chat`.
- `profiles`: which agents an agent profile's edit reaches (`New session`, `Continue session`).
- `remote-connections`: remote programs get the endpoint's environment (`Continue session`).
- `ui-components`: the examples of the prompt input's reason action, empty states, a disabled prompt input and alert actions.

## Impact

- `brindle`: user-visible strings in `src/actions.rs` (names and ids), `src/agent/` (`view.rs`, `conversations.rs`, `model/{choosing, queue, paging, startup, failure, children, points, ledger, recovery, prompt, phase, background}.rs`, `model/list/blocks.rs`, `close.rs`, `commands.rs`), `src/workspace.rs`, `src/workspace/{conversations, points}.rs`, `src/settings_dialog/{clipboard, usage, profiles}.rs`, `src/main.rs`, `src/instance.rs`; the accessibility tree test; the view and model tests that assert these strings.
- `brindle-remote-agent`: notice and refusal strings in `src/acp/reduce/`, `src/acp/checkpoint/`, `src/server/core/`; their tests. `brindle-remote-protocol`: the shown `LIST_NOT_OFFERED` text. No wire value changes.
- e2e cases that wait on a changed string (not on a debug-hook word).
- Docs: README (the "Earlier conversations" section, the actions table), `docs/code-map.md` (wording and the glossary line), `docs/manual-checks/`, `docs/reference/debug-hooks.md` (prose only; its words stay), `ui/README.md`.
- Specs: seven capabilities restated now; the rest of `openspec/specs/` swept at archive.
