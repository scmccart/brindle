# Design

## Context

`agents-form-elicitation`, decision 14, gave the agent's own turn the states idle, running, and stopping, and named the risk: "if an `idle` never comes after a stop, the row reads `Stopping…` until the agent exits". It was written for Codex, whose `threadStatus` is reliable. `agents-air-background-work` then drove the same state from Claude's `turn` task, which isn't.

## Decisions

### 1. The person's second stop ends it (`fcis R1`, `types R1`)

`Step::stop` handles `AGENT_CANCEL`. While the agent's own turn is stopping and no turn of Brindle's runs, it holds a waiting prompt, writes `session/cancel` again, answers the requests that came meanwhile, and makes the own turn idle, in one step. A message that the turn is being stopped for is then sent, as at any end of that turn. Anything else is `Step::cancel`, as before.

No request of Brindle's is out for that turn, so nothing is left unanswered: the state is only what the agent last said about itself. A prompt sent next is a request, whose cancel the agent must answer.

`Send now` and a clear call `cancel`, not `stop`, so neither ends a stopping turn. A clear never waited for it.

*Rejected:*
- **A timer.** It ends the state while the person looks away and the agent may still work, and it needs a length. The person's press says that they won't wait.
- **`_session/async_task/stop` for the `turn` task.** It ends the turn when the CLI answers the interrupt, but not when the CLI doesn't, Codex has no such task, and Claude's adapter writes `Task stopped by user` into the conversation for it.
- **Ending it at the first stop.** The zone would say idle while a healthy agent is still ending its work.

### 2. The client sends it

`ChatModel::cancel` is true while the agent's own turn is stopping. The stop button already shows then, and did nothing. A core from before this change ignores the message.

### 3. A stop while the agent starts

A continued agent's conversation is open while its option values are set back, and Claude can start a turn of its own then. The client already sends a stop for it, and the core dropped it. `cancel` and `stop` now need only a conversation to name (`conversation_id`), not a ready agent: the own turn is stopped and ended as in decision 1, and the start goes on.

With no turn running there is nothing to stop, and the client sends nothing. Giving up a start that hangs would be new, with words of its own: it is asked for apart.

### 4. A prompt queued during the start waits for the agent's own turn

`become_ready` sent it whatever ran. The own turn's end then came while the prompt was out, where it counts as the prompt's and changes nothing, so the zone read `Claude is working` for ever after. It now goes through `send_waiting`, as at every other end.

A clear of an empty log left the own turn in the same way, since no `Cleared` was emitted to end it. `cleared_into` now ends it.

### 5. The core's log (`fcis R1`)

The reducer says what a stop found and did (`Output::stop`). `server/core/agent_log.rs` turns that and the step's events into lines, purely, and the core logs them before it applies the step. A restart's line names the reducer's own reason (`Restart`), where every one read "after its login".

*Rejected:* logging the ACP lines. They hold the conversation.

## Risks

- [Escape pressed twice by habit] → the zone reads idle a moment before the agent does. The agent gets the interrupt before anything sent after it.
- [The adapter still holds its own turn open] → Claude's next own turn isn't announced until a prompt's echo closes the old one. The text shows, without the working row.
- [The CLI is hung] → a prompt sent next goes unanswered, but its stop is answered at once by the adapter, and a clear or continuing the conversation starts anew.
