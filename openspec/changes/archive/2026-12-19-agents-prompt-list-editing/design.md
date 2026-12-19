# Design

## Context

See `proposal.md` for why. The prompt input today:

- **The parts.** `brindle_ui::PromptInput` (`ui/src/components/prompt_input.rs`, after AI Elements' prompt input) owns a `TextArea` (`ui/src/text_area.rs`), whose editing core is `EditState` (`ui/src/text_input.rs`: `replace`, `insert`, `select`). The owner reads and sets the text through `PromptInput::{text, set_text, set_text_at}` and reads `TextArea::{selection, composing}`. There is no undo anywhere.
- **The keys** (`ui/src/actions.rs`, `default_bindings`, installed by the app):
  - `TextArea`: shift-enter → `TextAreaNewline` (inserts `\n`); enter → `TextAreaEnter`, which passes the key on unless an input method composes. A typed lone `\n` or `\t` is dropped.
  - `PromptInput`: enter → `PromptSubmit`, escape → `PromptStop`.
  - `PromptSuggesting > TextArea` (a `/` command or `@` mention list showing): up, down, enter, tab and escape go to the list first. They are bound after the text area's keys, so at the same depth they win, and enter goes on to the text area's while an input method composes.
  - `UiFocusScope`: tab → `FocusNext`, shift-tab → `FocusPrev`. The text area binds no tab, so tab in the prompt moves focus, which "The predicted prompt's button is a keyboard stop", "Tab to a question below the view" and `--key tab` rely on.
  - When a handler calls `cx.propagate()`, gpui goes on to the next binding matching the keystroke; the suggestion list's enter already relies on this.
- **No ctrl-enter** is bound in an agent zone (`src/terminal/keys.rs` encodes it for terminals only).
- **The rule for `brindle-ui`:** it knows no Markdown ("Response reads no markup", `ui/README.md`), and the app maps its concepts onto components (`ports R2`). So the list rules live in the app, and the component offers a hook.

## Goals / Non-Goals

**Goals:**

- Writing a Markdown list in the prompt the way a Markdown editor does, with the person always able to send (ctrl-enter) and to leave the input by keyboard (WCAG 2.1.2, no keyboard trap).
- Every rule in one pure, line-based module with unit tests; the component only routes keys and applies one edit.

**Non-Goals:**

- Undo (none exists; if it comes, a list edit is one step of it).
- Removing an auto-inserted marker with backspace, as GitHub does.
- Changing pasted text, or text typed into a line by hand: only the three keys edit lists.
- Any text area but the agent zone's prompt input (D4.4).
- A Markdown parser: list items are recognised line by line, as a person reads them.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `ListItem`, `Marker`, `parse_item`, `on_enter`, `on_indent`, `on_outdent`, `renumber`, `ListEdit` | pure (`fcis R1`, `R8`), a whole pure module | `brindle`, `src/agent/model/prompt_list.rs` (new; joins `PURE_MODULES` in `tests/architecture.rs` and the pure-modules table in `docs/architecture/functional-core-imperative-shell.md`) |
| `LineKey`, `LineEdit`, `PromptInput::set_line_edit`, the handlers that call it and apply one edit | component | `brindle-ui`, `ui/src/components/prompt_input.rs` |
| The bindings: enter, tab and shift-tab in `PromptInput > TextArea`; ctrl-enter | component | `ui/src/actions.rs` (`default_bindings`) |
| Giving the prompt input the callback that calls `prompt_list` | shell (entity) | `src/agent/view.rs` (where the prompt input is made) |

No crate reference changes: `brindle-ui` gains a plain-value callback and two types, and the app's pure module names no `brindle-ui` type (the view's closure maps its `ListEdit` onto `LineEdit`). `prompt_list.rs` is in the model band (`ports R15`).

## Decisions

### 1. Enter continues a list; ctrl-enter always sends (D4.1)

With the cursor on a list item (decision 3), and an empty selection:

