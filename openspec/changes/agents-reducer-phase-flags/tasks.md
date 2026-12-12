# Tasks: agents-reducer-phase-flags

No behaviour changes (design decision 2). All the work is in the pure modules `remote-agent/src/acp/reduce/` and `remote-agent/src/acp/checkpoint/`; there is no shared-crate, shell, UI or e2e work. New tests are named as sentences (`testing R15`). Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Re-read on main

- [ ] 1.1 Confirm `agents-air-codex` and `agents-usage-codex` have merged (if either hasn't, stop and wait), then rebase this branch on `origin/main`. Read `reduce/lifecycle.rs`, `reduce/mod.rs` (`AgentSession`, `continuing`), `reduce/login.rs` (`AfterLogin`, `restart_for_login`'s callers) and `checkpoint/state.rs` (`phase_value`, `with_start`, `restore_start`, the flags) again, and record under design.md's "Re-read on main", with the base commit: every reader and writer of `chose`, every `Start::Continue` constructor and which origin it gets, and any phase added since that carries a continue. Verify: `git grep -n 'chose' remote-agent/src` matches the list, and `git log -1 --oneline origin/main` names the base recorded.

## 2. The origin in the reducer

- [ ] 2.1 In `reduce/lifecycle.rs`, add `Origin { Chosen, Named }` with its doc comment (design decision 2) and an `origin` field on `Start::Continue`, `Phase::Resuming` and `Phase::Loading`; give every constructor its origin (`choose_conversation` `Chosen`, `AgentSession::continuing`, `restart` and `restart_for_login`'s `AfterLogin::Ready` arm `Named`, plus any found in 1.1), have `start` copy it into the phase, and have `continued`'s `-32000` arm copy the phase's into the `Start::Continue` it rebuilds. Verify: `cargo build -p brindle-remote-agent` and the existing `cargo test -p brindle-remote-agent acp::reduce` pass with `chose` still present.
- [ ] 2.2 Switch the guards to the origin and remove the flag: `start`'s `Choice::Neither` arm and `continue_refused` match on `Origin` (both arms written, no `_`; `railway R3`), `wait_for_choice` and `continued` drop their resets, and `AgentSession::chose` goes with its initialiser and the `list.rs` test's assertion (now that the ready phase carries no origin). Verify: `git grep -n '\bchose\b' remote-agent/src/acp/reduce` is empty and `cargo test -p brindle-remote-agent acp::reduce` passes.
- [ ] 2.3 Add unit tests beside the code: `a_chosen_conversation_continues_with_a_chosen_origin_into_a_fresh_log` (the only `Chosen` constructor makes `Log::Fresh`), `a_chosen_continue_refused_after_a_restart_for_a_login_returns_to_choosing` (choose `s7`, `session/resume` answered `-32000`, `AGENT_RESTART`, the new agent offers neither resume nor load: the agent is choosing with `CANT_CONTINUE`), and `a_named_continue_refused_after_a_restart_for_a_login_fails_the_agent` (the same from a kept log's restart: failed). Keep the existing tests of a refused choice returning to choosing passing unchanged. Verify: `cargo test -p brindle-remote-agent acp::reduce::lifecycle` passes.
- [ ] 2.4 Rewrite the doc comments of `AgentSession::lists` and `methods` to say they are the agent process's, replaced by each `initialize` answer and read in `Ready`, which carries no greeting (design decision 1). Verify: `cargo doc -p brindle-remote-agent --no-deps` builds with no broken intra-doc link.

## 3. The checkpoint

- [ ] 3.1 In `checkpoint/state.rs`, write `"chosen": true` in a continue's `start` object and in the resuming and loading phase values when the origin is `Chosen`, left out when `Named`; read it in `restore_start` and the two phases (absent `Named`, `true` `Chosen`, else `Unreadable::Field { name: "chosen" }`), refusing `chosen` with a kept log or a muted replay the same way (design decision 3). Stop writing the top-level `chose` key, and refuse a state that has one as `Unreadable::Field { name: "chose" }`. Verify: `cargo test -p brindle-remote-agent acp::checkpoint` passes.
- [ ] 3.2 Extend `every_phase_round_trips` with a chosen continue in `Spawning`, `Restarting`, `Resuming`, `Loading` (shown) and `LoginRequired { then: AfterLogin::Start(..) }`; replace `a_choosing_session_round_trips_without_its_list`'s `chose` assertions with the origin on the resuming phase and the encoded `"chosen": true`; add `a_chosen_origin_that_contradicts_its_log_is_unreadable`, `a_state_with_the_earlier_chose_key_is_unreadable`, and `a_named_continue_encodes_as_before` (a named continue's phase and start encode without `chosen`, so the encodings other tests pin are unchanged). Verify: `cargo test -p brindle-remote-agent acp::checkpoint` passes, and `git diff` shows no change to any pinned encoding of a named continue.
- [ ] 3.3 Update `checkpoint/mod.rs`'s format notes: drop `chose` from the paragraph naming the flags and from the segment table's "always, whole" row, and say a chosen continue's `start` and its resuming or loading phase carry `chosen`. Verify: `git grep -n '\bchose\b' remote-agent/src` is empty.

## 4. Docs and the whole check

- [ ] 4.1 In `docs/code-map.md`'s reducer entry, name `Start::Continue`'s `Origin` and that `Resuming` and `Loading` carry it, beside the phase list; in `docs/architecture/audits/2026-11-26-agents-remediation.md`'s "Not planned", say the change moved `chose` and kept `lists` and `methods` where they are, with this change's name. Verify: both files name `Origin` or the change, and neither names `chose` as a field of `AgentSession`.
- [ ] 4.2 Run the checks CI runs. Verify: `cargo test --workspace` (the architecture test included) and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass.

## Workflow follow-up

- Archive the change in the implementation PR (no spec to sync: `skip_specs`).
