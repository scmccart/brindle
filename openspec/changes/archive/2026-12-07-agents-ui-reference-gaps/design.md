# Design

## Context

See proposal.md for why. This design rests on:

- **The pinned reference** (`ui/README.md`, "Reference"): shadcn/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style. Read for this change on 2026-12-06: the patterns' docs under `apps/v4/content/docs/ai-elements/radix/` (Chat, Message, Confirmation, Tool, Task, Inline Citation, Model Selector), their examples under `apps/v4/examples/radix/` (`chat-demo`, `message-pattern`, `confirmation-demo`, `tool-approval`, `tool-sheet`, `trace-sheet`, `tool-states`, `inline-citation-demo`, `model-selector-demo`, `field-switch`), the components under `apps/v4/registry/bases/radix/ui/` (`message`, `bubble`, `message-scroller`, `scroll-area`, `sheet`, `switch`, `hover-card`) and `style-vega.css`. (The Switch and `field-switch` were read for open question 2, whose answer, a Model Selector menu, leaves them out of this change.)
- **What the reference does, point by point:**
  - *Assistant messages.* Chat and the Message pattern draw the agent's reply as Markdown straight in `MessageContent`, with no `Bubble` (`chat-demo.tsx`, `message-pattern.tsx`); only the person's turn is a `Bubble variant=muted align=end`. Message's own demo (`message-demo.tsx`), a chat between two people, gives the other person a muted bubble too. So `brindle-ui`'s ghost bubble for the agent follows the AI Elements pattern, and the user kept it (open question 1).
  - *Confirmation.* "The question is an Item with Deny and Approve buttons. Once the person answers, the call becomes a Tool line." Tool's states table: `approval-requested` is "not a line": an outline `sm` Item outside `Trace`, its media the tool's own icon (`TerminalIcon`), title `Run rm -rf dist?`, a description, then `Deny` (outline `sm`) and `Approve` (default `sm`). Answered, the same call is one Trace line: `Running …` (running) if approved, `Denied …` (no status) if not. There is no second row for the answer.
  - *Tool states.* `input-streaming` and `input-available` (the call exists, its output hasn't come) are `running` while the chat streams. ACP's `pending` ("the input is streaming or we're awaiting approval") is that state when no permission waits.
  - *Output in a Sheet* (Tool, "Output in a Sheet"; Trace, "dialog"): "For long output, wrap the `TraceLine` in a `SheetTrigger` and show the output in the sheet." The line ends in a `chevron-right` `TraceIcon`; the sheet's header is the path or command (`font-mono`) and a description (`12 lines`); its body a Code Block.
  - *Inline Citation:* "a source that sits in the sentence it supports … a Hover Card on a Button": a `Button variant=secondary size=xs` reading the source's hostname, its card (`w-64`) the title (`font-medium`), the description (muted) and the link (`text-xs` muted). "`title` is optional. Fall back to the URL's hostname."
  - *Model Selector:* each menu is an `InputGroupButton size=sm variant=outline`; the Effort button reads `<span class="text-muted-foreground">Effort</span>` then the value and a chevron, and its menu starts with a `DropdownMenuLabel` `Effort`. The model button reads its value alone.
  - *Message Scroller's viewport:* `scrollbar-thin scrollbar-gutter-stable overflow-y-auto`, a thin native scrollbar with its gutter kept. Scroll Area's `ScrollBar` (Vega): `w-2.5`, `p-px`, a transparent start border, the thumb `bg-border rounded-full`.
- **What Brindle draws today** (read 2026-12-06):
  - A `user_message_chunk` the agent sends mid-turn is a `user` entry like the person's prompt (`remote-agent/src/acp/reduce/mod.rs`, `chunk(RunKind::User, …)`, pinned by `a_user_prompt_is_no_run_the_agents_user_chunks_extend`), so `block_element` draws it as `MessageFrom::User`: a muted bubble at the end. That is the right-aligned "answer" the user saw after a permission. The answered permission itself is a trace line at the start (`Confirmation`'s outcome). Which agent text this is was to be confirmed by a capture (task 1.1).
