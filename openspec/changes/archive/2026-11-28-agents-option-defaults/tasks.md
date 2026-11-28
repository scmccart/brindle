# Tasks

## 1. Shared contract: the wire field

- [x] 1.1 Add `StartingOption`, `StartingValue` (`{"kind":"text","text":…}`, `{"kind":"flag","on":…}`), `MAX_STARTING_OPTIONS` (32) and `MAX_STARTING_TEXT` (1 KiB) to `remote-protocol/src/client.rs`, and `SpawnAgent::options` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`); a spawn without the field decodes with none, and one with it round-trips (`client.rs` tests); `fuzz.rs` builds spawns with options. Verify with `cargo test -p brindle-remote-protocol`.
  Done: the types, the field, its encoding and refusals in `client.rs`'s tests, a sample with options, three fuzz cases.
- [x] 1.2 Add the transcript `client-agent-starting-options` to `remote-protocol/tests/transcripts.rs` (a spawn with three values, the start's conversation and options, a prompt refused while applying, ready) and generate its fixture with `BRINDLE_REGEN_FIXTURES=1`, no other fixture changed (`git status`). Verify with `cargo test -p brindle-remote-protocol --test transcripts`.
  Done: `client-agent-starting-options.hex` is the only new fixture, none changed.

## 2. The server's pure code

- [x] 2.1 Add `acp/reduce/starting.rs` (pure): `resolve` (decisions 1 and 2) and `next_starting` (decision 4's order), the `Unmatched` texts, with unit tests over every captured agent's options (category, id and name keys; value, name and case matches; Copilot's URL modes; Claude's `fast` select by `true`; a toggle by `on`; each miss). Verify with `cargo test -p brindle-remote-agent acp::reduce::starting`.
  Done: `starting.rs` joins `PURE_MODULES` and `fcis`'s table; 7 tests over the Claude, Codex and Copilot captures.
- [x] 2.2 Add `AgentSession::starting` (`AgentSession::new` and `::choosing` take the values), `Phase::Applying { session, greeting, option, value }`, `Purpose::Starting` and `rpc.starting`, and the apply step (decision 12): `ready` applies values for a new conversation and spends them for a continue; each answer is read as a client set's, then the next is tried; misses and refusals are notices; output lost while applying; `Applying` in every phase match (not ready, reading, modes compared with the held options, stops as `Ready`). Unit tests in `reduce/` for each scenario of the `agent-sessions` delta but the restart. Verify with `cargo test -p brindle-remote-agent acp::reduce`.
  Done: the values go on with `AgentSession::with_starting` rather than new constructor arguments; `ready` takes `Opened::{New, Continued}`; 9 harness tests in `starting.rs`'s `applying` module.
- [x] 2.3 Checkpoint `starting` (whole, left out when empty), the `applying` phase and `Purpose::Starting` (`acp/checkpoint/state.rs`), with round-trip tests, a state without them reading as none, and an adoption mid-apply whose answer is read afterwards (`checkpoint/` tests). Verify with `cargo test -p brindle-remote-agent acp::checkpoint`.
  Done: the writing and reading landed with 2.2 (the phase match needed them); 3 tests here, including a truncated adoption's lost answer and an applying phase with no set out refused.
- [x] 2.4 Extend `policy::agent_spawn_refusal` with the bounds of decision 11 (count, empty option, length, control characters), with unit tests. Verify with `cargo test -p brindle-remote-agent server::core::policy`.
  Done: it takes the spawn's options; one test over each bound and the command's precedence.

## 3. The server's shell

- [x] 3.1 Pass `SpawnAgent::options` from `sessions.rs` into `Agent::new` and `Agent::choosing` (`agents.rs`), never into `Agent::continuing`. Verify with `cargo test -p brindle-remote-agent` (all).
  Done: committed with 2.4.
- [x] 3.2 Real-role tests in `remote-agent/tests/agents.rs` with the fake ACP agent: a spawn with values sets them in order before the agent is ready while a prompt sent meanwhile is refused, and the prompt sent once ready reaches the agent after the sets; a spawn continuing a conversation sends no set. Verify with `cargo test -p brindle-remote-agent --test agents`.
  Done: 4 tests, adding a continue after the values were set, the bounds refused with nothing listed, and a set out at a core kill answered to the new core.

## 4. Brindle

- [x] 4.1 Add `Profile::options` (`OptionSetting`, its `Deserialize`), the config errors of decision 10 and `ConfigFinding::AgentOnly` for a terminal profile, with unit tests in `src/config.rs`; document the key in `assets/default-config.toml`'s commented agent profile example if it has one, and in README.md's Agent tabs section. Verify with `cargo test -p brindle config`.
  Done: 3 tests; the default config has no agent profile example, so only README.md documents the key. A value of the wrong type is toml's error at its line (it can't name the profile), so the `profiles` delta says that.
- [x] 4.2 Carry the profile's values in `AgentSpawnRequest::options` (`src/agent/spawn.rs`, sorted as the profile's table is), empty for a continue, and into `SpawnAgent` (`src/remote/local/connection.rs`), with unit tests in `spawn.rs` and the connection's spawn test. Verify with `cargo test -p brindle agent::spawn remote::local`.
  Done: a choosing start keeps them, `continuing` and `continuing_listed` clear them; one test in `spawn.rs`, and `session.rs`'s scripted-core spawn checks carry a value and a continue's absence.

## 5. End to end

- [x] 5.1 Add `agent-option-defaults` and `agent-option-defaults-refused` to `tests/e2e/cases/agent_options.rs` and the case list (the `agent-zones` delta's scenarios: the sets in order before the `-p` prompt, the values and notices in the dump, the prompt answered after a miss and a refusal). Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-option`.
  Done: both pass with the other six `agent-option-*` cases; the first also holds a set's answer to show the zone starting with `-p`'s prompt unsent.
- [x] 5.2 Update `docs/code-map.md`'s agent and server entries (the apply step, `Phase::Applying`, the config key) and CLAUDE.md where it lists agent profile keys; no dump line changes. Verify by reading the entries against the code.
  Done: the protocols, ACP client (a "Starting values" paragraph, the phase and purpose lists, `starting.rs`) and commands-and-options entries; CLAUDE.md lists no agent profile keys, so it is unchanged.

## 6. Checks

- [x] 6.1 `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo fmt --check` on the changed files, and the e2e `agent` cases under `scripts/with-xvfb`, against the baseline. Verify by the counts in the report.
  Done: 3221 passed, 0 failed, 4 ignored (baseline 3193/0/4); clippy clean; e2e `agent` 85 passed, 0 failed, 2 skipped (the static fake agent's `remote-agent-*` cases); `cargo fmt --check` is no gate, since main isn't rustfmt-formatted.

## Workflow follow-up

- Capture request 1 of design.md (a continued conversation's values) before release, to settle decision 6.
- Archive the change (`docs(openspec): archive agents-option-defaults`) on the implementation PR.
