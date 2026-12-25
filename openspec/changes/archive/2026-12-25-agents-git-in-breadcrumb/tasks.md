# Tasks

## 1. Pure model (with its unit tests first)

- [x] 1.1 `model/background.rs`: `LinePart`, `line_segments`, and `line_stops`; unit tests for the order, for the first segment present with a directory alone, badges alone, both, or neither, and for the stops with and without a menu, tasks, and git.
- [x] 1.2 `model/git.rs`: `fit_line` counts the first segment (directory or kept badges), the join between segments, and the directory-to-badges gap only while both show; `git_room` follows. Unit tests: every step in the old order, the narrow cases of the mockup, the directory gone with the badges kept, neither, and no git row. The existing `fit_line` tests move to the new sums.

## 2. `brindle-ui`

- [x] 2.1 `HoverCard::align(HoverAlign::{Start, End})` (Radix's `align`), default `End`; a component test of the card's left and right edges against the trigger's, and a gallery check.
- [x] 2.2 `Breadcrumb::after(item, element)` and `BreadcrumbItem::Slot`; a component test (after the text, before the separator, an item with only a slot, no gap before it), a gallery check, and `ui/README.md` (G26's widening, "Brindle additions").

## 3. The view

- [x] 3.1 `AgentView::line` builds the items from `line_segments`, with the git row after the first item (`Breadcrumb::after`, `Slot` while the directory is gone); `measure_line` gives `LineWidths` for the new sums; `line_stops` follows `model::line_stops`. The row's element names (`agent-git`, `agent-git-card`, `agent-trail`) and hit names are kept.
- [x] 3.2 View tests in a GPUI test window: the drawn order at a wide size (directory, badges, conversation, tasks, nothing after), the mockup's three widths, the directory gone with the badges first, neither, a zone with no repository, a zone with no directory, the muted and stale states, the card inside the zone, the stops and the reading order, and the right end empty. The existing tests that pin the old order move.

## 4. End to end

- [x] 4.1 Run the git and breadcrumb e2e cases (`agent-git-status`, `agent-subagent-*`, `agent-background-task-stop`) under `scripts/with-xvfb` and `systemd-run --user --scope`. The dump holds no layout, so the order is the view tests'; no case changes.

## 5. Docs

- [x] 5.1 README (the git row's description), `docs/code-map.md`, `docs/reference/debug-hooks.md` (the `git` stop's order), `ui/README.md`.
- [x] 5.2 Light and dark screenshots of the line, wide and narrow, with every badge.
