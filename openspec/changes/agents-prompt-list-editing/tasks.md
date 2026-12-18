# Tasks

Before starting:
- G33 (list authoring on Prompt Input, design "Design system") must be approved by the user, with D4.1 (enter continues a list; ctrl-enter always sends) as written or changed to the shift-enter alternative. If the user picks shift-enter, decision 1, the agent-zones delta and tasks 1.2, 3.1 and 3.2 change before anything is built. Re-check that G33 is still free in `ui/README.md` and the open changes' designs.
- `agents-session-wording` is meant to land first: the delta says "the chat". If it hasn't landed, re-copy "The prompt input" from `openspec/specs/agent-zones/spec.md` at archive time and keep this change's edits only.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. The list rules (pure, `src/agent/model/prompt_list.rs`)

- [ ] 1.1 Add the module with `ListItem`, `Marker::{Bullet, Ordered}`, `Bullet::{Dash, Star, Plus}`, `Delimiter::{Dot, Paren}`, `Task::{Open, Done}` and `parse_item` (design decision 3), and add it to `PURE_MODULES` in `tests/architecture.rs` and to the pure-modules table in `docs/architecture/functional-core-imperative-shell.md` in the same commit. Verify with unit tests: every marker kind; `[ ]`, `[x]` and `[X]`; `- ` alone as an empty item; ten digits, a leading tab and `-x` as no item; and `cargo test -p brindle --test architecture` passing.
- [ ] 1.2 Add `ListEdit`, `on_enter` and the fenced-code-block scan (decisions 1, 3 and 4). Verify with unit tests: continuing each marker kind; splitting an item at the cursor; a done task continued open; an empty item ended at the top and at a nested level; a non-list line and a line inside a fenced block `None`; a selection deleted first, as one edit; byte offsets right around a multi-byte character.
- [ ] 1.3 Add `renumber` (decision 5) and use it from `on_enter`. Verify with unit tests: an inserted item renumbering the items after it; a list starting at 3; a nested list and lazy lines inside an ordered list not breaking its count; a blank line ending the list; `)` and `.` lists kept apart.
- [ ] 1.4 Add `on_indent` and `on_outdent` (decision 2). Verify with unit tests: a bullet nested by two; an ordered item nested by its content offset (`1. ` three, `10. ` four), starting a nested list at 1 and renumbering the outer list; a list's first item `Some` with no change; several selected items nested at once; outdent back to the parent's indentation with both lists renumbered; outdent of a top-level item `None`; tab on a non-list line `None`.

## 2. The prompt input's hook (`brindle-ui`)

- [ ] 2.1 Add `LineKey::{Enter, Indent, Outdent}`, `LineEdit` and `PromptInput::set_line_edit` to `ui/src/components/prompt_input.rs` (Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input), with the three handlers of decision 6 (propagate while composing or with no callback; apply `Some` as one `EditState::replace` and a cursor move; propagate on `None`), and mark the hook `//! Brindle addition (G33): …` in the module doc. Verify with component tests in a GPUI test window (`simulate_keystrokes`): an edit applied as one replacement with the cursor where it says; `None` letting enter submit and tab move focus; enter while composing reaching the input method, not the callback; no callback, no change.
- [ ] 2.2 Bind enter, tab and shift-tab to the new actions in `PromptInput > TextArea`, after the text area's keys and before the `PromptSuggesting > TextArea` ones, and ctrl-enter to `TextAreaEnter` in `TextArea` and `PromptSubmit` in `PromptInput`, in `ui/src/actions.rs`. Verify with the bindings' unit tests (each key's order of actions, as `names("enter", true)` checks today) and component tests: enter and tab while suggestions show go to the list; ctrl-enter submits, with suggestions showing and with an owner that takes enter; ctrl-enter while composing doesn't submit.
- [ ] 2.3 List G33 in `ui/README.md`'s gaps (with the user's approval and date) and the hook in "Brindle additions". Verify `cargo test -p brindle --test architecture` (`brindle_additions_are_listed`, `ui_components_name_their_counterpart`) passes.

## 3. The agent zone (shell, `src/agent/view.rs`)

- [ ] 3.1 Give the agent zone's prompt input its line-edit callback, mapping `LineKey` to `on_enter`, `on_indent` and `on_outdent` and `ListEdit` to `LineEdit`. Verify with view tests in `src/agent/view/tests.rs`: `- a` then enter gives `- a\n- `; enter again gives `- a\n`; enter again sends; `1. a`, `2. b` with an item inserted after `a` renumbers; ctrl-enter on a list item sends the text as it is.
- [ ] 3.2 Check focus never traps (decision 2). Verify with view tests: tab on `- b` under `- a` nests it and keeps focus; tab on a line that isn't an item moves to the next stop (the predicted prompt's button when it shows); shift-tab on a top-level item moves to the previous stop; a `/` command list showing takes enter and tab.

## 4. Docs and manual checks

- [ ] 4.1 Update README's agent-zone keys table (enter on a list item continues it, ctrl-enter sends, tab and shift-tab on list items), and `docs/code-map.md` (the `prompt_list` module and the prompt input's hook). Verify by reading both against the built behaviour.
- [ ] 4.2 Add to `docs/manual-checks/agents-prompts.md`: with real keys, a numbered list written, nested and renumbered; with IBus, `é` composed in a list item and committed by enter without a new marker; with Orca, tab and shift-tab leaving the input from a list line. Verify by reading the steps against the built zone.

## 5. Integration

- [ ] 5.1 Run `cargo test --workspace`, `cargo test -p brindle --test architecture` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify all pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-zones and ui-components deltas into the main specs.
