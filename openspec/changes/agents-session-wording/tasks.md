# Tasks

Before starting:
- Land this change before `agents-question-steps`, `agents-user-bubble-one-part` and `agents-prompt-list-editing` (their deltas use its words). Re-check that no open change's delta modifies one of the 44 requirements restated here (`grep '^### Requirement:'` over `openspec/changes/*/specs`); if one does, land that change first or fold its edit into this delta.
- Change user-visible text only: no wire message or field, on-disk name, type, module, file or debug-hook word (design decision 2, 4). `LIST_NOT_OFFERED`'s value stays.
- The research's classified list of strings is in the feedback batch's notes (`research-ui.md`, section 4); regenerate the raw list with a case-insensitive search for "conversation" in string literals.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Shared contracts

- [ ] 1.1 In `remote-protocol/src/client.rs`, document on `LIST_NOT_OFFERED` that its value is a wire value both sides compare and must not change with the UI's words (design decision 2). Verify `cargo test -p brindle-remote-protocol` passes and the constant's value is unchanged.

## 2. Pure code: the models' words

- [ ] 2.1 Change the words in the agent zone's models to the table of design decision 1: `src/agent/model/{choosing, queue, paging, startup, failure, children, points, ledger, recovery, prompt, phase, background}.rs` and `src/agent/model/list/blocks.rs` (the start steps, `Compacting session…` and `Session compacted`, `New session`, the rewind and fork palettes' and confirmation's words, `Main agent` and the group `Agents`, the agent process's notices). Verify with the unit tests in each file, updated to the new words.
- [ ] 2.2 Change the words of `src/agent/commands.rs` (`/clear` and `/rename` descriptions and refusals) and `src/agent/close.rs` (the clear and close confirmations, "end the agent process"). Verify with their unit tests.
- [ ] 2.3 Change the server's notices and refusals shown in a zone: `remote-agent/src/acp/reduce/{lifecycle, mod, clear, restore, rewind, rename, list, permission}.rs`, `remote-agent/src/acp/checkpoint/{format, adopt, harness}.rs`, `remote-agent/src/server/core/{policy, attachments, agents}.rs`. Verify with their unit tests and `cargo test -p brindle-remote-agent` (real-process tests included) passing; no transcript fixture changes.
- [ ] 2.4 Show the client's own words for `LIST_NOT_OFFERED` ("the agent can't list sessions") in `src/agent/model/choosing.rs` while still comparing against the unchanged value, and search `src/` for any other comparison against a server's text (`== brindle_remote_protocol::`, `starts_with`, `contains` on a refusal or notice) and handle each the same way. Verify with unit tests: the unchanged refusal marks the agent unlisted and shows the new words; an older core's text and a newer core's text both mark it.

## 3. The shell: actions, views, dialogs and the CLI

- [ ] 3.1 In `src/actions.rs`, rename the ids `agent_continue_conversation` → `agent_continue_session` and `agent_conversations` → `agent_sessions` with their new names, with no aliases for the old ids, and rename `Continue This Session`, `Rewind Agent Session…`, `Fork Agent Session…` and `Back to Main Agent` (design decision 3). Verify with the action table's tests: each new id builds its action, each old id resolves to no action, the palette lists only the new names, and a `[keybindings]` entry naming an old id is reported as an unknown action.
- [ ] 3.2 Change the words in `src/agent/conversations.rs` (the sessions palette's titles, rows, `Archived sessions…`, the shown-only note), `src/workspace.rs` and `src/workspace/{conversations, points}.rs` (`Continue a session of…`, `Rename session`, the clear and fork notices, the split refusal), and `src/agent/view.rs` (`Continue session`, `Choose a session`, the accessible names `Chat` and `Subagent chat`, Command, Empty and Button as they are). Verify with the view and Workspace tests in GPUI test windows, updated, and the accessibility tree test (`src/test_support/a11y/components.rs`) pinning `Chat` and `Subagent chat`.
- [ ] 3.3 Change the settings dialog's words (`src/settings_dialog/{clipboard, usage, profiles}.rs`, `N sessions followed`) and the CLI errors (`src/main.rs`, `src/instance.rs`). Verify with their tests.
- [ ] 3.4 Update the e2e cases that wait on a changed quoted text (a start step, a notice, a palette row's text), leaving debug-hook words alone. Verify with a full `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e` run from a `systemd-run --user --scope`.

## 4. Docs and the sweep check

- [ ] 4.1 Update README (the "Earlier conversations" section to "Earlier sessions", the actions table with the new ids only, the agent zone's keys table, the background-work and `Attach Session…` passages), `docs/manual-checks/*`, `docs/reference/debug-hooks.md` (prose and quoted texts only, its hook words kept), and `ui/README.md` (G24, G26). Verify by reading each against the built app.
- [ ] 4.2 Update `docs/code-map.md`'s wording and add the glossary line of design decision 2 under its opening paragraph. Verify by reading it.
- [ ] 4.3 Search production code in `src/`, `remote-agent/src` and `remote-protocol/src` for string literals holding "conversation" and record in the PR that the only ones left are `LIST_NOT_OFFERED`'s value and the debug-hook words of design decision 4. Verify the recorded search output.

## 5. Integration and the spec sweep

- [ ] 5.1 Run `cargo test --workspace`, `cargo test -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify all pass.
- [ ] 5.2 In the archive commit, after the seven deltas are synced, sweep the rest of `openspec/specs/`'s prose to the words of design decision 1 (design decision 6): every requirement body and scenario step that says "conversation" in sense (a) or (b), in `agent-zones`, `agent-sessions`, `command-line`, `agent-usage-ledger`, `profiles`, `session-restore`, `settings-dialog`, `terminal-server`, `tabs`, `desktop-notifications`, `accessibility`, `command-palette`, `remote-connections` and `ui-components`; keeping requirement and scenario titles, quoted title references and backticked debug-hook words; in `agent-sessions`, "the agent's session" where "session" alone is ambiguous. Verify with `openspec validate --specs --strict` passing and a search showing "conversation" left only in titles, title references and hook words.

## Workflow follow-up

- Archive the change in the implementation PR, with the sweep of task 5.2 in the archive commit.
- Tell the authors of the in-flight changes listed in the proposal's **Next:** to use the new words when they next revise them.
