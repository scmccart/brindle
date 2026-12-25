# Design

## Context

- `AgentView::line` draws one row: a `Breadcrumb` of the directory, the conversation and the tasks, then the git row (`git_row`: a `HoverCard` whose trigger is one stop holding the `Badge`s) as a sibling at the row's right end. `fit_line` (pure, `model/git.rs`) says what a width keeps; `AgentView::measure_line` measures in prepaint and stores it.
- The order of the parts is in three places: `line` (what is drawn), `line_stops` (Tab), and `fit_line`'s sum of widths. The git row's gap to the breadcrumb (`git_gap`) is a row gap; the breadcrumb's separators are drawn by `Breadcrumb`, a `chevron-right` between two items.
- A `Breadcrumb` item is a `Page`, a `Link`, an `Ellipsis` or a `Menu`; only a `Badge` can follow an item's text (`Breadcrumb::badge`, G26).

## Goals / Non-Goals

**Goals:** the approved mockup; the same badges, give-up order, tooltips, card and names; the new order for Tab and a screen reader.

**Non-Goals:** a configurable layout (`agents-status-line-layout`); changing what a badge says; anything on the line's right end.

## Decisions

### 1. The parts and their order are data in the pure model

`model/background.rs` (a whole pure module already) gets a closed `LinePart` (`Directory`, `Git`, `Conversation`, `Tasks`), `line_segments(directory, git, tasks)` (the segments left to right, each the parts it holds: the first holds `Directory` and `Git`, in that order, and is absent when neither is there; so no separator comes before the conversation then) and `line_stops(git, menu, tasks)` (the parts that are Tab stops, in order). The view maps each part to an element or a focus handle and decides nothing about order (`fcis R1`). `agents-status-line-layout` would make the data a person's choice; nothing here builds that.

### 2. The git row goes inside the first item, not beside the trail

The first segment is the directory item with the git row after its text. The row stays one `HoverCard` trigger and one stop; it is only drawn inside the item. Separators then fall where the mockup puts them: none between the directory and the badges, one after the badges. The other way, a separate first segment drawn by the view with its own separator, would repeat the breadcrumb's separator and join in the view (`design R5`) and split the trail into two navigation nodes for a screen reader.

`brindle-ui`'s `Breadcrumb` has no place for it, so it gets one: `Breadcrumb::after(item, element)` puts an element after an item's text inside the item, as shadcn's `BreadcrumbItem` (an `li` holding any children) allows, and `BreadcrumbItem::Slot` is an item with no text of its own, for a first segment whose directory has gone. This widens G26 (`Breadcrumb::badge`, a `Badge` after an item's text) from a badge to the owner's element; it is not a new look, so it is flagged here and not built as a new gap (see the Design system table).

### 3. `fit_line` counts the first segment

`total` counts a segment for the first item when the directory shows **or** a badge is kept (the old sum counted the directory alone), a `join` between two segments, and `git_gap` only between a shown directory and a kept badge. `git_room` (what the row may take, so the branch's label is cut with an ellipsis when it alone doesn't fit) is the room less the rest of the line and less what adding the row costs: the gap when the directory shows, a join when it is gone (the row then makes the first segment). The steps and their order are unchanged. The gap itself is the item's own `gap-1.5`, the same space as between a page and its badge (G26); no new spacing.

### 4. The card opens from the row's start

`HoverCard`'s card is drawn above its trigger with its end aligned to the trigger's (`align="end"`), which suits a trigger at a row's right end. At the left, a 16rem card ending at a badge row 5rem wide would run off the zone and the window. Radix's `HoverCardContent` has an `align` prop (`start`, `center`, `end`); `HoverCard::align(HoverAlign)` takes `Start` and `End` (the default stays `End`), and the git row asks for `Start`. This is the reference's own prop, not an addition.

### 5. What shares the line's right end

Nothing draws there. The scroll-to-end button is the conversation list's, the context and usage items are the prompt input's, and no drag area spans the line. `justify_between` goes: the trail takes its width and the rest stays empty.

### 6. Restarts and failures

A view-only change: no state, wire message, config key or checkpoint, so a core restart, a crash and an upgrade do nothing to it. The git row's failure states (`no git`, `git error`, `git slow`) are the same badges in the same place; the focus handle still lives as long as the view, so a row that goes while focused moves focus to the zone's home.

## Layer map

- **Pure:** `LinePart`, `line_segments`, `line_stops` (`model/background.rs`), `fit_line` and `LineWidths` (`model/git.rs`), each with unit tests.
- **Shell:** `AgentView::line` builds the items from the segments, `measure_line` measures, `line_stops` maps parts to handles.
- **`brindle-ui`:** `Breadcrumb::after`, `BreadcrumbItem::Slot`, `HoverCard::align`, each with a component test and a gallery check.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The line | shadcn `Breadcrumb`: https://ui.shadcn.com/docs/components/breadcrumb | Approved gaps G23 and G41, unchanged |
| The git badges in the first item | shadcn `Badge` (https://ui.shadcn.com/docs/components/badge) inside `BreadcrumbItem`, which is an `li` holding any children | Approved gaps G26 (a badge in an item) and G35 (the badges as one hover-card trigger), now together; `Breadcrumb::after` and `BreadcrumbItem::Slot` carry them. A widening of G26 for the user to confirm: the look is the approved mockup's and uses the item's own `gap-1.5` |
| The hover card from the row's start | shadcn `HoverCard`: https://ui.shadcn.com/docs/components/hover-card, `HoverCardContent`'s `align` prop | none: the reference's prop |
| Spacing between directory and badges, and between badges | the item's `gap-1.5`; the badges' `gap-1` | none |

## Risks / Trade-offs

- [`Breadcrumb::after` widens an approved addition] → named in the table above for the user to confirm; the change is small and local, and the look is the mockup's.
- [A wide row of badges makes the directory the line's squeezed part] → the give-up order is the old one, so the badges give up before the directory does.
- [Tab's first stop of the line is now the badges, so shift-tab from the prompt reaches the tasks button first] → the keyboard requirement says so.

## Migration Plan

None.

## Questions for the user

1. **Is `Breadcrumb::after` (the owner's element after an item, widening G26) acceptable as built, or is it a gap to answer first?** Recommended: acceptable, since the reference's `BreadcrumbItem` takes any children and the look is the approved one. If not, the view work waits for the answer (next free id G48).