- **What the captures show** (task 1.1, claude-agent-acp on Windows, 2026-12-07; kept outside the repo, `~/.cache/claude-tasks/brindle/agents-ui-reference-gaps/progress.md` summarises them): claude-agent-acp sent **no** `user_message_chunk` mid-turn, after a rejected permission or otherwise, and none but the person's prompt in a `session/load` replay of that conversation. After a rejection it sends a `tool_call_update` with `status: failed` and the content `User refused permission to run tool`, then its own `agent_message_chunk`s and `end_turn`. A tool call goes `pending`, then updates with no status, then `completed` or `failed`; `in_progress` never came. No `resource_link` came: the agent wrote its sources as Markdown links. The options with a `default` choice were the model (`Default (recommended)`, described with the model it resolves to), the effort (`Default`), the mode and the agent selector; none carried `_meta`. So no live agent the captures reached sends relayed text or citations; the user chose on 2026-12-07 to build decisions 1 and 3 as designed regardless, for agents that do (ACP defines both).
  - A pending permission is a `Permission` entry of its own, drawn after the tool call's line: an outline Item whose media is `shield-check`, or the warning icon with the approved destructive tone; answered, a second trace line (`shield-check`/`shield-x`, the title, the option) under the tool's line.
  - `resource_link` (and `resource`, `image`, `audio`) in a chunk becomes a placeholder (`[link]`, `tools.rs::placeholder`); the URI and name are dropped. Markdown links are inline links, acting on ctrl-click, with a tooltip of their target.
  - `tool::trace_status` maps `pending` to dimmed and only `in_progress` (while the turn works) to running. claude-agent-acp reports a call `pending` and then `completed`, so its lines stay dimmed while they run and only the working row (`Working…`, or the title of a call `in_progress`) shimmers.
  - Option buttons read the current choice's name alone (`commands::current_label`); Claude's effort and agent selectors both read `Default`. On/off options are outline `Toggle`s pressed when on (G17).
  - Tool details open inline as list items under the line, capped at 16 lines with `Show all` opening the zone's `Sheet` (G8), controlled by `[agent] tool_details` and `tool_details_when_done` and the Toggle Tool Details action. `brindle-ui` already has `Sheet` (`ui/src/components/sheet.rs`), used for attachments (G15) and `Show all`.
  - `MessageScroller` is gpui's `list` with no scrollbar. gpui 0.2.2's `ListState` exposes `max_offset_for_scrollbar`, `scroll_px_offset_for_scrollbar`, `set_offset_from_scrollbar`, `scrollbar_drag_started` and `scrollbar_drag_ended`, but no scrollbar element. `brindle-ui` has no Scroll Area.

## Goals / Non-Goals

**Goals:**
- Each of the nine points follows the pinned reference, or is a constraint or a gap the user answers before it is built (`design R1`–`R3`).
- Every new decision is a pure function or a GPUI-free model with unit tests; the view composes (`fcis R1`, `design R5`).

