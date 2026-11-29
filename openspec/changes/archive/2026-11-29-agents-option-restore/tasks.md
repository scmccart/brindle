# Tasks

## 1. Fixtures and failing tests

- [x] 1.1 Take the three captures from `origin/capture/option-defaults` into `remote-agent/tests/fixtures/acp/` (`claude-agent-acp-0.113.0`, `codex-acp-2.12.1` and `copilot-1.0.117` `-continue-options.log`), with `scripts/acpclient.py` and `scripts/capture-continue-options.py` beside the other capture scripts. Verify with `git log --stat -1`.
  Done: the capture commit cherry-picked whole (its `scripts/acp-log-wrapper.py` change included).
- [x] 1.2 Add the real-role tests to `remote-agent/tests/agents.rs` with the fake ACP agent: a resume that forgets the model and mode gets both set back, model first, before the agent is ready; a load that keeps the mode and forgets the model gets only the model set, its replay's empty mode triggering nothing; a load that keeps both gets no set; the resume in another mode (`an_exit_empties_both_lists_and_a_resume_in_another_mode_fills_them_and_says_so`) now gets its mode set back with no `Mode:` notice. Run them and see the first, second and fourth fail before the fix. Verify with `cargo test -p brindle-remote-agent --test agents options`.
  Done: four tests and the renamed one (`…_a_resume_in_another_mode_gets_it_set_back`); before the fix the resume, the load losing the model, the renamed one and 3.1's failed, and the load keeping both passed (it pins that nothing is sent, which held before too).

## 2. The server's pure code

- [x] 2.1 Add `acp/reduce/restore.rs` (pure, in `PURE_MODULES` and `fcis`'s table): `KeptValue`, `kept_values` (decision 5's rules), `resolve_kept`, `Unkept` and the notices' texts (decisions 3 and 8), and `next_restoring` (decision 7), with unit tests. Verify with `cargo test -p brindle-remote-agent acp::reduce::restore`.
  Done: with `KeptValue::{to_value, from_value}` for the checkpoint; 6 unit tests.
- [x] 2.2 Add `AgentSession::{kept, restoring}`, `Applied` on `Phase::Applying`, keeping the values in `replace_options` (`Compare::Held`/`Kept` only) and no mode comparison while restoring (`comparing`), `restoring` emptied by `clear_lists`, and the restore step: `ready` for a continue of the transcript's own conversation with values kept offers the answer with `Compare::None` and sets them back (`apply_restoring`), the answer read per `applied`, the lost answer, and `restored` (the `Mode:` notices of decision 9, `kept` taken, ready). Reducer tests for each scenario of the `agent-sessions` delta but the restarts, the replays of the three captures (as design.md's Tests lists them), and the existing tests whose continue in another mode changes. Verify with `cargo test -p brindle-remote-agent acp::reduce`.
  Done: `restored` re-holds the options with `Compare::Kept`, which gives decision 9's notices and takes `kept` in one place; the answers go through `applying_answered`/`applying_lost` (renamed from `starting_*`). 12 reducer tests and 3 capture replays in `restore.rs`'s `restoring` module; two `options.rs` tests changed (`a_continue_takes_its_answers_options_and_sets_back_a_mode_that_differs`, the muted load's).
- [x] 2.3 Checkpoint `kept` and `restoring` (whole, left out when empty, at most `MAX_OPTIONS` read) and the applying phase's `restoring` (`acp/checkpoint/state.rs`), with round-trip tests, a state without them reading as none, and an adoption mid-restore whose answer is read afterwards. Verify with `cargo test -p brindle-remote-agent acp::checkpoint`.
  Done: 3 tests; a read also refuses `restoring` outside a restore's applying phase.

## 3. Real roles and end to end

- [x] 3.1 See 1.2's tests pass, and add a real-role test of a core killed while the agent runs, the continue after its exit setting the model back (a stopped agent's session has no holder, so it doesn't outlast a core kill). Verify with `cargo test -p brindle-remote-agent --test agents`.
  Done: `values_kept_across_a_core_kill_are_set_back_after_the_agent_exits`, written with 1.2's; a first version killed the core after the exit and found no session, which the spec scenario now reflects.
- [x] 3.2 Add `agent-option-set-back` to `tests/e2e/cases/agent_options.rs` and the case list (the `agent-zones` delta's scenario), and change `agent-option-continue` (its mode set back, no `Mode:` notice). Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 BRINDLE_E2E_SLOW=2 cargo test --test e2e -- agent-option`.
  Done: the user sets Sonnet in the options palette and Plan with `agent_next_mode`; all nine `agent-option-*` cases pass at `BRINDLE_E2E_SLOW=2`. No dump line is new.

- [x] 3.3 Take the set-back captures from `origin/capture/option-restore` (claude-agent-acp 0.113.0, codex-acp 2.12.1, antigravity 1.5.17 and copilot 1.0.117 `-option-restore.log`, with `scripts/capture-option-restore.py`) and replay each in `restore.rs`, the core's sets answered with the capture's exchange for the same set. Verify with `cargo test -p brindle-remote-agent acp::reduce::restore`.
  Done: 4 replay tests; Codex's mode goes back through `session/set_config_option`, never the `set_mode` its capture answered `{}` with no update; design.md's capture requests now say what each answered.

## 4. Docs and checks

- [x] 4.1 Update `docs/code-map.md`'s ACP client entry (the restore step, `Applied`, `kept`, `restore.rs`, the checkpoint fields); no dump line changes, so CLAUDE.md is unchanged. Verify by reading the entry against the code.
  Done: a "Kept values" paragraph after the starting values', the phase's fields and the module list; README.md's agent options say what a continue does, and `fcis`'s table names `restore.rs` (with 2.1).
- [x] 4.2 Run `cargo test --locked --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and the agent e2e cases (`-- agent-`) at `BRINDLE_E2E_SLOW=2`, then `scripts/lint-commits`.
  Done: 3,483 tests pass and clippy is clean; the 106 `agent-` cases (the `remote-agent-*` ones included, with the static musl helper and fake agent rebuilt) pass at `BRINDLE_E2E_SLOW=2`. The first full run found `agents-option-defaults`' continue test still expecting no set, and a restore test's tag too long for the holder's socket path; both fixed.