- **An item with text:** enter inserts `\n`, the item's indentation and the next marker, and moves the text after the cursor into the new item. The next marker is the same bullet; for an ordered item, its number plus one with the same delimiter; for a task item, the same marker with an unchecked box `[ ] `. The list is then renumbered (decision 5). An ordered item numbered 999999999 (the largest an item holds) has no next number: enter still takes the key and inserts a plain `\n`, with no marker and no indentation, so it never sends.
- **The cursor in the marker or the indentation** (before the item's text starts): enter inserts a blank line above the item and moves the item down, with the cursor where it was in the item. It adds no marker and sends nothing, as there is no text before the cursor to continue. Decided by the user 2026-12-19.
- **An item with no text** (its marker alone, or a task's marker and box alone): enter removes the marker and its indentation, leaving the line empty with the cursor on it. That ends the list at any level (D4.1); the list after it, if any, is renumbered.
- **Any other line:** enter goes on to `PromptSubmit`, as today.

With a non-empty selection, the selection is deleted first and the rule applies to the cursor's line then; the edit is still one replacement.

Ctrl-enter is bound to submit in the prompt input (`PromptInput`), and to `TextAreaEnter` in the text area so that it passes on unless an input method composes. It sends whatever line the cursor is on, a suggestion list showing or not (the list closes as after any send). Shift-enter keeps inserting a plain line break, which is how a person adds a line inside an item without a marker.

So sending a prompt whose last line is a list item takes ctrl-enter, or enter twice (the first ends the list, the second sends from the empty line). The README's keys table says ctrl-enter sends.

Considered and not taken (the research's pick): the list rules on shift-enter only, with enter always sending. It never surprises a person sending a prompt that ends in a list, but the user asked for "numbers or bullets with enter" (D4.1). Also not taken: continuing only when the cursor isn't at the text's end, which makes the same key do different things on the same line.

### 2. Tab and shift-tab indent and outdent, never trapping focus (D4.2)

- **Tab on a list item** nests it under the item above it at its level: its indentation becomes that item's content offset (the column its text starts at: two for `- `, three for `1. `, four for `10. `), which is where CommonMark nests a child. With a selection, every list item the selection touches moves, each under the item above it. An item with no item above it at its level (a list's first item) can't nest, and tab on it changes nothing; the key is still taken, so focus doesn't move away from a list line. An ordered item that nests starts a new nested list at 1, or continues the nested list it joins; both lists are renumbered.
- **An item's nested lines move with it on tab** (decided by the user 2026-12-19). They are the lines after the item that are indented deeper than it, up to the first line at its indentation or shallower, a blank line or a fenced block; each moves right by the same number of columns as the item, so its children stay its children and each nested list keeps its own count, starting at 1. Selected items that move with an item above them in the selection nest once, with it, and not again.
- **Shift-tab on a nested item** outdents it to its parent's indentation and marker kind, and renumbers both lists; its nested lines stay where they are, and remain under it. The items that followed it in its old list are now a list nested under it, and start at 1 (decision 5).
- **Tab on a line that isn't a list item, and shift-tab on a top-level list item,** go on to `FocusNext` and `FocusPrev`, as today.

So from any line there is a keyboard way out: shift-tab, at most once per nesting level and then once more, leaves the input; and a line that isn't a list item lets tab leave. This keeps "The predicted prompt's button is a keyboard stop" and "Tab to a question below the view" true whenever the cursor isn't on a list item.

Considered and not taken: a separate key (ctrl-tab) to always move focus, which no Markdown editor uses and which the tab strip already binds.

### 3. What a list item is (D4.3; `types R1`, `R6`)

`parse_item(line) -> Option<ListItem>`, line by line, no parser:

```rust
pub struct ListItem {
    pub indent: usize,        // leading spaces
    pub marker: Marker,
    pub task: Option<Task>,   // a `[ ] ` or `[x] `/`[X] ` box after the marker
    pub content: usize,       // byte offset where the item's text starts
}
pub enum Marker { Bullet(Bullet), Ordered { number: u32, delimiter: Delimiter } }
pub enum Bullet { Dash, Star, Plus }
pub enum Delimiter { Dot, Paren }
pub enum Task { Open, Done }
```

A line is an item when, after leading spaces only (a line with a leading tab isn't one), it holds `-`, `*` or `+`, or one to nine digits and `.` or `)`, then a space or the line's end. A line inside a fenced code block (between two lines starting with three or more backticks or tildes after up to three spaces) is never an item: `on_enter` and the others scan the text's lines up to the cursor to know. `Task` exists only where a box was written; continuing a `Done` item gives `Open` (D4.3).

Closed enums keep out a number on a bullet, a box on nothing, or a "maybe ordered" flag (`types R1`); the text is parsed once into `ListItem` at the edit's entry and the edit works on that (`types R6`).

### 4. One edit, one replacement (D4.4; `fcis R9`)

The pure functions take the whole text and the selection and return what to do as data:

```rust
pub struct ListEdit { pub range: Range<usize>, pub text: String, pub cursor: usize }
pub fn on_enter(text: &str, selection: Range<usize>) -> Option<ListEdit>;
pub fn on_indent(text: &str, selection: Range<usize>) -> Option<ListEdit>;
pub fn on_outdent(text: &str, selection: Range<usize>) -> Option<ListEdit>;
```

`None` means "not mine": the key goes on. One `ListEdit` covers the changed lines and any renumbering as a single replacement, so the text area applies it with one `EditState::replace` and one cursor move, and a later undo would see one step. Byte offsets are on the text area's UTF-8 text (`types R5`: no UTF-16 offset crosses here).

### 5. Numbering (D4.3)

After an enter, tab or shift-tab edit, `renumber` walks each ordered list the edit touched (the contiguous items at one indentation with the same delimiter, children and lazy lines between them allowed, ending at a blank line, a line less indented, or a different marker) and numbers it from its first item's number up by one. A list that starts at 3 keeps starting at 3, except that a nested list starts at 1: an item that tab or shift-tab makes the first of a nested list is numbered 1. Typing or deleting by hand renumbers nothing.

### 6. The component's hook (`ports R2`; `fcis R5`)

`PromptInput::set_line_edit(f: impl Fn(LineKey, &str, Range<usize>) -> Option<LineEdit> + 'static)`, with `LineKey::{Enter, Indent, Outdent}` and `LineEdit { range, text, cursor }` as plain values. The callback is pure: it gets the text and selection and returns a value, and reaches nothing.

`ui/src/actions.rs` binds enter, tab and shift-tab to three new actions in `PromptInput > TextArea`, after the text area's own keys and before the `PromptSuggesting > TextArea` ones, so the suggestion list's keys still win while it shows (D4.4). Each handler:

1. while `composing()`, propagates (enter then reaches `TextAreaEnter`, which hands it to the input method, as today); so does a read-only text area (a disabled input), which the edit would be refused on, so that tab never traps focus there;
2. with no callback set, propagates;
3. calls the callback with the key, the text and the selection; on `Some`, applies the edit as one replacement and moves the cursor; on `None`, propagates, so enter reaches `PromptSubmit`, tab `FocusNext` and shift-tab `FocusPrev`.

A prompt input with no callback behaves exactly as today, so the component's other owners and its gallery are unchanged.

### 7. Where it applies

Only the agent zone's prompt input sets the callback (D4.4). The text area, the settings dialog's inputs and the find bar are untouched. `--send` types through the input handler, where a lone `\n` is dropped, so it never triggers a list edit; `--key enter`, `--key tab` and `--key shift-tab` drive the bindings, and need no new hook.

### 8. Tests (`testing R1`, `R13`, `R16`)

- **Unit tests** in `prompt_list.rs` (`fcis R8`): `parse_item` for every marker, a box `[ ]`, `[x]` and `[X]`, ten digits (not an item), a leading tab (not an item), `-x` (not an item), `- ` alone (an empty item); `on_enter` continuing each marker kind, splitting an item at the cursor, continuing a done task as open, ending an empty item at the top and at a nested level, a non-list line (`None`), a line in a fenced code block (`None`), a selection deleted first, and renumbering the items after an inserted one (`1. a`, `2. b`, enter after `a` gives `1. a`, `2. `, `3. b`); `on_indent` nesting a bullet under the item above by two, an ordered item by its content offset starting a nested list at 1 and renumbering the outer list, the item's nested lines moving with it (children, lazy lines, stopping at a blank line, a fence or a line at its depth) and a selected item and its children nesting once, a list's first item (`Some` with no change), several selected items, a non-list line (`None`); `on_outdent` back to the parent's indentation and both lists renumbered, the items left behind starting at 1, its nested lines staying, a top-level item (`None`); `on_enter` on item 999999999 (a plain line break, not `None`).
- **Component tests** in `ui/src/components/prompt_input.rs` (a GPUI test window with `simulate_keystrokes`, as `text_area.rs`'s tests do): an owner's edit applied as one replacement with the cursor where it says; `None` letting enter submit and tab move focus; enter while composing reaching the input method and not the callback; enter and tab while suggestions show going to the list; ctrl-enter submitting; no callback, no change.
- **View tests** in `src/agent/view/tests.rs`: in an agent zone, `- a` then enter gives `- a\n- `; enter again gives `- a\n`; enter again sends; ctrl-enter on a list item sends the text as it is; tab on `- b` under `- a` nests it, and tab on `2. b` takes its nested list along; tab on a line that isn't an item moves focus to the next stop; shift-tab on a top-level item moves focus to the previous stop; enter in a marker inserts a blank line above; enter on item 999999999 sends nothing; with a `/` command list showing, enter and tab are the list's, and ctrl-enter sends and closes the list.
- **Manual check** (`docs/manual-checks/agents-prompts.md`): with real keys, a numbered list written, nested and renumbered; with IBus, composing `é` in a list item and pressing enter to commit the composition without continuing the list; tab and shift-tab leaving the input from a list line with Orca reading where focus goes.
- No e2e case: the behaviour is the input's and the zone's, which the GPUI test window shows (`testing R13`).

### 9. The specs

`agent-zones`' "The prompt input" is modified, and its last sentence (enter before the session is set up) becomes a requirement of its own with the same words, because the modified description would pass the 500-character check otherwise; its scenarios all stay with it. `ui-components`' "Prompt input" is left as it is (its description is already past the check): ctrl-enter and the owner's line edit are new requirements beside it, and the second names the exception to its "enter SHALL ask the owner to submit".

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The prompt input and its text area | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input, and Textarea, https://ui.shadcn.com/docs/components/textarea | none in what is drawn |
| List authoring in the prompt (enter, tab and shift-tab on list items, numbering) and ctrl-enter to send | no counterpart: the reference's prompt input is a plain `textarea` with no list editing, and AI Elements has none | **gap G33, approved by the user 2026-12-18** (behaviour only, nothing drawn): the rules of decisions 1 to 5, through an owner's line-edit hook on Prompt Input. The hook is a Brindle addition to Prompt Input, named in its module doc and listed in `ui/README.md` once approved (`design R8`) |

## Risks / Trade-offs

- [A person who writes a list and presses enter to send gets a new marker instead] → ctrl-enter always sends; enter twice sends from an empty line; the README's keys table says so. The alternative (shift-enter for lists) is recorded in decision 1 if the user prefers it.
- [Tab on a list line no longer moves focus] → shift-tab always gets out (decision 2), and a non-list line lets tab out; the specs that rely on tab leaving the prompt hold whenever the cursor isn't on a list item.
- [A line that looks like an item but isn't meant as one (`1) I think…`)] → enter on it inserts `2) `; enter again removes it. Only the cursor's line is ever read as an item, and nothing happens while typing.
- [The scan for fenced code blocks reads every line up to the cursor on each key] → a prompt is at most a few hundred kilobytes and the scan is linear, once per key press, on the UI thread like any edit; no render or prepaint work is added (`process R14`).
- [An input method that uses enter or tab while composing] → every list key passes on while `composing()` (decision 6).

## Migration Plan

Nothing to migrate: no wire, state file or config changes. A keymap that binds ctrl-enter elsewhere in an agent zone would shadow it; none does by default.

## Open Questions

None. G33 (list authoring as a Brindle behaviour on Prompt Input) was approved by the user on 2026-12-18 with D4.1 to D4.4 as written.
