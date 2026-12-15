# Design

## Context

See proposal.md, "Why" and "What the investigation found". The investigation read gpui 0.2.2; this design reads the code again on `main` at `da2761b4`, with gpui 0.3.0.

**How a conversation is drawn today.**
- `AgentView` (`src/agent/view.rs`) draws `ChatModel`'s `Block`s as items of `brindle-ui`'s `MessageScroller` (gpui's `list`, which lays out only the items in and near the view). A `Block` is `{ entry: EntryId, part, start, last, body, inset }` (`src/agent/model/list/blocks.rs:304`).
- `BlockBody::UserText { text }` is one part of a user message (`blocks::parts` cuts a message at blank lines and past `BLOCK_LIMIT`), drawn inside `Message` as a plain string child (`view.rs:2924`), so gpui's own text element with no hooks.
- `BlockBody::AgentPart { block, continues }` is one top-level Markdown block, drawn as a one-block `Response` inside `Message`; `BlockBody::Thought { blocks, open }` is one `Response` of all its blocks inside `Reasoning`, drawn only while open (`view.rs:2925-2955`).
- `Response` (`ui/src/components/response.rs`) walks its blocks (`Draw`): each paragraph, heading, and table cell is one `StyledText::with_runs(text_runs(…))` (`Draw::inline`), wrapped in an `InteractiveText` when it has links, citations, or tooltips. Code blocks are `CodeBlock`s, whose code is a plain string child (`code_block.rs:370`). `Draw::number` already numbers every text and code block in walk order (the element ids, and `CitationKey.text`).
- Two canvases already sit over a text and read its `TextLayout` in paint: `first_char_targets` (hit-target records from `position_for_index`) and `pointer_guard` (the arrow over a link while ctrl isn't held). Reading a text's layout in paint is already done in the file; decision 3 moves it into one element.
- Tool lines, permissions, notices, failures, markers, the working row, and the plan are components whose text is a one-line label or a `TraceText`; the tool call sheet is a second `MessageScroller` of `Response`s, `CodeBlock`s, and `Diff`s.

**What gpui 0.3.0 offers** (`gpui-0.3.0/src/elements/text.rs`).
- No selectable text: `StyledText` and `InteractiveText` (`:367`, `:1082`) have no drag and no selection. Nothing in the crate is named or behaves as selectable text.
- `TextLayout` maps both ways: `index_for_position(point) -> Result<usize, usize>` (`:931`, `Err` the nearest index when the point is off the text, which is what a drag past a line's end wants), `position_for_index` (`:965`), `line_layout_for_index`, `line_layouts`, `bounds`, `line_height`, `len`, and `text`. Each of them `expect`s a layout and a prepaint: called before the text's prepaint, or on a layout from another frame being rebuilt, it panics.
- **`with_highlights` cannot be used by `Response`.** It debug-asserts that no runs were set (`:409-415`), and `Response` sets its runs with `with_runs`. The proposal's "the selection drawn with `with_highlights`" doesn't hold. The ways left are a `TextRun`'s `background_color` (`text_system.rs:1194`), which paints behind the glyphs only, leaving gaps between lines and at line ends, or quads painted under the text from `position_for_index`, which is how `TextArea` paints its selection (`text_area.rs:859-913`).
- `InteractiveText`'s `on_click` fires on a press and a release both inside a clickable range, whatever happened between (`:1124`); it doesn't stop propagation. Links act only with ctrl (`link_modifiers(Modifiers::control())`, `view.rs:2730`), so a plain drag starting on a link reaches the view's `press_link` with no ctrl, which does nothing.
- Key dispatch tries each matching binding in precedence order and stops at the first handler that doesn't call `cx.propagate()` (`window.rs:7177-7190`). So a deeper context's handler can pass a key on to a shallower context's binding of the same key.

**Copying and keys today.**
- A message's copy button and `copy_last_agent_message` copy the entry's Markdown source (`message_text`); a code block's copy button its code (`Code::copy_text`). The `agent-zones` spec pins the Markdown (`Copy keeps the Markdown`).
- The prompt input's `TextArea` binds `ctrl-c`, `ctrl-shift-c`, and `ctrl-insert` to `TextInputCopy` in the `TextInput` context (`ui/src/actions.rs:94-96`), and its handler copies the selection and does nothing when there is none, keeping the key (`text_area.rs:491-496`). The terminal's `Copy` action is `ctrl-shift-c` and `ctrl-insert` in the `Terminal` context (`src/actions.rs:707-708`).
- Terminals: finishing a selection writes the primary selection (`src/primary.rs`, the seam: the desktop's on Linux and FreeBSD, Brindle's own elsewhere) and the clipboard too when `copy_on_select` is on (`Terminal::finish_selection`). `TextArea` and `TextInput` paint a selection in the text colour at 28% (`text_area.rs:877`).

**Focus.** A press that no control took focuses the prompt (`agents-zone-focus-and-scroll` decision 1, `view.rs:3395-3409`); that decision already says a selectable text can let its press through.

**Debug hooks.** The pointer steps already press, drag (`--press`, `--hover` while held), and release at fractions of a named element (`@NAME+FX,FY`, `src/pointer_hook.rs`), and `--double-click` sends a click count of 2. The terminal's dump has a `--- selection "TEXT"` line. Agent zone items are named `N.P.K` by `PartPlace` (`src/agent/markdown.rs:1133`), whose group numbers a long table's or list's parts as one block, as the dump does.

**How Zed does it** (zed-industries/zed at `635c316a`, 2026-12-14, `crates/markdown/src/{markdown.rs,selection.rs}` and `crates/agent_ui`). Zed is GPL-3.0 and Brindle is MIT OR Apache-2.0: this design takes the approach and the shape of the API only, and no code is copied from it (`ports R12`). What it does:
- **One `Markdown` entity per message,** drawn by `MarkdownElement`. While laying out, the element builds a `RenderedText`: one `RenderedLine` per block of text (a paragraph, a heading, a table cell, a code block), each a gpui `StyledText`'s `TextLayout` in an element of its own (`RenderedLineElement`), plus a list of `SourceMapping { rendered_index, source_index }` runs that map the shown text back to the Markdown source.
- **The selection is a byte range of the message's Markdown source** (`Selection { start, end, reversed, pending, mode }`, `mode` one of `Character`, `Word(range)`, `Line(range)`, `All`). A click count of 1 places it (with shift, extends it), 2 selects a word, 3 a line (the shown text between hard line breaks: a paragraph, or one line of a code block), 4 or more everything; a drag after a double or triple click extends by words or lines.
- **Hit testing** (`RenderedText::source_index_for_position`) walks every line's `TextLayout::bounds`: a line whose bounds hold the point wins (so overlapping rows of table cells work), a point in the gap between two lines maps to the end of the upper one, else the first line at or below the point's height, else the end of the text. Each line then uses `index_for_position`.
- **Pointer listeners** are registered in paint on the element's hitbox: a press on text starts a pending selection and focuses the `Markdown`'s own focus handle; a left press anywhere else, in the capture phase, clears it, so only one message holds a selection; moves while pending set the head; the release ends it and, on Linux and FreeBSD, writes it to the primary selection. A press on a link remembers it and a release on the same link opens it (Zed's links need no modifier).
- **Paint order** in `RenderedLineElement::paint`: inline code chips, then `TextLayout::paint_background` (the runs' backgrounds), then the line's highlights (the selection and search matches) as quads per wrapped row, then `TextLayout::paint_foreground` (the glyphs). So the selection sits over inline-code backgrounds and under the glyphs, and the runs never change for it.
- **Copying.** `markdown::Copy` gives the shown text of the range (`text_for_range`); `markdown::CopyAsMarkdown` gives the source, snapped out of half-selected delimiters and with inline spans rebalanced (`selection.rs`, `rebalanced_markdown_for_selection`). Both are actions on the element's key context, also dispatched while an `input_focus_handle` the owner names has focus. The agent panel's context menu on a message offers Copy, Copy as Markdown, and Copy Link (`conversation_view/thread_view.rs:9255-9290`).
- **Scrolling during a drag** requests an autoscroll of the head's position, three lines either side, on each move: through a `ScrollHandle`'s offset, or `Window::request_autoscroll`, which gpui's `list` honours in prepaint. It moves only when the pointer moves.
- **What it doesn't do:** a selection never spans two messages (each is its own entity, and a press elsewhere clears it). Brindle's selection doesn't either (open question 1, answered): step 3, across messages, has no precedent in Zed and is the follow-up `agents-chat-selection-across-messages`.

**Zed's gpui against 0.3.0.** Zed builds against gpui from `github.com/zed-industries/gpui` at rev `8b275c12` (its `Cargo.toml:507`), not the published 0.3.0 crate. Every `Window` and `TextLayout` method `markdown.rs` calls exists by name in 0.3.0 (checked by search; signatures to confirm when building), including `TextLayout::paint_background` and `paint_foreground` (`text.rs:876-884`), `line_layouts`, `Window::request_autoscroll` and `take_autoscroll` (`window.rs:5072-5082`), and `list`'s use of the latter (`list.rs:1286-1338`). What Brindle can't do as Zed's element would: show a tooltip from its own element, since gpui 0.3.0 keeps `set_tooltip_on_window` and `register_tooltip_mouse_handlers` `pub(crate)` (`div.rs:3826-3839`); only `InteractiveText` and `div`'s `tooltip` reach them (decision 3).

**The reference** (shadcn-ui/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, read for this design). On the web a message's text and a code block's code are selectable by the browser: no component draws a selection. Code Block marks its line numbers and markers `select-none` and keeps an empty line's newline "so copying a selection keeps blank lines" (`registry/bases/radix/ui/code-block.tsx:192`, `:214`). Vega styles a selection only on Native Select (`selection:bg-primary selection:text-primary-foreground`, `style-vega.css:901`); body text gets the browser's default highlight, which no token names.

## Goals / Non-Goals

**Goals:**
- One selection model per zone, positioned by stable identity (entry, part, text, byte), so the proposal's steps 1 and 2 are two deliveries of one design, and the follow-up's step 3 can widen the same model rather than replace it.
- A selection within one text (step 1) and within one message or open thought (step 2), never across messages, as Zed's (open question 1, answered).
- The selection drawn under the text it covers, line by line, as a browser draws one, in the zone's tokens.
- A copy that gives the shown text (open question 2, answered), built from the model, never from what was painted, so text scrolled out of view still copies.
- Decisions pure and tested; the view gathers pointer input and paints.

**Non-Goals:**
- A selection across messages, thoughts, and the items between them (step 3): the follow-up `agents-chat-selection-across-messages`, a proposal only.
- A Copy as Markdown action (open question 2, answered).
- Triple-click and the `--triple-click` debug step (open question 3, answered).
- Writing the primary selection, or the clipboard on select (open question 5, answered).
- Extending a selection from the keyboard (shift and the arrows, select-all of the conversation).
- A right-click context menu (`Copy`) in the conversation.
- Selection through assistive technology (AccessKit text ranges); the message's node keeps carrying its text (`text_child`) as today.
- Middle-click paste into the prompt input.
- Text in tool lines, permissions, notices, failures, markers, the plan, the working row, the Earlier row, the Sheet, and the choosing and login screens.
- Any change to the wire, the transcript, or a state file.

## Layer map

| Part | Layer | Crate and module |
| --- | --- | --- |
| Text points, a selection's order and granularity, word bounds, a text's slice, the nearest text to a point, the quads of a range from line geometry | pure | `brindle-ui`, new `ui/src/primitives/text_selection.rs` |
| `TextArea`'s word bounds | pure (moved) | `EditState::select_word_at` calls `text_selection::word_bounds` |
| The texts of a response in walk order (`text_leaves`) and the copy text of a run of them (`leaf_copy_text`) | pure | `brindle-ui`, `response.rs` beside `spans` and `text_runs` |
| `SelectableText`, the element that paints a text with its selected range between the runs' backgrounds and the glyphs, takes its presses and link presses, sets the pointer, and records the text for hit testing, and the per-frame record of drawn texts (`SelectionFrame`) | shell (gpui elements) | `brindle-ui`, new `ui/src/primitives/selectable.rs` |
| `Response` (its texts through `SelectableText` in place of `InteractiveText`, its link tooltips through the owner as its citation cards are), `CodeBlock`'s code, and a user message's text | component | `brindle-ui` |
| `MessageScroller::scroll_by` and holding the follow during a drag | component | `message_scroller.rs` |
| `TextArea` passing a copy key on when nothing is selected; `PromptInput::collapse_selection` | component | `text_area.rs`, `prompt_input.rs` |
| `ChatSelection` (press, drag, release, follow the list, a part's slices, the copy text, the dump's words) | pure model | app, new `src/agent/model/selection.rs`, a whole pure module |
| Holding the selection, dropping it with the list | model | `ChatModel` and `ChatList` (`src/agent/model/list/`) |
| Pointer events, the drag's global listeners, the edge-scroll timer, `Copy` and its clipboard write | shell | `AgentView` (`src/agent/view.rs`) |
| The dump's line and the `text:N.P.K` name | pure | `src/agent/model/dump.rs`, `src/pointer_hook.rs` |

`brindle-ui` gains no dependency and still knows nothing of agents (`ports R1`, `R2`); the app's model names `EntryId`, so it stays in the app. No platform `cfg` is added, and `src/primary.rs` isn't touched: a conversation selection never writes the primary selection (decision 11, `ports R4`).

## Decisions

### 1. One model, two deliveries (`types R3`; open question 1, answered)

The selection is two points, anchor and head, each a `ChatPoint { entry: EntryId, part: usize, text: usize, offset: usize }`: the entry by its id (`types R3`: an id, never a list index; `EntryId` is per session, from 1, never reused, and ordered as the log is), the rendered part (`Block::part`), the text within the part's response in walk order, and a byte offset on a char boundary. Points order lexicographically, which is the conversation's reading order, so "which comes first" needs no layout.

*Against Zed:* Zed's selection is one byte range of one message's Markdown source, which works because each message is one entity with a source map from every shown character. Brindle's points use shown offsets within a text, because `Inline` holds the shown text with no map back to the source (only a whole `Part` knows its source range), and an entry id, because a message is several list items (one `Block` per part), so the selection is held by the zone rather than by one element, and the id is what lets it survive a trim or a re-render (decision 8) and lets the follow-up widen it across entries without a new model.

Step 1 (within one text) and step 2 (across a message's or an open thought's texts) are what the drag may reach, not different models: `Reach::Text` clamps the head to the anchor's text, `Reach::Entry` to the anchor's entry. A selection never crosses into another entry (the user's answer of 2026-12-14, as Zed's): step 3, a third reach across entries with the scroller, is split out to the proposal-only change `agents-chat-selection-across-messages`. The deliveries are task groups 3 and 4, each mergeable on its own. Building step 1 on a per-`Response` selection is the alternative, rejected: a message's parts are separate list items, so step 2 needs the zone-held model anyway, and most of its work (leaf paths, hit testing across texts, the copy text) would be thrown away.

### 2. What a "text" is: the response's walk, shared (`fcis R1`, `R8`)

A text (a leaf) is one run of selectable characters drawn by one text element: a paragraph, a heading, a table cell, or a code block's code (a whole `Code`; `CodeBlock::lines`' line numbers and markers are not text, as the reference's `select-none` says), and, outside `Response`, a user message's part. List markers, task marks, quote bars, and rules are not texts.

`response::text_leaves(blocks) -> Vec<TextLeaf>` walks the blocks in `Draw`'s order and gives each text its index, its shown string (`Inline::text`, `Code::shown`), and its place (`Paragraph`, `Heading`, `ListItem { depth, marker }`, `Cell { row, column }`, `Code`, `Quote { depth }`), and `Draw` numbers its texts from the same walk, so the drawn index and the model's can't drift. A unit test walks a nested list, a quote, a table, and a code block, and a `TestAppContext` test draws the same blocks with hit-target recording on and checks that each recorded `text` name sits over the text `text_leaves` gives.

For a long table or list split over parts (`continues`), the model keeps the rendered part and its own text index; only the dump and the hit-target names count on from the group's earlier parts, through a new `PartPlace::texts`, as they already do for code blocks, links, and citations.

### 3. Drawing: a `SelectableText` element, in Zed's paint order (`design R4`)

`selectable::SelectableText` (in `ui/src/primitives/selectable.rs`) is a gpui `Element` that owns a `StyledText`, as Zed's `RenderedLineElement` does: its layout and prepaint are the text's, and its paint is `TextLayout::paint_background`, then the selection's quads, then `TextLayout::paint_foreground`. So the selection covers inline code's and a citation chip's backgrounds and sits under the glyphs, and the runs never change while dragging. The quads are one per wrapped row: from the range's start (or the row's start) to its end, or to the row's end plus a small tail when the range goes on past it (the browser's look, and `TextArea`'s). The geometry is `text_selection::row_quads(range, rows)`, pure over each row's start and end index, top, and the x of its indices, and unit-tested; the element only reads the rows from `TextLayout::line_layouts` and paints.

In paint the element also inserts a hitbox over its bounds and registers its listeners there, as Zed's element does:
- the pointer: the I-beam over text; the pointing hand over a link or citation only while the owner's link modifiers are held (what `pointer_guard` does today, which it replaces);
- a left press: over a link or citation with the link modifiers held, it remembers the range and a release on the same range calls `on_link` or `on_citation`, as today; otherwise it calls the owner's `on_select_press(TextPress { text, offset, clicks, shift })`, the offset from `index_for_position` (its `Err` value too). It doesn't prevent the default, so the zone's press rule focuses the prompt and the prompt keeps its stop (decision 7);
- moves over a citation call `on_citation_hover`, as `InteractiveText::on_hover` does today;
- when recording is on (the hit-target global, test instrumentation), it records the text under the owner's name for it, so `@text:N.P.K` resolves, and keeps recording links' and citations' first characters (`first_char_targets`).

It replaces `InteractiveText` in `Response`: the two can't nest, since `InteractiveText` owns and paints its `StyledText`. A link's tooltip, the one `InteractiveText` feature the element can't rebuild (gpui 0.3.0 keeps the tooltip helpers `pub(crate)`, Context), moves to the way citation cards already work: the response reports the hovered link (`on_link_hover`), the owner holds a `HoverCardState` for it, and the response draws the `Tooltip` above the link's run while the owner names it (`open_link_tooltip`), drawn with `defer_draw` as `citation_card` is. A `Response` with no owner for that (the gallery, a test) shows no link tooltip.

*Constraint:* gpui has no native text selection, and `StyledText::with_highlights` can't be combined with the runs `Response` sets (Context). *Rejected:* a canvas under an unchanged `InteractiveText` (inline code's and chips' backgrounds would paint over the selection, and the tooltip move would be avoided only for that); a translucent quad over the text (it tints the glyphs, and G31's `primary-foreground` alternative needs the text's colour to change); splitting the runs at the selection and setting `background_color` (it paints behind glyphs only, leaving gaps between rows and at a wrapped row's end, and it reshapes every text the selection crosses on each drag frame).

### 4. Hit testing during a drag: the frame's record of drawn texts (`fcis R5`)

A press starts on a text, but a drag moves over gaps, markers, other items, and past the scroller. `SelectionFrame<K>` (an `Rc`, generic over the owner's key, created by the owner) holds, for the frame last drawn, each selectable text's key, bounds (clipped to the content mask), and `TextLayout`. The owner clears it at the start of its render (as `Workspace::render` clears hit targets), and each `SelectableText` records itself in paint, after its text's prepaint, so every layout in it satisfies `index_for_position`'s preconditions until the next frame starts, and no event is dispatched in between. The point to text is pure, `text_selection::nearest(point, &[(K, Bounds)]) -> Option<Hit<K>>`, with Zed's rule (Context, "How Zed does it"): a text whose bounds hold the point wins (table cells share rows); a point in the gap between two texts maps to the end of the upper one (`Hit::End`); else the first text at or below the point's height; else the end of the last. The text's layout then gives the offset. Zed applies the rule to one message's lines; here it runs over the drawn texts of the anchor's entry, in reading order (the reach, decision 1), so a point over another message maps to the nearest end of the anchor's entry. A key not in the frame (scrolled out) is never hit-tested; it stays in the selection by identity.

`AgentView` follows the drag as `TerminalView` does: while its model says a drag is held, a canvas at its root registers window-level `MouseMoveEvent` and `MouseUpEvent` listeners in paint, so the drag follows the pointer outside the text and outside the zone, and ends wherever the button is released.

### 5. The model: `ChatSelection` (`fcis R1`, `R5`, `R8`; `types R1`, `R2`)

`src/agent/model/selection.rs`, a whole pure module (added to `fcis`'s table and `PURE_MODULES`):

```rust
pub enum ChatSelection {
    None,
    Dragging { anchor: ChatPoint, head: ChatPoint, by: Granularity, reach: Reach },
    Made { anchor: ChatPoint, head: ChatPoint },
}
pub enum Granularity { Char, Word }   // a press, a double click (a count above two acts as two)
pub enum Reach { Text, Entry }        // decision 1's deliveries
```

- `press(point, clicks, shift, texts)` starts a drag at the point or a word, or extends a `Made` selection's head with shift; `drag_to(point)` moves the head, snapping to words by the granularity and clamping by the reach; `release()` gives `Made` when the selection isn't empty, else `None`, and writes nothing anywhere (decision 11). A press elsewhere in the zone that starts no selection clears it (`clear`).
- `slices(entry, part) -> Vec<(usize, Range<usize>)>`: the range each text of a block paints, which the view passes to the block's `Response` or `SelectableText` (`Response::selected(…)`). It is computed per drawn block, from the two points and the block's text lengths only.
- `copy_text(list) -> Option<String>`: the selected text, built from the list's blocks through `text_leaves` and `leaf_copy_text` (decision 6), never from a layout.
- `follow(list)` keeps the selection valid after the list changes (decision 8).

Illegal states the types rule out: a selection with one end only; a drag that isn't held (`Dragging` exists only between a press and a release); a point naming a list index (it names an `EntryId`); a `Made` selection that is empty (`release` gives `None` instead). A selection whose ends name two entries is ruled out by `press` and `drag_to`, which clamp the head to the anchor's entry, and a unit test pins it. An offset off a char boundary is floored to one when the point is made (`text_selection::floor_char`), so slicing never panics (`railway R5` for text that came from an agent).

`ChatModel` holds one `ChatSelection` per list (`Which::{Main, Subagent}`): the main conversation's in `ChatList`, beside its entries, so a trim, a reset, and a new log drop them together (`agents-model-state-ownership` decision 3); showing a different conversation or subagent clears the shown one's.

### 6. What a copy gives (open question 2, answered)

Decided (2026-12-14): the shown text, as a browser's plain-text copy gives it, and no Copy as Markdown. Within a text, the selected slice. Between texts: a line break between table cells' rows and a tab between a row's cells, a line break between list items, each item's text preceded by its marker as shown (`•`, `3.`, a task as `[ ]` or `[x]`) when the selection covers the item's start, a blank line between other blocks (and between a message's parts), and a code block's code as it is (with its final line break when the selection reaches its end). `leaf_copy_text(leaves, ranges)` is that rule, pure, in `response.rs`; `ChatSelection::copy_text` joins the texts of the selection's one entry through it. Copying a whole message's Markdown stays the copy button's and `copy_last_agent_message`'s.

*Alternatives considered:* (b) Zed's pair: `Copy` gives the shown text and a second action, Copy as Markdown, gives the selected source with half-selected delimiters snapped out and inline spans rebalanced. Brindle has no source map finer than a part (`Part { range }`), so this needs one: `markdown.rs`'s renderer recording, per text, runs of shown offset to source offset (as Zed's `SourceMapping`), kept app-side by `(entry, part, text)`, and a pure rebalancing rule; about three more days, and a task group of its own after group 4. (c) The Markdown source of the parts the selection touches, widened to whole parts, which needs no map but copies more than was selected. (d) The shown text, but the source when the selection covers whole parts exactly, which reads as inconsistent.

### 7. Keys, focus, and one selection per zone (open question 4, answered)

Decided (2026-12-14), as recommended:
- **Focus stays in the prompt.** A press on text lets the zone's press rule focus the prompt; typing goes on into the prompt while a selection shows, and `FocusStops` don't change.
- **The copy keys.** `TextArea`'s `TextInputCopy` handler calls `cx.propagate()` when its selection is empty (a `TextArea` option, `copy_passes_when_empty`, set by `PromptInput`; `TextInput`, inside the find bar and the palettes, is unchanged), so `ctrl-c`, `ctrl-shift-c`, and `ctrl-insert` reach the `AgentZone` context's bindings, which run the existing `Copy` action (the terminal's), now handled by `AgentView` too. `Copy` copies the conversation's selection and leaves the clipboard alone with none; the palette lists `Copy` in an agent zone.
- **One selection per zone.** Starting a conversation selection collapses the prompt's (`PromptInput::collapse_selection`, the cursor kept at the selection's head), and a selection made in the prompt clears the conversation's (`PromptInputEvent::Selected`), so a copy key always has one meaning.

Zed differs on focus and agrees on the effect: its press focuses the message's own handle, and its `Copy` is also dispatched while the owner's input has focus (`input_focus_handle`), so typing and copying both keep working. Brindle keeps focus in the prompt, because `agents-zone-focus-and-scroll` decision 1 and G9 keep conversation content out of the stops, and passes the copy key on instead.

*Alternatives considered:* (b) the conversation's selection copies only with `ctrl-shift-c` (the terminal's key), leaving `ctrl-c` to the prompt alone; it still needs the pass-on, since `TextInput` binds `ctrl-shift-c` too; (c) a press on text takes focus to a conversation stop of its own (a new `FocusStops` entry, which `agents-zone-focus-and-scroll` decision 1 and G9 kept out); (d) the two selections independent, the prompt's winning a copy key.

### 8. A selection while the conversation changes (open question 7, answered)

Decided (2026-12-14), as recommended: kept and clamped as content changes, dropped when its entry leaves or a different conversation or subagent is shown. `follow(list)` runs after every absorb that changed the list:
- An entry that left the list (a trim past `trimmed_through`, a replay's reset, a rewind, a clear, a new log) drops a selection in it. The list drops its selection itself on a reset and a new log (decision 5), and showing a different conversation or subagent drops the shown one's.
- A part or text that no longer exists (a streaming message whose last part was re-rendered into fewer texts) moves that end to the end of the entry's last text.
- An offset past its text's new length is clamped to it and floored to a char boundary. Text appended to a streaming message leaves earlier offsets where they were: `blocks::parts` cuts depend only on the text before them, and `absorb` splices from the first part that differs, so the parts before keep their texts.
- A drag in progress keeps going; its anchor follows the same rules.

*Alternative considered:* clear the selection whenever its entry changes, which loses a selection in a message still streaming at every chunk.

### 9. Scrolling during a drag (open question 8, answered)

Decided (2026-12-14), as recommended. A message or an open thought can be longer than the view, so a drag within one still needs to scroll. While a drag is held and the pointer is above the scroller's top or below its bottom (or within a band of `0.5rem` inside the edge), the scroller scrolls toward it at a speed growing with the distance, through a new `MessageScroller::scroll_by(delta)`; a timer in `AgentView` (a task on gpui's executor, stopped by the release) steps it at the frame rate and moves the head to the text now under the pointer, within the anchor's entry; once the entry's end (or start) is in view, the head stays at it, and the scrolling stops there (the drag never scrolls past the anchor's entry, since nothing beyond it can be selected). The speed is `text_selection::edge_speed(pointer_y, view_top, view_bottom) -> Option<f32>`, pure. While a drag is held the scroller doesn't follow the end (`MessageScroller::hold_follow(true)`), so the conversation never jumps to its end during a drag and a streaming reply doesn't scroll the text away under the pointer; after the release it follows as before, and the selection, kept by identity, survives the scroll.

*Against Zed:* Zed scrolls on each move of a drag by asking for an autoscroll of the head's position (`Window::request_autoscroll`, which gpui 0.3.0's `list` honours in prepaint). Brindle doesn't use that path: `MessageScroller` owns where the view is (`agents-zone-focus-and-scroll` decision 2: it never relies on gpui's own rewrite of the list's position), and a child's request would move the list behind its `Follow` and anchoring rules. Zed's also stops while the pointer rests past the edge; a browser's keeps going, which the timer gives.

*Alternatives considered:* Zed's behaviour (scroll only as the pointer moves), through `scroll_by` from the move handler with no timer; no edge scrolling (a selection longer than the view is then made by scrolling with the wheel while holding the button, which gpui's list allows).

### 10. Gestures (open question 3, answered)

Decided (2026-12-14): Zed's set (Context) without triple-click. Press and drag selects by character; a double-click selects a word and a drag after it extends by words; a click count above two (a third click in quick succession) acts as a double-click, so there is no line or "everything" selection; shift-click extends a made selection to the point; a press anywhere in the zone that starts no selection clears it; a plain press on a link starts a selection, and ctrl-click opens it as today (`Response links`, unchanged); escape keeps its meaning (cancel the turn) and leaves the selection. The I-beam shows over selectable text, the pointing hand over a link while ctrl is held (as today), and the arrow elsewhere.

Word bounds are `text_selection::word_bounds`, which `EditState::select_word_at` moves to, so the prompt and the conversation agree on what a word is. The pointer hook gains no step: `--double-click` already exists, and there is no `--triple-click`.

*Alternatives considered:* Zed's triple-click for a line (the shown text between hard line breaks) and a drag by lines, with a `--triple-click` debug step; a press elsewhere keeping the selection until another starts.

### 11. Clipboard settings (open question 5, answered)

Decided (2026-12-14): neither. Finishing a selection writes nothing: a conversation selection never writes the primary selection (`src/primary.rs` isn't called), and `copy_on_select` doesn't apply to it. Only the copy keys and the `Copy` action write the clipboard (decision 7). Copying never shows the terminal's "Copied" feedback label (it belongs to the grid). The Settings dialog's Clipboard section and README say its switches apply to terminals.

*Alternative considered:* as in terminals, the primary selection on release and the clipboard too with `copy_on_select`.

### 12. The dump and the names (`testing R2`)

- `--- agent-selection from=N.P.K:B to=N.P.K:B "TEXT"` after the entry lines while a selection is made or dragged (` dragging` before TEXT while held), N.P.K numbered as `--- block` and the names number them (part as the group, text counted on through `PartPlace::texts`), B the byte offset, TEXT what `Copy` would give, escaped onto one line. `model/dump.rs` builds it; `--wait-for` matches it.
- `AgentHit::Text(PartItem)`, the name `text:N.P.K`, recorded by `SelectableText` over the whole text's bounds, so `--press @text:2.0.0+0,0.5 --release @text:2.0.0+1,0.5` selects a one-line paragraph whole. `HitName` stays a closed enum (`types R1`).

### 13. Wire, state, and failures (`process R4`–`R6`, `R15`; `railway`)

Nothing crosses a process: the selection is view state in Brindle, made from the zone's copy of the log. No protocol message, transcript event, checkpoint, config key, or state file changes, so client protocol 4 and checkpoint format 2 are untouched and no transcript test is added. A core restart, a Brindle crash, or an upgrade loses the selection, as it loses a terminal's.

The expected failures are values: a point that no longer resolves is moved or dropped (decision 8), a copy with nothing selected copies nothing and leaves the clipboard alone, and a clipboard the platform refuses is gpui's, as today. A `TextLayout` read outside its frame is ruled out by decision 4's frame, not caught.

### 14. Tests (`testing R1`, `R13`, `R15`, `R16`, `R19`)

- **Unit, in their files:** `text_selection` (order, granularity snapping, word bounds, `row_quads`, `nearest`, `edge_speed`, `floor_char`); `response::text_leaves` and `leaf_copy_text` (each block kind, nesting, a continued table); `ChatSelection` (press, drag, release, shift, a click count of three acting as two, clamping by reach, never past the anchor's entry, `slices`, `copy_text` across a message's parts, each `follow` rule); the dump line; `pointer_hook`'s `text:N.P.K` parsing.
- **Component, `TestAppContext`:** a response paints a quad per covered line and none outside the range; a press reports its text and offset, a press on a link without ctrl reports a press and no link, with ctrl a link and no selection; a code block's numbers aren't covered; `TextArea` passes the copy key on only when empty and only with the option; `MessageScroller::scroll_by` and `hold_follow`. The gallery gains a selectable response for a by-eye check.
- **View, in a GPUI test window (`src/agent/view/tests.rs`):** a drag over a paragraph, across a message's parts, and from one message toward the next (stopping at the first's end), through `simulate_mouse_down`, `move`, and `up`, with the model's selection and the clipboard after `Copy` checked; double-click, and a third click acting as a double; shift-click; a press elsewhere clears; focus stays in the prompt; the copy keys with and without a prompt selection; one selection per zone; a release that leaves the clipboard unchanged with `copy_on_select` on; a streaming append keeps the selection, a trim drops it, showing a subagent drops it; edge scrolling with the executor's clock advanced, no sleep.
- **e2e, one case (`agent-select-copy`):** in the launched app, a press and release on `@text:` names over a fake agent's reply, a `--double-click`, then `--action copy`, `--action text_input_paste`, and the dump's `--- agent-selection` and `--- input` lines; only the launched app runs the real clipboard and the pointer hook through `main` (`testing R13`).
- **Manual (`docs/manual-checks/README.md`, `testing R16`):** a real drag's feel and the I-beam's shape; edge scrolling with a real mouse; double-click timing; the copy keys on Windows (a run handed to the brindle-windows session).

## Design system

Reference URLs at the pinned commit; "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Selectable message text | Message pattern's Markdown (https://ui.shadcn.com/docs/ai-elements/radix/message), whose text the browser selects natively | drawn by Brindle (`SelectableText`, decision 3) | constraint: gpui has no native text selection, and `with_highlights` can't combine with a response's runs |
| Selectable code | Code Block (https://ui.shadcn.com/docs/components/radix/code-block): code selectable, line numbers and markers `select-none`, blank lines kept | — | follows |
| Selectable user message text | Message, Bubble (https://ui.shadcn.com/docs/components/radix/bubble) | drawn by Brindle | constraint (as above) |
| The selection's colour | none: Vega styles no selection on body text, so the browser's default highlight shows | the foreground at 28%, decision 3 | **gap G31, approved by the user 2026-12-14** (`agents-chat-selection`, open question 6) |
| Pointer over text | the browser's I-beam over selectable text | set per hitbox | constraint: gpui sets the pointer per hitbox |
| Copy keys | the browser's copy of the document's selection | `ctrl-c` passes from the prompt when it has no selection; `ctrl-shift-c` and `ctrl-insert` too | follows, by decision 7 |

**G31, the selection's colour (approved by the user 2026-12-14, `agents-chat-selection`).** *Approved:* the foreground at 28% under the text, the text keeping its colour: what `TextArea` and `TextInput` already draw, so the prompt and the conversation select alike in one zone, read from the zone's tokens (`agents-zone-theme-scope`). *Alternatives considered:* `primary` under the text with the text in `primary-foreground` (the reference's only `selection:` style, on Native Select); the terminal theme's selection colour; `accent` at 40% (the proposal's example). No Brindle addition is made: the selection is the reference's native behaviour, drawn by gpui means, and no component gains a variant.

## Open questions (the user's)

Asked in the order they block, and all answered by the user on 2026-12-14. The decisions, the spec deltas, and the tasks follow the answers.

1. **Scope.** **Answered (2026-12-14):** steps 1 and 2 only: a selection within one text and within one message (or open thought), never across messages, as Zed's. Step 3 (`Reach::Conversation`, the former task group 5, and its scenarios) is dropped from this change and proposed as `agents-chat-selection-across-messages`. Surfaces as recommended. *As asked, recommended:* all three steps, in this one change, landed as three PRs (task groups 3, 4, and 5), on user messages, agent messages (paragraphs, headings, lists, quotes, table cells, code blocks), and open thoughts. Not tool lines, permissions, notices, failures, markers, the plan, or the Sheet: their text is a one-line label, most are pressable, and a tool's text is in its sheet (a follow-up can make the Sheet's responses and code blocks selectable through the same element). *Alternatives:* step 1 alone first (under a week, but steps 2 and 3 rebuild part of it); steps 1 and 2; any of the excluded surfaces added (each a task in group 3 or 4). Changes: decision 1's reaches and task groups 4 and 5.
2. **What a copy gives** (decision 6). **Answered (2026-12-14):** the shown text, laid out like a browser's plain-text copy, as recommended; no Copy as Markdown. *As asked, recommended:* the shown text, structured as a browser's plain-text copy (Zed's `Copy` gives the shown text too). *Alternatives:* Zed's pair, adding a Copy as Markdown action that gives the selected source rebalanced (needs a per-text source map from `markdown.rs`, about three more days); the Markdown source of the whole parts touched; the source for whole parts and the shown text otherwise. Changes: `leaf_copy_text`, the copy scenarios.
3. **Gestures** (decision 10). **Answered (2026-12-14):** Zed's set without triple-click: drag, double-click a word, shift-click extends, a press elsewhere clears, a plain press on a link starts a selection and ctrl-click opens it. No `--triple-click` debug step. *As asked, recommended:* drag, double-click a word, triple-click a line between hard breaks (Zed's), shift-click to extend, a press elsewhere clears, a plain press on a link selects. *Alternatives:* no triple-click (no `--triple-click` hook); a press elsewhere keeps the selection until another starts. Changes: `Granularity`, the pointer hook task.
4. **Keys, focus, and one selection** (decision 7). **Answered (2026-12-14):** as recommended: focus stays in the prompt; `ctrl-c`, `ctrl-shift-c`, and `ctrl-insert` copy the conversation's selection when the prompt has none; one selection per zone. *As asked, recommended:* focus stays in the prompt; `ctrl-c`, `ctrl-shift-c`, and `ctrl-insert` copy the conversation's selection when the prompt has none, through `Copy`; one selection per zone. *Alternatives:* `ctrl-shift-c` only; a conversation focus stop; two independent selections. Changes: the `TextArea` option, `PromptInput`'s event, the key scenarios.
5. **The clipboard settings** (decision 11). **Answered (2026-12-14):** neither. A conversation selection never writes the primary selection, and `copy_on_select` doesn't apply; only the copy keys and actions copy. *As asked, recommended:* the primary selection on release, and the clipboard too with `copy_on_select`, as in terminals. *Alternative:* neither. Changes: one requirement and its view tests.
6. **G31, the selection's colour.** **Answered (2026-12-14): G31 approved,** the foreground at 28%, as the prompt's `TextArea` draws. *As asked, recommended:* the foreground at 28%, as the prompt draws. *Alternatives:* `primary` with `primary-foreground` text; the terminal's selection colour; `accent` at 40%. Changes: one token read in `SelectableText` (the `primary` alternative also sets the selected runs' colour).
7. **A selection while the conversation changes** (decision 8). **Answered (2026-12-14):** as recommended: kept and clamped as content changes; dropped when its entry leaves or a different conversation or subagent is shown. *As asked, recommended:* kept and clamped; dropped when its entry leaves. *Alternative:* cleared when a touched entry changes.
8. **Scrolling during a drag** (decision 9). **Answered (2026-12-14):** as recommended: edge scrolling keeps going while the pointer rests past the edge, and the conversation never jumps to its end during a drag. *As asked, recommended:* edge scrolling that goes on while the pointer rests past the edge (a browser's), and no following while the drag is held. *Alternatives:* Zed's, scrolling only as the pointer moves; no edge scrolling.

## Chosen in implementation

- **After a drag (the user's decision, 2026-12-15):** when a drag ends, the conversation stays where it is, even if messages arrived during the drag; it follows its end again only once the person scrolls back to it, and the scroll-to-bottom button shows meanwhile. This is `hold_follow`'s behaviour as built; the spec's "follow as before" now says so.

Small choices the decisions above left open, made while implementing groups 1 to 3:

- The app reuses `brindle_ui::Granularity` rather than an enum of its own: `model/selection.rs` re-exports it.
- Text hit names come from a separate `Response::text_targets` (`text:N.P.K`), not a new `ResponseTarget` variant, so the existing targets keep their meaning.
- A `CodeBlock` drawn by its lines (a tool's output) isn't selectable; only `CodeBlock::code_text`, a Markdown block's code as one text, is.
- The selection's quads follow the text's alignment (a right-aligned table cell's quads start where its glyphs do).
- `MessageScroller::hold_follow(true)` pins the scroller where it is, counts as away from the end and hides the scroll-to-bottom button until released.
- `PromptInput` emits `PromptInputEvent::Selected` from an observer of its text area, when its selection becomes non-empty.
- A numbered task item's copy reads `3. [x] text`, its number then its marker.
- `edge_speed` starts within `EDGE_BAND` (8 pixels) of the scroller's edge and steps a quarter of the distance past the band's inner edge, at least a pixel and at most `EDGE_MAX_STEP` (48 pixels), a step (group 4 uses it).
- A drag after a double click keeps the pressed word whole (`Dragging.word`), so dragging back across it never cuts it.
- `copy_text` joins parts with a blank line, and with one line break when the next part continues the same table or list.
- The `Agent` entity's selection methods don't notify the entity; `AgentView` notifies itself when the model reports a change, so a drag doesn't sync the agent's observers on each move.
- A drag hit-tests only the anchor entry's drawn texts (`SelectionFrame::hit` with a filter), and the model clamps the head to the reach.
- A pointer move with no button held while the model drags (the up was lost, such as outside the window) releases the drag.
- `ctrl-c` is the last of the three `Copy` bindings in the `AgentZone` context, so the palette shows it as Copy's key.
- The dump's `from` and `to` are in reading order, not the anchor and head.
- A link's tooltip in a selectable response goes through the view, reusing `citation_hover` (made generic over its key) and `HoverCardState`.
- `tests/architecture.rs`' `SEMANTICS_COMPOSED` no longer lists `response.rs`, which holds no interactive child once its links are drawn by `SelectableText`.
- The main list's selection is cleared in `Children::show` when another conversation shows; a subagent's list keeps none across a switch.
- The Clipboard section's Copy on select switch gains a hint, "In terminals. An agent's conversation copies only on Copy.", since nothing there said so.

Made while implementing group 4:

- "The entry's end (or start) is in view" is read from the frame: `SelectionFrame` keeps each text's whole bounds beside its clipped ones, and `shows_start` and `shows_end` say whether the end of the drag's reach (`ChatSelection::reach_ends`, through `ChatModel::selection_reach`) was drawn uncut. The step itself is pure, `text_selection::edge_scroll` (`edge_speed` filtered by those two), taken every `EDGE_STEP` (16 ms) by a task on gpui's executor; the task stops itself when the step is `None`, so a pointer resting in view, a release, or the reach's end ends it.
- The edge scroll reads the view from a new `MessageScroller::viewport()`, where the last frame drew it.
- `AgentView::follow_drag` keeps each scroller's `hold_follow` equal to whether its list's drag is held, after a press, a release, a clear and each `sync`, so a drag whose entry leaves the list (a trim, a rewind) lets the scroller follow again.
- A message that arrived during a held drag leaves the view where it is after the release (the scroll button shows), as `hold_follow`'s release rule from group 2 says: it follows its end again once a frame shows the end.
- The scroll button occludes what it is drawn over: gpui's hitboxes don't block each other by default, so a press on it also started a selection in the text under it, which now holds the scroller and kept it from going back to the end (found by `zone_view`'s `a_named_press_on_scroll_to_bottom…`). The zone's root also ends a drag on a left button's release, for a press and release inside one frame, before the drag's window listeners are drawn.
- After the architecture review (task 5.1, `types R12`: an abstraction "MUST exist for a meaning the code has today"): `Reach` is gone, since with step 2 shipped only `Reach::Entry` was ever made; a drag always clamps to its anchor's entry, and the follow-up `agents-chat-selection-across-messages` brings a reach back when a second one exists. `text_selection::TextPoint` and `ordered`, which nothing used, are gone too. The review also found that a link's tooltip showed only in the main conversation (group 3 kept the zone's one tooltip to it, keyed by entry and part alone): its key now names the list too, so a subagent's conversation's links show theirs, as the `links` spec asks of "a link in an agent message or thought". A `Response` drawn outside the conversation (the Sheet, a tool's details, a question card) has no owner for the tooltip and shows none (decision 3).
- `agent-select-copy`'s waits match the input line's last line (`… " cursor=`), since `--dump-when` turns a `\n` in its text into a line break that the dump's escaped line never holds.

## Risks / Trade-offs

- [`TextLayout` reads panic outside their frame] → only `SelectableText`'s paint and the frame's record read them, and the frame is cleared at the start of each render (decision 4); a `TestAppContext` test drags across a frame where a text left the list.
- [A drag re-renders the whole window on every move (gpui caches no view)] → a move that doesn't change the head notifies nothing (`drag_to` reports whether it changed), as the terminal's drag; `SelectableText` computes quads only for the texts a selection covers.
- [The dump's `N.P.K` and the model's `(part, text)` differ for a continued table] → one mapping through `PartPlace::texts`, unit-tested with the dump's numbering.
- [A selection over a very long message builds a large string on the UI thread] → `copy_text` runs only on `Copy` and for the dump, never in render or on a release; its cost is the selected text's length, bounded by one entry.
- [`TextArea` passing a copy key on changes what `ctrl-c` does in the prompt with nothing selected] → only `PromptInput` sets the option, and without a conversation selection `Copy` does nothing, so the visible behaviour is the same.
- [Windows shows a new pointer only at the next `WM_SETCURSOR`] → the I-beam is a hover pointer, set before a press; the manual check on Windows covers it, run by the brindle-windows session.
- [Streaming re-renders the last part's texts every chunk] → points clamp (decision 8); a view test streams into a selected message.

## Migration Plan

1. The user answered the open questions on 2026-12-14; the answers are recorded above, and the spec deltas and tasks follow them.
2. Task groups 1 and 2 (pure code, then components) land with group 3 (step 1); group 4 (step 2, with edge scrolling) lands as a PR of its own, each green on its own. Step 3 waits for `agents-chat-selection-across-messages`.
3. Nothing is persisted, so a rollback is a revert of the PR.
