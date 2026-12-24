# Design

## Context

See proposal.md for why. What this design rests on, read from `origin/main` on 2026-12-18, revised the same day with the user's answers (section "Decided by the user"), and corrected against `02da5450` as each task group was built:

- **The prompt bound is the server's alone.** `MAX_PROMPT` = 256 KiB is in `remote-agent/src/acp/limits.rs`. `reduce/turn.rs` (`prompt`) cleans the text (`brindle_transcript::clean`: each control character but `\n`, `\t` and a `\r` before `\n` becomes U+FFFD, three bytes) and refuses `clean(text).len() > MAX_PROMPT` with `Refused::TooLong`, "the prompt is N bytes, over the limit of 256 KiB". The cleaned text is what the user entry and the queue slot (`Slot::Waiting`, `Slot::Held`) hold. Brindle doesn't check the bound before sending; the refusal shows beside the input with the text kept. `src/main.rs` has its own `PROMPT_LIMIT` = 256 KiB for `brindle agent -p`, where a longer prompt is a usage error.
- **The prompt message** (`remote-protocol/src/client.rs`): `AgentPrompt { req, session, text, attachments: Vec<PromptAttachment> }` (`AGENT_PROMPT`, type 16, protocol 4), `PromptAttachment::Link { path, name }` or `Upload { upload }` (`#[serde(tag = "kind")]`), attachments left out when empty. Neither it nor `brindle-transcript`'s forms deny unknown fields. The core (`server/core/kept.rs`, `client_agent_prompt`) takes the uploads, turns each into a transcript `Attachment` (`Link { path, name }`, `Text { id, name, bytes }`, `Image { id, name, kind, bytes }`), reads the kept texts and images, and steps `Command::Prompt { text, attachments }`. Transcripts: `remote-protocol/tests/fixtures/client-agent-attach*.hex` and `client-agent-attachments*.hex`; the transcript's `added-user-attachments.json`, `queue-waiting-attachments.json`, `queue-held-attachments.json`.
- **How a prompt reaches the agent** (`acp/reduce/attach.rs`, `parts`, called by `turn.rs`'s `send_prompt` at send time): the text first as one `Part::Text`, then each attachment in order: a link by its resolved path's URI; a kept text embedded as a `resource` when the agent advertises `promptCapabilities.embeddedContext` and the text is at most `EMBED_LIMIT` = 64 KiB, else a `resource_link` to the kept file; an image whole or as a link. A kept attachment that is gone is left out with a warning notice. `limits.rs` bounds the line (`LARGEST_PROMPT_LINE`) and the queue event (`QUEUE_EVENT`, with `ATTACHMENTS_LEN`).
- **The upload** (`agents-prompt-images`): `AGENT_UPLOAD_BEGIN`, `_CHUNK`, `_END`, one text up to `UPLOAD_LIMIT` = 5 MiB, the store `STORE_LIMIT` = 64 MiB a session, `MAX_ATTACHMENTS` = 8. The client's `send_plan(text, draft)` (`src/agent/model/attach.rs`; given the places in decision 3) lists the uploads and `PlanPart`s in the draft's order.
- **The paste today** (`src/agent/view.rs`, `AgentView::paste`, a capture listener for `brindle_ui::TextInputPaste`): it reads the clipboard into `model::Clipboard { text, image }` and asks the pure `model::paste_plan(clipboard, image_only)`. Only `Paste::Image` stops the event; `Paste::Text` goes on to the text area, whose `paste` reads the clipboard again and inserts it normalized (`text-input`'s "Text areas": `\r\n` and `\r` become `\n`, other control characters but tab are dropped). The text area has no undo and one event, `TextAreaEvent::Changed`.
- **brindle-ui's text input** (`ui/src/text_input.rs`, `ui/src/text_area.rs`): the pure `EditState` holds the text, selection and composition and does every edit; `TextArea` is the entity (focus, actions, mouse, clipboard, input handler) and draws shaped, wrapped rows. Nothing in it holds anything but text.
- **The draft and its words** (`attach.rs`): `Draft::Text { name, text }`, added by `ChatModel::attach`, which refuses `TooMany` (8) and `TooLong { bytes, limit }` (over `UPLOAD_LIMIT`). A refusal reaches the window's notice line as the `Agent`'s `AttachRefused(String)` event. A pasted image is named `PASTED_IMAGE` = `pasted image`. The prompt input draws each draft as an `AttachmentItem` (a text's detail is its size). Backspace at the very start of the text removes the last attachment.
- **Shown and dumped already:** the conversation's user entry lists a text attachment under its text with its name and size and opens it in the sheet; the dump has `--- draft index=N kind=text name="…" bytes=N "…"` and `--- attached … kind=text id=N name="…" bytes=N state=…`.
- **GPUI 0.3.0** has `App::observe_keystrokes`, called after a keystroke is resolved with the action that handled it, if any (`gpui-0.3.0/src/app.rs`).

## Goals / Non-Goals

**Goals:**
- A large paste becomes a text attachment in the same gesture, with a marker at the cursor where it stands in the prompt, so the person writes around it and the agent reads it in that place.
- Pasting again at once undoes the choice: the text goes in inline.
- Marker and attachment are one thing: removing either removes both.
- Brindle measures a paste by the server's bound, from one constant both sides share; every refusal is said where it happens.
- Each decision a pure function with unit tests (`fcis R1`–`R3`); the wire change pinned by transcripts and fixtures (`process R4`–`R6`).

**Non-Goals:** a first prompt from `brindle agent -p` over the bound (decision 9); typed text that grows past the bound (the server's refusal stays the backstop); opening or editing a draft attachment before it is sent; the terminal's paste and every input other than the agent zone's prompt input; file mentions as tokens (the token is built so they can use it later; not here); a change to `MAX_PROMPT`, the store's bounds or `EMBED_LIMIT`.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `MAX_PROMPT` (moved); `Attachment`'s `at`; `clean_placed` | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs`; re-exported by `remote-agent/src/acp/limits.rs`; `src/main.rs`'s `PROMPT_LIMIT` becomes it |
| `PromptAttachment`'s `at` | pure, shared contract | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| Carrying the places into the command; refusing a bad place | shell (core role) | `remote-agent/src/server/core/kept.rs` |
| Cleaning with places, the prompt's ordered parts | pure (the reducer) | `acp/reduce/turn.rs`, `acp/reduce/attach.rs` |
| Bounds; the checkpoint's check of a place | pure | `acp/limits.rs`, `acp/checkpoint/state.rs` |
| Inline tokens: the edit model, deletion reported, the drawing | pure model and component | `brindle-ui`: `text_input.rs` (`EditState`), `text_area.rs` (`TextArea`), `components/attachment.rs` (the compact chip) |
| `paste_plan`, `PASTE_LINES`, `PASTE_BYTES`, `paste_name`, `paste_labels`, `second_paste`, `send_plan`'s places, the notice words | pure | `brindle`, `src/agent/model/attach.rs` |
| `ChatModel::attach_paste`, `inline_paste`, removal by marker | GPUI-free model | `src/agent/model/attach.rs` |
| Reading the clipboard and the area; stopping the event; the keystroke observer; inserting, replacing and removing tokens; the notice | shell (entity listeners) | `src/agent/view.rs` (`AgentView::paste`), `src/agent/mod.rs` (`Agent::attach_paste`) |
| The user message's marker in place | pure model and view | `src/agent/model/list/blocks.rs` (`user_blocks`), `src/agent/view.rs` |

No crate reference changes (`ports R1`–`R3`): `brindle-transcript` and `brindle-remote-protocol` are already in both binaries' lists, and the app already names `brindle-ui`. No platform code (`ports R4`, `R5`). The wire envelope stays in `src/server/client` (`types R9`). Every decision is a pure function or the GPUI-free `EditState`; the listeners gather, call and apply (`fcis R9`).

## Decisions

### 1. The trigger (decided by the user, 2026-12-18)

A text paste becomes an attachment when the text, as the input would hold it, has more than `PASTE_LINES` = 256 lines or more than `PASTE_BYTES` = 16 KiB, or when inserting it would leave the input's text over `MAX_PROMPT`, counted as the server counts a prompt. Anything smaller inserts as today.

```rust
pub const PASTE_LINES: usize = 256;
pub const PASTE_BYTES: usize = 16 * 1024;

/// What the paste would land in: the area's text (tokens included, as
/// `TOKEN_CHAR`s) and its selection, in byte offsets.
pub struct PasteRoom<'a> { pub text: &'a str, pub selection: Range<usize>, pub takes_text: bool }

pub enum Paste {
    Text(String),                       // insert, as before (the text area does it)
    Attach { text: String, lines: usize, why: Large }, // attach with a marker (decision 3); `lines` as the input would hold it
    Image(Draft),
    Nothing,
    Refused(PasteRefusal),
}
pub enum Large { Lines(usize), Bytes(usize), PastPrompt(usize) }

pub fn paste_plan(clipboard: Clipboard, image_only: bool, room: &PasteRoom) -> Paste
```

- `Clipboard` gains `inline: String`, the text as the area would insert it (`brindle_ui::text_input::many_lines`, which the listener calls): lines and bytes are counted on it, so a CRLF log counts as the person will see it. `Attach.text` is the clipboard's text as copied: the attachment keeps the bytes whole.
- Lines are `inline.lines().count()`; bytes are `inline.len()`. The prompt check builds nothing: it adds the room's cleaned length outside the selection (tokens counted as nothing, decision 3) to the inline text's, by `cleaned_len`, stopping as soon as the sum passes `MAX_PROMPT` (a bounded scan, `process R13`).
- `Large` names which rule fired, in the order `PastPrompt` (the prompt would pass `MAX_PROMPT`), `Lines`, `Bytes`, for the notice (decision 4) and for decision 5 (a `PastPrompt` attachment can't be inlined).
- Text wins over an image as today; large text is `Attach` whatever else the clipboard holds. Paste Image (`image_only`) is unchanged. `takes_text` false gives `Nothing` for text.
- The constants are pure code beside `paste_plan`, with unit tests at each edge (256 and 257 lines, 16 KiB and one byte more, `MAX_PROMPT` and one byte more).

### 2. The name and the labels (decided by the user, 2026-12-18)

- `paste_name(drafts: &[Draft]) -> String` (pure): `pasted text` when no draft has that name, else `pasted text N` for the smallest N ≥ 2 that none has. `PASTED_TEXT` sits beside `PASTED_IMAGE`.
- `paste_labels(name, lines, bytes) -> PasteLabels { row, marker }` (pure): the attachment row's item reads `pasted text · 412 lines · 21 KiB` (its detail `412 lines · 21 KiB`, sizes in the words the row already uses for a text's size), and the marker reads `pasted text · 412 lines`. A one-line paste says `1 line`.
- `Draft::Text` gains the line count it was pasted with (`lines: Option<usize>`, `None` for a text attached any other way, whose row stays the size alone).

### 3. The marker: an inline token at the cursor (decided by the user, 2026-12-18)

An attachment made from a paste has a marker: an atomic token in the prompt's text, at the cursor (replacing the selection), drawn as a compact Attachment chip reading `pasted text · N lines`. The person writes before and after it; the agent receives the attachment at the marker's place (decision 6).

**In `brindle-ui` (gap G37, decision 11):**

```rust
/// A token's stand-in in an `EditState`'s text: one char, so the cursor,
/// selection, word motion and deletion treat a token as one unit.
pub const TOKEN_CHAR: char = '\u{FFFC}';

pub struct InlineToken { pub id: u64, pub label: SharedString }

impl EditState {
    pub fn insert_token(&mut self, token: InlineToken);          // at the cursor, replacing the selection
    pub fn remove_token(&mut self, id: u64) -> bool;
    pub fn replace_token(&mut self, id: u64, text: &str) -> bool; // the token becomes text, cursor after it
    pub fn tokens(&self) -> impl Iterator<Item = (usize, &InlineToken)>; // byte offset, in order
}
```

- The n-th `TOKEN_CHAR` in the text is the n-th token, so the list and the text can't disagree about order. Text arriving any other way (typing, paste, an input method, `set_text`) has `TOKEN_CHAR` replaced by U+FFFD, so only `insert_token` makes one.
- Every edit that removes token characters (backspace or delete over one, a deleted, cut or typed-over selection) drops those tokens from the list, and `TextArea` emits a new `TextAreaEvent::TokensRemoved(Vec<u64>)` after `Changed`. So does the owner taking away the text around one (`set_text`, `rewrite`, or `take_handed`, the sent text taken out once the prompt is accepted), which emits no `Changed`; a token the owner names itself (`remove_token`, `replace_token`) isn't said, and the text's change is (`Changed`).
- An owner's edit that gives text back keeps the tokens in it: `EditState::rewrite` leaves what the new text repeats of the old one's start and end as it was, and gives back each token between them when the new text holds as many token characters there (a list numbered again). `TextArea::replace` (the Markdown list edits, G33) and `PromptInput::set_text_at` (a completed command or file mention) go through it, or completing `@src/ma` beside a marker would drop its attachment. Copy and cut put each token's label in the clipboard text. An input method's composition never spans a token: inserting one ends the composition first.
- `TextArea` lays out each token as an inline box the width of its chip (the label at the chip's size plus its padding, within the row's line height) and paints the chip there; the wrap map treats it as one unbreakable glyph. gpui 0.3.0's `shape_text` has no inline box, so a line that holds a token is wrapped in `ui/src/token_rows.rs` with gpui's `LineWrapper` (its `LineFragment::Element` is such a box) and each row's texts are shaped apart; every other line is laid out as before.
- A token is a word of its own: a word move stops at each side of it, deleting the word before the cursor takes it alone, and a double click on it selects it alone. Its accessible value reads the label. The owner gets `insert_token`, `remove_token`, `replace_token`, `tokens` and `text` through the area, and `TextArea::revision()`, a counter bumped by every change of text, selection or cursor, for decision 5.
- The chip is `brindle-ui`'s Attachment item at its compact size, `AttachmentSize::Inline` (file-text icon, label, no remove mark), so the marker and the row's item read as one thing.

**In the app:**

- `Draft::Text` gains `marker: Option<Marker>` (`Marker(u64)`, the token's id, unique in the zone's life). `ChatModel::attach_paste(text, lines) -> Result<Pasted, AttachRefusal>` names the draft, gives it a new marker, and adds it through `attach` (its `TooMany` and `TooLong` unchanged); `Agent::attach_paste` emits the notice and the view inserts the token with `paste_labels`' marker label.
- **Marker and attachment are one.** `TokensRemoved` makes the model remove each draft whose marker is named. Removing a draft any other way (its remove mark, Clear Attachments, backspace at the very start of the text, a send that clears the draft) returns its marker, and the view removes the token. Neither is left alone, and the pure model tests check both ways.
- The prompt's text for sending is the area's text with each `TOKEN_CHAR` taken out: `outgoing(draft, token_ids) -> Outgoing { text, marks }`, each `Mark { marker, at }` the byte offset where that token stood in the sent text, and `send_plan(text, marks, draft)` gives each marked draft its mark's `at` (decision 6). The submit leaves its marks in the model for the send that follows it (a held first prompt keeps them until it goes). A token whose draft is gone can't exist (the rule above), and `outgoing` drops a stray `TOKEN_CHAR`, or a token with no character, should one appear. A draft of one token alone is a prompt: its text is empty and the attachment goes alone (the server takes an empty text with an attachment).
- **A token removed while its prompt is on its way** (the user's decisions, 2026-12-24): the row always loses the draft of a token the person deletes, whatever is being sent. What a send takes is fixed at submit: `Outbox::submit(places)` snapshots the marked drafts the prompt has (`submitted`), and `start_send` carries those plus the plain attachments in the row then, so the plan and `carried` hold what is on its way and the prompt goes as it was sent (the snapshot is copied, not emptied, so a held prompt refused as not ready and held again goes with its paste; it is cleared when the prompt is taken or a held one is dropped for good, so an old one never joins a later prompt), with the attachment of a token deleted meanwhile; a refusal doesn't bring a deleted draft back. A paste made after enter (a marked draft not in `submitted`) stays in the row and the input for the next prompt, and a plain attachment added while the prompt is held still joins it. A second paste during another prompt's upload inlines the new draft only (`pasteable()` leaves out the drafts a send holds). When the server takes the prompt, the tokens of the drafts that went with it are taken out of the input (`AgentUpdate::TakeTokens`), whatever was typed since staying. A refused prompt keeps its text, tokens and drafts as they were, minus any deleted. Removing a draft by an unknown marker does nothing. An empty prompt with nothing attached is never sent.
- **A Brindle command with a marker in the input** (`/exit`, `/clear`, any local command) doesn't run: the draft stays and the line beside the input says a Brindle command takes no pasted text (`Why::CommandWithPaste`, as `TakesNothing` says its reason). An agent's own slash command with a marker goes to the agent.
- A paste over a selected token replaces it: its draft doesn't count for the name or the limits of the new attachment (`attach_paste(.., replacing)`).
- The input's dump line shows a token as `[[LABEL]]`; the `--- draft` line gains `lines=N` and `at=N` (the token's offset in the sendable text) for a marked draft.

### 4. The notice

The paste is attached at once and the window's notice line says so. `AttachRefused(String)` is renamed `AttachNotice(String)` (a line for the notice, a refusal or not); `ZoneTreeView` and `Workspace` pass it on unchanged. The words are pure, beside `AttachRefusal::text`:

| Case | Notice |
| --- | --- |
| `Large::Lines` or `Large::Bytes` | `the pasted text (412 lines, 21 KiB) is attached as "pasted text"; pasting again right away inserts it as text` |
| `Large::PastPrompt` | `the pasted text is 300 KiB, and the prompt would pass the 256 KiB its text takes, so it is attached as "pasted text"` |
| a second paste refused (decision 5) | `inserting "pasted text" would pass the 256 KiB a prompt's text takes, so it stays attached` |
| over `UPLOAD_LIMIT`, `TooMany` | as today, with `what` = `the pasted text` |

### 5. Pasting again inserts the text (decided by the user, 2026-12-18; replaces "no undo")

Pasting again immediately, with no other action in between (no typing, cursor move, pointer press or other key), replaces the marker with the text inline and drops the attachment.

```rust
pub struct LastPaste { pub marker: Marker, pub revision: u64 }

pub enum SecondPaste {
    Inline { marker: Marker, text: String }, // replace the token with `text`, remove the draft
    TooLong { name: String },                // said on the notice line; the attachment stays
    No,                                      // not a second paste: decide it as a first
}
pub fn second_paste(last: Option<&LastPaste>, revision: u64, clipboard: &Clipboard, room: &PasteRoom, draft: &[Draft]) -> SecondPaste
```

- It is a second paste when `last` is set, the area's revision is the one recorded right after the token went in, the marked draft is still there, and the clipboard's text is the draft's text. Then it is `Inline` with the clipboard's inline text, unless the room's text without the token plus that text would pass `MAX_PROMPT`, which is `TooLong` (always so for a `PastPrompt` attachment).
- **The shell:** `AgentView::paste` asks `second_paste` before `paste_plan`. On `Inline` it calls `replace_token` and `ChatModel::inline_paste(marker)` (which removes the draft and returns nothing to remove from the area); on `TooLong` it emits the notice and changes nothing. `LastPaste` is set after a paste that attached, and cleared by: any keystroke `observe_keystrokes` reports whose action isn't `TextInputPaste`, a pointer press in the zone, the area losing focus, a second paste of either outcome, and any revision change (which `second_paste` checks itself). The keystroke observer fires after the paste's own dispatch, so the paste that set `LastPaste` doesn't clear it.
- A third paste is a first paste again: it is decided by `paste_plan`, so it attaches anew.
- **A held key** (review N8): a paste within `PASTE_REPEAT` (100 ms) of a large one, or of a repeat it swallowed, does nothing, neither inlining nor attaching, decided by the pure `paste_repeats(last, now)` (the shell moves `large_paste_at` on at each swallowed repeat, so the window lasts as long as the key is held); a small paste repeats as it always did. Limit: gpui dispatches key-binding actions before key listeners and X11 never reports `is_held`, so the first repeat, which comes after the system's delay (typically 250 to 600 ms), can't be told from a deliberate second press and inserts the text as a second paste does.

### 6. The agent gets ordered blocks; protocol 4 carries the places (decided by the user, 2026-12-18)

The server sends the ACP prompt as the text before the marker, the attachment's block at the marker's place (an embedded `resource`, or a `resource_link` for an agent without `embeddedContext` or a text over `EMBED_LIMIT`), then the text after.

**Wire (`brindle-remote-protocol`, protocol 4 amended in place):**

```rust
pub enum PromptAttachment {
    Link { path: String, name: String, #[serde(default, skip_serializing_if = "Option::is_none")] at: Option<u64> },
    Upload { upload: u64, #[serde(default, skip_serializing_if = "Option::is_none")] at: Option<u64> },
}
```

`at` is the attachment's place: a byte offset into `AgentPrompt.text`, on a char boundary, at most the text's length. An attachment without one goes after the text, as today. Every kind may carry one, so a later file mention needs no wire change; this change sets it only for a pasted text's upload. Two attachments at one place go in the list's order.

**Transcript (`brindle-transcript`):** each `Attachment` kind gains the same `at: Option<u64>`, left out when `None`, an offset into the cleaned text of the user entry (the whole text the entry's `Added` and `Appended` events fold to) or of the queue slot that holds it. So the entry keeps the places for a replay and the bubble (decision 7), and a waiting, held or sending prompt (`Slot::Sending`, added since by `agents-prompt-ghost-text-send-now`) keeps them until it is sent. An entry cut to a log's trim mark (`Entry::cut_to`) keeps its text's end, so its places move back by what was cut, and an attachment whose place was cut away is kept without one.

**Core and reducer (`brindle-remote-agent`):**

- `client_agent_prompt` (`server/core/kept.rs`) carries each `at` into the transcript `Attachment` it makes.
- `prompt` (`reduce/turn.rs`) replaces `clean(text)` with `clean_placed(text, &places) -> Result<(String, Vec<u64>), BadPlace>` (pure, `brindle-transcript` beside `clean`): it cleans the whole text, as `clean` does, and maps each place into the cleaned text. A place past the text or inside a char is refused as `Refused::BadPlace { at }` (`an attachment's place N isn't in the prompt's text`), answered to the client as an `ERROR` on its request, with the client's text and draft kept, as any refused prompt (`railway R6`); no place reaches the reducer unchecked, and decoding never panics (`railway R5`). The `MAX_PROMPT` check is on the cleaned text as today: a marker takes no bytes.
- `attach::parts` (`reduce/attach.rs`): with no placed attachment, exactly as today (one `Part::Text`, then the attachments), so every existing ACP transcript stays byte for byte. With placed ones, the cleaned text is split at the places (stable order: by place, then list order): each non-empty piece is a `Part::Text`, each placed attachment's part stands at its place, and the unplaced follow in list order. A placed attachment that is gone is left out with the existing notice, its neighbouring pieces joined into one `Part::Text`. `parts` serves a prompt, a retry, and a message given to the running turn (Send now, `_session/steering`) alike, so each goes in order.

**Bounds (`acp/limits.rs`, `process R13`):** at most `MAX_ATTACHMENTS` + 1 text parts and the attachments' parts: `LARGEST_PROMPT_LINE`'s derivation adds a text part's JSON overhead per placed attachment; `ATTACHMENTS_LEN` adds `,"at":` and a `u64` per attachment, which moves `QUEUE_EVENT` and the user entry's measure; limits rows pin each figure (`ATTACHMENTS_LEN` 70,352, `QUEUE_EVENT` 725,840, and `LARGEST_PROMPT_LINE` 12,993,452 bytes, with 208 more in the checkpoint's `STATE_PARTS`), and the asserts under `MAX_EVENT` and `ENTRY_LIMIT` stay. The checkpoint decoder (`acp/checkpoint/state.rs`) refuses an attachment whose `at` isn't a char boundary of its entry's or slot's text (`refuses what this core wouldn't write`).

**Versions (`process R4`–`R6`, `R15`):** protocol 4, the transcript and checkpoint format 2 are unreleased, and the user treats them as amendable in place: no new version, no `Welcome` flag. Neither side denies unknown fields, so an older dev core ignores `at` and sends the attachment after the text, and an older dev client lists a placed attachment under the bubble: degraded, nothing lost. Pinned by a new client transcript `client-agent-attach-placed.hex` (upload, a prompt with `at`, the user entry's `Added` with `at`, a refused bad place), decode tests in `client.rs` for `"at"` absent, set, negative and a string, new transcript fixtures `added-user-placed.json`, `queue-waiting-placed.json`, `queue-held-placed.json` and `queue-sending-placed.json`, fold and fuzz cases, ACP prompt-line tests in `attach.rs` and a reducer transcript test of the ordered blocks for an agent with and without `embeddedContext`. Every existing fixture stays byte for byte.

**A core restart, a Brindle crash and an upgrade** (`process R1`–`R3`, `R12`): the places live in the user entry and the slot, so a restart restores them with the checkpoint, a reattach replays them, and an upgrade moves them with the log. An unsent draft (its tokens and attachments) is lost with a Brindle crash, as unsent text is. The holder sees opaque bytes (`process R1`).

### 7. The sent message shows the marker in place

`user_blocks` (`src/agent/model/list/blocks.rs`) splits a user entry's text at its placed attachments' `at`s, and the view draws each as the same compact chip inline in the message's text. The transcript's `Attachment::Text` carries a name and a size but no line count, so the sent chip reads `pasted text · 21 KiB` (pure, `placed_label(attachment)`); adding the line count to the transcript isn't worth a field. Pressing it opens the attachment in the sheet, as the listed item does. A placed attachment isn't listed again under the text; unplaced ones are listed as today. The dump's `--- attached` line gains `at=N`.

**As built.** `user_blocks` puts a `TOKEN_CHAR` at each placed attachment's `at` in the text it shows (`place_chips`; a stray `TOKEN_CHAR` the person typed becomes U+FFFD while chips exist) and lists the chips in `BlockBody::UserText.chips` (`PlacedChip { index, label }`). A placed attachment past the trimmed bubble's end, or with no place in the text, stays a listed row. The view draws a message with chips through `brindle-ui`'s `ChipText` (`primitives/chip_text.rs`), which lays the text out with `token_rows::lay_out` and draws each chip with `token_rows::chip_box`, the same `AttachmentSize::Inline` box the text area's token uses, so there is no second layout or styling; selection quads come from the same wrap map, and the text and chips record into the owner's `SelectionFrame` as one text (a chip is three bytes, never split), so a drag across it works. A press on a chip, released on the same chip, opens the sheet (`AgentView::press_chip`); closing it focuses the prompt, since no row opened it. The chip is not a keyboard stop, and a placed attachment has no row, so the way in is a pointer press; the sheet is reached from the chip alone. Copy Message and a selection copy a chip as its label (`TextLeaf.chips`, `labelled_text`). The sheet's whole-message view shows the text with each chip's label in its place (`labelled_text`). The covering gap is G37 (extended, not a new G46: the chip is the one G37 approved, in the Message's text).

### 8. Bounds and what the person sees past them

| Bound | Past it |
| --- | --- |
| `UPLOAD_LIMIT` 5 MiB, raw bytes as pasted | `AttachRefusal::TooLong` on the notice line; nothing inserted or attached |
| `MAX_ATTACHMENTS` 8 | `AttachRefusal::TooMany` on the notice line; nothing inserted or attached |
| `STORE_LIMIT` 64 MiB a session | the server's `StoreFull` at `AGENT_UPLOAD_BEGIN`, beside the input, text, tokens and draft kept |
| `MAX_PROMPT` on a second paste | decision 5's `TooLong`, the attachment kept |
| A place the server can't read | `Refused::BadPlace` beside the input, text and draft kept (a client bug, never expected) |

A refused large paste inserts nothing: inserting what the person didn't choose would be a second surprise (`railway R6`, `R8`).

### 9. `brindle agent -p` stays bounded (decided by the user, 2026-12-18)

A `-p` prompt over 256 KiB stays a usage error, now measured by the shared `MAX_PROMPT` (`PROMPT_LIMIT` becomes it). A first prompt carries no attachments, and a hand-off to a running Brindle is one request of at most 1 MiB.

### 10. The spec's shape

- `agent-zones` gains "A large paste becomes a text attachment", "A pasted attachment's name and labels", "A pasted attachment's marker", "Pasting again inserts the text", "A large paste that can't be attached is said" and "A placed attachment in the conversation"; "Pasting an image" (MODIFIED) points text to the new requirement, reworded to stay within 500 characters with its scenarios kept; "Attachments in the conversation" (MODIFIED) leaves placed ones to their place.
- `agent-sessions` gains "An attachment's place in a prompt" and "A placed attachment is kept with its place"; "Prompts carry attachments" (MODIFIED) sends a placed one at its place.
- `text-input` gains "Inline tokens in a text area"; `ui-components` gains "Inline attachment tokens".
- `command-line` needs none: `-p` is unchanged.

### 11. Design system (`design R1`–`R3`, `R8`)

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The pasted text's item in the prompt input's row (a text icon, `pasted text`, `412 lines · 21 KiB`, the remove mark) | AI Elements Prompt Input's attachments, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input, drawn with shadcn's Attachment, https://ui.shadcn.com/docs/components/attachment, as every draft item is | a line count in the detail | follows (a detail is the owner's text) |
| A large text paste attached, with an inline marker token in the prompt text | Prompt Input attaches what a paste holds only for files; a textarea paste of text is inserted; no reference part holds a token in a textarea | **gap G37, approved by the user 2026-12-18**: a text paste past the owner's thresholds is attached by the owner, and `brindle-ui`'s text input holds atomic inline tokens (one cursor and Backspace unit, drawn as a compact Attachment chip), reusable by file mentions later. The token and the chip are a Brindle addition, marked in `brindle-ui` and listed in `ui/README.md` (`design R8`) | approved gap |
| The marker in the sent message | the same chip, inline in the Message's text (https://ui.shadcn.com/docs/ai-elements/radix/message) | under G37 | approved gap |
| The notice saying it was attached | the window's notice line, as attach refusals already use | — | follows |

G37 was reserved when this was designed, and task 1.1 confirmed on 2026-12-24 that it is still free: `ui/README.md` has gaps up to G45 with no G37, and no other open or archived change names it. The pinned Prompt Input (`apps/v4/content/docs/ai-elements/radix/prompt-input.mdx` at `c1ead5c9`) says nothing of pasted text or of anything inline in the textarea: its attachments come from the attach button's file input and stand as `sm` Attachments in the `block-start` addon. The pinned Attachment has a third size, `xs` (`gap-1.5`, `px-1.5`, `text-xs`, `rounded-lg`, a `size-7` media square), which is still taller than a line of the prompt's text, so the compact chip is a size below it: an addition under G37.

### 12. Tests (`testing R1`, `R13`)

- **Unit, `brindle-transcript`:** `clean_placed` at the text's ends, past it, inside a char, across a control character (three bytes) and a `\r\n`; the fixtures' round-trips.
- **Unit, `brindle-remote-agent`:** `parts` with places at the start, the middle, the end, two at one place, one gone, with and without `embeddedContext`, and no place giving today's line; `prompt` refusing a bad place; limits rows; the checkpoint's refusal.
- **Unit, `brindle-ui`:** `EditState` tokens: insert at the cursor and over a selection, motion and word motion past a token, backspace and delete over one, a selection over two removing both, typed-over and cut selections, `TOKEN_CHAR` arriving as text replaced, `replace_token`, the composition ended, copy giving labels, the order kept.
- **Unit, the app (`attach.rs`):** `paste_plan` at each threshold and one over (lines, bytes, `MAX_PROMPT`), a CRLF paste counted as inserted, a replaced selection counted out, tokens counted as nothing, an image too, read-only, Paste Image unchanged; `paste_name`; `paste_labels`; `second_paste` (same revision and text, a moved cursor, another clipboard text, a removed draft, past `MAX_PROMPT`); `send_plan`'s places; removal both ways; the notice words.
- **Component (`brindle-ui`):** the gallery's text area holds a token (`ui/examples/gallery`), and its `--check` scenarios press backspace over it and read the event; view tests of `TextArea` in a GPUI test window for drawing, wrapping a token, and `TokensRemoved`.
- **View (GPUI test window, `src/agent/view/tests.rs`):** a 300-line paste into `why?` with the cursor after `why` puts the token there and the item `pasted text · 300 lines · …` in the row, with the notice; a second `TextInputPaste` inlines it and empties the row; a keystroke between makes the second paste attach `pasted text 2`; backspace over the token removes the item; the item's remove mark removes the token; a 2 KiB paste inserts; past `MAX_PROMPT` the second paste is refused with the notice; a 6 MiB paste and a ninth attachment are refused; a read-only input takes nothing.
- **Real core** (`src/agent/view/tests/real_core/`, the fake ACP agent): `look at [token] and fix it` reaches the agent as a text block `look at `, the attachment's block, and ` and fix it`, for an agent with and without `embeddedContext`; the user message shows the chip in place.
- **E2E:** `agent-paste-attach` (task 6.1) and its Windows counterpart.
- **Manual:** ctrl-v twice in a row with the real keyboard, and a real pointer press between two pastes (the keystroke observer and the pointer rule can't be reached without real input); the token's look against a real font. Listed in `docs/manual-checks/README.md`.

## Risks / Trade-offs

- [A pasted attachment over 64 KiB reaches the agent as a link, which a strict permission mode asks about] → for text that could have gone inline, the person pastes again to inline it.
- [A copy of text holding a token gives its label, so cut and paste of a marker loses the attachment] → the cut removes the attachment as a backspace would, and the pasted label says what it was; moving a marker by cut and paste is out of scope.
- [An older dev core ignores `at`] → the attachment goes after the text, as before this change: nothing is lost (decision 6).
- [The token's drawing needs an inline box in the text area's shaped rows] → settled by task 2.2: gpui's `LineWrapper` takes boxes (decision 3), and the token is drawn as an element of its own in the area's prepaint.
- [A paste of several MiB is read and scanned on the UI thread] → the clipboard read was already there; the scans stop at their bounds, and the text area no longer lays out the text.
- [Kept pasted text may hold secrets and stays on disk 14 days after its session] → as for every text attachment.

## Migration Plan

Nothing to migrate: protocol 4, the transcript and the checkpoint are unreleased and amended in place. Rolling back removes the trigger and the places; a long paste is inserted again.

## Decided by the user

Answered 2026-12-18; each decision above is written as decided. Decisions 5 and 11 of the first design (no wire change; no `brindle-ui` change) are void.

1. **The trigger** (decision 1): a paste of more than 256 lines or more than 16 KiB becomes an attachment, and so does any paste that would push the prompt past `MAX_PROMPT`; a smaller one stays inline.
2. **The name** (decision 2): `pasted text`, `pasted text 2`, …; the chip shows the line count and size (`pasted text · 412 lines · 21 KiB`).
3. **Marker and double paste** (decisions 3 and 5, replacing "no undo"): the attachment's marker is an inline atomic token at the cursor in the prompt text; pasting again immediately, with no other action in between, replaces the marker with the inline text and drops the attachment, refused on the notice line past `MAX_PROMPT`; marker and attachment are one; the sent message shows the marker in place.
4. **Ordered blocks** (decision 6): the agent gets the text before, the attachment at the marker's place, the text after; protocol 4's prompt message gains the places, amended in place with fixtures and transcript tests.
5. **`brindle agent -p`** (decision 9): unchanged, a usage error past the shared `MAX_PROMPT`.
6. **Gap G37** (decision 11): approved and expanded: the attach behaviour, plus atomic inline tokens in `brindle-ui`'s text input, drawn as a compact Attachment chip, reusable by file mentions later.
