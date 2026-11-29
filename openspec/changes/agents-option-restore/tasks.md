# Tasks

## 1. Fixtures and failing tests

- [ ] 1.1 Take the three captures from `origin/capture/option-defaults` into `remote-agent/tests/fixtures/acp/` (`claude-agent-acp-0.113.0`, `codex-acp-2.12.1` and `copilot-1.0.117` `-continue-options.log`), with `scripts/acpclient.py` and `scripts/capture-continue-options.py` beside the other capture scripts. Verify with `git log --stat -1`.
- [ ] 1.2 Add the real-role tests to `remote-agent/tests/agents.rs` with the fake ACP agent: a resume that forgets the model and mode gets both set back, model first, before the agent is ready; a load that keeps the mode and forgets the model gets only the model set, its replay's empty mode triggering nothing; a load that keeps both gets no set; the resume in another mode (`an_exit_empties_both_lists_and_a_resume_in_another_mode_fills_them_and_says_so`) now gets its mode set back with no `Mode:` notice. Run them and see the first, second and fourth fail before the fix. Verify with `cargo test -p brindle-remote-agent --test agents options`.

## 2. The server's pure code

- [ ] 2.1 Add `acp/reduce/restore.rs` (pure, in `PURE_MODULES` and `fcis`'s table): `KeptValue`, `kept_values` (decision 5's rules), `resolve_kept`, `Unkept` and the notices' texts (decisions 3 and 8), and `next_restoring` (decision 7), with unit tests. Verify with `cargo test -p brindle-remote-agent acp::reduce::restore`.
- [ ] 2.2 Add `AgentSession::{kept, restoring}`, `Applied` on `Phase::Applying`, keeping the values in `replace_options` (`Compare::Held`/`Kept` only) and no mode comparison while restoring (`comparing`), `restoring` emptied by `clear_lists`, and the restore step: `ready` for a continue of the transcript's own conversation with values kept offers the answer with `Compare::None` and sets them back (`apply_restoring`), the answer read per `applied`, the lost answer, and `restored` (the `Mode:` notices of decision 9, `kept` taken, ready). Reducer tests for each scenario of the `agent-sessions` delta but the restarts, the replays of the three captures (as design.md's Tests lists them), and the existing tests whose continue in another mode changes. Verify with `cargo test -p brindle-remote-agent acp::reduce`.
- [ ] 2.3 Checkpoint `kept` and `restoring` (whole, left out when empty, at most `MAX_OPTIONS` read) and the applying phase's `restoring` (`acp/checkpoint/state.rs`), with round-trip tests, a state without them reading as none, and an adoption mid-restore whose answer is read afterwards. Verify with `cargo test -p brindle-remote-agent acp::checkpoint`.

## 3. Real roles and end to end

- [ ] 3.1 See 1.2's tests pass, and add a real-role test of a core killed while the agent is stopped, the continue setting the model back. Verify with `cargo test -p brindle-remote-agent --test agents`.
- [ ] 3.2 Add `agent-option-set-back` to `tests/e2e/cases/agent_options.rs` and the case list (the `agent-zones` delta's scenario), and change `agent-option-continue` (its mode set back, no `Mode:` notice). Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 BRINDLE_E2E_SLOW=2 cargo test --test e2e -- agent-option`.

## 4. Docs and checks

- [ ] 4.1 Update `docs/code-map.md`'s ACP client entry (the restore step, `Applied`, `kept`, `restore.rs`, the checkpoint fields); no dump line changes, so CLAUDE.md is unchanged. Verify by reading the entry against the code.
- [ ] 4.2 Run `cargo test --locked --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and the agent e2e cases (`-- agent-`) at `BRINDLE_E2E_SLOW=2`, then `scripts/lint-commits`.
