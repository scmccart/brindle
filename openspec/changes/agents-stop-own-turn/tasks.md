# Tasks

## 1. The server

- [x] 1.1 Failing tests in `acp/reduce/turn.rs`: a second stop ends the agent's own turn, holds a prompt sent meanwhile, answers a late form, and sends the message that the turn is stopped for
- [x] 1.2 Failing test in `remote-agent/tests/agents/agent_turn.rs` with the fake agent, which takes the stop and never goes idle
- [x] 1.3 `Step::stop` in `acp/reduce/turn.rs`, for `AGENT_CANCEL`

## 2. Brindle

- [x] 2.1 `ChatModel::cancel` while the agent's own turn is stopping, with a test that each stop goes to the server

## 3. Docs

- [x] 3.1 `docs/code-map.md`
