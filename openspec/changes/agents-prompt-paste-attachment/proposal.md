# Proposal

**Depends on:** `agents-prompt-context` (archived 2026-11-28: the attachment store and text attachments) and `agents-prompt-images` (archived 2026-11-28: the upload in pieces that replaced `AGENT_ATTACH`, the 5 MiB text bound, the 64 MiB store, and `paste_plan`).
**Next:** nothing depends on it.

**Status: designed; decisions confirmed 2026-12-18.** Split out of `agents-bounds-no-silent-loss` by the user's decision of 2026-12-15: that change found that the prompt bound loses nothing silently (a prompt over 256 KiB is refused with a message naming its size) and left the bound alone, and the user chose a follow-up for a long paste becoming an attachment. `agents-prompt-context` had listed "a long paste becoming an attachment" among its non-goals. The user answered the design's open decisions on 2026-12-18 (design.md, "Decided by the user"): a lower trigger, an inline marker with a double paste to inline, ordered blocks to the agent through protocol 4, `-p` unchanged, and gap G37 approved and expanded.

## Why

A prompt's text is bounded at 256 KiB (`MAX_PROMPT`). A person who pastes a long log, a large diff, or a whole file into the prompt input and sends it gets "the prompt is N bytes, over the limit of 256 KiB", and has to cut the text by hand or save it to a file and attach that. Below the bound, a paste of hundreds of lines fills the input and buries what the person is writing around it. The text was already in the input; Brindle can keep it as a text attachment instead, with a marker where it was pasted, so the person writes around it and the agent reads it in that place.

## What Changes

- **A large paste becomes a text attachment with a marker.** A paste of more than 256 lines or more than 16 KiB, or one that would push the prompt's text past 256 KiB, is attached as a text attachment named `pasted text` (`pasted text 2`, … in one draft), and a marker token `pasted text · N lines` is put at the cursor in the prompt's text. The attachment row's item reads `pasted text · 412 lines · 21 KiB`. A smaller paste inserts as today. The notice line says what happened.
- **Pasting again inserts it.** Pasting again immediately, with nothing else in between, replaces the marker with the text inline and drops the attachment; past 256 KiB that is refused on the notice line.
- **Marker and attachment are one.** Backspace over the marker removes the attachment; removing the attachment removes the marker.
- **The agent gets it in place.** The prompt goes to the agent as ordered blocks: the text before the marker, the attachment (embedded, or a link for an agent without `embeddedContext` or past 64 KiB), the text after. Protocol 4's `AGENT_PROMPT` attachments gain their place in the text, and the transcript's user entry and queue slot keep it, amended in place since protocol 4 is unreleased; the sent message shows the marker in place.
- **`brindle-ui`'s text input gains atomic inline tokens** (gap G37): one unit for the cursor and Backspace, drawn as a compact Attachment chip, reusable by file mentions later.
- **The bounds say no aloud.** A paste over 5 MiB, or a ninth attachment, is refused on the notice line, and nothing is inserted or attached.
- **`MAX_PROMPT` moves to `brindle-transcript`**, so Brindle measures a paste by the server's own bound, and `brindle agent -p`'s `PROMPT_LIMIT` becomes the same constant; `-p` over it stays a usage error.

Not in this change: a first prompt from `brindle agent -p` over the bound; typed text that grows past the bound (the server's refusal stays the backstop); opening or editing a draft attachment before it is sent; file mentions as tokens; the terminal's paste.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: a large paste becomes a text attachment with a marker; its name and labels; the marker and the attachment as one; pasting again to inline; refusals; the marker in the sent message; "Pasting an image" and "Attachments in the conversation" adjusted.
- `agent-sessions`: an attachment's place in a prompt, the ordered blocks the agent receives, and the place kept in the user entry, the queue and the checkpoint; "Prompts carry attachments" adjusted.
- `text-input`: inline tokens in a text area.
- `ui-components`: the inline attachment token's look.

`command-line` needs no change: `-p` is unchanged.

## Impact

- **`brindle-transcript`**: `MAX_PROMPT` moves here; `Attachment` gains `at`; `clean_placed`; new fixtures.
- **`brindle-remote-protocol`**: `PromptAttachment` gains `at`; a new client transcript and decode tests.
- **`brindle-remote-agent`**: `server/core/kept.rs` (carrying places), `acp/reduce/turn.rs` (`clean_placed`, `Refused::BadPlace`), `acp/reduce/attach.rs` (ordered parts), `acp/limits.rs`, `acp/checkpoint/state.rs`.
- **`brindle-ui`**: `text_input.rs` (`EditState` tokens, `TOKEN_CHAR`), `text_area.rs` (token layout, `TokensRemoved`, `revision`), `components/attachment.rs` (the compact chip), the gallery, `ui/README.md` (G37, the Brindle addition).
- **`brindle`**: `src/agent/model/attach.rs` (`paste_plan`, the thresholds, `paste_name`, `paste_labels`, `second_paste`, `send_plan`'s places, markers), `src/agent/model/list/blocks.rs` (the marker in the user message), `src/agent/mod.rs` (`AttachNotice`), `src/agent/view.rs` (the paste listener, the keystroke observer), `src/main.rs` (`PROMPT_LIMIT` is `MAX_PROMPT`).
- **Tests:** unit tests in each crate; component and view tests in GPUI test windows; a real-core view test through the fake ACP agent; transcripts and fixtures; the e2e case `agent-paste-attach` and its Windows counterpart; manual checks for real keys.
- **Docs:** `docs/code-map.md`, `README.md` (agent zones' attachments), `ui/README.md`, `docs/reference/debug-hooks.md` (the dump's new fields), `docs/manual-checks/README.md`.
