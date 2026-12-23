# Design

## Context

- `shown_suggestion` (`src/agent/model/suggestion.rs`) already decides when a prediction may show: no turn, agent ready, slot empty, setting on, main conversation shown. The view draws it with `Suggestions` above the input, a stop of its own.
- The slot (`brindle_transcript::Slot`) is `Empty`, `Waiting`, or `Held`. `Step::end_turn` sends a waiting prompt only after `end_turn`; `Step::cancel` holds it first.
- Steering is `_session/steering {sessionId, prompt, _meta.steering.idleBehavior}`, advertised as `_meta.steering.supported: true` beside the capabilities in `initialize`'s answer.

What the adapters do, read from their source (Claude 0.119.0, Codex 2.12.0) and from `initialize` in our fixtures:

| Agent | Advertises steering | Answers seen in source |
| --- | --- | --- |
| Claude, 0.112.0 on | yes | `injected`; `promptRequired` with the opt-in and no running turn; an error for a gone session |
| Codex, 2.12.0 to 2.14.0 | yes | `injected`; `promptRequired` also while it compacts, reviews, or cancels; errors, such as an image to a text-only model |
| Copilot | 1.0.125 on yes, 1.0.124 and older no | source not read; 1.0.129 captured: `injected` mid-turn. Its idle answer isn't captured |
| Antigravity | no | none |

Task 0.1's captures (`*-steering*.log`, Claude 0.119.2, Codex 2.17.0, Copilot 1.0.129) agree: `injected` mid-turn for all three and with a Claude permission request open, which stays open; `promptRequired` (`reason: "noRunningTurn"`) for Claude idle and for Codex while it compacts, though Codex's `/compact` prompt is unanswered. Each injected message was answered in the same turn, in the same `session/prompt` answer, and no agent echoed it as a user message.

Claude takes the message at its next tool boundary, and with a permission request or question open, only once the running cycle ends. It drops the message's echo, so Brindle writes the user entry.

## Goals / Non-Goals

**Goals:** the approved mockup's ghost text and queue row; a waiting message sent now, never twice and never lost without a word.

**Non-Goals:** a queue longer than one; steering a subagent; withdrawing a message the agent was already given; steering with a message that was never queued (enter during a turn still queues).

## Decisions

### 1. Ghost text is a state of the prompt input

`PromptInput::set_ghost(Option<SharedString>)` in `brindle-ui`. The input draws it where the placeholder goes, on one line ending in an ellipsis, with a `Kbd` `Tab` after it, while it has no text, no composition, and no attachments. The owner passes what `shown_suggestion` gives; the input decides the rest, in a pure `ghost_shown(text, composing, attachments, ghost)`.

The prediction stays the session's until a prompt is sent, so clearing the filled text brings the ghost back.

### 2. Tab, in order

1. An input method composing: the composition keeps the key.
2. A `/` or `@` list showing: it completes. A list needs text, so it is never up with ghost text.
3. Ghost text showing: Tab fills the input with the whole prediction, line breaks included, the cursor at its end, as one edit. (The plan said "one undo empties it", but the text area has no undo at all, so there is no step to make; select-all and delete empty it, and the ghost text then returns. Adding undo to the text area is a change of its own.)
4. A list item: it nests.
5. Otherwise focus moves on.

The ghost has a key context of its own on the input (`PromptGhost`, as the `/` list has), so the binding exists only while it shows. Shift-tab is never taken, so the keyboard can always leave; a second Tab leaves forwards. Enter with ghost text showing sends nothing, as on any blank input (question 1).

### 3. One request, and the server chooses how

`AGENT_SEND_NOW` carries `AgentRequest {req, session}`, as `AGENT_UNQUEUE` does. The client doesn't say how: the turn may end while the request travels, and only the core knows the agent's capability. A pure `send_now(slot, turn, agent_turn, ready, steering) -> Result<SendNow, Refused>` decides:

