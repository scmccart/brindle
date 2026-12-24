# Proposal

**Depends on:** nothing. It follows `agents-enter-while-sending`, whose rule it extends.
**Next:** nothing depends on it.

**Status: approved (2026-12-24).** The user decided it when `agents-enter-while-sending` was built.

## Why

A prompt entered before its zone's session is set up is held, and goes by itself once the session runs. It takes its text and its pasted texts as they were at the enter, but every other attachment as the row holds it when it goes. So a file, a picture, or a terminal's output attached after the enter goes with a prompt the person had already finished. An enter remembered while a prompt waits for its answer doesn't do that: nothing the person hasn't pressed enter on is sent.

## What Changes

- A held prompt goes with the attachments that were in the row at its enter. One attached afterwards stays in the row for the next prompt.
- An attachment removed from the row while the prompt is held doesn't go. This is so today for a file or a picture. For a pasted text it is new: its remove mark, backspace at the start, or Clear Attachments now takes it from the held prompt too.
- Deleting a pasted text's marker in the input still leaves the held prompt as it was, as for a prompt on its way.
- A held prompt that was only a pasted text, now removed, is dropped. It isn't sent empty.
- A prompt refused because the agent isn't ready, or needs a login, is held again and goes with the same attachments, but for what was removed since.

What stays as it is:

- `brindle agent -p`'s prompt has no attachments, so a file attached before it goes was the next prompt's already.
- The row takes 8 attachments in all, the held prompt's and the later ones together. When the start fails, all of them are left to one prompt, which can't take more.
- The row looks as it did. It shows the held prompt's attachments and the later ones side by side, as it does while a prompt is sent.

## Capabilities

### Modified Capabilities

- `agent-zones`: a new requirement says which attachments a held prompt takes, and "Attachments in the prompt input" counts from the enter, not from the send.

## Impact

- **`brindle`**: `src/agent/model/attach.rs` (one snapshot at every enter, in place of the marked attachments alone), `src/agent/model/behind.rs` (which takes its snapshot from the same function), and `src/agent/model/prompt.rs`.
- No change to the wire, the terminal server, or `brindle-ui`.
- **Docs:** `docs/code-map.md`.
