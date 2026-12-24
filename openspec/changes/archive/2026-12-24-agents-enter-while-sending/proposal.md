# Proposal

**Depends on:** nothing. It builds on the fix for issue #337, which keeps text typed while a prompt waits for its answer.
**Next:** nothing depends on it.

**Status: approved (2026-12-24).** The user took the recommendation below, with one correction to what goes (see "What Changes").

## Why

Brindle sends one prompt at a time: until the terminal server has answered the last one, enter sends nothing (`Why::InFlight`) and says nothing. The text stays, and the button shows its spinner. The server sends a turn's start before that answer, so a person can see the turn running, type the next message, press enter, and find it still in the input. They have to notice and press enter again.

The gap is one round trip, so it is short on this machine and longest on a remote host, or while a prompt's attachments upload. Issue #337's two tests fell into it: they typed as soon as the turn showed, and their prompt was never queued.

Before a session is set up, Brindle already does better: enter is remembered, and the prompt goes by itself once the session runs.

## What Changes

- Enter while a prompt waits for its answer, its uploads included, is remembered. The input shows its text as on its way, exactly as it does for a prompt held before a session is set up: the text stays, with no reason beside it.
- When the server accepts the first prompt, the remembered one is sent as a second enter would send it: to the queue during a turn, or as the next prompt with none running. With the queue slot taken by then, the text stays with the usual reason. A Brindle command (`/clear`, `/exit`, `/model`) behind the first prompt's text waits in the same way, and runs then; one alone in the input runs at once, as before.
- What goes is the text and the attachments as they were at the enter. Anything typed, pasted, or attached after it stays for the next prompt. The proposal first recommended sending the input as it is at the answer. That was wrong: nothing the person hasn't pressed enter on is ever sent. A prompt held before a session treats text typed after its enter in the same way, so the rule and its code are reused.
- One enter is remembered. More of them change nothing, and say that a prompt is already queued.
- The enter is forgotten, and the text stays, when the first prompt is refused, when the link drops before the answer, when the person changes what they entered (an edit inside its text, or one of its attachments removed), or when they press escape.

**Alternatives not taken:**

- **Say why.** Enter still sends nothing, and the reason line says the last prompt hasn't been accepted yet. Smaller, but the person still has to press enter again, for a gap they can't see.
- **Leave it.** The text is kept since the fix for issue #337, so nothing is lost; the enter is.

## Capabilities

### Modified Capabilities

- `agent-zones`: new requirements for what enter does while a prompt waits for its answer, when that enter is forgotten, and what escape does with one. Stopping a turn, sending attachments, and removing them say how they meet it.
- `ui-components`: the prompt input passes enter on while its status is submitted, so its owner can remember it.

## Impact

- **`brindle`**: `src/agent/model/behind.rs` (new: the remembered enter), `src/agent/model/prompt.rs`, `src/agent/model/attach.rs`, `src/agent/model/ledger.rs`, `src/agent/mod.rs`, and `src/agent/view.rs`.
- **`brindle-ui`**: `enter_submits` while submitted, and a second text handed over behind the first in `EditState`, `TextArea`, and `PromptInput`. The proposal first said that this crate wouldn't change. It must: a submitted input kept enter to itself, and the input could mark only one text as on its way. Nothing looks different.
- No change to the wire or the terminal server.
- **Tests:** model tests for each way the enter ends, view tests beside `src/agent/view/tests/in_flight.rs`, and a test on a real core.
- **Docs:** `docs/code-map.md`, `README.md`, and `ui/README.md`.
