# Proposal

**Status: approved by the user on 2026-12-24, with the mockup below.** Follows `agents-breadcrumb-menus` (archived 2026-12-23).

## Why

The breadcrumb's two menus list every subagent and every task the session ever held. A long session fills them with rows that ended long ago, and the few that run or wait are hard to find.

## What Changes

- The conversation menu and the tasks menu hide what has ended, whatever the end (completed, failed, cancelled, disconnected, other).
- Always shown: `Main conversation`; the conversation on screen, though it ended; an ended subagent with a live one anywhere under it (and, for the same reason, one above the conversation on screen), so the indentation still makes sense; and a conversation that waits for approval.
- The last row, after a separator, is `Show N finished`, N the rows it adds. Choosing it by pointer or keyboard expands the list in place and the menu stays open. The row then reads `Hide finished` and folds the list again. With nothing hidden there is no row.
- Every opening starts folded. A tasks heading whose tasks are all hidden is hidden too; with nothing live the tasks menu holds only `Show N finished`, and the conversation menu `Main conversation` and `Show N finished`, with no `Subagents` heading over nothing.
- `brindle-ui`'s menu gains an item that keeps the menu open when chosen (gap G47), as shadcn's `DropdownMenuItem` does when its `onSelect` prevents the default.

```
When it opens                              After "Show 6 finished"
 Main conversation                  ✓       Main conversation                  ✓
 Subagents                                  Subagents
 Explore                      running       Explore                      running
 Runner          Waiting for approval       List files                 completed
 ────────────────────────────────────       Runner          Waiting for approval
 Show 6 finished                            Check links                   failed
                                            …(the others)
                                            ────────────────────────────────────
                                            Hide finished
```

Unchanged: the breadcrumb's items, badges, and counts; Next and Previous Subagent; the palettes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the conversation menu and the tasks menu.
- `ui-components`: a menu item that keeps the menu open.

## Impact

- `ui/`: `MenuItem::keeps_open`, `Menu::replace_entries`, the opener's choice handling in `components/menu.rs`; a gallery check; `ui/README.md` (G47).
- `src/agent/`: `model/background.rs` (the two menus' functions, the toggle's choice), `model/children.rs`, `model/dump.rs`, `view.rs`.
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`; the README only if it describes the menus.
