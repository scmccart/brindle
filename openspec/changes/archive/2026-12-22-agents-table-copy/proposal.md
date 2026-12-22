## Why

Agents answer with tables that belong in an issue, a document, or a page. Selecting one in the conversation gives text without its structure, so the user has to copy the whole message and cut the table out, or rebuild it.

## What Changes

- Every table in an agent message or thought gets a header with two buttons, "Copy Markdown" and "Copy HTML", always shown.
- "Copy Markdown" copies the table as the agent wrote its cells; "Copy HTML" copies plain HTML with no styling. Both copy the whole table, however long.
- Both go on the clipboard as plain text, on Linux and Windows alike.
- Two command-palette commands do the same from the keyboard for the last table: "Copy Last Table as Markdown" and "Copy Last Table as HTML", with no default keys.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones` (`openspec/specs/agent-zones/spec.md`): copying a table, what its HTML holds, and copying the last one from the keyboard.
- `ui-components` (`openspec/specs/ui-components/spec.md`): a response's table copy buttons.
- `command-line` (`openspec/specs/command-line/spec.md`): the two pointer targets, `copy-table-md:N.P.K` and `copy-table-html:N.P.K`.

## Impact

- `ui/src/components/response.rs`, its gallery page, and `ui/README.md`.
- `src/agent/markdown.rs` (`Part.tables`, `table_at`) and a new pure module `src/agent/table_copy.rs`; `src/agent/model/list/`, `src/agent/view.rs`, `src/actions.rs`, and `src/pointer_hook.rs`.
- `README.md`, `docs/code-map.md`, and `docs/reference/debug-hooks.md` (two pointer targets).
- No wire, config, or state-file change, and no new dependency.
