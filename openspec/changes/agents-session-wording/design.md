# Design

## Context

See `proposal.md` for why. "Conversation" has two senses in Brindle today, and "session" already has three:

- **Conversation (a):** the agent's ACP session, its `sessionId`: what is continued, listed, forked, rewound, archived, renamed and cleared. `/clear` starts a new one in the same Brindle agent session.
- **Conversation (b):** the list of messages a zone shows: "the card ends the conversation", the log's accessible name `Conversation` (`src/agent/view.rs`), `Subagent conversation`, and the background-work menu's `Main conversation` and group label `Conversations` (`src/agent/model/background.rs`), where it means the main thread against the subagents' threads inside one session.
- **Session (terminal server):** `Attach Session…`, the sessions palette, `--attach`, `src/session.rs`, `brindle-remote`.
- **Session (Brindle's agent session):** the server-held object that runs an agent, keeps the log and outlives conversations; user-visible in strings such as "the agent session isn't connected; nothing was sent", "the agent session on A8 has ended", and "Brindle can't show this agent session any more; attach it again from Attach Session…". It is also the `agent-sessions` spec capability.
- **Session (restore):** `session.toml`, "Session restore" in the README, the `session-restore` spec.
- **Session already in sense (a):** "Session options under the prompt input", `agents-session-info`, `--- session-info`.

Counts (research, at `0fb8590e`): about 87 user-visible string lines in `src/`, about 60 server notices in `remote-agent/src`, 64 README lines, 262 lines in `docs/`, and 926 spec lines in 14 capabilities. The identifiers are many more (about 840 in `src/` and `remote-agent/src`), which is why this change renames only words a person sees.

## Goals / Non-Goals

**Goals:**

- Every word a person reads for sense (a) says "session", in the app, the server's notices shown in a zone, the README, `docs/` and the specs.
- No meaning collides: sense (b) and Brindle's own agent session get words of their own.
- No user's keymap, config, state file, script or saved session breaks.

**Non-Goals:**

- Renaming wire messages and fields, on-disk names, types, modules, files or debug-hook words (D11.1). The research counts them; the user's rule that unreleased protocols aren't binding would allow it, but nothing a person sees would change.
- Renaming `Attach Session…` or the terminal server's sessions.
- Renaming the `agent-sessions` capability, or any requirement or scenario title (decision 6).
- Rewriting archived changes: they are history.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| The words of the choosing screen, the start steps, failure actions, the compaction line, the rewind and fork palettes and confirmation, the background-work menu, notices | GPUI-free models (`fcis R1`) | `brindle`, `src/agent/model/{choosing, queue, paging, startup, failure, children, points, ledger, recovery, prompt, phase, background}.rs`, `src/agent/model/list/blocks.rs` |
| The palette's action names and the new ids | the action table | `src/actions.rs` (`ACTIONS`) |
| The sessions palette's rows and titles; the workspace's notices; `/clear` and `/rename` descriptions; the close confirmation | shell and its models | `src/agent/conversations.rs`, `src/workspace.rs`, `src/workspace/{conversations, points}.rs`, `src/agent/commands.rs`, `src/agent/close.rs` |
| The log's and a subagent's accessible names | view (`design R9`: names given to components) | `src/agent/view.rs` |
| The Usage section and the profile and clipboard sections' words | view | `src/settings_dialog/{usage, profiles, clipboard}.rs` |
| CLI errors | composition root and instance | `src/main.rs`, `src/instance.rs` |
| The server's notices and refusals | pure reducer and core | `remote-agent/src/acp/reduce/*.rs`, `remote-agent/src/acp/checkpoint/*.rs`, `remote-agent/src/server/core/*.rs` |
| `LIST_NOT_OFFERED` | wire value (unchanged), with the client's own words for it | `remote-protocol/src/client.rs`, `src/agent/model/choosing.rs` |

No crate reference, band or module changes; only string values and the action table change.

## Decisions

### 1. The words (D11.3)

| Meaning | Today | After |
| --- | --- | --- |
| (a) the agent's session | conversation | session (`Continue Agent Session…`, `Agent Sessions…`, `Continue This Session`, `Rewind Agent Session…`, `Fork Agent Session…`, `Continue session`, `Sessions…`, `New session`, `Choose a session`, `Archived sessions…`, `Rename session`, `Whole session`, `Opening a new session`, `Continuing the session`, `Compacting session…`, `Session compacted`, `N sessions followed`, "Start a new session with this agent", "Rename this session") |
| (b) the list of messages | conversation | chat (accessible names `Chat` and `Subagent chat`; prose "the chat") |
| (b) the main thread against subagents | `Main conversation`, group `Conversations`, `Back to Main Conversation` | `Main agent`, group `Agents`, `Back to Main Agent` |
| Brindle's agent session, in UI text | agent session | agent process ("the agent process isn't connected; nothing was sent", "the agent process on A8 has ended", "Brindle can't show this agent process any more; attach it again from Attach Session…", "closing the zone will interrupt it and end the agent process") |
| The terminal server's sessions | session | session, unchanged (`Attach Session…`; an agent row reads `agent · <activity> · <session title>`) |

The background menu's group is `Agents` rather than D11.3's `Subagents`, because it lists the main agent too; `Main agent` and the subagents' names are its rows. The refusals the core prefixes `session N:` keep that prefix: it names the terminal server's session by number, and Brindle strips it before showing a refusal where it does today.

### 2. User-visible text only (D11.1; `process R4`–`R6`, `types R9`)

Wire messages and fields, on-disk names, types, modules, files and debug-hook words keep "conversation". The rename is a change of string values, so no protocol version, transcript fixture or state format changes, and versions meet as before. `docs/code-map.md` gains a glossary line under its opening paragraph: "*Conversation* in code, wire and state names is what the UI calls a *session*: the agent's ACP session. Brindle's own server-held agent session is the *agent process* in UI text."

**`LIST_NOT_OFFERED` is a wire value, not just words.** The core sends `"the agent can't list conversations"` as a list refusal, and the client compares the refusal to the constant to mark an agent that can't list (`src/agent/model/choosing.rs`, `list_refused`). Changing the constant would make a new Brindle miss the mark from an older core and the reverse. So the constant keeps its value, and the client shows its own words for it ("the agent can't list sessions") wherever it shows the refusal. The implementer checks the client for any other comparison against server text in the same way (task 2.4) and treats each the same.

The server's other notices are shown as sent: a mixed fleet (a new Brindle on an older core, or the reverse) shows the core's words, old or new. Notices already in a log, a checkpoint or a replay keep the words they were written with.

### 3. Action ids, with no aliases (D11.2)

In `src/actions.rs`, `agent_continue_conversation` becomes `agent_continue_session` and `agent_conversations` becomes `agent_sessions`, with their new names. The old ids are dropped, not put in `ALIASES`: the user decided on 2026-12-18 that, as the only consumer, they fix their own keymap ("break things"), so nothing keeps the old ids working. A `[keybindings]` entry naming an old id is reported on the config line as an unknown action, as any unknown id is today, and `--action` with an old id fails as an unknown action. The action types (`AgentContinueConversation`, `AgentConversations`) keep their names (D11.1). This is a breaking change: the implementation PR's title takes `!`. The README's actions table names only the new ids.

### 4. Debug hooks keep their words (`testing R2`)

The focus words `conversations` and `conversation`, `failure:N:new_conversation`, the dump lines `--- conversation entries=…` and `--- palette conversations …`, and the selector `agent-subagent-conversation` stay as they are: e2e cases and docs depend on them, and they aren't shown to a person. What changes in a dump is only the quoted UI text it already prints (`--- startup step=opening state=running "Opening a new session"`, a notice's words, a palette row's text). `docs/reference/debug-hooks.md` keeps its words and gets the new quoted texts in its examples.

### 5. Where each word changes

- **App strings** (`src/`): about 87 lines, listed in the research by file; the strings in models are each pinned by a unit test that asserts them, which moves with them.
- **Server strings** (`remote-agent/src`): about 60 notices and refusals shown in a zone, and their unit and real-process tests.
- **Accessibility:** the tree test `src/test_support/a11y/components.rs` pins `Chat` and `Subagent chat`.
- **README:** the "Earlier conversations" section becomes "Earlier sessions", the actions table, the agent zone keys table ("the chat" where it meant the list of messages), and the background-work section.
- **Docs:** `docs/code-map.md` (wording, plus the glossary line), `docs/manual-checks/*`, `docs/reference/debug-hooks.md` (prose and quoted texts only), `ui/README.md` (G24's "conversations-palette row" becomes "sessions-palette row", G26).
- **Collisions to keep:** "Session restore", `session.toml`, tmux sessions, the terminal server's sessions and `Attach Session…` are untouched.

### 6. The specs: restated now, swept at archive

The delta specs restate in full every main-spec requirement that names a string or action id this change alters: 44 requirements in seven capabilities (the proposal lists them). In each, the whole requirement's prose is in the new words: sense (a) as "session", sense (b) as "the chat", the main thread as "the main agent".

Two things stay as they are on purpose, so other changes' deltas keep matching and the specs keep pointing at real hooks:

- **Requirement and scenario titles** keep "conversation" (`Continuing a conversation`, `The conversations palette`), and so do quoted references to a title ("see "A new conversation's starting options""). OpenSpec matches a MODIFIED requirement by its title and checks its scenarios by name; renaming them here would break every in-flight delta that names them.
- **Debug-hook words** inside backticks (`--- palette conversations`, the focus word `conversations`).

The rest of the specs' prose (about 200 requirements that say "conversation" without naming a changed string, mostly in `agent-zones`, `agent-sessions`, `command-line`, `agent-usage-ledger`, `profiles`, `session-restore`, `settings-dialog`, `terminal-server`, `tabs` and `desktop-notifications`) is swept in the archive step, in the same commit as the archive: the same words, written straight into `openspec/specs/`, titles and backticked hook words kept. Restating all of it here would make a delta of several thousand lines that collides with every in-flight change touching those requirements. The sweep is task 5.2. In `agent-sessions`, where "agent session" is the server's object and the capability's own name, the sweep writes "the agent's session" for sense (a) wherever "session" alone would be ambiguous.

### 7. Tests (`testing R1`, `R13`)

- **Unit tests** that assert a changed string move with it, in the same file.
- **The action table's test** (`palette_keys_and_picker_aliases` or a new test beside it): `agent_continue_session` and `agent_sessions` build their actions, `agent_continue_conversation` and `agent_conversations` resolve to no action; the palette lists `Continue Agent Session…` and `Agent Sessions…` and no old name.
- **`list_refused`:** a refusal reading the unchanged `LIST_NOT_OFFERED` marks the agent unlisted and shows "the agent can't list sessions".
- **The accessibility tree test** pins `Chat` and `Subagent chat`.
- **e2e:** cases that wait on a changed quoted text (a startup step, a notice) are updated; cases that use debug-hook words are untouched. A full run shows none waits on an old word.
- A test sweep: no user-visible string literal in production code under `src/`, `remote-agent/src` and `remote-protocol/src` holds "conversation" afterwards, except `LIST_NOT_OFFERED`'s value and the debug-hook words (task 4.3, a one-time grep recorded in the PR, not an architecture test).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Palette commands (`Continue Agent Session…`, `Agent Sessions…`, …) | Command, https://ui.shadcn.com/docs/components/command | none (words only) |
| The choosing screen and a stopped zone's buttons (`Sessions…`, `New session`, `Continue session`) | Empty, https://ui.shadcn.com/docs/components/empty, and Button, https://ui.shadcn.com/docs/components/button | none (words only) |
| The background-work menu (`Agents`, `Main agent`) | Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu | none (words only) |
| The start steps and the compaction line | Chain of Thought, https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought, and Chat's Marker, https://ui.shadcn.com/docs/ai-elements/radix/chat | none (words only) |
| The log's accessible name `Chat` | Message Scroller, https://ui.shadcn.com/docs/components/message-scroller (a `log` region) | none: the accessible name is the owner's to give |

## Risks / Trade-offs

- ["Session" now means both the agent's session and the terminal server's (`Attach Session…`)] → the agent process takes its own word in UI text, and `Attach Session…`'s agent rows carry the session's title; the README's glossary says which is which. The `agent-sessions` capability keeps its name and says "the agent's session" where needed.
- [A mixed fleet shows old and new words in one zone] → only for the core's notices, and only until both sides are upgraded; `LIST_NOT_OFFERED` keeps working (decision 2).
- [The spec sweep at archive is large and could drift from the restated part] → it uses the table of decision 1, keeps titles and hook words, and is reviewed as one commit.
- [Searching the code for a UI word no longer finds its identifier] → the glossary line in `docs/code-map.md`.
- [Other in-flight changes keep writing "conversation"] → the proposal's **Next:** asks each to use the new words when next revised; none of their deltas modifies a requirement restated here (checked when this change was written).

## Migration Plan

Config, state files and the wire are unchanged. Keymaps that name either old action id must be edited by hand (`agent_continue_conversation` → `agent_continue_session`, `agent_conversations` → `agent_sessions`); the config line names each one as an unknown action until then. Rollback is reverting the strings and ids.

## Open Questions

- The background menu's group label: `Agents` (chosen, decision 1) or D11.3's `Subagents`. One string and one spec line differ; nothing else does.
