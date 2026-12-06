# Proposal

**Depends on:** `agents-commands` (the completion list, option commands, `local_command` and the `brindle:` long names) and `agents-profiles` (the close confirmation, `close_plan`), implemented and archived. No server, wire or config change, so it stacks on `main` alone.

## Why

Every agent CLI a user comes from (Claude Code, Codex, Gemini, Copilot) ends with `/exit`, and a shell zone ends with `exit`. An agent zone doesn't: `/exit` typed at its prompt goes to the agent as a prompt (no captured agent offers such a command), and the only ways out are Close Zone (ctrl-shift-x), the header's ×, and Close Tab. The user asked for `/exit` to end the agent session and close the zone.

## What Changes

- **`/exit`, a command of Brindle's own.** Sent from an agent zone's prompt input (alone on its line, whitespace before the slash ignored, as an option command is), it closes the zone as Close Zone does: the agent session ends in the terminal server (`CLOSE`, the agent hung up), nothing reaches the agent as a prompt, nothing is queued and nothing is added to the conversation. `/brindle:exit` always means the same.
- **A busy agent asks first.** While the agent is working or waiting for permission, `/exit` opens the existing close confirmation (Cancel focused), exactly as ctrl-shift-x does; the prompt input is emptied either way.
- **The tab's last zone closes the tab**, and the window's last tab its window (the last window quits Brindle), as Close Zone and a shell's `exit` already do. Focus goes to the most recently focused zone left.
- **Brindle's `/exit` wins over an agent's.** An agent command named `exit` is left out of the zone's list and can't be run by name (recommended; design.md's open question 1).
- **One enter runs it.** Typed in full, `/exit` and enter close the zone; a partial word (`/ex`) and enter complete the name first, as every command does today.
- **`/exit now` is refused** beside the input ("/exit takes nothing after it"), the text kept; `/exit` followed by more lines is a prompt, as for option commands. A launch's `-p /exit` and a queued or held prompt stay text.
- **Brindle's commands are marked as Brindle's.** Every row of the completion list that is Brindle's (`/exit` and the option commands) carries a small `Brindle` badge, the agent's rows none; the dump's row ends with `  (Brindle)`.
- **A small registry.** Commands of Brindle's own that act on the zone are one closed enum, `ZoneCommand`, with one variant, `Exit`; a later command is a new variant, which the compiler then asks every match to handle.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-zones`: zone commands and `/exit` (new requirements); the completion list lists and marks Brindle's commands, and enter runs a zone command typed in full.
- `ui-components`: a prompt input suggestion may carry a badge.

## Impact

- **`brindle`**: `src/agent/commands.rs` (pure: `ZoneCommand`, the zone commands in `completion`, `local_command` and `completion_key`, option commands' names avoiding a zone command's, the rows' `CommandBy`), `src/agent/model/prompt.rs` (`Submit::Zone`, `Why::TakesNothing`), `src/agent/mod.rs` (`AgentAsk::Close`), `src/agent/view.rs` (the badge), `src/zone_view.rs` (`AgentAsk::Close` → `request_close_zone`), `src/agent/close.rs`'s list of close paths.
- **`brindle-ui`**: `Suggestion::badge`, drawn with `Badge`, shown in the gallery and listed in `ui/README.md`.
- **Not touched:** the terminal server, client protocol 4, the transcript, the checkpoint, config, state files.
- **Tests:** unit tests in `commands.rs` and `model/prompt.rs`, entity tests in `src/agent/tests.rs` and `src/zone_view.rs`, e2e cases `agent-exit-*`, the completion rows' parser in the e2e self-test.
- **Docs:** README.md's "Commands and options", `docs/code-map.md`'s commands entry, CLAUDE.md's completion row form, `ui/README.md`.
