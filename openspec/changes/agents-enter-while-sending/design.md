# Design

## Context

What a prompt goes through today, from the code at `62568d54`:

- `ChatModel::submit_marked` decides what an enter does. While a prompt is on its way (`in_flight`, or a send's uploads) it answers `Why::InFlight`, or `Why::AlreadyQueued` while the agent starts. The prompt input doesn't even ask while its status is `Submitted`.
- An enter before the session runs is `Early::Typed(text)`. The input keeps the text and marks it as handed over (`EditState::hand_over`). `Outbox::submit` keeps where the pasted texts' markers stood, and copies their drafts. The text goes once the session runs.
- When the server takes a prompt, `Replied::Taken` has the input take out the text that was handed over, by where it is. Text typed around it stays (issue #337).
- Four requests count as a prompt on its way (`Ledger`): a typed prompt, a launch's first prompt, a predicted prompt, and a Retry. A prompt whose answer was lost with the link counts until the replay settles it.

So while the first prompt waits, the input holds two things: the first prompt's text, and what was typed since. Its attachment row holds both prompts' attachments too.

## Decisions

### 1. The remembered enter is a snapshot behind the first prompt

`ChatModel::behind: Option<Behind>` (`model/behind.rs`, pure) holds the text at the enter, where its markers stood, a copy of its attachments, and whether the prompt ahead was taken:

```rust
struct Behind { out: Outgoing, attached: Vec<Attached>, ahead: Ahead }
enum Ahead { Waiting, Taken }
```

- `Submit::Behind` is the new outcome of an enter. The view hands the text over in the input, as it does for `Submit::Held`.
- The snapshot is the rule a prompt held before a session has, and the send goes through the same code (`Outbox::submit`, `start_send`). One thing differs, and the user decided it: every attachment is fixed at the enter, plain ones too. A prompt held before a session fixes only its pasted texts, and a file attached while it is held joins it. That stays as it is.
- The first prompt's own places and drafts stay in the `Outbox` untouched, since a refusal for a login may hold it again and need them.

An enter is remembered in every state where a prompt waits: submitted, uploading, and starting with a prompt on its way. Starting with a prompt still held (no session yet) keeps answering that one is already queued.

### 2. What the second enter covers

The enter covers the input without the first prompt's text and without the first prompt's attachments. If it covered the whole input, the first text would be sent twice.

- `EditState` keeps the texts handed over in order: `hand_over` marks the whole text and forgets the others, `hand_over_rest` marks what is outside the first one, and `take_handed` takes the first one out. `rest()` gives the text and the tokens outside the first.
- Whether a typed prompt is on its way is the model's to say (`typed_ahead`), and the view picks `rest` or the whole text by it. A refused prompt's text is the person's again, though the input still marks it, so the input alone can't tell.
- The rest may be two pieces, before and after the first prompt. They are sent joined, which is what the input would hold after the first is taken.
- When the person edited the first prompt's text meanwhile, that text is theirs (issue #337), and the rest is the whole input. A marker of the first prompt in it is dropped, since its attachment goes with the first prompt.
- A rest with nothing in it is blank, so pressing enter twice on one text sends it once. The blank check comes after the first prompt's markers are dropped, so nothing is sent empty.

### 3. Accepted: the remembered enter is judged again, as an enter

When no prompt waits any more and the one ahead was taken, `ChatModel::release` gives the snapshot to the same function an enter goes through. So each outcome is one that exists: a send (which the server queues during a turn), `ALREADY_QUEUED` with the slot taken, a command's own refusal, or a login's reason. The server refuses a second queued prompt too, which covers a queue event that comes late.

- The order in one update is: the first text leaves the input, then its markers, then the second goes. Its text stays in the input until its own answer, as any prompt's does.
- Uploads are never of two prompts at once: the second's start only here.
- `Behind::ahead` starts as `Waiting` and only an acceptance sets `Taken`. Anything else that ends the wait leaves `Waiting`, and `release` then drops the snapshot. So a path nobody thought of forgets the enter; it never sends it.

### 4. Brindle's commands wait too

`/clear`, `/exit`, `/model`, and the others are remembered like a prompt, and run when the first prompt is accepted. Run at once, `/clear` would overtake the prompt it was typed after, `/model` would change the model that prompt is answered with, and `/exit` would close the zone while its uploads still go, which loses it. When the first prompt is refused, the command stays in the input.

A command that runs from a remembered enter takes only its own text out of the input (`AgentUpdate::PromptTaken`), and not the whole draft as a command does at an enter (`ClearDraft`), since text may have been typed after it.

### 5. When it is forgotten

| What happens | The remembered enter |
| --- | --- |
| the first prompt, its upload, a predicted prompt, or a Retry is refused, or couldn't go | forgotten; the reason shown is that refusal's |
| the first prompt is refused as not ready, or for a login, and held again | forgotten, with `a prompt is already queued` beside the input: that is what an enter says while a prompt is held |
| the link drops | forgotten, whatever the replay then says of the first prompt |
| the agent stops taking prompts (a login, an exit, a failure, a lost session, a choosing screen) | forgotten; the input shows that reason |
| the zone continues in a new session | forgotten, with the old session's requests |
| the input holds nothing beyond the first prompt | forgotten |
| escape, the stop button, or `agent_cancel` | forgotten (decision 6) |

A second enter that is remembered after a reconnect, while the replay hasn't yet settled the first prompt, waits for that: `Taken::Yes` sends it, and the other answers forget it.

A marker or an attachment removed after the enter goes with the prompt all the same, as it does for a prompt being sent. Its draft isn't brought back when the enter is forgotten.

A rewind, or a clear from the palette, while an enter is remembered changes nothing about it: it goes when the first prompt is accepted, as an enter pressed then would. A rewind puts its message back only into an empty input, which this isn't.

### 6. Escape

Escape keeps what it does, in the order it has, and the same press forgets the remembered enter:

1. An open `/` or `@` list closes, and nothing else happens.
2. Uploads on their way stop. The first prompt isn't sent, so the second isn't either.
3. A running turn is stopped.
4. With neither, escape only forgets the enter.

One press does both in cases 2 and 3. A message that was queued in time is held when its turn is stopped, so a message that wasn't queued yet must not go to the agent after a stop. Asking for a second press would leave a turn running that the person tried to stop. The stop button and `agent_cancel` are the same.

A message sent after a stop is unchanged: it is remembered if the first prompt still waits, and the server holds it in the queue until the turn has stopped.

### 7. Layers

The rules are in the model and are pure (`fcis R1`): `submit_marked`, `release`, `typed_ahead`, and the forgetting. `EditState` (pure, `brindle-ui`) keeps the ranges. `Agent` asks `release` after each answer and carries the outcome out; the view hands texts over. `Submit` and `Ahead` are closed enums, and an enter can't be remembered twice, since there is one `Option` (`types R1`). `brindle-ui` learns nothing of prompts on their way (`ports R2`): it passes enter on while submitted, and its owner decides.

No wire message, config key, or state file changes. A remembered enter lives in the zone's model alone, so a core restart doesn't touch it beyond the link dropping, and a Brindle that quits or crashes loses it with the input's text, as today.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Enter while submitted | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input: its textarea submits on enter unless the submit button is disabled | none in what it asks; the button itself stays a spinner that can't be pressed, as before |
| The remembered text | the prompt input as it shows a prompt held before a session: the text in place, no reason | none: no new look, by the user's decision |

## Risks / Trade-offs

- **Nothing says that the enter was remembered.** A held prompt's look is its text in the input with no reason beside it, so that is the look here too. The spinner on the button is the first prompt's.
- **Text replaced after the enter.** Selecting the remembered text and typing over it doesn't take the enter back: the snapshot goes, and the new text stays. Emptying the input, or escape, takes it back. A prompt held before a session does the same.
- **A command waits for a long upload.** `/exit` during a slow upload closes the zone once the prompt is accepted. Escape first stops the upload.
