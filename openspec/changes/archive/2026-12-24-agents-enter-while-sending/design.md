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
- The send goes through the code a prompt held before a session uses (`Outbox::submit`, `start_send`). The user decided two differences: every attachment is fixed at the enter, plain ones too, and a change to what was entered takes the enter back (decision 5). A prompt held before a session fixes only its pasted texts, a file attached while it is held joins it, and an edit doesn't stop it. That stays as it is.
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

### 4. A command alone runs at once; one behind the first text waits

A Brindle command that is all the input holds is carried out at once, as before this change, though a prompt waits (the user's decision after the review, 2026-12-24). The input holds nothing else when the prompt ahead isn't in it (a launch's, a predicted one, a Retry) or its text was replaced. This is so on every path: enter in the command's list, enter, ctrl-enter, and `agent_submit`. Before, enter and ctrl-enter reached the zone only while uploading or while the agent started, since a submitted input kept them; there they run now too. A rename that goes to the agent as its own command is a prompt, and is kept while another waits, as before.

Run at once, `/clear` or `/exit` could end the prompt ahead without a word, since its turn doesn't show yet. So a prompt on its way, uploads included and until its answer, is asked about as a running turn is (the user's decision after the second review, 2026-12-24): `/clear`, `/exit`, Close Zone, and closing the tab open the confirmation they already have. `ChatModel::close_busy` alone counts it, through `prompt_on_its_way`. Only those confirmations read it, so the zone's status, its dots, the notices, and quitting are as before.

A clear that goes ahead first stops the uploads on their way, as escape does. Otherwise the prompt would be sent to the new conversation once they end. Its attachments stay in the row. A prompt the server already has is the server's to stop, as before.

Behind the first prompt's text, `/exit` makes the input `one/exit`, which is no command. It is remembered like any other text (`submit_rest`), and runs as a command when its turn comes. When the first prompt is refused, it stays in the input.

A command that runs from a remembered enter takes only its own text out of the input (`AgentUpdate::PromptTaken`), and not the whole draft as a command does at an enter (`ClearDraft`), since text may have been typed after it.

### 5. When it is forgotten

| What happens | The remembered enter |
| --- | --- |
| the first prompt, its upload, a predicted prompt, or a Retry is refused, or couldn't go | forgotten; the reason shown is that refusal's |
| the first prompt is refused as not ready, or for a login, and held again | forgotten, with `a prompt is already queued` beside the input: that is what an enter says while a prompt is held |
| the link drops | forgotten, whatever the replay then says of the first prompt |
| the agent stops taking prompts (a login, an exit, a failure, a lost session, a choosing screen) | forgotten; the input shows that reason |
| the zone continues in a new session | forgotten, with the old session's requests |
| an edit inside the text that was entered: deleting, typing in it, or over it | forgotten |
| an attachment or a marker that was entered with it is removed | forgotten |
| escape, the stop button, or `agent_cancel` | forgotten (decision 6) |

A second enter that is remembered after a reconnect, while the replay hasn't yet settled the first prompt, waits for that: `Taken::Yes` sends it, and the other answers forget it.

**The enter holds only while what was entered is still there** (the user's decision after the review, 2026-12-24). Nothing has left the machine yet, so a person who takes out a wrong file or a word expects it not to go. The text and what is left stay in the input, and the person presses enter again. Text typed or pasted before or after it, an attachment added since, and edits to the first prompt's text or attachments don't touch it. `EditState::last_handed_is_whole` says whether an edit went inside the text, and `attachments_went` compares the row with the snapshot by key; the model decides. A prompt held before a session keeps its own rule.

So that the rule holds during uploads too, a send now keeps only its own attachments from being removed. Before, it kept the whole row.

A second enter while one is remembered shows `a prompt is already queued`, as one behind a held prompt does. The line goes when the enter does.

A rewind while an enter is remembered changes nothing about it: it goes when the first prompt is accepted, as an enter pressed then would. A rewind puts its message back only into an empty input, which this isn't.

### 6. Escape

Escape keeps what it does, in the order it has, and the same press forgets the remembered enter:

1. An open `/` or `@` list closes, and nothing else happens.
2. Uploads on their way stop. The first prompt isn't sent, so the second isn't either.
3. A running turn is stopped.
4. With neither, escape only forgets the enter.

One press does both in cases 2 and 3. A message that was queued in time is held when its turn is stopped, so a message that wasn't queued yet must not go to the agent after a stop. Asking for a second press would leave a turn running that the person tried to stop. The stop button and `agent_cancel` are the same.

A message sent after a stop is unchanged: it is remembered if the first prompt still waits, and the server holds it in the queue until the turn has stopped.

### 7. Layers

The rules are in the model and are pure (`fcis R1`): `submit_marked`, `submit_rest`, `release`, `typed_ahead`, and the forgetting. `EditState` (pure, `brindle-ui`) keeps the ranges. `Agent` asks `release` after each answer and carries the outcome out; the view hands texts over. `Submit` and `Ahead` are closed enums, and an enter can't be remembered twice, since there is one `Option` (`types R1`). `brindle-ui` learns nothing of prompts on their way (`ports R2`): it passes enter on while submitted, and its owner decides.

No wire message, config key, or state file changes. A remembered enter lives in the zone's model alone, so a core restart doesn't touch it beyond the link dropping, and a Brindle that quits or crashes loses it with the input's text, as today.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Enter while submitted | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input: its textarea submits on enter unless the submit button is disabled | none in what it asks; the button itself stays a spinner that can't be pressed, as before |
| The remembered text | the prompt input as it shows a prompt held before a session: the text in place, no reason | none: no new look, by the user's decision |

## Risks / Trade-offs

- **Nothing says that the enter was remembered.** A held prompt's look is its text in the input with no reason beside it, so that is the look here too, until a second enter says that a prompt is queued. The spinner on the button is the first prompt's. While uploading, the reason line shows the progress, and the second enter's line only after it.
- **An edit takes the enter back without a word.** The text is still there, and the person has to press enter again.
- **A command alone can overtake the prompt ahead.** `/model` may change the model it is answered with. `/clear` and `/exit` ask first.
- **The confirmation's words are a running turn's.** During uploads the agent isn't `still working` yet, though the zone is. No new words were made for that short time.
- **A list opened on a command typed before the first prompt's text** acts at once, as before this change: it takes the enter itself, and never sends.
