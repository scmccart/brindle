# Tasks

## 1. Shared contracts: client protocol and transcript

- [x] 1.1 `brindle-remote-protocol`: `MSG_AGENT_CLEAR` (69) with `{ session }`, answered `OK` or `ERROR`; `Welcome::clear` (optional, omitted when false, set only on protocol 4); the module docs' protocol 4 notes; transcript tests byte for byte with and without the flag; fuzz the decoder
- [x] 1.2 `brindle-transcript`: `Event::Cleared { through }` (`"kind":"cleared"`), its fold (entries through it, trimmed count, plans, queue and held prompt dropped), `replay` starting after the cut, `page`'s `Window.earlier` counting only kept entries; `cleared.json` fixture; replay and fold property tests with clears; `fuzz.rs`
- [x] 1.3 Capture requests 1 and 2 (design): Claude, Codex, Copilot, Antigravity second `session/new` and `session/close`; Copilot's `/rename` as a prompt; add the logs under `remote-agent/tests/fixtures/acp/`
## 2. Terminal server: the reducer (pure)

- [x] 2.1 `acp/v1`: decode `sessionCapabilities.close` into the greeting; encode `session/close { sessionId }`; tests over every captured `initialize`
- [x] 2.2 `Command::Clear` from `Ready`: `session/new` in the conversation's cwd, `Phase::Creating { clearing: Some(Clearing { old, values }) }`; during a turn, cancel as `AGENT_CANCEL` does and keep `pending_clear` until the prompt's answer
- [x] 2.3 On the answer: `Applying { applied: Applied::Clearing }` with the carried values (restore order and notices), then one step that emits `Cleared { through }`, the new untitled `Conversation` (old `retitle`), `Ready { session: new }`, and `session/close` when advertised; its answer logged only
- [x] 2.4 Failures: an error answer to the clear's `session/new` falls back to a restart (the notice, hang-up, `Phase::Restarting { start: Start::Clear(..) }`, `session/new` and `Applying { Clearing }` on the new process, then the cut, no `session/close`); a failed restart leaves the log uncut, the failed or exited state, and `Start::Continue { log: Kept }` of the old conversation on Continue; `-32000` → `LoginRequired` with `AfterLogin::Clear`; `Refused::{ClearBusy, ClearNotReady}`; kept text of cut entries released as trimmed entries' is
- [x] 2.5 Unit tests for 2.2–2.4 (design decision 11's reducer list), and a replay test over a scripted capture with a clear
- [x] 2.6 Checkpoint: `clearing` on `Creating`, `Applying` and `Ready`, and `Start::Clear` in the checkpointed start, optional and omitted when absent; round trips; adoption mid-clear keeps the old conversation and adds the "clear didn't finish" notice

## 3. Terminal server: the core and the fake agent

- [x] 3.1 The core handles `AGENT_CLEAR` (attached client only, protocol 4, refusals as `ERROR`) and sets `WELCOME.clear`
- [x] 3.2 `brindle-fake-acp-agent`: a second `session/new` on one connection, `session/close`, a script that refuses a second session, one whose restart refuses `initialize`, and a mode that offers `rename` without the title capability
- [x] 3.3 Real-role tests (`remote-agent/tests/agents.rs`): clear on the same pid with `session/close`; options set again; `LIST` shows the new conversation; the restart fallback on a new pid with the old conversation listed; a failed restart continued; SIGKILLed core mid-clear

## 4. Client: pure and model

- [x] 4.1 `src/agent/commands.rs`: `ZoneCommand::{Clear, Rename}`, `Takes`, `ZoneRun`, `RenameRoute` and `rename_route`; availability in `completion` and `local_command` (`/clear` only with `WELCOME.clear` and no clear under way; `/rename` only with a route); `Local::Unavailable`; option commands skip the new names; unit tests
- [x] 4.2 Model: `Submit::Zone(ZoneRun)`, `KeyOutcome::Zone(ZoneRun)`, `Why::{TakesNothing, NoRename, NoClear}` with their reasons; model tests while ready and streaming

## 5. Client: shell

- [x] 5.1 `Requests::clear`, `AgentLink::clear`, `Session::clear` (sent only when the core's `WELCOME` has `clear`), `Sent::Clear`, `Replied::ClearRefused` on the notice line
- [x] 5.2 `Agent`: `ZoneRun::Clear` sends at once when idle, else emits `AgentAsk::ConfirmClear`; `ZoneRun::Rename(Some)` by `Title` → `AgentAsk::Rename(title)`, by `AgentCommand` → a prompt `/rename TITLE` through the usual path and `AgentAsk::Rename(title)` for the tab; `Rename(None)` → `AgentAsk::RenamePrompt`; entity tests
- [x] 5.3 `Workspace`: `CloseTarget::Clear { tab, zone }` on the close confirmation (shadcn `AlertDialog`, as the close confirmation); `apply_tab_title(tab, text)` factored out of `rename_tab_at`; the "Rename conversation" prompt (the existing rename prompt); on `Cleared`, clear the manual title of the zone's tab when it is the active zone, and the notice when the agent lists; Workspace tests in a GPUI test window
- [x] 5.4 The startup indicator's step for a new conversation between `OK` and the cut; the dump (`--- confirm clear …`, completion rows) and its self-test

## 6. End-to-end, docs and checks

- [x] 6.1 E2E cases in `tests/e2e/cases/agent_clear_rename.rs` (`needs_fake_agent()`, debug build): `agent-clear-idle`, `agent-clear-busy`, `agent-clear-options`, `agent-clear-restart`, `agent-clear-restart-fails`, `agent-rename-title`, `agent-rename-command`, `agent-rename-none`
- [x] 6.2 `agent-exit-completion` and `agent-command-completion` still pass with the new rows (`agent-command-completion` is no longer an e2e case: its checks are the real-core `options` tests in `src/agent/view/tests/real_core`, which pass)
- [ ] 6.3 `docs/code-map.md` (agent zone commands; the reducer's clear), README's agent zone commands, `docs/reference/e2e.md` (the fake agent's new scripts)
- [ ] 6.4 Manual checks in `docs/manual-checks/README.md`: each real agent keeps its process on `/clear` and lists the old conversation; `/rename` shows in Claude's, Codex's and Copilot's own lists; the clear confirmation in brindle-light and brindle-dark
- [ ] 6.5 `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test -p brindle --test architecture`, and `openspec validate agents-clear-rename --strict`
