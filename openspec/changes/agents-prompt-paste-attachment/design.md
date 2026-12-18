# Design

## Context

See proposal.md for why. What this design rests on, read from `origin/main` on 2026-12-18:

- **The prompt bound is the server's alone.** `MAX_PROMPT` = 256 KiB is in `remote-agent/src/acp/limits.rs`. `reduce/turn.rs` cleans the text (`brindle_transcript::clean`: each control character but `\n`, `\t` and a `\r` before `\n` becomes U+FFFD, three bytes) and refuses `clean(text).len() > MAX_PROMPT` with `Refused::TooLong`, "the prompt is N bytes, over the limit of 256 KiB". Brindle doesn't check it before sending; the refusal shows beside the input with the text kept. `brindle_transcript::cleaned_len` counts the cleaned length without building it. `src/main.rs` has its own `PROMPT_LIMIT` = 256 KiB for `brindle agent -p`, where a longer prompt is a usage error (`command-line`, and `-p -` reads at most `PROMPT_LIMIT` + 1 bytes).
- **`AGENT_ATTACH` is gone.** `agents-prompt-images` replaced it with the upload in pieces (`AGENT_UPLOAD_BEGIN`, `_CHUNK`, `_END`; `PromptAttachment::Upload`), raised one text attachment to `UPLOAD_LIMIT` = 5 MiB, the store to `STORE_LIMIT` = 64 MiB a session, and kept `MAX_ATTACHMENTS` = 8 (`transcript/src/event.rs`, `server/core/attachments.rs`). A kept text is stored exactly as sent and cleaned only where it is embedded or shown. The store's keep time is `[agent] attachments_keep_days`, 14 days by default.
- **How a kept text reaches the agent** (`acp/reduce/attach.rs`): embedded as a `resource` when the agent advertises `promptCapabilities.embeddedContext` and the text is at most `EMBED_LIMIT` = 64 KiB; otherwise a `resource_link` to the kept file. An embedded text's name isn't sent (ACP's embedded resource has no name; `agents-prompt-context` flag 7). `agents-prompt-context`'s captures found every captured agent reads a linked kept file in its default mode, and three of four ask permission first in stricter modes.
- **The paste today** (`src/agent/view.rs`, `AgentView::paste`, a capture listener for `brindle_ui::TextInputPaste`): when the prompt input's text area is focused, it reads the clipboard into `model::Clipboard { text, image }` and asks the pure `model::paste_plan(clipboard, image_only)` (`src/agent/model/attach.rs`). Only `Paste::Image` stops the event and attaches; `Paste::Text` lets the event go on to the text area, whose `paste` reads the clipboard again and inserts (`ui/src/text_area.rs`; `edit` does nothing while the area is read-only). The text area has no undo.
- **The draft** (`attach.rs`): `Draft::Text { name, text }`, added by `ChatModel::attach`, which refuses `TooMany` (8) and `TooLong { bytes, limit }` (over `UPLOAD_LIMIT`, raw bytes). A refusal reaches the window's notice line as the `Agent`'s `AttachRefused(String)` event, through `ZoneTreeView` to `Workspace::show_notice`. A pasted image is named `PASTED_IMAGE` = `pasted image`. The prompt input draws each draft as an `AttachmentItem` (a text's detail is its size).
- **Shown and dumped already:** the conversation's user entry lists a text attachment with its name and size and opens it in the sheet (the first 256 KiB of a longer one, with a line giving the whole size); the dump has `--- draft index=N kind=text name="…" bytes=N "…"` and `--- attached … kind=text id=N name="…" bytes=N state=…`.

## Goals / Non-Goals

**Goals:**
- A paste that would make the prompt unsendable is kept, whole, as a text attachment, in the same gesture, and the person is told.
- Nothing new on the wire, in the transcript, in the checkpoint or in the server: the attachment is an ordinary text attachment.
- Brindle measures a paste by the server's bound and rule, from one constant both sides share.
- Every refusal is said where it happens; nothing pasted is lost silently.

**Non-Goals:** a first prompt from `brindle agent -p` over the bound (decision 7); typed or edited text that grows past the bound, and text put in the input by other paths (decision 2); opening, editing or turning a draft attachment back into text before it is sent (decision 6); a line-count trigger (decision 1); the terminal's paste and every input other than the agent zone's prompt input; a change to `MAX_PROMPT`, the store's bounds or `EMBED_LIMIT`.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `MAX_PROMPT` (moved) | pure, shared constant | `brindle-transcript`, `transcript/src/event.rs`; re-exported by `remote-agent/src/acp/limits.rs`; `src/main.rs`'s `PROMPT_LIMIT` becomes it |
| `paste_plan(clipboard, image_only, room)` and its `Paste::LongText` arm; `PasteRoom`; `paste_name(drafts)` | pure | `brindle`, `src/agent/model/attach.rs` |
| `ChatModel::attach_paste(text) -> Result<String, AttachRefusal>` (names and attaches) | GPUI-free model | `src/agent/model/attach.rs` |
| Reading the clipboard and the text area's text and selection; stopping the event; emitting the notice | shell (entity listener) | `src/agent/view.rs` (`AgentView::paste`), `src/agent/mod.rs` (`Agent::attach_paste`) |
| The notice line | shell (existing) | `src/zone_view.rs`, `src/workspace.rs` |
| The attachment item | component (unchanged) | `brindle-ui`, `ui/src/components/attachment.rs` through `PromptInput::set_attachments` |

No crate reference changes: `brindle-transcript` is already in both binaries' lists (`ports R1`, `R3`). The server, the holder and `brindle-remote-protocol` are untouched. Every decision is in `attach.rs`, which is GPUI-free and listed in `tests/architecture.rs`' pure modules (`fcis R1`, `R5`); the listener gathers the clipboard and the text area's state, calls the plan and applies it (`fcis R9`).

## Decisions

### 1. The trigger: the text the input would hold passes the prompt bound (open: the user confirms)

A paste becomes an attachment when the input's text after the paste, counted as the server counts a prompt, would pass `MAX_PROMPT`:

```rust
/// What the paste would land in: the input's text and its selection (byte offsets).
pub struct PasteRoom<'a> { pub text: &'a str, pub selection: Range<usize>, pub takes_text: bool }

pub enum Paste {
    Text(String),          // insert, as before (the text area does it)
    LongText(String),      // attach it as a text attachment (decision 3)
    Image(Draft),
    Nothing,
    Refused(PasteRefusal),
}
```

- `paste_plan` builds the would-be text (before the selection, the paste, after it) and counts it with `cleaned_len`, so a `\r` at the joint and every control character count exactly as the server's `clean` will. The count stops as soon as it passes `MAX_PROMPT` (a bounded scan, `process R13`): a several-MiB paste costs one pass over at most 256 KiB plus what precedes it, less than the text area's insert would.
- Text wins over an image as today; long text is `LongText` whatever else the clipboard holds. Paste Image (`image_only`) is unchanged.
- `takes_text` false (the area is read-only) gives `Nothing` for text: a paste that couldn't insert doesn't attach either.
- **Why the bound:** only a paste that would be refused changes. Below it the text goes inline, in the prompt, as the person sees it, and an agent never has to read a file; a 64–256 KiB paste turned into an attachment would reach the agent as a link (over `EMBED_LIMIT`), which a stricter permission mode asks about. The prompt input stays editable for everything it can send.
- *Alternative:* a smaller fixed size (64 KiB, the embedding limit, so each pasted attachment is still embedded; or 16 KiB) or a line count (Claude Code's "[Pasted text +N lines]"), keeping the input short and readable. It changes what an agent receives for text that is sendable today, and it makes "turn it back into text" (decision 6) worth building. Rejected for now; it is a one-constant change in `paste_plan` if the user prefers it.
- *Alternative:* ask each time (a dialog: attach, or cancel). Rejected: the only other outcome is a refusal at send.

### 2. No question, a notice; typed text keeps the server's refusal

- The paste is attached at once and the window's notice line says so: `the pasted text is 300 KiB, over the 256 KiB a prompt's text takes, so it is attached as "pasted text"`. An attachment appearing where text was expected is behaviour the person didn't ask for, so it is never silent (`railway R6`).
- The notice reaches the line by the event refusals already use. `AttachRefused(String)` is renamed `AttachNotice(String)` (it carries a line for the notice, a refusal or not); `ZoneTreeView` and `Workspace` pass it on unchanged.
- **Typed text** can't realistically pass 256 KiB, and other ways text enters the input (a launch's `-p` draft, a held prompt taken back, `--send`) are already within the bound or are debug steps. The server's `TooLong` refusal stays the backstop, beside the input with the text kept. *Alternative:* a reason-line action "Attach as text" on that refusal (G2's slot); rejected as a second path for a case paste now covers.

### 3. Bounds and what the person sees past them

The pasted attachment is a `Draft::Text` and takes `ChatModel::attach`'s checks unchanged:

| Bound | Past it |
| --- | --- |
| `UPLOAD_LIMIT` 5 MiB, raw bytes as pasted | `AttachRefusal::TooLong`: `the pasted text is 6 MiB, and an attachment takes at most 5 MiB` on the notice line |
| `MAX_ATTACHMENTS` 8 | `AttachRefusal::TooMany`: `a prompt takes at most 8 attachments` |
| `STORE_LIMIT` 64 MiB a session | the server's `StoreFull` at `AGENT_UPLOAD_BEGIN`, beside the input, text and draft kept, as for any attachment |

- A refused long paste inserts nothing: the event is stopped whatever the outcome, since the text would be refused at send anyway. The input is unchanged (`railway R6`, `R8`: the action, then the cause).
- 5 MiB holds a paste of several MiB; the store's 64 MiB holds a dozen of them a session, and log trims and discarded prompts free their files.
- `ChatModel::attach_paste(text)` names the draft (decision 4), calls `attach`, and returns the name or the refusal; `Agent::attach_paste` turns either into the notice's words. The words are pure functions beside `AttachRefusal::text`, with `what` = `the pasted text`.

### 4. The name: `pasted text`, numbered (open: the user confirms)

- `paste_name(drafts: &[Draft]) -> String` (pure): `pasted text` when no draft has that name, else `pasted text N` for the smallest N ≥ 2 that none has. `PASTED_TEXT` sits beside `PASTED_IMAGE`.
- The row's detail is the text's size, as for every text item; the conversation lists the name and size; the sheet opens it (the first 256 KiB, with the whole size). Nothing new is drawn.
- **Why:** it matches `pasted image`, says where the text came from, and two pastes in one prompt stay apart. The agent rarely sees the name: an embedded text carries no name, and a link names the file.
- *Alternative:* the paste's first non-blank line, cut to `MAX_ATTACHMENT_NAME` (`error[E0308]: mismatched types`), which says what the text is. Rejected as the default: a log's first line is often a timestamp or a blank banner, and names of different pastes can collide.

### 5. How it travels: the existing upload, no wire change (`process R4`–`R6`)

- At send, `send_plan` makes an `Upload { kind: Text, … }` of the draft as for any text: `AGENT_UPLOAD_BEGIN`, pieces of at most `MAX_PIECE`, `AGENT_UPLOAD_END`, then `AGENT_PROMPT` naming it. The prompt input shows the send's progress and can stop it ("Sending attachments shows progress and can be stopped").
- The log, the queue slot and the checkpoint hold `Attachment::Text { id, name, bytes }`; the store keeps the bytes for the session and `attachments_keep_days` after it.
- **No version meets anything new:** client protocol 4, the transcript forms and checkpoint format 2 are untouched, so no fixture changes and no transcript test is added (`process R4`–`R6`, `R15`). *Rejected:* recording that an attachment came from a paste (`Attachment::Text { origin }`), which would amend protocol 4 and the transcript for a fact only the name needs to show.
- **A core restart, a Brindle crash and an upgrade** (`process R1`–`R3`, `R12`) do to it what they do to any text attachment: a sent one is a file and a reference, kept across all three; an unsent draft is lost with a Brindle crash, as unsent text is, and an upload cut off by a crash or restart leaves no file.

### 6. No undo, opening or editing before sending

- The draft attachment is removed as any is: backspace at the start of the text, its remove mark, Clear Attachments. Then the person can paste a shorter text.
- **Why not "turn it back into text":** with decision 1's trigger, the text it would turn back into passes the bound and would be refused at send. *Alternative:* a Paste as Text action that always inserts, and opening a draft text in the sheet to read it before sending. Both are worth building only with a smaller trigger (decision 1's alternative); opening a draft is a follow-up for every text draft, not only pasted ones, and would be its own proposal-only change.

### 7. `brindle agent -p` stays bounded (open: the user confirms)

- A `-p` prompt over 256 KiB stays a usage error, now measured by the shared `MAX_PROMPT` (`PROMPT_LIMIT` becomes it).
- **Why:** a first prompt carries no attachments (`agents-prompt-context` and `agents-prompt-images` left them off `-p`); a hand-off to a running Brindle is one request of at most 1 MiB, so a several-MiB attachment would need its own path there; and `-p -` reading a file is better served by `brindle agent … -p 'look at this'` with the file attached once the zone is open, or by a link.
- *Alternative:* `-p` over the bound (and `-p -` up to 5 MiB) becomes the text `see the attached text` with a `pasted text` attachment. It needs attachments on the first prompt (the early-prompt path, `Early::Typed`), a larger hand-off request or a file passed by path, and e2e cases for both launch routes. A change of its own if wanted.

### 8. The spec's shape

- Three requirements are added to `agent-zones` ("A long paste becomes a text attachment", "A pasted attachment's name", "A long paste that can't be attached is said").
- "Pasting an image" says paste "SHALL insert the text, as before". Its description is 494 characters, so it can't take a clause under MODIFIED without passing the 500-character bound, and splitting it isn't this change's to do. The new requirement says long text is attached "whatever else the clipboard holds" and has the text-and-image scenario, so the two read together. When the user next has `agent-zones` split for length, "Pasting an image" should point to it.
- `agent-sessions`, `ui-components` and `command-line` need no delta: the server takes the attachment as any text, the item draws as any item, and the dump's lines already show its name and size.

### 9. Failures (`railway R6`, `R8`)

| Failure | Where it shows |
| --- | --- |
| A paste over 5 MiB | the notice line, with its size and the limit; nothing inserted or attached |
| A ninth attachment | the notice line; nothing inserted or attached |
| The store is full at send | beside the input, text and draft kept (existing) |
| The kept text is gone when a queued prompt is sent | a warning notice in the conversation, the prompt sent without it (existing) |
| The agent won't read the linked file, or asks first | the agent's reply or its permission request, shown as any (existing) |

### 10. Design system (`design R1`–`R3`, `R8`)

| Part | Follows | Difference |
| --- | --- | --- |
| The pasted text's item in the prompt input's row (a text icon, `pasted text`, its size, the remove mark) | AI Elements Prompt Input's attachments, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input, drawn with shadcn's Attachment, https://ui.shadcn.com/docs/components/attachment, as every draft item is | none: a new name and detail only |
| A paste of long text becoming an attachment, not inserted | Prompt Input attaches what a paste holds only for files (its paste handler takes clipboard files); a textarea paste of text is inserted | **gap G37, to approve**: on Prompt Input, a text paste that would pass the owner's bound is the owner's to attach. Behaviour only, decided and applied by the app (`AgentView::paste` stops `TextInputPaste` before the text area), so no `brindle-ui` component, variant or option changes and nothing is a Brindle addition (`design R8`); listed in `ui/README.md`'s gaps once approved |
| The notice saying it was attached | the window's notice line, as attach refusals already use | none |
| The user entry's attachment and its sheet | as built by `agents-prompt-context` and `agents-prompt-images` | none |

G37 is the next free id: G33 to G35 are taken by open changes (`agents-prompt-list-editing`, `agents-git-status`), and G36 is named, as unused, by `agents-quota-status`; G37 avoids any doubt. The pinned reference's paste behaviour was read from its docs' description, not re-fetched for this design: task 1.1 re-checks it before G37 is put to the user as a gap.

### 11. Tests (`testing R1`, `R13`)

- **Unit** (`attach.rs`): `paste_plan` at the bound and one byte over, with a selection replaced, with control characters and a `\r`/`\n` joint, with an image too, read-only, Paste Image unchanged; `paste_name` with none, one, a gap in the numbers, and an image named `pasted image`; `attach_paste` with its refusals; the notice words. `MAX_PROMPT`'s move is pinned by the existing reducer tests and `src/main.rs`'s `-p` tests.
- **View** (GPUI test window, `src/agent/view/tests.rs`): a 300 KiB clipboard string pasted with `TextInputPaste` leaves the input's text, adds `pasted text` with its size, and emits the notice; a small paste inserts; a 6 MiB paste emits the refusal and changes nothing; eight attachments refuse a ninth; a read-only input takes nothing.
- **Real core** (`src/agent/view/tests/real_core/`, the fake ACP agent): a pasted 300 KiB text sent with `why?` reaches the agent as a link to a kept file holding all of it, and the user entry lists `pasted text`.
- **E2E:** `agent-paste-attach` (task 4.1): a terminal command's 300 KiB of output copied with Copy Last Command Output, pasted in an agent zone with `text_input_paste`, then sent.
- **Manual:** none new: ctrl-v in the prompt input is the same action the e2e case and view test run, and the system clipboard is reached in the e2e case.

## Risks / Trade-offs

- [A pasted attachment over 64 KiB reaches the agent as a link, which a strict permission mode asks about] → before this change the prompt was refused outright; the request is shown and answered as any, and the store's directory is named in `additionalDirectories` where an agent offers it (`agents-prompt-context` decision D-cap-1).
- [The person may not expect an attachment] → the notice says what happened and why, and the item can be removed at once.
- [A paste of several MiB is read and scanned on the UI thread] → the clipboard read was already there; the scan stops at the bound, and the text area no longer lays out the text. The upload goes in pieces off the UI thread as today.
- [Kept pasted text may hold secrets and stays on disk 14 days after its session] → as for every text attachment: a private directory, `attachments_keep_days = 0` to remove it with the session, and the README says where it is.
- ["Pasting an image" reads alone as "text always inserts"] → decision 8; the new requirement covers the case explicitly.

## Migration Plan

Nothing to migrate: no state, wire or config changes. Rolling back removes the trigger, and a long paste is inserted and refused at send again.

## Open decisions for the user

Each with the recommendation first:

1. **The trigger (decision 1).** Recommended: a paste becomes an attachment only when the input's text after it would pass the 256 KiB prompt bound. Alternative: a smaller size (64 KiB, or 16 KiB) or a line count, which would also want a Paste as Text action (decision 6).
2. **The name (decision 4).** Recommended: `pasted text`, then `pasted text 2`, … in one draft. Alternative: the paste's first non-blank line, cut to the name bound.
3. **`brindle agent -p` (decision 7).** Recommended: stays a usage error past 256 KiB. Alternative: a `-p` (and `-p -`) over the bound becomes a short prompt with the text attached, in a change of its own.
4. **Gap G37 (decision 10).** Recommended: approve a text paste that would pass the prompt bound being attached by the owner (behaviour on Prompt Input, nothing new drawn, the notice line saying so). Not built until answered (`design R3`).
