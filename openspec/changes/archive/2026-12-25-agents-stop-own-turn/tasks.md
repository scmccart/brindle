# Tasks

## 1. The server

- [x] 1.1 Failing tests in `acp/reduce/turn.rs`: a second stop ends the agent's own turn, holds a prompt sent meanwhile, answers a late form, and sends the message that the turn is stopped for
- [x] 1.2 Failing test in `remote-agent/tests/agents/agent_turn.rs` with the fake agent, which takes the stop and never goes idle
- [x] 1.3 `Step::stop` in `acp/reduce/turn.rs`, for `AGENT_CANCEL`

## 2. Brindle

- [x] 2.1 `ChatModel::cancel` while the agent's own turn is stopping, with a test that each stop goes to the server

## 3. While the agent starts

- [x] 3.1 Failing tests in `acp/reduce/restore.rs`: a stop reaches the agent's own turn while values are set back, and a prompt queued then waits for that turn
- [x] 3.2 `cancel` and `stop` by `conversation_id`, and `become_ready` through `send_waiting`
- [x] 3.3 A clear of an empty log ends the agent's own turn

## 4. The core's log

- [x] 4.1 `Output::stop`, and `server/core/agent_log.rs` with its tests
- [x] 4.2 The restart's reason in its line, checked for a start that its shared process refused

- [x] 4.3 A bound on the lines that the agent alone causes

## 5. One press is one stop

- [x] 5.1 Failing tests in `acp/reduce/turn.rs`: a double click, repeats within the second, a double stop after `Send now`, and a turn restored while it stops
- [x] 5.2 `STOP_AGAIN_AFTER` and `OwnStop`
- [x] 5.3 `HeldKey` in Brindle, with a view test of escape held for three seconds

## 6. Docs

- [x] 6.1 `docs/code-map.md`, and the pure modules in `fcis` and `tests/architecture.rs`