**Non-Goals:**
- Subagents as collapsible sections (`agents-acp-v2`, the user's note of 2026-12-06).
- Markdown links as citations (open question 4, decided: they stay links).
- A surface for the agent's message (open question 1, decided: the ghost bubble stays).
- Message Scroller's `scroll-fade-b`, scrollbars on other scrolled areas (the settings dialog, palettes, the sheet's own body beyond what `MessageScroller` gives it), and any part of the zone not named in the proposal.
- Reading AIR's `recommendedValue` and `reasoningEfforts`: `agents-air-extensions` reads them, and fills the field decision 7 adds only in the case decision 7 names.
- Citations in thoughts or in relayed text (they keep their placeholders).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Entry::Relayed`, `Citation`, `Event::Cited`, `OptionDefault`; their fold, bounds and encodings | pure | `brindle-transcript` (`event.rs`, `fold.rs`) |
| Keeping a `resource_link`'s fields | decoder | `brindle-remote-agent`, `acp/v1/decode.rs` → `acp/forms.rs` (`Content::Link`) |
| A live user chunk as relayed text, a link as a citation, their bounds | pure (the reducer) | `acp/reduce/mod.rs`, `acp/limits.rs` |
| Which line a relayed entry nests under and its one-line text; a citation's place in the rendered blocks; the tool call status mapping; an option's shown value and menu, on/off options included; which sheet is open and what Previous and Next Tool Call open | pure, unit-tested | `brindle`: `src/agent/model/blocks.rs`, `src/agent/markdown.rs`, `src/agent/tool.rs`, `src/agent/commands.rs`, a new `src/agent/model/sheet.rs` |
| `ScrollBar`, citation runs in `Response`, `Tool` as a sheet trigger, `Confirmation` in the tool's place, `FooterItem` as a closed enum (an on/off item a Model Selector button with an `On`/`Off` menu) | components | `brindle-ui`, `ui/src/components/` |
| Composing the zone; holding the citation hover card's timer and the scrollbar drag | shell | `src/agent/view.rs` |

No crate reference changes (`ports R1`–`R3`): `brindle-ui` draws the scrollbar and the chip with gpui alone; the transcript stays on `serde` and `serde_json`; only `acp/v1/` names the schema crate's `ResourceLink` (`ports R14`).

## Decisions

### 1. Relayed text: its own entry kind, nested under what caused it

The reducer knows which user entries it made: `prompt()` adds the person's prompt. Any `user_message_chunk` that arrives while a turn it sent is live (`Phase::Ready` with a turn working, blocked or cancelling) is the agent's, and starts or extends an `Entry::Relayed { text }` run (`RunKind::Relayed`). A user chunk during a replay (`Replay::Shown`) stays `Entry::User`: a replay is the agent retelling the conversation, where user chunks are the person's prompts, and Brindle can't tell a relayed one apart there (risk below).

The app's blocks model nests a relayed entry under the newest trace line of its turn (a tool call, a permission or a thought after the turn's last `User` entry): pure, `relayed_parent(entries, id) -> Option<EntryId>`. The entry is drawn where it is in the log, indented under that line, as one Marker line (the user's answer to open question 3, G18): `Marker::icon` lucide `corner-down-right`, then the text cut to one line (each run of line breaks a space, an ellipsis at the line's width; pure, `relayed_line(text)`), muted, never a bubble. `Marker::on_press` (approved G4) opens the whole text in the zone's Sheet: `ZoneSheet::Relayed { entry }` (decision 5), its title `Sent by the agent`, its body the text whole and plain in a `MessageScroller`. With no line before it in its turn, the Marker is drawn the same way under the person's message. The Marker takes no focus (G9). Copy Last Agent Message skips it; the dump prints `--- entry N relayed[ after=M] open=yes|no "TEXT"`, `open=yes` while its sheet shows, TEXT whole.

- *Rejected:* a flag on `Entry::User` (`from_agent: bool`): every reader of a user entry (the ledger's prompt matching, `facts.rs`'s `last_user`, the turn start in `relayed_parent` itself) would have to remember to check it; a kind of its own is matched without `_` arms and can't be mistaken for a prompt (`types R1`, `R2`). *Rejected:* moving the text into the tool entry (the permission's answer may follow several calls, and the wire has no link from the chunk to a call). *Rejected (user, 2026-12-06):* the whole text, muted, as Trace content under the line (`TraceContent` holding `TraceText`): a long relayed text would make the conversation long again, as the inline tool details did.
- No reference part shows text the agent sends on the person's side: gap **G18**, approved by the user on 2026-12-06 in the Marker form above.

### 2. The permission request stands in its tool call's place (Confirmation)

Following Confirmation and Tool's states table:

- **Pending:** the request is drawn at the permission entry's place, as today (so a request after a long turn is at the end, in view). The tool call it names has no line of its own while the request is pending (`BlockBody::Tool` isn't emitted for it). The Item's media is the tool call's kind icon (`tool::tool_icon`), as the reference's `TerminalIcon`, except under the approved destructive tone, which keeps its warning icon. Title, description (the call's summary when it has one), the detail (G3) and the buttons stay as today: reject options first as outline, allow options destructive (approved, `agents-zone-attention`).
- **Answered:** the permission entry draws nothing; the tool call's line comes back, its description the chosen option's name (or `Cancelled`) before its summary (`Allow once · +12 −3`), its status from the call as decision 4 maps it. The reference's titles (`Ran …`, `Denied …`) are the app's verbs over its own tool input; an ACP title is the agent's text (`ToolCall.title`), so the outcome goes in the description: a constraint of ACP's data, the least change that keeps the title the agent's.
- **A request naming no tool call** keeps its answered line (`shield-check`/`shield-x`, the title, the option), as `agents-ui-ai-elements` decision 7 approved: there is no call line to carry it.
- The dump keeps both entry lines (`permission … outcome=…` and the tool's), since lines describe state, not looks.

The decision of what a block shows is pure in `blocks.rs` (`ToolDraw` gains `Hidden { by: EntryId }` while a request waits, and `Answered { outcome }` after), with unit tests.

### 3. Citations: a `resource_link` kept and drawn as Inline Citation

- **Wire.** `acp/v1/decode.rs` decodes a `resource_link` block into `Content::Link { uri, name, title, description }` (each field cleaned and cut, the URI at `MAX_CITATION_URI` (`MAX_PATH`) and the name, title and description at `MAX_CITATION_TEXT` (1 KiB); `mimeType` and `size` dropped: at `FIELD_LIMIT` (64 KiB) a field each, an agent message's 64 citations would escape to about 32 MiB, past `LOG_TRIM_TO`, and break `acp/limits.rs`'s I2). In an agent message run the reducer emits `Event::Cited { id, citation: Citation { at, uri, name, title, description } }` after the text so far, `at` the run's text length in bytes; the fold appends it to `Entry::Agent`'s `citations` (omitted when empty) and refuses an `at` past the text's end or not on a character boundary (`FoldError`, never a panic, `railway R5`). At most `MAX_CITATIONS` (64) per entry; past that the reducer writes the link's name into the text as plain words. In thoughts and relayed text a link keeps its `[link]` placeholder. A replay and a page send an agent entry's `Cited` events after the `Appended` piece that reaches each `at`, so a page folds to the same entry (`agents-log-paging`'s laws, a property test).
- **Placing.** `markdown.rs` places each citation, purely, at the end of the inline text that ends at or before its `at`: inside the paragraph, list item, heading, quote or table cell that holds that offset; after a fenced code block or a rule, at the end of the block before it, else as a paragraph of its own. Unit tests cover each.
- **Drawing.** Inline Citation's chip is a Button inside the sentence. gpui lays a paragraph out as one `StyledText` whose runs can't hold an element, so the chip is a text run: the host (`docs.rs`) or, for a `file:` URI or one with no host, the name, on the `secondary` colour (`TextRun::background_color`, as inline code takes `muted`), in `secondary-foreground` at the `xs` text size. Constraint: no padding or radius on a run (gpui text layout). Its card is `brindle-ui`'s Hover Card, anchored at the run's bounds from the text layout: the title (else the host) in `font-medium`, the description muted, and the target in `xs` muted. Ctrl-click acts on the target as on a link (`link_press`: open, confirm or refuse). Neither the chip nor the card is a keyboard stop (G9); the dump lists every citation (`--- citation entry=N part=K target="URI" text="HOST" title="…" action=…`) and Copy Last Agent Message copies the text with each citation as a Markdown link `[name](uri)`.
- The open card is the view's (one per zone), its timing the pure `HoverCardState` (`fcis R2`), as the Context card's is.
- *Rejected:* writing the link into the text as Markdown (`[name](uri)`): it would read as an ordinary link, and a reader couldn't tell a citation from a link the agent wrote. *Rejected:* a citation entry of its own between messages: a citation belongs in the sentence (the pattern's point).

### 4. Tool call status: running while the turn works

`tool::trace_status(status, exit_failed, permission_waits, turn)`:

| ACP status | Turn working | Turn not working | Permission waiting |
| --- | --- | --- | --- |
| `pending` | running | pending (dimmed) | not drawn (decision 2) |
| `in_progress` | running | pending (dimmed) | not drawn |
| `completed` | none, or error after a failed exit | same | — |
| `failed` | error | error | — |

A running line shimmers its title from the motion clock, which already runs while the turn works (`Motion::want`). After the turn ends an unfinished call stays dimmed: Tool's table draws it `error` ("Failed to run …"), and `agents-ui-ai-elements` decision 5 approved the dimming, since Brindle can't tell a call the agent never finished from one that failed; this change keeps that approval. The working row stays as the turn's own status (`Working…`, `Stopping…`) and drops its tool-title form (`WorkingRow::Tool` goes), since the running line now shimmers in place; the dump's `--- working` line follows.

### 5. Tool call details in a Sheet (reverses G8 and the inline detail)

- **The line** is a Trace line wrapped in a Sheet trigger, as Tool's "Output in a Sheet": icon, title, description, status, then a `chevron-right` `TraceIcon` when the call has anything to show (the same test as today's `open=none`). A primary press opens the zone's Sheet on that call. It takes no focus (G9). No tool call opens inline any more; `Tool::open` and the collapsible line go from tool rows (thoughts and plans keep `TraceCollapsible`).
- **The Sheet** (`brindle-ui`'s, side `right`, over the zone alone): title the call's title (`font-mono` for an `execute` call, as the reference's path), description the summary (`+12 −3 · exit 1`) or the kind's words, then the whole detail as today's parts, uncapped: the whole title as a `command` or `title` Code Block when it has several lines, each content item (a text item as a response, a diff as a Code Block with line variants, an output as a Code Block `sm`), the locations as nested trace lines, raw input and result only without content. The body is a `MessageScroller` over those parts (one list item per part, split as `Diff::joined` splits today), so a growing output re-lays out one item, and it follows its end while the call runs and the reader is at the end (`Command output in the conversation`'s rule, moved into the Sheet). Copy buttons stay on each diff and output.
- **One sheet at a time per zone:** a pure model, `ZoneSheet` (`src/agent/model/sheet.rs`): `Closed`, `Attachment { entry, index }`, `Tool { entry }` or `Relayed { entry }` (decision 1), a closed enum, so two open sheets, or a tool sheet on an attachment row, can't be represented (`types R1`). Opening one replaces the other. An entry that leaves the zone (a new conversation, a page dropped) closes its sheet. Focus goes into the sheet and back, on closing, to what had it (the Sheet requirement).
- **Keyboard:** two new actions, `agent_previous_tool_call` (Previous Tool Call) and `agent_next_tool_call` (Next Tool Call), listed in the palette while an agent zone is active, with no default keys (as Toggle Tool Details had none). With no tool sheet open, Previous opens the newest call that has something to show; with one open, they step to the call before or after it, staying put at either end. Escape closes. Pure: `sheet::step(entries, open, direction) -> Option<EntryId>`.
- **A pending permission** keeps its detail inside the request (G3) with today's 16-line cap; its `Show all` opens the call's Sheet. `CodeBlock`'s `Show all` (G8's addition) stays for that use alone.
- **Settings and actions retired:** `[agent] tool_details` and `tool_details_when_done` become removed keys (`config.rs`'s `removed_findings`, the configuration spec's rule: loaded without an error, the config line naming each as ignored); `toggle_agent_tool_details` leaves the actions table, so a keybinding to it is named on the config line as an unknown action. Nothing else reads them.
- **The dump:** a tool call's `open=yes` now means its sheet shows; `no`, `permission` and `none` keep their meanings.
- **`agents-sticky-row-headers`** (proposal only) asked for an open tool row's line to stay pinned while its detail scrolls past. It was withdrawn on 2026-12-06 because tool details moved into the Sheet (open question 5): no tool row in the conversation is taller than one line, and a long open thought, the only case left, its own open question 1 doubted.
- *Rejected:* keeping inline details with a setting to choose Sheet or inline (two layouts to keep, and the user asked for the Sheet). *Rejected:* opening the running call's sheet on its own (`tool_details = "open"` read as "open the sheet"): a modal panel appearing mid-turn takes focus from the prompt (`Nothing is answered for the user`'s spirit).

### 6. Session options: labelled Model Selector buttons

Each select option is a Model Selector button: `InputGroupButton size=sm variant=outline` reading the option's name in the muted colour, then its shown value and a chevron; its menu starts with a `DropdownMenuLabel` of the name, then the grouped radio items as today. The model option is labelled too: the reference leaves its label out because a model's name says what it is, but Brindle can't know which of an agent's options is self-explaining, and the user asked for every label. That is a choice among the reference's own forms (Effort's), not a difference. `FooterItem` becomes a closed enum (`Select { key, label, value, choices }` and `OnOff { key, label, on }`), so an on/off item with choices can't be built (`types R1`); both are drawn as Model Selector buttons (decision 8).

### 7. A `default` choice that resolves

`SessionOption` gains `default: Option<OptionDefault { choice, resolves_to }>`: "choice `choice` stands for the agent's default, which is `resolves_to`", omitted when unset. With AIR's `recommendedValue` (`agents-air-extensions`, its decision 4), claude-agent-acp removes Claude's `default` model and effort rows itself and lists concrete choices, so for those there is nothing to resolve and `default` stays unset. `agents-air-extensions` fills `OptionDefault` in one case only: when an effort (thought-level) option still lists a `default` row, from the current model choice's `reasoningEfforts` (`OptionDefault { choice: "default", resolves_to: recommended }`). It also adds `SessionOption.recommended`, the agent's recommended choice, which this change doesn't read. Until that change lands, `default` is never set and the rule below changes nothing. The display rule, pure in `commands.rs` (`shown_option(option) -> ShownOption`):

- With `default` set and `resolves_to` one of the choices: the menu leaves `choice` out; while the current value is `choice`, the button reads `resolves_to`'s name and the menu checks `resolves_to`. Choosing the checked item asks nothing.
- Otherwise (unset, or `resolves_to` not a choice): the menu and the button are as today, so `Default` shows, labelled (`Effort Default`).

The dump's `--- option` line adds ` default="CHOICE" resolves="VALUE"` when set. The palette's Agent Options… follows the same rule, so the two never disagree.

### 8. On/off options (reverses G17; open question 2)

The user found a pressed Toggle doesn't read as on. Model Selector has only menus, so an on/off option has no counterpart: gap **G19**, approved by the user on 2026-12-06 in this form:

- An on/off option is a Model Selector button like the others (`InputGroupButton size=sm variant=outline`): its name, muted, then `On` or `Off` and a chevron (`Ultracode On`). Its menu starts with a `DropdownMenuLabel` of the name, then two radio items, `On` and `Off` (`DropdownMenuRadioGroup`), the current one checked. Choosing the other asks the server for it; the button changes only when the server confirms (`A session option shows what the server reports`). Choosing the checked one asks nothing. Not a keyboard stop (G9).
- The palette's Agent Options… lists the option's two choices the same way.
- `Switch` and `FieldLabel` gain nothing in this change; `Toggle` leaves the prompt input's footer (the component stays for other uses).
- *Rejected (user, 2026-12-06):* a horizontal `Field` holding a `Switch size=sm` and its `FieldLabel` (`field-switch.tsx`'s composition), one press flipping it: the user wants the on/off options to read and work as the other options do.

### 9. A scrollbar on the conversation (Scroll Area)

Message Scroller's viewport has a thin scrollbar with a stable gutter. gpui has no native scrollbar, so `brindle-ui` gains `ScrollBar` after Scroll Area's (`w-2.5`, `p-px`, the thumb `bg-border rounded-full`): constraint, the least deviation (the reference's own drawn scrollbar). `MessageScroller` keeps the bar's width at its end always (the gutter), and draws the thumb when its content is taller than its view. The thumb's size and place come from `ListState`'s scrollbar offsets through a pure function (`thumb_of(view, content, offset) -> Option<Thumb>`, a least size of `2rem`, unit-tested); dragging it calls `set_offset_from_scrollbar` between `scrollbar_drag_started` and `_ended`, and a press on the track pages toward the press. A drag away from the end is `Follow::Away`, as a wheel scroll is; reaching the end follows again. The bar takes no focus (the scroller's keys are the keyboard path). The Sheet's body (decision 5) is a `MessageScroller`, so it gets the bar too.

### 10. The dump (`testing R2`)

Additions and changes, all in `docs/reference/debug-hooks.md`: `--- entry N relayed[ after=M] open=yes|no "TEXT"`; `--- citation …` after its block's line, as `--- link` lines are; `--- working` without the tool-title form; `--- option … default="…" resolves="…"`; `open=yes` meaning the tool call's sheet shows. An on/off option's line is unchanged (`kind=toggle current=on|off`).

### 11. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them), so `Entry::Relayed`, `Event::Cited`, `Entry::Agent`'s `citations` and `SessionOption`'s `default` amend protocol 4 in place (`brindle-transcript`'s crate doc, "until then the `agents-*` changes amend them in place"), each with a new fixture under `tests/fixtures/v4/`, a fuzz case and fold tests; `citations` and `default` are optional fields omitted when unset, so every existing fixture stays byte for byte. No negotiation changes, and Brindle and the core are always the same build's (per-build copies). The core's log, and so its checkpoint, holds the new entry and fields as transcript forms: a core restart restores them from the checkpoint, a Brindle crash re-attaches and gets them in the page, and an upgrade moves the log as today (an unreleased checkpoint format has no older reader to keep). `acp/limits.rs` gains rows for a citation (its fields at `MAX_CITATION_URI` and `MAX_CITATION_TEXT`, `MAX_CITATIONS` per entry within `CITATIONS_LEN`, which `LARGEST_ENTRY` counts, the `Cited` event within `MAX_EVENT`) and for a relayed entry (`ENTRY_LIMIT`, as a text entry).

### 12. Failures

- A `resource_link` the decoder can't read (no `uri`) is the `[link]` placeholder, as today (`railway R5`).
- A `Cited` event the fold refuses is a `FoldError`, shown as every fold error is (the zone's broken state, naming it), never a panic.
- A citation whose ctrl-click is refused says why on the notice line, as a link's does.
- A set of a resolved option the server refuses shows its reason on the notice line and changes nothing (unchanged).

## Design system

Reference URLs are at the pinned commit; "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Agent message | Message pattern, Chat (https://ui.shadcn.com/docs/ai-elements/radix/message, …/chat): Markdown in `MessageContent`, no Bubble | — | follows (kept by the user, 2026-12-06, open question 1) |
| Relayed text under a tool call | none (AI Elements have no agent-sent text on the person's side); drawn as a Marker (https://ui.shadcn.com/docs/components/radix/marker) with lucide `corner-down-right` and the text cut to one line, indented under its line, opening the whole text in the zone's Sheet | no counterpart; `Marker::icon` and `Marker::on_press` (approved G4) | approved gap **G18** (user, 2026-12-06, open question 3) |
| Relayed text's sheet | Sheet (https://ui.shadcn.com/docs/components/radix/sheet), side right, as the tool call sheet | over the zone, not the window | approved (G15, 2026-12-03) |
| Pending permission | Confirmation (https://ui.shadcn.com/docs/ai-elements/radix/confirmation): outline `sm` Item in the tool's place, the tool's icon as media | destructive tone: warning icon, tint, border, destructive allow buttons; reject options first | approved (`agents-zone-attention`, 2026-11-25) |
| Pending permission's detail | Code Block `sm` in the Item, actions in `ItemFooter` | inside the request | approved (G3, 2026-12-03) |
| Answered permission | Tool line (https://ui.shadcn.com/docs/ai-elements/radix/tool, "Approval") | outcome in the description, not a verb in the title | constraint: ACP's `ToolCall.title` is the agent's text |
| Answered permission naming no call | Trace line | a line of its own (no call line to carry it) | approved (`agents-ui-ai-elements` decision 7) |
| Citation chip | Inline Citation (https://ui.shadcn.com/docs/ai-elements/radix/inline-citation): `Button secondary xs` reading the host | a text run on `secondary` (no padding, no radius) | constraint: gpui's `StyledText` runs can't hold an element |
| Citation card | Hover Card (https://ui.shadcn.com/docs/components/radix/hover-card), `w-64`: title, description, link | anchored at the run's bounds; not a stop | constraint (as above); approved (G9) |
| Running tool line | Tool states (`running` while the chat streams), Trace (https://ui.shadcn.com/docs/components/radix/trace) | an unfinished call after its turn is dimmed, not `error` | approved (`agents-ui-ai-elements` decision 5) |
| Tool line as sheet trigger | Tool, "Output in a Sheet"; `trace-sheet`: `SheetTrigger > TraceLine` ending in `chevron-right` | every call with a detail opens in the Sheet, never inline | follows (the reference's Sheet form, chosen by the user 2026-12-06; supersedes G8) |
| Tool call sheet | Sheet (https://ui.shadcn.com/docs/components/radix/sheet), side right: header title (`font-mono`), description, Code Block body | over the zone, not the window; body a list of parts | approved (G15, 2026-12-03); constraint: streaming cost (`agents-tool-content`) |
| `Show all` in a pending permission's detail | Code Block | the footer button | approved Brindle addition (G8) |
| Working row | Marker with the shimmer (Message's typing indicator) | — | follows |
| Option buttons | Model Selector (https://ui.shadcn.com/docs/ai-elements/radix/model-selector): `InputGroupButton sm outline`, muted label, value, chevron; `DropdownMenuLabel` | every option labelled, the model too | follows (Effort's form) |
| On/off option | none in Model Selector; drawn as a Model Selector button (https://ui.shadcn.com/docs/ai-elements/radix/model-selector) reading the name, muted, then `On` or `Off` and a chevron, its menu a `DropdownMenuLabel` and two `DropdownMenuRadioItem`s, `On` and `Off` (https://ui.shadcn.com/docs/components/radix/dropdown-menu) | no counterpart for an on/off option | approved gap **G19** (user, 2026-12-06, open question 2) |
| Conversation scrollbar | Message Scroller's viewport (`scrollbar-thin scrollbar-gutter-stable`, https://ui.shadcn.com/docs/components/radix/message-scroller), drawn as Scroll Area's `ScrollBar` (https://ui.shadcn.com/docs/components/radix/scroll-area) | a drawn bar, not a native one | constraint: gpui has no native scrollbar |
| Keyboard stops (lines, chips, option buttons, the bar) | every trigger a stop | kept out of Tab | approved (G9, 2026-12-03) |

No Brindle addition is added: `chevron-right` and `corner-down-right` are lucide icons the reference uses, and the relayed Marker uses the approved G4 setters.

## Open questions (the user's)

All five were answered on 2026-12-06; the gaps among them (G18, G19) are approved in the forms below.

1. **A surface for the agent's message?** **Decided (user, 2026-12-06):** keep the ghost bubble, as recommended. The pinned AI Elements (Chat, Message pattern) draw the agent's reply with no Bubble, so Brindle's ghost bubble follows the reference and is not a bug; turns read apart by the person's muted bubble, the trace lines and the spacing between turns. *Rejected:* an `outline` Bubble filling the row on the start side, a listed difference that would have reopened `agents-markdown-layout-fixes` F1's parts-and-edges work and the `agent-markdown-layout` e2e capture.
2. **On/off options (G19).** **Decided (user, 2026-12-06):** the alternative, a Model Selector button reading the name, muted, then `On` or `Off` and a chevron, its menu the radio items `On` and `Off` (decision 8). *Rejected:* the recommended labelled Switch `sm` in a horizontal Field; no Switch is built in this change.
3. **Relayed text (G18).** **Decided (user, 2026-12-06):** the alternative, a one-line Marker under the turn's newest trace line (lucide `corner-down-right` and the text cut to one line), opening the whole text in the zone's Sheet (decision 1). *Rejected:* the recommended muted text, whole, indented as Trace content.
4. **Markdown links as citations?** **Decided (user, 2026-12-06):** no, as recommended: Markdown links stay links, and only ACP's `resource_link` becomes a citation, since turning `[words](url)` into a host chip drops the agent's words. *Rejected:* a link whose text is its URL (an autolink) drawn as a citation.
5. **`agents-sticky-row-headers`.** **Decided (user, 2026-12-06):** withdrawn, as recommended: its proposal was removed on 2026-12-06 because tool details moved into the Sheet, so no tool row in the conversation is taller than a line. *Rejected:* narrowing it to long open thoughts.

## Risks / Trade-offs

- [A replayed conversation draws a relayed text as the person's bubble: in a replay the agent's user chunks can't be told from prompts] → live turns are right from the start; the log keeps `Relayed` once recorded, so attaches and pages draw it right. Only an agent-side replay (`session/load` with `Replay::Shown`) of a turn Brindle didn't see live shows the old look.
- [claude-agent-acp's user chunks may include text the user wants as a bubble, such as a slash command's echo] → task 1.1 captures what it sends before the reducer change lands; the nesting rule is about the look, so a misjudged kind is a reviewable change to one match.
- [The details move off the conversation, so a reader sees less without a press] → the line's description keeps the summary (`+12 −3`, `exit 1`), and Previous Tool Call opens the newest from the keyboard.
- [A config that sets `tool_details` loses its effect] → the config line names the key as ignored until the file drops it; the proposal marks the change breaking.
- [The scrollbar's thumb jumps as the list measures items it hadn't laid out] → gpui's `ListState` sums the heights it knows; the thumb follows the measured content, and `remeasure_all` already keeps the reading place. A manual check drags it over a long conversation.
- [Citation runs and hover cards in a long message cost layout] → a citation is a run in an existing paragraph, measured with it; the card is drawn only while open.

## Migration Plan

1. The user answered open questions 1 to 5 on 2026-12-06, and this change was updated to match.
2. The task groups build in order; none waits on an answer.
3. Nothing persisted outside the unreleased protocol changes, so a rollback is a revert. A user's config that still sets `tool_details` keeps loading.
