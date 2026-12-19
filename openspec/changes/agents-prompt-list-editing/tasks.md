# Tasks

Before starting:
- G33 (list authoring on Prompt Input) was approved by the user on 2026-12-18, with D4.1 (enter continues a list; ctrl-enter always sends) as written. Re-check that G33 is still free in `ui/README.md` and the open changes' designs.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. The list rules (pure, `src/agent/model/prompt_list.rs`)

- [x] 1.1 Add the module with `ListItem`, `Marker::{Bullet, Ordered}`, `Bullet::{Dash, Star, Plus}`, `Delimiter::{Dot, Paren}`, `Task::{Open, Done}` and `parse_item` (design decision 3), and add it to `PURE_MODULES` in `tests/architecture.rs` and to the pure-modules table in `docs/architecture/functional-core-imperative-shell.md` in the same commit. Verify with unit tests: every marker kind; `[ ]`, `[x]` and `[X]`; `- ` alone as an empty item; ten digits, a leading tab and `-x` as no item; and `cargo test -p brindle --test architecture` passing.
- [x] 1.2 Add `ListEdit`, `on_enter` and the fenced-code-block scan (decisions 1, 3 and 4). Verify with unit tests: continuing each marker kind; splitting an item at the cursor; a done task continued open; an empty item ended at the top and at a nested level; a non-list line and a line inside a fenced block `None`; a selection deleted first, as one edit; byte offsets right around a multi-byte character.
- [x] 1.3 Add `renumber` (decision 5) and use it from `on_enter`. Verify with unit tests: an inserted item renumbering the items after it; a list starting at 3; a nested list and lazy lines inside an ordered list not breaking its count; a blank line ending the list; `)` and `.` lists kept apart.
- [x] 1.4 Add `on_indent` and `on_outdent` (decision 2). Verify with unit tests: a bullet nested by two; an ordered item nested by its content offset (`1. ` three, `10. ` four), starting a nested list at 1 and renumbering the outer list; a list's first item `Some` with no change; several selected items nested at once; outdent back to the parent's indentation with both lists renumbered; outdent of a top-level item `None`; tab on a non-list line `None`.

## 2. The prompt input's hook (`brindle-ui`)

- [x] 2.1 Add `LineKey::{Enter, Indent, Outdent}`, `LineEdit` and `PromptInput::set_line_edit` to `ui/src/components/prompt_input.rs` (Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input), with the three handlers of decision 6 (propagate while composing or with no callback; apply `Some` as one `EditState::replace` and a cursor move; propagate on `None`), and mark the hook `//! Brindle addition (G33): …` in the module doc. Verify with component tests in a GPUI test window (`simulate_keystrokes`): an edit applied as one replacement with the cursor where it says; `None` letting enter submit and tab move focus; enter while composing reaching the input method, not the callback; no callback, no change.
- [x] 2.2 Bind enter, tab and shift-tab to the new actions in `PromptInput > TextArea`, after the text area's keys and before the `PromptSuggesting > TextArea` ones, and ctrl-enter to `TextAreaEnter` in `TextArea` and `PromptSubmit` in `PromptInput`, in `ui/src/actions.rs`. Verify with the bindings' unit tests (each key's order of actions, as `names("enter", true)` checks today) and component tests: enter and tab while suggestions show go to the list; ctrl-enter submits, with suggestions showing and with an owner that takes enter; ctrl-enter while composing doesn't submit.
- [x] 2.3 List G33 in `ui/README.md`'s gaps (with the user's approval and date) and the hook in "Brindle additions". Verify `cargo test -p brindle --test architecture` (`brindle_additions_are_listed`, `ui_components_name_their_counterpart`) passes.

## 3. The agent zone (shell, `src/agent/view.rs`)

- [x] 3.1 Give the agent zone's prompt input its line-edit callback, mapping `LineKey` to `on_enter`, `on_indent` and `on_outdent` and `ListEdit` to `LineEdit`. Verify with view tests in `src/agent/view/tests.rs`: `- a` then enter gives `- a\n- `; enter again gives `- a\n`; enter again sends; `1. a`, `2. b` with an item inserted after `a` renumbers; ctrl-enter on a list item sends the text as it is.
- [x] 3.2 Check focus never traps (decision 2). Verify with view tests: tab on `- b` under `- a` nests it and keeps focus; tab on a line that isn't an item moves to the next stop (the predicted prompt's button when it shows); shift-tab on a top-level item moves to the previous stop; a `/` command list showing takes enter and tab.

## 4. Docs and manual checks

- [x] 4.1 Update README's agent-zone keys table (enter on a list item continues it, ctrl-enter sends, tab and shift-tab on list items), and `docs/code-map.md` (the `prompt_list` module and the prompt input's hook). Verify by reading both against the built behaviour.
- [x] 4.2 Add to `docs/manual-checks/agents-prompts.md`: with real keys, a numbered list written, nested and renumbered; with IBus, `é` composed in a list item and committed by enter without a new marker; with Orca, tab and shift-tab leaving the input from a list line. Verify by reading the steps against the built zone.

## 5. Integration

- [x] 5.1 Run `cargo test --workspace`, `cargo test -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify all pass.

## 6. Review follow-ups (review of 2026-12-19 and the user's decisions)

- [x] 6.1 Tab moves an item's nested lines with it (decision 2; the user's decision): `on_indent` moves the deeper-indented lines after the item (to a line at its depth or shallower, a blank line or a fence) by the same width, and an item already moved with one above it in the selection doesn't nest again; shift-tab leaves its children where they are. Verify with unit tests (bullets, numbered children keeping their own count from 1, lazy lines, a blank line and a fence ending them, a selected item with its children, the cursor on a moved plain line, shift-tab leaving children), a view test, and the design, the spec scenarios "Nesting an item with its children" and "Outdenting leaves the children".
- [x] 6.2 Shift-tab numbers the items it leaves behind from 1 (decision 5, "A nested numbered list SHALL start at 1"). Verify with unit tests at the start, the middle and the end of a nested list, and the scenario "The items left behind by an outdent".
- [x] 6.3 Enter on item 999999999 inserts a plain line break and never sends. Verify with a unit test and a view test, and the scenario "Past the largest number".
- [x] 6.4 Enter with the cursor in a marker or its indentation inserts a blank line above (the user's decision): keep the behaviour, and add the requirement "Enter inside a list item's marker" with a view test.
- [x] 6.5 A read-only (disabled) prompt input passes the keys on (the user's decision, implied by no keyboard trap): add the ui-components scenario "A read-only input" (tested by `a_disabled_input_never_holds_tab`).
- [x] 6.6 Reword the scenario "A suggestion list" to one that can happen (`/mo` alone) and add view tests: tab on the command list (3.2), ctrl-enter with the command list showing closing it, and the input empty after a ctrl-enter send.
- A multi-line selection collapsing to its end after tab or shift-tab is accepted as built; nothing is recorded (the user, 2026-12-19).

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-zones and ui-components deltas into the main specs.
