# Proposal

**Depends on:** `agents-prompt-context` (archived 2026-11-28: the attachment store, text attachments and `AGENT_ATTACH`).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-15).** Split out of `agents-bounds-no-silent-loss` by the user's decision of 2026-12-15: that change found that the prompt bound loses nothing silently (a prompt over 256 KiB is refused with a message naming its size) and left the bound alone, and the user chose a follow-up for a long paste becoming an attachment. `agents-prompt-context` had listed "a long paste becoming an attachment" among its non-goals. It has no design, specs or tasks yet.

## Why

A prompt's text is bounded at 256 KiB (`MAX_PROMPT`). A person who pastes a long log, a large diff, or a whole file into the prompt input and sends it gets "the prompt is N bytes, over the limit of 256 KiB", and has to cut the text by hand or save it to a file and attach that. The text was already in the input; Brindle could keep it as a text attachment instead, which the attachment store holds outside the prompt's own bound and the agent receives as named embedded context, as a command's output sent with `send_last_output_to_agent` is.

## What Changes (to design)

- When a paste turns into a text attachment: past a size (the prompt bound, or a smaller one), always or after asking, and whether the person can turn it back into text in the input.
- What the attachment is named (the first line of the paste, "Pasted text", its size), and how it shows in the prompt input's attachment row and in the conversation's user entry.
- How it travels: the existing `AGENT_ATTACH` upload of a text attachment and the store's bounds and keep time, or a new path, as an additive amendment of protocol 4 if it is still unreleased, else a new version.
- What happens with an agent that doesn't take embedded context (ACP's `embeddedContext` prompt capability): the refusal stays, or the text goes as a file link.

## Open questions

- **The trigger:** a size alone, or a paste of many lines too; and whether a typed prompt that grows past the bound is offered the same.
- **The bound:** whether the store's per-attachment and per-session bounds hold a paste of several MiB, and what the person sees past them.
- **Undo:** whether the attachment can be opened, edited, or turned back into text before sending.
- **`brindle agent -p`:** whether a first prompt from the command line that passes the bound becomes an attachment too (`agents-prompt-context` left attachments off `-p`).
