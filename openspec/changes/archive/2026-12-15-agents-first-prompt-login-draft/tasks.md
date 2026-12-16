# Tasks

Tests come first, written as sentences (`testing R15`). No test sleeps (`testing R9`).

## 1. The draft after a queued first prompt

- [x] 1.1 Model test `a_queued_first_prompt_stranded_by_a_login_becomes_the_draft` (`src/agent/model/login.rs`): handed while starting, taken, queued, then a login with no method gives `First::Unqueue("hi")` once; the same in one batch; a usable method keeps it queued; after ready a later demand touches nothing.
- [x] 1.2 Real-core test `a_first_prompt_queued_before_a_login_demand_is_left_as_the_draft`: `session/new` answers its login error only after the queue row shows `hi`; the dump reaches the demand with no queued line, the draft is `hi`, and no prompt reached the agent. It fails without 1.3.
- [x] 1.3 `Early::Queued`, `ChatModel::settle_queued` and `First::Unqueue`; `Agent::apply_absorbed` sends `AGENT_UNQUEUE` and sets the draft.
- [x] 1.4 `a_first_prompt_to_an_agent_needing_a_login_is_left_as_the_draft` waits for the demand with nothing queued, whichever order came.
- [x] 1.5 Verify: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p brindle --bin brindle` on Windows.
