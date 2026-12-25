# Proposal

**Depends on:** `agents-breadcrumb-menus` and `agents-git-status`, both archived.
**Next:** `agents-status-line-layout` (proposal only) would make this line's parts and their order a choice.

## Why

The dock's line puts the git badges at its far right, after the conversation and tasks items, so on a wide zone they sit a long way from the directory they describe. The user chose to move them to just after the directory, inside the breadcrumb's first segment (approved with the mockup, 2026-12-25):

```
Now
~/src/brindle  ›  Main conversation ⌄  ›  1 task ⌄              (main) (wt paste) (↑2) (+19 −4) (●3)

New
~/src/brindle (main) (wt paste) (↑2) (+19 −4) (●3)  ›  Main conversation ⌄  ›  1 task ⌄

In a narrow zone
…/brindle (main)  ›  Main conversation ⌄  ›  1 ⌄
```

## What Changes

- **The git badges follow the directory,** inside the line's first segment, before the first separator. Their look, presses, tooltips, hover card, states (not a repository, loading, an error, a muted text) and accessible name are as they were; only the place changes.
- **The order of giving up room is the same:** changed files, lines, ahead and behind, worktree, repository name, then the short directory, short tasks, the branch's cut, the conversation's label cut, and the directory gone. The two menus never go.
- **With the directory gone,** what is left of the badges stays first in the line, before the separator. With neither, the line starts with the conversation, and no separator comes before it.
- **The right end of the line is empty.** Nothing else draws there, so nothing else moves.
- **Keyboard and screen reader follow the new order:** the git badges, the conversation button, then the tasks button. This changes a requirement (the git row was the last stop).
- **The line's parts and their order are data** in the pure model, not spread through the view (`LinePart`, `line_segments`, `line_stops`).
- **Two small things in `brindle-ui` make it possible:** a `Breadcrumb` item can hold an element after its text (`Breadcrumb::after`, and `BreadcrumbItem::Slot` for an item that holds nothing else), and a hover card can open from its trigger's start (`HoverCard::align`, Radix's own prop), since a card whose end is the trigger's end would now run off the zone's left edge.

Out of scope: choosing the line's layout (`agents-status-line-layout`), and any change to what the badges say or when git is read.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: where the git row is, the keyboard order of the line's stops, and what a narrow zone keeps first.

## Impact

- **Crates:** `brindle` (`src/agent/model/background.rs`, `git.rs`, `src/agent/view.rs`), `brindle-ui` (`breadcrumb.rs`, `hover_card.rs`, gallery pages).
- **No** wire, config, state or checkpoint change; no new dependency.
- **Docs:** README, `docs/code-map.md`, `docs/reference/debug-hooks.md` (the focus stop's order; element and hit names are kept), `ui/README.md`.
