# Proposal

**Depends on:** nothing. It builds on the fix for issue #337, which keeps text typed while a prompt waits for its answer.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-23), waiting for the user's decision.** Found while fixing issue #337 and left out of that fix, since it changes what enter does. This change has no design, specs, or tasks yet.

## Why

Brindle sends one prompt at a time: until the terminal server has answered the last one, enter sends nothing (`Why::InFlight`) and says nothing. The text stays, and the button shows its spinner. The server sends a turn's start before that answer, so a person can see the turn running, type the next message, press enter, and find it still in the input. They have to notice and press enter again.

The gap is one round trip, so it is short on this machine and longest on a remote host, or while a prompt's attachments upload. Issue #337's two tests fell into it: they typed as soon as the turn showed, and their prompt was never queued.

Before a session is set up, Brindle already does better: enter is remembered, and the prompt goes by itself once the session runs.

## What Changes

**Recommended: remember one enter, and send at the answer.**

- Enter while a prompt waits for its answer is remembered, and the input shows that its text is on its way, as it does before a session is set up.
- When the server accepts the first prompt, what the input then holds is sent as a second enter would send it: to the queue during a turn, or as the next prompt with none running. With the queue slot taken by then, the text stays with the usual reason.
- One enter is remembered. More of them change nothing, and text typed after the enter goes with the rest, since the input is sent as it is at the answer.
- The enter is forgotten, and the text stays, when the first prompt is refused, when the link drops before the answer, when the person empties the input, or when they press escape.
- Attachments uploading count as part of the same gap.

**Alternatives:**

- **Say why.** Enter still sends nothing, and the reason line says the last prompt hasn't been accepted yet. Smaller, but the person still has to press enter again, for a gap they can't see.
- **Leave it.** The text is kept since the fix for issue #337, so nothing is lost; the enter is.

**To decide with the design:** whether text typed after the remembered enter goes with it (recommended, as above) or stays for the next prompt, as it does before a session is set up.

## Capabilities

### Modified Capabilities

- `agent-zones`: "The prompt input" gains what enter does while a prompt waits for its answer, with scenarios for a prompt accepted, a prompt refused, and a link that drops.

## Impact

- **`brindle`**: `src/agent/model/prompt.rs` (`submit`, and the remembered enter beside `Early`), `src/agent/model/ledger.rs` (the answer that lets it go), `src/agent/mod.rs`, and `src/agent/view.rs`.
- No change to the wire, the terminal server, or `brindle-ui`.
- **Tests:** model tests for each way the enter ends, and view tests beside `src/agent/view/tests/in_flight.rs`.
- **Docs:** `docs/code-map.md`, and `docs/reference/debug-hooks.md` if the dump shows the remembered enter.