| State | Result |
| --- | --- |
| Slot not `Waiting` | refused: nothing is queued |
| Agent not ready, or starting | refused: it is sent once the agent is ready |
| Turn working or blocked, or the agent's own turn; steering advertised | `Steer` |
| The same, no steering | `StopThenSend` |
| Turn already cancelling | `StopThenSend`, with no second cancel |
| Nothing running | `Prompt` |

`ready` is false too while a clear or a rewind is out: its answer sends a waiting prompt already, in the conversation it leads to. `steering` is the agent state's own `steering` field (decision 8), so what the client is told and what the core does can't differ, and it survives a core restart with the log.

`OK` answers the request once the slot has moved; what the agent then says arrives as transcript events.

### 4. `Slot::Sending {text, attachments, how}`

`how` is `Steering` or `Stopping`. As a slot variant it rules out "waiting and also being sent", and every reader must handle it (`types R1`). It counts as occupied: a new prompt is refused as already queued.

- **Steering.** The core checkpoints the slot and `Purpose::Steer`, then writes the request, always with `idleBehavior: "promptRequired"`, so the agent never starts a turn Brindle doesn't own.
  - `injected`: the user entry is added there, at the end of the log, the slot empties, and the prediction clears. A chunk run is cut, as a prompt cuts it.
  - `promptRequired`: with nothing running it is sent as a prompt; else the slot goes back to `Waiting`, with a notice that the agent will get it when the turn ends.
  - An error: the agent refused, so it doesn't have the message. `Waiting` again while a turn runs, with the agent's words in a notice; `Held {Failed}` when none does.
  - An answer Brindle can't read (an outcome it doesn't know, a broken answer, or one over the line limit): the agent may have the message, so `Waiting` would send it twice. It is `Held {Unconfirmed}`, whose words are "the agent may have received it", with a notice saying why, whether or not a turn runs. The person sends it again or discards it. `Unconfirmed` is a new `HoldReason`.
  - **Every steer left unanswered is `Unconfirmed` too, whatever the cause (decided 2026-12-23 from the review's recommendation while the user was asleep; the user may reverse it).** The person decides to send again at the row, so the row says the one thing that matters there: it reads `the agent may have received it`, without `not sent ·`. The cause (the agent stopped, its handling failed, the answer was lost) is in the notice, which starts `the agent may have received the queued message`, so a narrow zone that cuts it still shows that.
  - The turn may end first. The slot stays `Sending` until the answer, and the row then offers `Discard`, so an agent that never answers can't block the input. A discard says in a notice that the agent may have received the message. A late answer to a discarded steer changes nothing. While a turn runs, a steered message can't be removed: the request is refused, saying it is with the agent.
- **Stopping.** `cancel`'s steps without holding the prompt. When the cancelled turn ends, by whatever stop reason or a failure, with the agent ready, the prompt is sent. Pending permission requests and questions are answered cancelled, as by any stop. Removing the message meanwhile empties the slot; the turn still stops. An agent that loses readiness holds it as today. A second stop changes nothing, as during any stopping turn: the message is still sent, and removing it is how to keep it back.
- **The user stops a turn while a steer is out:** the cancel goes out, and the steer's answer decides the message as above, but for one it didn't take: with the turn stopping, that is `Held {Cancelled}` at once, as a waiting prompt is held by a stop, rather than `Waiting` with a promise to send it.
  - **Nothing starts a turn after a Stop (decided 2026-12-23 from the review's recommendation while the user was asleep; the user may reverse it).** The turn may end before the steer's answer. A `promptRequired` or an error that comes then holds the message as `Cancelled` too, however the stopped turn ended. The log can't say it was the person's stop: a turn may end `end_turn` as the stop travels, the agent's own turn leaves no ending, and Codex ends a turn `cancelled` after a rejected permission. So the awaited `Purpose::Steer` keeps `stopped`, checkpointed as `steer_stopped`. With no stop of the person's, every ending still sends, since they asked for now.
- **A clear.** With a steer out it is refused, saying the message is with the agent: the answer belongs to the conversation being cleared. A `Stopping` message becomes `Waiting` again and goes to the new conversation, as one queued while a clear waits does.
- **No room.** A steer whose line doesn't fit isn't written (decision 5).

### 5. Attachments

Both paths build the content blocks with `attach::parts`, as a prompt does, at send time, with its notice for a file no longer kept. The adapters read a steer's blocks as a prompt's. A steer whose line doesn't fit the process's room isn't written: the slot stays `Waiting` and a notice says so, once while it is the log's last entry.

### 6. Restarts, crashes, and upgrades

- **Core restart or upgrade mid-steer:** the slot and `Purpose::Steer` are in the checkpoint, written before the request (`process R2`), so the answer reaches the new core and is applied as usual. If the agent's output was lost meanwhile, the prompt is held as `Unconfirmed`, with a notice saying why. It is never sent again on its own. A core that ends between the checkpoint and the write leaves a steer no one will answer: the message reads as being sent until the turn ends, and can then be discarded.
- **Core restart mid-stop:** `Stopping` is in the checkpoint, and the turn's end sends the prompt. If the output was lost, the turn's end may be too: held as `OutputLost`, as a waiting prompt is. It was never sent, so no notice.
- **The agent exits, or its handling fails:** a steer still unanswered is held as `Unconfirmed`, with a notice, which matters when the conversation is continued; a `Stopping` message, never sent, as `AgentStopped`.
- **A checkpoint that says otherwise:** a `Steering` slot with no steer out, or the reverse, is one this core never writes, and reads as unreadable.
- **Brindle crashes:** nothing changes; the state is the core's, and a replay carries the slot.

### 7. Wire

`AGENT_SEND_NOW` takes the next free client message number (82 at 881b465d; recheck at landing, since other open changes add messages). `Welcome` gains `send_now`, optional and absent by default, set only when 4 is negotiated; a client without it shows no `Send now`. `Slot::Sending`, `HoldReason::Unconfirmed`, and a user entry's `steered` (decision 9) amend protocol 4, which shipped in v0.4.0, in place, by the user's decision as its only consumer. Transcripts: the request, the slot in both forms, and `WELCOME` with and without the flag; a fuzz case for each (`process R4`–`R6`). The ACP side is one form in `forms.rs`, one `Dialect` method, and v1's encoder and decoder (`ports R14`).

### 8. The queue row

`Send now` shows while the prompt waits, something runs, the host is connected, and the server has the capability; not while the agent starts, and not on a held prompt, which has send-again. Its tooltip says what it will do: `Give it to the agent now`, or `Stop the turn, then send`. The client knows which from a `steering` field on the agent's state event, optional and false by default. While sending, the row reads `Sending…` in place of `Queued`. A link that drops after the request was written loses only its answer: the zone says nothing, and the reconnect's replay shows the slot, or the message in the conversation. A request that never left is a refusal.

### 9. A steered message isn't its turn's prompt

**Decided 2026-12-23 from the review's recommendation while the user was asleep; the user may reverse it.** Until now every user entry of a live turn was a turn's prompt, and readers took "the last user entry" for it. A steer adds a second one. `Entry::User` gains `steered`, set only when the agent answered `injected`, and omitted when false, so every existing transcript stays byte for byte. `Entry::began_turn` is what a reader of a turn's prompt asks. Every reader of user entries was checked:

| Reader | With a steered entry |
| --- | --- |
| A failure's `Retry` | skips it: the turn's own prompt is sent again, and with that above the page there is no `Retry` |
| Rewind and fork points (`cursors::place`) | a cursor after an entity passes over it. It took the point before, so a rewind cut more of the log than the agent forgot |
| Commentary drawn as steps | doesn't end the turn, so commentary before it still counts as answered by what follows |
| Rewind and Fork buttons and their palettes | follow the point alone, so it offers neither unless the agent anchors a cursor right before it |
| A lost answer's check (`ledger::taken`), the relayed text's parent, the unfinished calls' recheck | want the latest user message, or any: unchanged |
| The conversation's title and the conversation list | come from the agent |
| Notifications | read the asks, the turn's end, and failures, never a user entry |
| Usage | counted by turn, and a steer begins none |
| Search | a zone searches files for mentions, not its messages |

A conversation the agent replays (`session/load` into a fresh log) says nothing of steering, so its user messages are all unmarked, and `Retry` there may still take a steered one.

## Layer map

- **Pure:** `ghost_shown`; `shown_suggestion`; `queue_row` with a `Sending` arm; the core's `send_now`; steering's encode and decode.
- **Seam:** `src/server/client` alone names the envelope (`types R9`).
- **Reducer:** `Step::send_now` and its answers, with the pure `send_now`, in a module of their own, `acp/reduce/send_now.rs`.
- **Shell:** `server/core/agents.rs`; `AgentView`.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Ghost text in the prompt input | AI Elements Prompt Input, `PromptInputTextarea`'s placeholder: https://ui.shadcn.com/docs/ai-elements/prompt-input | Approved gap (the user, mockup of 2026-12-22): an accept key on a placeholder has no counterpart. Listed in `ui/README.md` as a Brindle addition, G39 (G38 went to `agents-table-copy`, which landed first; renumbered 2026-12-23 from the review's recommendation while the user was asleep). |
| `Tab` hint | shadcn `Kbd`: https://ui.shadcn.com/docs/components/kbd | none |
| `Send now` | AI Elements Queue, `QueueItemAction`: https://ui.shadcn.com/docs/ai-elements/queue; shadcn `Button`, outline, small | Approved in the mockup: a text button beside the icon button |
| Its tooltip | shadcn `Tooltip`: https://ui.shadcn.com/docs/components/tooltip | none |

## Risks / Trade-offs

- [`injected` means accepted, not read: Claude may take it only after the cycle] → the message is in the log from then on; the tooltip promises to give it, not that the agent acts at once.
- [Stop then send throws away the turn's unfinished work] → question 2; the tooltip says it stops the turn.
- [Copilot's errors are unread] → an error is a refusal, which puts the message back in the queue; an outcome Brindle doesn't know holds it, since the agent may have it.
- [An older Brindle or core meets a form it doesn't know: the `sending` slot or the `unconfirmed` hold] → a session has one attached client at a time, so an older client only meets one by attaching later, and its zone then says it can't show the session: with `sending` until the agent answers or the turn ends, with `unconfirmed` until a newer client sends the message again or discards it. An older core that adopts a checkpoint holding `sending`, `steer`, or `unconfirmed` can't read it, and shows the conversation as one that could not be restored. Both follow the standing rule on protocol 4, whose only consumer is the user. An older reader ignores a user entry's `steered`.
- [Tab no longer leaves an empty input that shows ghost text] → shift-tab and a second Tab do.
- **Accepted risk (2026-12-22): a prediction can hold invisible characters.** Ghost text drops control and bidirectional-reordering characters when drawn and filled, but other invisible Unicode (zero-width characters, for example) can stay in what Tab fills. The user accepted this: the prediction comes from the model and goes back to the model, so it is treated as safe, and the person can read what Tab filled before pressing enter.
- **Accepted risk (2026-12-22): a prediction that is a slash command runs as one once accepted and sent.** Nothing is sent until the person fills it with Tab and presses enter, and the zone's commands (`/clear`, `/exit`, and the agent's own) take their usual path. The user accepted this for the same reason: the suggestion comes from the model and feeds back into it, and the person can inspect it before running it.

## Migration Plan

No config or state migration. A checkpoint from before this change has no `Sending` slot and reads as is.

## Questions for the user (answered)

**1 was taken as recommended without asking (2026-12-22):** (a). 2 was answered by the user (2026-12-22): (a), stop the turn, then send.

1. **What does enter do on an empty input showing ghost text?**
   - a. Nothing: Tab fills, then enter sends. *Recommended:* it is what the mockup does, and a stray enter can't send words you never accepted.
   - b. It sends the prediction at once, saving a key.
2. **What does `Send now` do with an agent that can't take a message mid-turn (Antigravity, older Copilot)?**
   - a. It stops the turn, then sends; the tooltip says so. *Recommended:* the button means the same everywhere, "the agent gets this now".
   - b. The button doesn't show for those agents.
   - c. It asks for confirmation first.
