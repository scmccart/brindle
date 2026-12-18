# Proposal

**Depends on:** `agents-prompt-context` (archived 2026-11-28: the attachment store and text attachments) and `agents-prompt-images` (archived 2026-11-28: the upload in pieces that replaced `AGENT_ATTACH`, the 5 MiB text bound, the 64 MiB store, and `paste_plan`).
**Next:** nothing depends on it.

**Status: designed (2026-12-18); open decisions listed for the user.** Split out of `agents-bounds-no-silent-loss` by the user's decision of 2026-12-15: that change found that the prompt bound loses nothing silently (a prompt over 256 KiB is refused with a message naming its size) and left the bound alone, and the user chose a follow-up for a long paste becoming an attachment. `agents-prompt-context` had listed "a long paste becoming an attachment" among its non-goals. The design (2026-12-18) answers the proposal's open questions as numbered decisions; four wait for the user's confirmation, among them gap G37 (design.md, "Open decisions for the user").

## Why

A prompt's text is bounded at 256 KiB (`MAX_PROMPT`). A person who pastes a long log, a large diff, or a whole file into the prompt input and sends it gets "the prompt is N bytes, over the limit of 256 KiB", and has to cut the text by hand or save it to a file and attach that. The text was already in the input; Brindle could keep it as a text attachment instead, which the attachment store holds outside the prompt's own bound and the agent receives as named embedded context or a link to the kept file, as a command's output sent with `send_last_output_to_agent` is.

## What Changes

- **A paste that would push the prompt's text past 256 KiB becomes a text attachment.** Pasting into an agent zone's prompt input checks the text the input would hold, counted as the server counts a prompt. Past the bound, the pasted text is attached as a text attachment named `pasted text` (`pasted text 2`, … for later ones in the same draft) instead of being inserted; the input's own text is unchanged, and the window's notice line says what happened and why. A smaller paste inserts as today. No question is asked: the text would be refused if inserted.
- **It is an ordinary text attachment.** It shows in the prompt input's attachment row with its size, can be removed as any attachment, goes to the server through the existing upload in pieces, is kept in the attachment store under the store's bounds and keep time, and shows in the conversation's user entry as a text attachment that opens in the sheet. Nothing on the wire, in the transcript or in the checkpoint changes.
- **The bounds say no aloud.** A paste over 5 MiB (`UPLOAD_LIMIT`), or a ninth attachment, is refused on the notice line with its size and the limit, and nothing is inserted or attached. A store that is full refuses at send, beside the input, as for any attachment.
- **Every agent gets it.** An agent without ACP's `embeddedContext` gets a link to the kept file, as for any text attachment; most pasted attachments are over the 64 KiB embedding limit and go as a link anyway.
- **`MAX_PROMPT` moves to `brindle-transcript`**, so Brindle measures a paste by the server's own bound, and `brindle agent -p`'s `PROMPT_LIMIT` becomes the same constant.

Not in this change: a first prompt from `brindle agent -p` over the bound (it stays a usage error); a typed or edited text that grows past the bound (the server's refusal stays the backstop); opening, editing or turning a draft attachment back into text before it is sent; a line-count trigger; the terminal's paste.

## Open questions

Answered in design.md as decisions 1 to 8; the trigger, the name, `-p` and gap G37 wait for the user's confirmation there.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: a long paste becomes a text attachment, under a name of its own; a long paste that can't be attached is said. "Pasting an image" is left as it is (its text is at the 500-character bound, so it can't take a clause under MODIFIED); the new requirement covers a clipboard of long text and an image (design.md, decision 8).

`agent-sessions`, `ui-components` and `command-line` need no change: the server takes the attachment as any text attachment, the prompt input's row draws it as any item, and the dump's `--- draft` and `--- attached` lines already show it.

## Impact

- **`brindle-transcript`** (`transcript/src/event.rs`): `MAX_PROMPT` moves here from `remote-agent/src/acp/limits.rs`, which re-exports it. No form changes.
- **`brindle`**: `src/agent/model/attach.rs` (`paste_plan` gains the input it would paste into and a `Paste::LongText` arm; `paste_name`; `PasteRefusal` unchanged), `src/agent/model/` (`ChatModel::attach_paste`), `src/agent/mod.rs` (the notice for an attached paste), `src/agent/view.rs` (the paste capture listener passes the input's text and selection), `src/main.rs` (`PROMPT_LIMIT` is `MAX_PROMPT`).
- **`brindle-remote-agent`**: none beyond the moved constant.
- **`brindle-ui`**: none; G37 is behaviour on Prompt Input composed in the app, drawn with the existing Attachment item.
- **Tests:** `paste_plan` and `paste_name` unit tests; a view test in a GPUI test window; a real-core view test through the fake ACP agent; one e2e case, `agent-paste-attach`. No new transcript fixture: no wire or transcript form changes.
- **Docs:** `docs/code-map.md` (the prompt input's paste), `README.md` (agent zones' attachments), `ui/README.md` (G37 once approved).
