# Tasks

## 1. The wire

- [x] 1.1 `Initialized.instructions` (`acp/forms.rs`), read by `initialize_result` in `acp/v1/decode.rs` from `append: true` alone. Tests: every captured `initialize` answer, where only Antigravity's offer it, and the odd forms.
- [x] 1.2 `instructions` on `Request::NewSession` and `Request::Continue`, written by `start_meta` in `acp/v1/encode.rs` beside the predictions' member. Tests: both members, each request, and the lines of before when there are none.

## 2. The reducer

- [x] 2.1 `acp/reduce/instructions.rs`, a whole pure module (`fcis`'s table, `PURE_MODULES`): `compose`, `Instructions`, and which starts carry the text. Tests: a new conversation, a load, a resume, a clear, no fork, and agents that don't offer it.
- [x] 2.2 The one try more after a refusal (`created` and `continued` in `lifecycle.rs`), its notice, and `may_start`. Tests: each request refused once and twice, a replay that had begun, a login's demand, a shared process, and a later start.
- [x] 2.3 The checkpoint's `instructions`. Tests: a round trip, a value that doesn't read, and a new core between the two tries.

## 3. The shell

- [x] 3.1 `Output::instructions`, logged by `agent_apply`.
- [x] 3.2 A real-process test with the fake agent (`remote-agent/tests/agents/instructions.rs`): the text arrives and is logged, an agent without the offer gets nothing, and a refusing one starts.

## 4. Docs

- [x] 4.1 README, `docs/code-map.md`, and `fcis`'s table.
- [x] 4.2 `agents-composed-instructions`, proposal only, has what this change leaves out.
