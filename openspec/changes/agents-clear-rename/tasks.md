# Tasks

## 1. Pure: zone commands that take text (`src/agent/commands.rs`)

- [ ] 1.1 Add `ZoneCommand::{Clear, Rename}` to the enum and `ALL`, with names, long names (`brindle:clear`, `brindle:rename`), descriptions and `takes() -> Takes { Nothing, Line }`; `Rename` has the hint `<title>`
- [ ] 1.2 Add `ZoneRun { Exit, Clear, Rename(Option<String>) }`; `local_command` returns `Local::Zone(ZoneRun)`, `TakesNothing` for `/clear` with text, the trimmed rest of the line (blank → `None`) for `/rename`, and `None` with more lines after
- [ ] 1.3 `completion` lists `/clear` and `/rename` after option commands, hides an agent's `clear` and `rename`, and option commands skip the new names; `completion_key` runs a fully typed `/clear` on enter and accepts `/rename ` (it takes text)
- [ ] 1.4 Unit tests: design decision 11's `commands.rs` list, plus the dump rows' `(Brindle)` mark for both commands

## 2. Pure: what a clear starts and asks (`src/agent/spawn.rs`, `src/agent/close.rs`)

- [ ] 2.1 `clear_request(profile, host, conversation, options) -> NewAgent`: `NewAgent::Chosen` in the conversation's `cwd` (else the start's directory), the session's option values over the profile's starting values; refuse a gone or non-agent profile as `continuing_profile` does
- [ ] 2.2 `ConfirmFor::{Close, Clear}`: the confirmation's title, body and action text for a clear ("Clear the conversation?", "Clear"), reusing `close_plan`'s busy lines
- [ ] 2.3 Unit tests for both, in their files

## 3. Model (`src/agent/model/{prompt, options}.rs`)

- [ ] 3.1 `Submit::Zone(ZoneRun)` and `KeyOutcome::Zone(ZoneRun)`; `Why::TakesNothing { command }` gives "/clear takes nothing after it"
- [ ] 3.2 Model tests: `/clear` and `/rename Build` while ready and streaming, `/clear all` refused with the text kept, enter on the list

## 4. Shell: entity, zone tree and window

- [ ] 4.1 `Agent` maps `ZoneRun::Clear` to `AgentAsk::Clear` and `ZoneRun::Rename(t)` to `AgentAsk::Rename(t)`, emptying the draft first (`AgentUpdate::ClearDraft`); entity tests with `take_calls` empty
- [ ] 4.2 `ZoneTreeView::request_clear_zone(id)`: `close_plan` for the zone; `Now` → `start_clear` (build with `clear_request`, `self.starts.agent`, `replace_agent`); `Ask` → emit `ClearZoneAsk`; zone tree tests beside the `/exit` ones (idle replaces with a new spawn carrying values and directory, focus kept; busy asks and closes nothing)
- [ ] 4.3 `Workspace`: `CloseTarget::Clear { tab, zone }` on the close confirmation (shadcn `AlertDialog`, as the close confirmation), confirming calls `start_clear`; the transient notice when the old agent lists conversations; clear the tab's manual title when the zone is its active zone
- [ ] 4.4 `Workspace::apply_tab_title(tab, text)` factored out of `rename_tab_at`'s submit; `rename_zone_tab(tab, Some(title))` applies it, `None` opens the rename prompt; `ZoneTreeView` forwards `AgentAsk::Rename` with its tab; Workspace tests in a GPUI test window (`/rename Build` sets the manual title and calls `retitle_active`; `/rename` opens the prompt with the title)
- [ ] 4.5 The dump: `--- confirm clear target=zone:ID busy=…`; self-test over it

## 5. End-to-end and docs

- [ ] 5.1 E2E cases in `tests/e2e/cases/agent_clear_rename.rs` (`needs_fake_agent()`): `agent-clear-idle`, `agent-clear-busy`, `agent-clear-options`, `agent-rename`, `agent-rename-prompt` (design decision 11); run on a debug build
- [ ] 5.2 `agent-exit-completion` and `agent-command-completion` still pass with the two new rows
- [ ] 5.3 `docs/code-map.md` (agent zone commands), README's agent zone commands, CLAUDE.md/AGENTS.md's description of completion rows if it lists zone commands
- [ ] 5.4 Manual checks in `docs/manual-checks/README.md`: Claude and Codex `/clear` then Agent Conversations… lists the old conversation; `/rename` shows in each agent's own list; the clear confirmation's look in brindle-light and brindle-dark
- [ ] 5.5 `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `openspec validate agents-clear-rename --strict`
