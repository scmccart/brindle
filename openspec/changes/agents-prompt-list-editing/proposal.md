# Proposal

**Depends on:** nothing unbuilt. It builds on the prompt input of `agents-ui-ai-elements` and the suggestion lists of `agents-commands` and `agents-file-mentions`, as they are on main. It is written in the words of `agents-session-wording`, which should land first.
**Next:** nothing depends on it.

**Status: proposal, design, specs and tasks written; D4.1 to D4.4 confirmed and G33 approved by the user on 2026-12-18.** Decisions D4.1 to D4.4 of the feedback batch are the design: **enter continues a list** (enter on a non-empty item inserts the next marker, on an empty item ends the list, anywhere else sends), and **ctrl-enter always sends**; tab and shift-tab indent and outdent list lines without trapping focus; the markers `-`, `*`, `+`, `1.`, `1)` and task boxes, renumbered after each list edit; the prompt input only, with the keys left alone while an input method composes or a suggestion list shows. The alternative the research preferred (list keys on shift-enter, enter always sends) is recorded in the design. List authoring has no counterpart in shadcn/ui, so it is a gap, G33, which the user approved on 2026-12-18 (design, "Design system").

## Why

A prompt often holds a list: steps for the agent to follow, files to look at, a checklist. Writing one in the prompt input today means typing every marker and number by hand, and enter, the key that ends a line everywhere else a list is written, sends the half-written prompt. Markdown editors (GitHub's comment box, VS Code, Obsidian) continue a list on enter, end it on an empty item, and indent with tab; a person writing a list in Brindle expects the same.

## What Changes

- In an agent zone's prompt input, enter on a list item that holds text inserts a line break and the next item's marker: the same bullet, the next number, an unchecked task box. Text after the cursor moves to the new item.
- Enter on a list item with no text removes its marker, ending the list; the line stays, empty.
- Enter on any other line sends the prompt, as today. **Ctrl-enter always sends**, whatever line the cursor is on. Shift-enter always inserts a plain line break, as today.
- Tab on a list item nests it under the item above; shift-tab on a nested item outdents it. Tab on a line that isn't a list item, and shift-tab on a list item that isn't nested, move focus as today, so the input never traps focus.
- After each of these edits, each ordered list it touched is renumbered from its first item's number.
- Recognised markers: `-`, `*`, `+`, `1.`, `1)`, and task items `- [ ]` and `- [x]`. Lines inside a fenced code block are never list items.
- While an input method composes, or a `/` or `@` suggestion list shows, enter, tab and shift-tab do what they do today. Pasted text is never changed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: "The prompt input" (enter sends unless the cursor is on a list item, ctrl-enter always sends; its sentence on enter before the session is set up moves, unchanged, to a requirement of its own to keep the description within the length check), and new requirements for continuing and ending a list, indenting list items, numbering, and the keys the list editing leaves alone.
- `ui-components`: new requirements: ctrl-enter submits a prompt input, and an owner can take enter, tab and shift-tab on the current line as one edit.

## Impact

- `brindle`: a new pure module `src/agent/model/prompt_list.rs` (joining `PURE_MODULES` and the pure-modules table in `docs/architecture/functional-core-imperative-shell.md`); the agent view gives the prompt input its line-edit callback.
- `brindle-ui`: `ui/src/components/prompt_input.rs` (the owner's line-edit callback and its key handlers), `ui/src/actions.rs` (the bindings in the prompt input's text area, and ctrl-enter), with tests.
- Docs: README's agent-zone keys table, `docs/code-map.md`, `docs/manual-checks/agents-prompts.md` (real keys and IME), `ui/README.md` (the gap, once approved).
