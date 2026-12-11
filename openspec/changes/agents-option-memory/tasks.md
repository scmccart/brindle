# Tasks

Docs only until applied. Never run `cargo fmt` (the repository isn't rustfmt-formatted).

## 1. Start

- [ ] 1.1 Rebase on main and re-read what this change touches, since `agents-air-codex` and `agents-usage-codex` (unmerged) change the reducer and the zone's option handling: `AgentZone::set_option` and its callers (`src/agent/mod.rs`), `Sent::SetOption` (`src/agent/model/ledger.rs`), the zone's options model (`src/agent/model/options.rs`), `spawn::starting_options` (with `agents-option-flags`' layers if it has landed; else add the layering, its decision 5), `RecentDirs` and `session::StateFile` (`src/recent_dirs.rs`, `src/session.rs`, `main.rs`), `Workspace::apply_config` and `renamed` (`src/workspace.rs`), and `ConfigFinding::AgentOnly` (`src/config.rs`). Note in design.md's Context anything that moved. Verify with `openspec validate agents-option-memory --strict`.

## 2. Pure code

- [ ] 2.1 Add `src/agent_options.rs` (pure, in the `fcis` pure-module list): `Remembered`, `RememberedValue`, `remember` (32 per profile, least recently chosen evicted; 64 profiles), `forget`, `rename` (case ignored), `parse`/`to_text` keeping unknown top-level tables, `AgentOptionsLoad::{Read, Bad, Newer}`, an unreadable entry left out (decisions 5, 7, 8). Unit tests: round trip, unknown tables kept byte for byte through a write, a newer version, a bad file, a bad entry, both bounds, a rename. Verify with `cargo test -p brindle agent_options`.
- [ ] 2.2 Add `remembered_key` and `remembered_setting` (decision 5) with unit tests over the captured agents' options (Claude's `mode`, `model`, `effort` and `fast`; Codex's `reasoning_effort`; a second option of one category keyed by id). Verify with `cargo test -p brindle agent_options`.
- [ ] 2.3 Add the zone's pending choices (`Chosen`, `confirmed`) to the options model (decision 2): recorded at `set_option`, remembered when an `Options` event while ready shows the value current, cleared by a stop, a new conversation or a later choice, never by the agent's own change. Unit tests for each. Verify with `cargo test -p brindle agent::model::options`.
- [ ] 2.4 Add the remembered layer to `spawn::starting_options` between the profile's and the launch's, and the merged trim (decision 8), with unit tests: remembered over the profile by key ignoring case, the launch over both, past 32 the profile's unnamed entries dropped from the end and then the least recently chosen remembered ones. Verify with `cargo test -p brindle agent::spawn`.
- [ ] 2.5 Add `Profile::remember_options` (a boolean, default false), its type error at its line, and `AgentOnly` on a terminal profile (decision 4), with config tests. Verify with `cargo test -p brindle config`.

## 3. Shell

- [ ] 3.1 Read `agent-options.toml` at the instance's start into a global and write it through `session::StateFile` within seconds of a change and at `Workspace::quit`, off the UI thread, never from a debug run beside the instance (decision 7); a log line for `Bad` and `Newer`. Verify with `cargo test -p brindle agent_options` and a `Workspace` test that a debug run writes nothing.
- [ ] 3.2 Record a zone's confirmed choice for a remembering profile, pass the remembered layer to every new conversation's `SPAWN_AGENT` (new tab, split, a stopped zone's New conversation, a choosing session's start) and never to a continue, show the merged values as pending chips, and move entries on `apply_config`'s renames. `Workspace` tests in a GPUI test window for the `profiles` and `agent-zones` delta scenarios: the last model chosen, off by default, the agent's own change, a refused change, a rename, continued conversations, and pending remembered values. Verify with `cargo test -p brindle workspace::window_tests`.
- [ ] 3.3 Add `agent_forget_options` (`src/actions.rs`), listed as Forget Remembered Options only while an agent zone of a remembering profile is active, forgetting and saying so on the notice line, or that there is nothing to forget (decision 6). It follows the shadcn/ui Command palette and the notice line as built. `Workspace` tests for both `agent-zones` scenarios. Verify with `cargo test -p brindle workspace::window_tests` and `cargo test -p brindle actions`.

## 4. End to end and docs

- [ ] 4.1 Add the e2e case `agent-option-memory` (`tests/e2e/cases/agent_options.rs` and the case list): with `BRINDLE_STATE_DIR` set and a profile with `remember_options = true`, the user sets the model in the options palette, the agent confirms, Brindle quits; a `--no-restore` launch of the profile sends the model as a starting value before the prompt, and `agent-options.toml` holds it. Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-option-memory`.
- [ ] 4.2 Document `remember_options` and Forget Remembered Options in README.md (agent profiles), `agent-options.toml` beside `recent-dirs.toml` where the state directory is described, and add a `docs/code-map.md` entry for `agent_options.rs` and the zone's pending choices. Verify by reading the rendered sections.
- [ ] 4.3 Run the full checks. Verify with `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.

## Workflow follow-up

- Archive the change in the implementation PR, syncing its delta specs.
