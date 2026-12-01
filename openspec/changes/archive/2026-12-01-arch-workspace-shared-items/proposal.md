# Proposal

**Depends on:** nothing. `arch-module-order` lists the four pairs below as exceptions until this change lands.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records four of the nine upward references the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): modules the workspace owns reach back into it for ids and small helpers.

## Why

`Workspace` owns the tabs, their zone views and, through them, the terminal views and agent zones. Four of the modules under it name it back:

| Item | Defined in | Named by |
| --- | --- | --- |
| `TabId` | `workspace/tabs.rs` | `zone_view.rs` (`zone_facts`), `agent/conversations.rs` |
| `TabTarget` | `workspace/tabs.rs` | `actions.rs` (an action's payload) |
| `shortcut(action, focus, window)` | `workspace.rs` | `zone_view.rs`, `find_bar.rs` |
| `program_title`, `terminal_automatic_title` | `workspace.rs` | `zone_view.rs` |
| `tab_bar_height()` | `workspace.rs` | `zone_view.rs` (a zone's content height) |
| `mark::{Mark, mark}` | `workspace/mark.rs` | `zone_view.rs` |

None of these is the window. They are ids, a key-text lookup, title rules and a status mark that happen to be filed in the highest module of the app. That makes `workspace.rs` (4,767 lines) the one file every view depends on, and it is why `actions.rs`, a table with no view in it, names the workspace.

## What Changes

Each item moves below every module that uses it:

- **`TabId` and `TabTarget`:** to a module of the window's identities, beside `ZoneId` or in one of its own. `workspace/tabs.rs` keeps the tab strip's model and names the ids from there.
- **`shortcut`:** to `actions.rs`. It answers "which keys run this action here", from an `Action` and a focus handle, and names nothing of the workspace.
- **The title rules:** `program_title` and `terminal_automatic_title` are pure functions of an OSC title, a path style and process facts. They go beside what they read, in `terminal/`.
- **`mark`:** beside the status state it takes (`status::State` and whether an agent works), where the tab strip and the zone header both reach it.
- **`tab_bar_height`:** the zone view is told the strip's height by the workspace that draws the strip, or reads it from a `brindle-ui` token.
- **Docs and the check:** four rows leave the C4 layering table and `arch-module-order`'s exception list; `docs/code-map.md`.

No behaviour, dump or state change is intended. Each moved function keeps its unit tests (`fcis R8`).

Open questions, to answer before a design:
1. **One home for identities.** `TabId`, `ZoneId` (`zone_tree.rs`) and `SessionKey` (`remote/`) are the app's stable identities (`types R3`). Do the tab's ids join `zone_tree.rs`, or does a small module hold the window's ids?
2. **`tab_bar_height` as an argument or a token.** The zone view computes a content height from the window's height less the strip. Passing the height keeps the strip's metrics in one place; a token makes it a theme fact. Which is true of it?
3. **What else in `workspace.rs` is not the window.** These six are the ones other modules name today. A read of the file may find more helpers of the same kind, which this change can move while it is there or leave.
4. **The title rules' other reader.** `workspace.rs` uses them for a tab's face. After the move it names `terminal/` for them, which points down.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: no behaviour changes.

## Impact

- `src/workspace.rs`, `src/workspace/{tabs,mark}.rs`, `src/zone_view.rs`, `src/find_bar.rs`, `src/actions.rs`, `src/agent/conversations.rs`, and the module each item moves to.
- `docs/c4/3-components-app.md` (four red lines and their rows), `docs/code-map.md`.
- `tests/architecture.rs`: the exception list once `arch-module-order` has landed; the pure-module list, which names `src/workspace/tabs.rs` and `src/workspace/mark.rs`.
